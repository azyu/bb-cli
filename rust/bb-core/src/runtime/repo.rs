use std::io::Write;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::context;
use crate::error::CliError;
use crate::render;
use crate::{
    ListOutput, RepoAction, RepoListRequest, RepoRequest, RepoSettings, RepoTargetRequest,
    WriteOutput,
};

use super::support::{
    braced_uuid, client_from_profile, collect_query, parse_json_fields, parse_list_output,
    parse_write_output, print_json_list, print_json_object,
};

const REPO_JSON_FIELDS: &[&str] = &[
    "description",
    "full_name",
    "is_private",
    "links",
    "mainbranch",
    "name",
    "project",
    "scm",
    "slug",
    "updated_on",
    "uuid",
];

pub(super) fn handle_repo<O: Write>(request: &RepoRequest, stdout: &mut O) -> Result<(), CliError> {
    match request {
        RepoRequest::Help => write!(stdout, "{}", render::repo_usage()).map_err(CliError::from),
        RepoRequest::ForkHelp => {
            write!(stdout, "{}", render::repo_fork_usage()).map_err(CliError::from)
        }
        RepoRequest::List(list) => handle_repo_list(list, None, stdout),
        RepoRequest::ForkList { list, repo } => {
            let (workspace, repo) = repo_target(list.workspace.as_deref(), repo.as_deref())?;
            handle_repo_list(list, Some(&format!("{workspace}/{repo}")), stdout)
        }
        RepoRequest::Target(target) => handle_target(target, stdout),
    }
}

fn handle_repo_list(
    request: &RepoListRequest,
    parent: Option<&str>,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let output = parse_list_output(&request.output)?;
    let json_fields = parse_json_fields(
        request.json_fields.as_deref(),
        output == ListOutput::Json,
        if parent.is_some() {
            "bb repo fork list"
        } else {
            "bb repo list"
        },
        REPO_JSON_FIELDS,
    )?;
    let query = collect_query([
        ("q", request.q.as_deref()),
        ("sort", request.sort.as_deref()),
        ("fields", request.fields.as_deref()),
    ]);
    let values = if let Some(parent) = parent {
        let path = format!("/repositories/{parent}/forks");
        let client = client_from_profile(request.profile.as_deref())?;
        let values = client.list_values(&path, &query, request.all, None)?;
        let partial = query.iter().any(|(key, _)| key == "fields");
        if !values
            .iter()
            .all(|value| is_repository(value, None, partial))
        {
            return Err(CliError::Internal(
                "expected an array of repository forks".into(),
            ));
        }
        values
    } else {
        let (workspace, _) =
            context::resolve_repo_target(request.workspace.as_deref(), None, false)?;
        let client = client_from_profile(request.profile.as_deref())?;
        let path = format!("/repositories/{workspace}");
        if request.all {
            client.get_all_values(&path, &query)?
        } else {
            client.get_page(&path, &query)?.0
        }
    };

    match output {
        ListOutput::Json => print_json_list(stdout, &values, json_fields.as_deref()),
        ListOutput::Table => {
            write!(stdout, "{}", render::render_repo_table(&values)).map_err(CliError::from)
        }
    }
}

fn repo_target(workspace: Option<&str>, repo: Option<&str>) -> Result<(String, String), CliError> {
    let (workspace, repo) = context::resolve_repo_target(workspace, repo, true)?;
    if !context::valid_workspace_id(&workspace) {
        return Err(CliError::InvalidInput(
            "expected a workspace ID with ASCII letters, digits, '-' or '_'".into(),
        ));
    }
    validate_slug("--repo", &repo)?;
    Ok((workspace, repo))
}

pub(super) fn validate_slug(flag: &str, slug: &str) -> Result<(), CliError> {
    if !context::valid_repo_slug(slug)
        || (!slug.bytes().all(|b| b == b'-')
            && (slug.starts_with('-') || slug.ends_with('-') || slug.contains("--")))
    {
        return Err(CliError::InvalidInput(format!(
            "{flag} requires a valid Bitbucket Cloud repository slug (1 to 62 ASCII letters, digits, '-', '_' or '.')"
        )));
    }
    Ok(())
}

pub(super) fn is_repository(value: &Value, expected: Option<&str>, partial: bool) -> bool {
    if !value.is_object()
        || value.get("error").is_some()
        || value.get("type").is_some_and(|kind| kind != "repository")
    {
        return false;
    }
    let full_name = match value.get("full_name") {
        Some(name) => name.as_str(),
        None if partial => expected,
        None => return false,
    };
    let Some(full_name) = full_name else {
        return partial && value.get("full_name").is_none();
    };
    let Some((workspace, slug)) = full_name.split_once('/') else {
        return false;
    };
    !workspace.is_empty()
        && !slug.is_empty()
        && !slug.contains('/')
        && expected.is_none_or(|name| name.eq_ignore_ascii_case(full_name))
        && value
            .get("slug")
            .is_none_or(|s| s.as_str().is_some_and(|s| s.eq_ignore_ascii_case(slug)))
        && value["workspace"].get("slug").is_none_or(|s| {
            s.as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(workspace))
        })
}

pub(super) fn matches_target(item: &Value, workspace: &str, slug: &str) -> bool {
    let matches_id = |record: &Value, id: &str| {
        let field = if braced_uuid(id) { "uuid" } else { "slug" };
        record
            .get(field)
            .is_none_or(|s| s.as_str().is_some_and(|s| s.eq_ignore_ascii_case(id)))
    };
    is_repository(item, None, true)
        && matches_id(item, slug)
        && matches_id(&item["workspace"], workspace)
        && item["full_name"].as_str().is_none_or(|name| {
            name.split_once('/').is_some_and(|(ws, repo)| {
                (braced_uuid(workspace) || ws.eq_ignore_ascii_case(workspace))
                    && (braced_uuid(slug) || repo.eq_ignore_ascii_case(slug))
            })
        })
}

fn settings_body(settings: &RepoSettings, creating: bool) -> Result<Value, CliError> {
    let mut body = json!({});
    if let Some(description) = &settings.description {
        body["description"] = json!(description);
    }
    if let Some(key) = &settings.project_key {
        if key.is_empty() || key.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(CliError::InvalidInput(
                "--project-key must be a nonblank key without whitespace".into(),
            ));
        }
        body["project"] = json!({"key":key});
    }
    if let Some(private) = settings.is_private.or(creating.then_some(true)) {
        body["is_private"] = json!(private);
    }
    Ok(body)
}

fn handle_target(request: &RepoTargetRequest, stdout: &mut impl Write) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    if matches!(
        request.action,
        RepoAction::Create(_) | RepoAction::Delete { .. }
    ) && (request.workspace.is_none() || request.repo.is_none())
    {
        return Err(CliError::InvalidInput(
            "select an explicit target with -R WORKSPACE/REPO or both --workspace and --repo"
                .into(),
        ));
    }
    let (workspace, repo) = repo_target(request.workspace.as_deref(), request.repo.as_deref())?;
    let target = format!("{workspace}/{repo}");
    let path = format!("/repositories/{target}");
    let client = || client_from_profile(request.profile.as_deref());
    let (settings, name) = match &request.action {
        RepoAction::Get {
            fields,
            json_fields,
        } => {
            let projection = parse_json_fields(
                json_fields.as_deref(),
                output == WriteOutput::Json,
                "bb repo get",
                REPO_JSON_FIELDS,
            )?;
            let query = collect_query([("fields", fields.as_deref())]);
            let value =
                client()?.request_object(Method::GET, &path, &query, None, StatusCode::OK)?;
            if !is_repository(&value, Some(&target), !query.is_empty()) {
                return Err(CliError::Internal(
                    "expected the selected repository".into(),
                ));
            }
            return match output {
                WriteOutput::Json => print_json_object(stdout, &value, projection.as_deref()),
                WriteOutput::Text => show_repository(stdout, "Repository", &target, &value, None),
            };
        }
        RepoAction::Delete { confirm } => {
            if confirm != &target {
                return Err(CliError::InvalidInput(
                    "--confirm must exactly match the selected WORKSPACE/REPO".into(),
                ));
            }
            // Bitbucket resolves "name.git" to "name", so a DELETE by name can remove another
            // repository (BCLOUD-23982).
            let client = client()?;
            let current = client.get_for_update(&path)?;
            let uuid = current["uuid"]
                .as_str()
                .and_then(super::support::bare_uuid)
                .filter(|_| is_repository(&current, Some(&target), false))
                .ok_or_else(|| {
                    CliError::Internal(
                        "could not confirm the selected repository before deletion".into(),
                    )
                })?;
            client
                .delete_without_redirects(
                    &format!("/repositories/{workspace}/%7B{uuid}%7D"),
                    StatusCode::NO_CONTENT,
                )
                .map_err(write_error)?;
            return match output {
                WriteOutput::Json => render::print_json(
                    stdout,
                    &json!({"workspace":workspace,"repo":repo,"action":"deleted","ok":true}),
                ),
                WriteOutput::Text => {
                    writeln!(stdout, "Deleted repository {target}").map_err(CliError::from)
                }
            };
        }
        RepoAction::Create(settings) => (settings, None),
        RepoAction::Update { name, settings } => (settings, name.as_deref()),
        RepoAction::Fork { name, settings } => (settings, Some(name.as_str())),
    };

    let update = matches!(request.action, RepoAction::Update { .. });
    let fork = matches!(request.action, RepoAction::Fork { .. });
    let mut body = settings_body(settings, !update)?;
    if let Some(name) = name {
        validate_slug("--name", name)?;
        body["name"] = json!(name);
    }
    let (method, endpoint, status, title) = if fork {
        if name.is_some_and(|name| name.eq_ignore_ascii_case(&repo)) {
            return Err(CliError::InvalidInput(
                "--name must differ from the parent repository slug".into(),
            ));
        }
        body["workspace"] = json!({"slug":workspace});
        (
            Method::POST,
            format!("{path}/forks"),
            StatusCode::CREATED,
            "Created fork",
        )
    } else if update {
        if body == json!({}) {
            return Err(CliError::InvalidInput(
                "provide --name, --description, --project-key, --public or --private".into(),
            ));
        }
        (Method::PUT, path, StatusCode::OK, "Updated repository")
    } else {
        body["scm"] = json!("git");
        (Method::POST, path, StatusCode::OK, "Created repository")
    };
    let client = client()?;
    let previous = if update {
        let current = client.get_for_update(&endpoint)?;
        if !is_repository(&current, Some(&target), false) {
            return Err(CliError::Internal(
                "could not confirm the selected repository before update".into(),
            ));
        }
        Some(current)
    } else {
        None
    };
    let destination = format!("{workspace}/{}", name.unwrap_or(&repo));
    let visibility = body["is_private"].as_bool().or_else(|| {
        previous
            .as_ref()
            .and_then(|old| old["is_private"].as_bool())
    });
    let (mut value, location) = client
        .write_resource("repository", method, &endpoint, body, status)
        .map_err(write_error)?;
    // After a rename, Bitbucket sends an /api/1.0 address that returns HTTP 410.
    let location = location.filter(|_| !update);
    if !is_repository(&value, Some(&destination), false)
        || previous
            .as_ref()
            .and_then(|old| old.get("uuid"))
            .zip(value.get("uuid"))
            .is_some_and(|(before, after)| before != after)
        || visibility
            .zip(value.get("is_private"))
            .is_some_and(|(requested, actual)| actual != requested)
        || (fork
            && value["parent"].get("full_name").is_some_and(|parent| {
                parent
                    .as_str()
                    .is_none_or(|name| !name.eq_ignore_ascii_case(&target))
            }))
    {
        return Err(CliError::Api {
            status: status.as_u16(),
            body: "unexpected repository in the response. Check the repository before retrying"
                .into(),
        });
    }
    match output {
        WriteOutput::Json => {
            if let Some(location) = location {
                value["location"] = json!(location);
            }
            render::print_json(stdout, &value)
        }
        WriteOutput::Text => {
            show_repository(stdout, title, &destination, &value, location.as_deref())
        }
    }
}

fn write_error(error: CliError) -> CliError {
    match error {
        CliError::Api { status: 202, .. } => CliError::Api {
            status: 202,
            body: "request accepted but completion is unconfirmed. Check the repository before retrying".into(),
        },
        other => other,
    }
}

fn show_repository(
    stdout: &mut impl Write,
    title: &str,
    target: &str,
    value: &Value,
    location: Option<&str>,
) -> Result<(), CliError> {
    writeln!(
        stdout,
        "{title} {}",
        value["full_name"].as_str().unwrap_or(target)
    )?;
    if let Some(private) = value["is_private"].as_bool() {
        writeln!(
            stdout,
            "Visibility: {}",
            if private { "private" } else { "public" }
        )?;
    }
    for (label, field) in [
        ("Description", value["description"].as_str()),
        ("Project", value["project"]["key"].as_str()),
        ("Main branch", value["mainbranch"]["name"].as_str()),
        ("URL", value["links"]["html"]["href"].as_str()),
        ("Location", location),
    ] {
        if let Some(text) = field.filter(|s| !s.is_empty()) {
            writeln!(stdout, "{label}: {text}")?;
        }
    }
    Ok(())
}
