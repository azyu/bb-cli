use std::collections::HashSet;
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::Path;

use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::client::{Client, LogRange};
use crate::context;
use crate::error::CliError;
use crate::render;
use crate::{
    ListOutput, PipelineGetRequest, PipelineListRequest, PipelineLogRequest, PipelineRequest,
    PipelineRunRequest, PipelineStepAction, PipelineStepRequest, PipelineStepsRequest,
    PipelineStopRequest, WriteOutput,
};

use super::commit::matches_sha;
use super::refs::valid_ref_name;
use super::support::{
    bare_uuid, client_from_profile, collect_query, optional_trimmed, parse_json_fields,
    parse_list_output, parse_write_output, print_json_list, print_json_object, required_string,
};

mod runner;

enum PipelineSelector {
    Uuid(String, String),
    Build(u64),
}

const PIPELINE_SELECTOR_NAME: &str = "pipeline selector";

const PIPELINE_JSON_FIELDS: &[&str] = &[
    "build_number",
    "completed_on",
    "created_on",
    "creator",
    "links",
    "state",
    "target",
    "trigger",
    "uuid",
];

const PIPELINE_STEPS_JSON_FIELDS: &[&str] = &[
    "completed_on",
    "image",
    "links",
    "name",
    "run_number",
    "script_commands",
    "setup_commands",
    "started_on",
    "state",
    "step",
    "trigger",
    "uuid",
];

pub(super) fn handle_pipeline<R: Read, O: Write, E: Write>(
    request: &PipelineRequest,
    stdin: &mut R,
    stdout: &mut O,
    stderr: &mut E,
) -> Result<(), CliError> {
    match request {
        PipelineRequest::Help => {
            write!(stdout, "{}", render::pipeline_usage()).map_err(CliError::from)
        }
        PipelineRequest::List(request) => handle_pipeline_list(request, stdout),
        PipelineRequest::Get(request) => handle_pipeline_get(request, stdout),
        PipelineRequest::Steps(request) => handle_pipeline_steps(request, stdout),
        PipelineRequest::StepHelp => {
            write!(stdout, "{}", render::pipeline_step_usage()).map_err(CliError::from)
        }
        PipelineRequest::Step(request) => handle_pipeline_step(request, stdout),
        PipelineRequest::RunnerHelp => {
            write!(stdout, "{}", render::pipeline_runner_usage()).map_err(CliError::from)
        }
        PipelineRequest::Runner(request) => runner::handle(request, stdout, stderr),
        PipelineRequest::Log(request) => handle_pipeline_log(request, stdout),
        PipelineRequest::Run(request) => handle_pipeline_run(request, stdin, stdout),
        PipelineRequest::Stop(request) => handle_pipeline_stop(request, stdout),
    }
}

fn pipeline_commit_fields(fields: &str) -> Result<String, CliError> {
    const HASH: &str = "values.target.commit.hash";
    let mut selectors: Vec<_> = fields.split(',').map(str::trim).collect();
    let mut sources = ["values", "values.target", "values.target.commit", HASH]
        .into_iter()
        .filter(|source| selectors.contains(source))
        .peekable();
    if !selectors.contains(&"next")
        || selectors.iter().any(|s| s.contains(['-', '+', '*']))
        || sources.peek().is_none()
    {
        return Err(CliError::InvalidInput(
            "with --commit, omit --fields or include next and one of values, values.target, values.target.commit or values.target.commit.hash. Selectors with -, + or * are not supported".into(),
        ));
    }
    // Cloud returns the hash with each of these objects. A nested selector replaces the object,
    // so `values,values.build_number` returns only the build number.
    let replaced = |source: &str| {
        selectors.iter().any(|s| {
            s.strip_prefix(source)
                .is_some_and(|rest| rest.starts_with('.'))
        })
    };
    if sources.all(replaced) {
        selectors.push(HASH);
    }
    Ok(selectors.join(","))
}

fn handle_pipeline_list<O: Write>(
    request: &PipelineListRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let output = parse_list_output(&request.output)?;
    let json_fields = parse_json_fields(
        request.json_fields.as_deref(),
        output == ListOutput::Json,
        "bb pipeline list",
        PIPELINE_JSON_FIELDS,
    )?;
    for (flag, value) in [
        ("--branch", &request.branch),
        ("--ref-name", &request.ref_name),
        ("--selector-pattern", &request.selector_pattern),
    ] {
        if value.as_deref().is_some_and(|v| v.trim().is_empty()) {
            return Err(CliError::InvalidInput(format!("{flag} must not be empty")));
        }
    }
    let mut query = collect_query([
        ("target.branch", request.branch.as_deref()),
        ("status", request.status.as_deref()),
        ("target.ref_name", request.ref_name.as_deref()),
        ("trigger_type", request.trigger_type.as_deref()),
        ("sort", request.sort.as_deref()),
    ]);
    if let Some(commit) = &request.commit {
        if commit.len() != 40 || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(CliError::InvalidInput(
                "--commit requires a full commit hash (40 hexadecimal characters)".into(),
            ));
        }
        // Even a single match can require scanning the entire pipeline history.
        query.push(("pagelen".into(), "100".into()));
        if let Some(fields) = &request.fields {
            query.push(("fields".into(), pipeline_commit_fields(fields)?));
        }
    } else if let Some(fields) = optional_trimmed(request.fields.as_deref()) {
        query.push(("fields".into(), fields.into()));
    }
    if let Some(pattern) = &request.selector_pattern {
        // Preserve spaces in quoted YAML keys that collect_query would trim.
        query.push(("target.selector.pattern".to_string(), pattern.clone()));
    }
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let client = client_from_profile(request.profile.as_deref())?;
    let path = format!("/repositories/{workspace}/{repo}/pipelines");
    let mut values = if let Some(commit) = &request.commit {
        // Cloud's exact hash filter splits builds of the same commit by letter case.
        // Cloud also stored a 12-character hash for some older builds.
        let limit = (!request.all).then_some(request.limit.unwrap_or(10));
        client.get_matching_values(&path, &query, limit, |pipeline| {
            pipeline["target"]["commit"]["hash"]
                .as_str()
                .is_some_and(|hash| hash.len() >= 7 && matches_sha(commit, hash))
        })?
    } else if request.all {
        client.get_all_values(&path, &query)?
    } else if let Some(limit) = request.limit {
        client.get_values_up_to(&path, &query, limit)?
    } else {
        client.get_page(&path, &query)?.0
    };
    values.iter_mut().for_each(remove_variables);

    match output {
        ListOutput::Json => print_json_list(stdout, &values, json_fields.as_deref()),
        ListOutput::Table => {
            write!(stdout, "{}", render::render_pipeline_table(&values)).map_err(CliError::from)
        }
    }
}

fn handle_pipeline_get<O: Write>(
    request: &PipelineGetRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    let json_fields = parse_json_fields(
        request.json_fields.as_deref(),
        output == WriteOutput::Json,
        "bb pipeline get",
        PIPELINE_JSON_FIELDS,
    )?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let selector = validate_pipeline_selector(
        request.uuid.as_deref(),
        request.build.as_deref(),
        request.positional_selector.as_deref(),
    )?;
    let client = client_from_profile(request.profile.as_deref())?;
    let (_, pipeline_uuid) = resolve_pipeline_selector(&client, &workspace, &repo, &selector)?;
    let query = collect_query([("fields", request.fields.as_deref())]);
    let mut value = client.request_value(
        Method::GET,
        &format!("/repositories/{workspace}/{repo}/pipelines/{pipeline_uuid}"),
        &query,
        None,
    )?;
    remove_variables(&mut value);

    match output {
        WriteOutput::Json => print_json_object(stdout, &value, json_fields.as_deref()),
        WriteOutput::Text => write_pipeline_summary(stdout, "Pipeline", &value),
    }
}

fn handle_pipeline_steps<O: Write>(
    request: &PipelineStepsRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let output = parse_list_output(&request.output)?;
    let json_fields = parse_json_fields(
        request.json_fields.as_deref(),
        output == ListOutput::Json,
        "bb pipeline steps",
        PIPELINE_STEPS_JSON_FIELDS,
    )?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let selector = validate_pipeline_selector(
        request.uuid.as_deref(),
        request.build.as_deref(),
        request.positional_selector.as_deref(),
    )?;
    let client = client_from_profile(request.profile.as_deref())?;
    let (_, pipeline_uuid) = resolve_pipeline_selector(&client, &workspace, &repo, &selector)?;
    let query = collect_query([
        ("sort", request.sort.as_deref()),
        ("fields", request.fields.as_deref()),
    ]);
    let path = format!("/repositories/{workspace}/{repo}/pipelines/{pipeline_uuid}/steps");
    let mut values = if request.all {
        client.get_all_values(&path, &query)?
    } else {
        client.get_page(&path, &query)?.0
    };
    values.iter_mut().for_each(remove_image_credentials);

    match output {
        ListOutput::Json => print_json_list(stdout, &values, json_fields.as_deref()),
        ListOutput::Table => write!(stdout, "{}", render::render_pipeline_steps_table(&values))
            .map_err(CliError::from),
    }
}

fn remove_variables(pipeline: &mut Value) {
    if let Some(fields) = pipeline.as_object_mut() {
        fields.remove("variables");
    }
}

/// Bitbucket repeats registry credentials in an undocumented `image.auth` object,
/// which also holds the AWS keys for ECR images. The YAML format puts these keys in `image.aws`
/// and allows the same image options for service containers. Bitbucket documents no response
/// shape for services, so this checks `image` objects at any depth.
fn remove_image_credentials(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            if let Some(image) = fields.get_mut("image").and_then(Value::as_object_mut) {
                for secret in ["password", "auth", "aws"] {
                    image.remove(secret);
                }
            }
            fields.values_mut().for_each(remove_image_credentials);
        }
        Value::Array(items) => items.iter_mut().for_each(remove_image_credentials),
        _ => {}
    }
}

fn handle_pipeline_step<O: Write>(
    request: &PipelineStepRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let selector = validate_pipeline_selector(
        request.uuid.as_deref(),
        request.build.as_deref(),
        request.positional_selector.as_deref(),
    )?;
    let (step, step_uuid) = normalize_uuid_arg("--step", request.step.as_deref())?;
    if bare_uuid(&step).is_none() {
        return Err(CliError::InvalidInput(
            "--step must be a Bitbucket UUID".into(),
        ));
    }
    // Resolve numeric builds only after validating the action's output and nested IDs.
    let target = || -> Result<_, CliError> {
        let (workspace, repo) = context::resolve_repo_target(
            request.workspace.as_deref(),
            request.repo.as_deref(),
            true,
        )?;
        let client = client_from_profile(request.profile.as_deref())?;
        let (pipeline, pipeline_uuid) =
            resolve_pipeline_selector(&client, &workspace, &repo, &selector)?;
        let path =
            format!("/repositories/{workspace}/{repo}/pipelines/{pipeline_uuid}/steps/{step_uuid}");
        Ok((client, pipeline, path))
    };
    match &request.action {
        PipelineStepAction::Get => {
            let output = parse_write_output(&request.output)?;
            let (client, _, path) = target()?;
            let mut value = client.request_object(Method::GET, &path, &[], None, StatusCode::OK)?;
            remove_image_credentials(&mut value);
            match output {
                WriteOutput::Json => render::print_json(stdout, &value),
                WriteOutput::Text => {
                    writeln!(stdout, "Step {}", value["uuid"].as_str().unwrap_or(&step))?;
                    writeln!(
                        stdout,
                        "State: {}",
                        value["state"]["name"].as_str().unwrap_or("-")
                    )?;
                    for (label, field) in [
                        ("Name", value.get("name").unwrap_or(&value["step"]["name"])),
                        ("Stage", &value["state"]["stage"]["name"]),
                        ("Result", &value["state"]["result"]["name"]),
                        ("Started", &value["started_on"]),
                        ("Completed", &value["completed_on"]),
                        ("URL", &value["links"]["html"]["href"]),
                    ] {
                        if let Some(text) = field.as_str().filter(|s| !s.trim().is_empty()) {
                            writeln!(stdout, "{label}: {text}")?;
                        }
                    }
                    Ok(())
                }
            }
        }
        PipelineStepAction::TestCases { all } => {
            let output = parse_list_output(&request.output)?;
            let (client, _, path) = target()?;
            let path = format!("{path}/test_reports/test_cases");
            let values = if *all {
                client.get_all_values(&path, &[])?
            } else {
                client.get_page(&path, &[])?.0
            };
            match output {
                ListOutput::Json => render::print_json(stdout, &values),
                ListOutput::Table => write!(
                    stdout,
                    "{}",
                    render::render_pipeline_test_cases_table(&values)
                )
                .map_err(CliError::from),
            }
        }
        PipelineStepAction::TestReport | PipelineStepAction::TestCaseReasons { .. } => {
            let output = parse_write_output(&request.output)?;
            let (suffix, label) =
                if let PipelineStepAction::TestCaseReasons { test_case } = &request.action {
                    let (_, case) = normalize_uuid_arg("--test-case", test_case.as_deref())?;
                    (
                        format!("/test_cases/{case}/test_case_reasons"),
                        "test case reasons",
                    )
                } else {
                    (String::new(), "test report data")
                };
            let (client, _, path) = target()?;
            let value = client.request_value(
                Method::GET,
                &format!("{path}/test_reports{suffix}"),
                &[],
                None,
            )?;
            match output {
                WriteOutput::Json => render::print_json(stdout, &value),
                WriteOutput::Text => write_test_data(stdout, &value, label),
            }
        }
        PipelineStepAction::Start => {
            let output = parse_write_output(&request.output)?;
            let (client, pipeline, path) = target()?;
            let location = client.start_pipeline_step(&format!("{path}/start"))?;
            match output {
                WriteOutput::Json => render::print_json(
                    stdout,
                    &json!({
                        "pipeline_uuid": pipeline, "step_uuid": step,
                        "http_status": StatusCode::ACCEPTED.as_u16(), "location": location,
                    }),
                ),
                WriteOutput::Text => {
                    writeln!(
                        stdout,
                        "Start request accepted for step {step} in pipeline {pipeline} (HTTP 202)"
                    )?;
                    if let Some(url) = location {
                        writeln!(stdout, "Location: {url}")?;
                    }
                    Ok(())
                }
            }
        }
    }
}

fn write_test_data(stdout: &mut impl Write, value: &Value, label: &str) -> Result<(), CliError> {
    match value {
        Value::Object(fields) if !fields.is_empty() => {
            for (key, field) in fields {
                if let Some(text) = field.as_str() {
                    writeln!(stdout, "{key}: {text}")?;
                } else {
                    writeln!(stdout, "{key}: {field}")?;
                }
            }
        }
        Value::Array(items) if !items.is_empty() => return render::print_json(stdout, value),
        Value::String(text) if !text.is_empty() => writeln!(stdout, "{text}")?,
        Value::Bool(_) | Value::Number(_) => writeln!(stdout, "{value}")?,
        _ => writeln!(stdout, "No {label} returned.")?,
    }
    Ok(())
}

fn handle_pipeline_log<O: Write>(
    request: &PipelineLogRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let selector = validate_pipeline_selector(
        request.uuid.as_deref(),
        request.build.as_deref(),
        request.positional_selector.as_deref(),
    )?;
    let (step_display_uuid, step_uuid) = normalize_uuid_arg("--step", request.step.as_deref())?;
    let log_uuid = request
        .log_uuid
        .as_deref()
        .map(|uuid| normalize_uuid_arg("--log-uuid", Some(uuid)))
        .transpose()?;
    let range = request.range.as_deref().map(LogRange::parse).transpose()?;
    let client = client_from_profile(request.profile.as_deref())?;
    let (pipeline_display_uuid, pipeline_uuid) =
        resolve_pipeline_selector(&client, &workspace, &repo, &selector)?;
    let step =
        format!("/repositories/{workspace}/{repo}/pipelines/{pipeline_uuid}/steps/{step_uuid}");
    let path = match &log_uuid {
        Some((_, encoded)) => format!("{step}/logs/{encoded}"),
        None => format!("{step}/log"),
    };
    let bytes = client.pipeline_log(&path, range)?;
    match output {
        WriteOutput::Text => stdout.write_all(&bytes).map_err(CliError::from),
        WriteOutput::Json => {
            let log = if range.is_none() {
                String::from_utf8_lossy(&bytes).into_owned()
            } else {
                String::from_utf8(bytes).map_err(|_| {
                    CliError::InvalidInput(
                        "log range is not valid UTF-8. Adjust --range or use --output text to preserve the bytes".into(),
                    )
                })?
            };
            let mut value = json!({
                "pipeline_uuid": pipeline_display_uuid,
                "step_uuid": step_display_uuid,
                "log": log,
            });
            if let Some((uuid, _)) = log_uuid {
                value["log_uuid"] = json!(uuid);
            }
            render::print_json(stdout, &value)
        }
    }
}

fn handle_pipeline_run<R: Read, O: Write>(
    request: &PipelineRunRequest,
    stdin: &mut R,
    stdout: &mut O,
) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    // Quoted YAML keys may carry spaces. Only trim to check for blanks.
    for (flag, pattern) in [
        ("--custom", &request.custom),
        ("--selector-pattern", &request.selector_pattern),
    ] {
        if pattern.as_deref().is_some_and(|p| p.trim().is_empty()) {
            return Err(CliError::InvalidInput(format!("{flag} must not be empty")));
        }
    }
    let value = match request.yaml.as_deref() {
        Some(file) => run_yaml(request, file, stdin)?,
        None => run_json(request, stdin)?,
    };
    match output {
        WriteOutput::Json => render::print_json(stdout, &value),
        WriteOutput::Text => write_pipeline_summary(stdout, "Triggered pipeline", &value),
    }
}

fn run_endpoint(request: &PipelineRunRequest) -> Result<(Client, String), CliError> {
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let client = client_from_profile(request.profile.as_deref())?;
    Ok((
        client,
        format!("/repositories/{workspace}/{repo}/pipelines"),
    ))
}

fn yaml_is_blank(bytes: &[u8]) -> bool {
    fn wide<const N: usize>(bytes: &[u8], decode: impl Fn([u8; N]) -> u32) -> bool {
        let (units, tail) = bytes.as_chunks::<N>();
        tail.is_empty()
            && units
                .iter()
                .copied()
                .map(decode)
                .skip_while(|&unit| unit == 0xfeff)
                .all(|unit| char::from_u32(unit).is_some_and(char::is_whitespace))
    }

    // YAML 1.2.2 §5.2 checks UTF-32 first because its LE mark starts with the UTF-16LE mark.
    match bytes {
        [0, 0, 0xfe, 0xff, ..] | [0, 0, 0, 0..=0x7f, ..] => wide(bytes, u32::from_be_bytes),
        [0xff, 0xfe, 0, 0, ..] | [0..=0x7f, 0, 0, 0, ..] => wide(bytes, u32::from_le_bytes),
        [0xfe, 0xff, ..] | [0, 0..=0x7f, ..] => wide(bytes, |u| u16::from_be_bytes(u).into()),
        [0xff, 0xfe, ..] | [0..=0x7f, 0, ..] => wide(bytes, |u| u16::from_le_bytes(u).into()),
        _ => std::str::from_utf8(bytes)
            .is_ok_and(|s| s.trim_start_matches('\u{feff}').trim().is_empty()),
    }
}

fn run_yaml(
    request: &PipelineRunRequest,
    file: &Path,
    stdin: &mut impl Read,
) -> Result<Value, CliError> {
    let branch = request.branch.as_deref().unwrap_or_default();
    if branch.trim().is_empty()
        || !valid_ref_name(branch)
        || branch.starts_with('-')
        || branch == "HEAD"
    {
        return Err(CliError::InvalidInput(
            "--yaml requires --branch with a short Git branch name".into(),
        ));
    }
    let mut query = vec![
        ("target.type".into(), "pipeline_ref_target".into()),
        ("target.ref_type".into(), "branch".into()),
        ("target.ref_name".into(), branch.to_owned()),
    ];
    if let Some(pattern) = &request.custom {
        query.push(("target.selector.type".into(), "custom".into()));
        query.push(("target.selector.pattern".into(), pattern.clone()));
    }
    let yaml = if file.as_os_str() == "-" {
        let mut bytes = Vec::new();
        stdin.read_to_end(&mut bytes).map(|_| bytes)
    } else {
        std::fs::read(file)
    }
    .map_err(|e| CliError::Io(format!("read --yaml: {e}")))?;
    if yaml_is_blank(&yaml) {
        return Err(CliError::InvalidInput("--yaml must not be empty".into()));
    }
    let (client, path) = run_endpoint(request)?;
    let pipeline = client.run_yaml_pipeline(&path, &query, yaml)?;
    let uuid = pipeline["uuid"].as_str().unwrap_or_default();
    if bare_uuid(uuid).is_none()
        || pipeline.get("type").is_some_and(|kind| kind != "pipeline")
        || pipeline.get("error").is_some()
    {
        return Err(CliError::Api {
            status: 201,
            body: "expected a pipeline with a UUID. Check the run before retrying".into(),
        });
    }
    Ok(run_summary(&pipeline, uuid))
}

fn run_json(request: &PipelineRunRequest, stdin: &mut impl Read) -> Result<Value, CliError> {
    let mut body = json!({"target": run_target(request)?});
    let variables = request
        .variables
        .as_deref()
        .map(|path| read_run_variables(path, stdin))
        .transpose()?;
    if let Some(variables) = &variables {
        body["variables"] = json!(variables);
    }
    let (client, path) = run_endpoint(request)?;
    let mut value = client.run_pipeline(&path, body)?;
    if let Some(variables) = variables {
        value = variable_run_summary(&value, &variables)?;
    } else {
        remove_variables(&mut value);
    }
    Ok(value)
}

// Bitbucket stores a full hash in the letter case it receives.
fn commit_hash(flag: &str, value: &str) -> Result<String, CliError> {
    let hash = value.trim();
    if hash.is_empty() || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CliError::InvalidInput(format!(
            "{flag} must be a hexadecimal commit hash"
        )));
    }
    Ok(hash.to_ascii_lowercase())
}

fn run_target(request: &PipelineRunRequest) -> Result<Value, CliError> {
    let commit = request
        .commit
        .as_deref()
        .map(|s| commit_hash("--commit", s))
        .transpose()?;
    if let Some(pr) = request.pr {
        let source = required_string("--source is required", request.source.as_deref())?;
        let destination =
            required_string("--destination is required", request.destination.as_deref())?;
        let source_hash = required_string("--commit is required", commit.as_deref())?;
        let destination_hash = commit_hash(
            "--destination-commit",
            request.destination_commit.as_deref().unwrap_or_default(),
        )?;
        return Ok(json!({
            "type": "pipeline_pullrequest_target",
            "pullrequest": {"id": pr.to_string()},
            "source": source, "destination": destination,
            "commit": {"hash": source_hash},
            "destination_commit": {"hash": destination_hash},
            "selector": {"type": "pull-requests", "pattern": request.selector_pattern.as_deref().unwrap_or("**")}
        }));
    }
    let mut target = match (&request.branch, &request.tag) {
        (Some(name), None) | (None, Some(name)) => {
            let kind = if request.branch.is_some() {
                "branch"
            } else {
                "tag"
            };
            let name = required_string(&format!("--{kind} must not be empty"), Some(name))?;
            json!({"type":"pipeline_ref_target", "ref_type":kind, "ref_name":name})
        }
        (None, None) if commit.is_some() => {
            if request.custom.is_none() {
                return Err(CliError::InvalidInput(
                    "--commit without a branch, tag or PR requires --custom".to_string(),
                ));
            }
            json!({"type": "pipeline_commit_target"})
        }
        _ => {
            return Err(CliError::InvalidInput(
                "specify --branch, --tag, --commit with --custom, or --pr".to_string(),
            ));
        }
    };
    if let Some(hash) = commit {
        target["commit"] = json!({"type": "commit", "hash": hash});
    }
    if let Some(pattern) = &request.custom {
        target["selector"] = json!({"type": "custom", "pattern": pattern});
    }
    Ok(target)
}

// Untagged struct variants require JSON objects. A plain struct also accepts a positional array.
#[derive(Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
enum RunVariable {
    Plain {
        key: String,
        value: String,
    },
    WithFlag {
        key: String,
        value: String,
        secured: bool,
    },
}

impl RunVariable {
    fn fields(&self) -> (&str, &str) {
        match self {
            Self::Plain { key, value } | Self::WithFlag { key, value, .. } => (key, value),
        }
    }
}

fn read_run_variables(path: &str, stdin: &mut impl Read) -> Result<Vec<RunVariable>, CliError> {
    let parsed = if path == "-" {
        serde_json::from_reader(stdin)
    } else {
        let file = File::open(path).map_err(|e| CliError::Io(format!("read --variables: {e}")))?;
        serde_json::from_reader(BufReader::new(file))
    };
    let variables: Vec<RunVariable> = parsed.map_err(|error| {
        if error.is_io() {
            return CliError::Io("could not read --variables".to_string());
        }
        CliError::InvalidInput(
            "--variables expects a JSON array of objects with string key and value fields and an optional boolean secured field".to_string(),
        )
    })?;
    let mut keys = HashSet::new();
    for variable in &variables {
        let (key, value) = variable.fields();
        if key.is_empty()
            || key.as_bytes()[0].is_ascii_digit()
            || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(CliError::InvalidInput(
                "--variables keys must contain only ASCII letters, digits and underscores and cannot start with a digit".to_string(),
            ));
        }
        if !keys.insert(key) {
            return Err(CliError::InvalidInput(
                "--variables has a duplicate key".to_string(),
            ));
        }
        if value.chars().count() > 120_000 {
            return Err(CliError::InvalidInput(
                "--variables values cannot exceed 120000 characters".to_string(),
            ));
        }
    }
    Ok(variables)
}

fn variable_run_summary(value: &Value, variables: &[RunVariable]) -> Result<Value, CliError> {
    let uuid = value["uuid"].as_str().unwrap_or_default().trim();
    let id = uuid.trim_matches(['{', '}']);
    // A short value such as "1" can legitimately occur in a generated UUID.
    let standard_uuid = id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        });
    if normalize_uuid_arg("--uuid", Some(uuid)).is_err()
        || variables.iter().any(|variable| {
            let input = variable.fields().1.trim();
            !input.is_empty()
                && (uuid == input || id == input || !standard_uuid && uuid.contains(input))
        })
    {
        return Err(CliError::Api {
            status: 201,
            body: "invalid pipeline UUID. Check pipeline status before retrying".to_string(),
        });
    }
    Ok(run_summary(value, uuid))
}

// The server may echo YAML or variable values anywhere, including links and diagnostics.
fn run_summary(value: &Value, uuid: &str) -> Value {
    let mut summary = json!({"uuid":uuid});
    if let Some(number) = value["build_number"].as_u64() {
        summary["build_number"] = json!(number);
    }
    if let Some(name @ ("PARSING" | "PENDING" | "IN_PROGRESS" | "COMPLETED")) =
        value["state"]["name"].as_str()
    {
        summary["state"] = json!({"name":name});
    }
    summary
}

fn handle_pipeline_stop<O: Write>(
    request: &PipelineStopRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    let selector = validate_pipeline_selector(
        request.uuid.as_deref(),
        request.build.as_deref(),
        request.positional_selector.as_deref(),
    )?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let client = client_from_profile(request.profile.as_deref())?;
    let (pipeline_display_uuid, pipeline_uuid) =
        resolve_pipeline_selector(&client, &workspace, &repo, &selector)?;
    client.request_no_content(
        Method::POST,
        &format!("/repositories/{workspace}/{repo}/pipelines/{pipeline_uuid}/stopPipeline"),
        &[],
    )?;

    match output {
        WriteOutput::Text => writeln!(
            stdout,
            "Requested stop for pipeline {pipeline_display_uuid}"
        )
        .map_err(CliError::from),
        WriteOutput::Json => render::print_json(
            stdout,
            &json!({
                "uuid": pipeline_display_uuid,
                "action": "stop_requested",
                "ok": true,
            }),
        ),
    }
}

fn write_pipeline_summary<O: Write>(
    stdout: &mut O,
    heading: &str,
    value: &Value,
) -> Result<(), CliError> {
    writeln!(
        stdout,
        "{heading} {}",
        render::string_field(value, &["uuid"]).unwrap_or("-")
    )?;
    writeln!(stdout, "State: {}", render::pipeline_state_label(value))?;
    if let Some(reference) = render::string_field(value, &["target", "ref_name"]) {
        if !reference.trim().is_empty() {
            writeln!(stdout, "Ref: {reference}")?;
        }
    }
    if let Some(build_number) = render::int_field(value, &["build_number"]) {
        if build_number > 0 {
            writeln!(stdout, "Build: {build_number}")?;
        }
    }
    if let Some(url) = render::string_field(value, &["links", "html", "href"]) {
        if !url.trim().is_empty() {
            writeln!(stdout, "URL: {url}")?;
        }
    }
    Ok(())
}
fn normalize_uuid_arg(flag_name: &str, value: Option<&str>) -> Result<(String, String), CliError> {
    let value = required_string(&format!("{flag_name} is required"), value)?;
    let trimmed = value.trim();
    let lowercase = trimmed.to_ascii_lowercase();
    let has_encoded_open = lowercase.starts_with("%7b");
    let has_encoded_close = lowercase.ends_with("%7d");
    if has_encoded_open ^ has_encoded_close {
        return Err(CliError::InvalidInput(format!(
            "{flag_name} must be a Bitbucket UUID"
        )));
    }
    if has_encoded_open && has_encoded_close && trimmed.len() > 6 {
        let inner = &trimmed[3..trimmed.len() - 3];
        validate_uuid_arg(flag_name, inner)?;
        return Ok((format!("{{{inner}}}"), format!("%7B{inner}%7D")));
    }

    let has_open_brace = trimmed.starts_with('{');
    let has_close_brace = trimmed.ends_with('}');
    if has_open_brace ^ has_close_brace {
        return Err(CliError::InvalidInput(format!(
            "{flag_name} must be a Bitbucket UUID"
        )));
    }

    let inner = trimmed.strip_prefix('{').unwrap_or(trimmed);
    let inner = inner.strip_suffix('}').unwrap_or(inner);
    validate_uuid_arg(flag_name, inner)?;
    Ok((format!("{{{inner}}}"), format!("%7B{inner}%7D")))
}

fn validate_pipeline_selector(
    uuid: Option<&str>,
    build: Option<&str>,
    positional_selector: Option<&str>,
) -> Result<PipelineSelector, CliError> {
    match (uuid, build, positional_selector) {
        (Some(uuid), None, None) => {
            let (display_uuid, encoded_uuid) = normalize_uuid_arg("--uuid", Some(uuid))?;
            Ok(PipelineSelector::Uuid(display_uuid, encoded_uuid))
        }
        (None, Some(build), None) => Ok(PipelineSelector::Build(parse_pipeline_build_arg(
            "--build", build,
        )?)),
        (None, None, Some(selector)) => {
            let selector = selector.trim();
            if selector.starts_with('{') {
                let (display_uuid, encoded_uuid) =
                    normalize_uuid_arg(PIPELINE_SELECTOR_NAME, Some(selector))?;
                Ok(PipelineSelector::Uuid(display_uuid, encoded_uuid))
            } else {
                Ok(PipelineSelector::Build(parse_pipeline_build_arg(
                    PIPELINE_SELECTOR_NAME,
                    selector,
                )?))
            }
        }
        (None, None, None) => Err(CliError::InvalidInput(
            "pipeline identifier is required: pass a build number or {uuid} positionally, or --uuid/--build"
                .to_string(),
        )),
        _ => Err(CliError::InvalidInput(
            "pass exactly one of the positional selector, --uuid, or --build".to_string(),
        )),
    }
}

fn resolve_pipeline_selector(
    client: &Client,
    workspace: &str,
    repo: &str,
    selector: &PipelineSelector,
) -> Result<(String, String), CliError> {
    match selector {
        PipelineSelector::Uuid(display_uuid, encoded_uuid) => {
            Ok((display_uuid.clone(), encoded_uuid.clone()))
        }
        PipelineSelector::Build(build) => {
            resolve_pipeline_build_lookup(client, workspace, repo, *build)
        }
    }
}

fn parse_pipeline_build_arg(arg_name: &str, build: &str) -> Result<u64, CliError> {
    let build = required_string(&format!("{arg_name} is required"), Some(build))?;
    let build = build
        .parse::<u64>()
        .map_err(|_| CliError::InvalidInput(format!("{arg_name} must be a positive integer")))?;
    if build == 0 {
        return Err(CliError::InvalidInput(format!(
            "{arg_name} must be a positive integer"
        )));
    }
    Ok(build)
}

fn resolve_pipeline_build_lookup(
    client: &Client,
    workspace: &str,
    repo: &str,
    build: u64,
) -> Result<(String, String), CliError> {
    let value = client.request_value(
        Method::GET,
        &format!("/repositories/{workspace}/{repo}/pipelines/{build}"),
        &[],
        None,
    )?;
    let returned_build = value
        .get("build_number")
        .and_then(Value::as_u64)
        .ok_or_else(|| {
            CliError::Internal("pipeline lookup response missing build_number".to_string())
        })?;
    if returned_build != build {
        return Err(CliError::Internal(format!(
            "pipeline lookup returned build {returned_build}, expected {build}"
        )));
    }
    let uuid = value
        .get("uuid")
        .and_then(Value::as_str)
        .ok_or_else(|| CliError::Internal("pipeline lookup response missing uuid".to_string()))?;
    normalize_uuid_arg("--build", Some(uuid))
}

/// The UUID is interpolated into the URL path; allowlist characters so backslashes, dot
/// segments, or internal whitespace cannot alter the path.
fn validate_uuid_arg(flag_name: &str, value: &str) -> Result<(), CliError> {
    if value.is_empty()
        || !value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
    {
        return Err(CliError::InvalidInput(format!(
            "{flag_name} must be a Bitbucket UUID"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_pipeline_selector_reads_positional_build_number() {
        let selector = validate_pipeline_selector(None, None, Some("14588"))
            .expect("positional build number should be accepted");

        assert!(matches!(selector, PipelineSelector::Build(14588)));
    }

    #[test]
    fn validate_pipeline_selector_reads_positional_uuid() {
        let selector = validate_pipeline_selector(None, None, Some("{pipe-123}"))
            .expect("positional uuid should be accepted");

        let PipelineSelector::Uuid(display_uuid, encoded_uuid) = selector else {
            panic!("expected uuid selector");
        };
        assert_eq!(display_uuid, "{pipe-123}");
        assert_eq!(encoded_uuid, "%7Bpipe-123%7D");
    }

    #[test]
    fn validate_pipeline_selector_rejects_non_numeric_positional() {
        let Err(error) = validate_pipeline_selector(None, None, Some("abc")) else {
            panic!("positional selector should be rejected");
        };

        assert_eq!(error.code(), "invalid_input");
        assert_eq!(
            error.message(),
            "pipeline selector must be a positive integer"
        );
    }

    #[test]
    fn validate_pipeline_selector_rejects_zero_positional() {
        let Err(error) = validate_pipeline_selector(None, None, Some("0")) else {
            panic!("positional selector should be rejected");
        };

        assert_eq!(error.code(), "invalid_input");
        assert_eq!(
            error.message(),
            "pipeline selector must be a positive integer"
        );
    }

    #[test]
    fn validate_pipeline_selector_rejects_positional_with_flags() {
        for (uuid, build) in [(Some("{pipe-123}"), None), (None, Some("17"))] {
            let Err(error) = validate_pipeline_selector(uuid, build, Some("17")) else {
                panic!("positional selector with a flag should be rejected");
            };

            assert_eq!(error.code(), "invalid_input");
            assert_eq!(
                error.message(),
                "pass exactly one of the positional selector, --uuid, or --build"
            );
        }
    }

    #[test]
    fn validate_pipeline_selector_requires_an_identifier() {
        let Err(error) = validate_pipeline_selector(None, None, None) else {
            panic!("missing identifier should be rejected");
        };

        assert_eq!(error.code(), "invalid_input");
        assert_eq!(
            error.message(),
            "pipeline identifier is required: pass a build number or {uuid} positionally, or --uuid/--build"
        );
    }

    #[test]
    fn validate_uuid_arg_rejects_path_traversal_characters() {
        assert!(validate_uuid_arg("--uuid", "pipe-123").is_ok());
        for bad in [
            r"..\..\widgets",
            "..",
            ".",
            "a/b",
            "a?b",
            "a#b",
            "a%2Fb",
            " pipe-123 ",
        ] {
            assert!(
                validate_uuid_arg("--uuid", bad).is_err(),
                "{bad} should be rejected"
            );
        }
        assert!(normalize_uuid_arg("--uuid", Some("%7B pipe-123 %7D")).is_err());
        assert!(normalize_uuid_arg("--uuid", Some("{ pipe-123 }")).is_err());
    }
}
