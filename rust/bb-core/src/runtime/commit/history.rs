use std::io::Write;

use reqwest::{Method, StatusCode};
use serde_json::Value;

use super::super::refs::valid_ref_name;
use super::super::support::{
    DIFFSTAT_JSON_FIELDS, client_from_profile, collect_query, optional_trimmed, parse_json_fields,
    parse_list_output, parse_write_output, print_json_list, print_json_object,
};
use crate::{
    CliError, CommitReadAction, CommitReadRequest, ListOutput, WriteOutput, context, render,
};

const COMMIT_JSON_FIELDS: &[&str] = &[
    "author",
    "committer",
    "date",
    "hash",
    "links",
    "message",
    "parents",
    "participants",
    "repository",
    "summary",
    "type",
];

fn valid_sha(sha: &str) -> bool {
    (1..=40).contains(&sha.len()) && sha.bytes().all(|b| b.is_ascii_hexdigit())
}

fn comparison(spec: &str) -> Result<&str, CliError> {
    let valid = match spec.split_once("..") {
        Some((source, destination)) => valid_ref_name(source) && valid_ref_name(destination),
        None => valid_ref_name(spec),
    };
    if !valid {
        return Err(CliError::InvalidInput(
            "expected a single revision or SOURCE..DESTINATION".into(),
        ));
    }
    Ok(spec)
}

fn is_item(value: &Value, kind: &str, partial: bool) -> bool {
    if !value.is_object()
        || value.get("error").is_some()
        || value.get("type").is_some_and(|actual| actual != kind)
    {
        return false;
    }
    if kind == "commit" {
        match value.get("hash") {
            Some(hash) => hash.as_str().is_some_and(valid_sha),
            None => partial,
        }
    } else {
        match value.get("status") {
            Some(status) => status.as_str().is_some_and(|s| !s.is_empty()),
            None => partial,
        }
    }
}

pub(super) fn handle_read(
    request: &CommitReadRequest,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let base = format!("/repositories/{workspace}/{repo}");
    let (resource, revision, topic, page) = match &request.action {
        CommitReadAction::Get {
            sha,
            fields,
            json_fields,
            output,
        } => {
            if !valid_sha(sha) {
                return Err(CliError::InvalidInput(
                    "expected a hexadecimal commit hash".into(),
                ));
            }
            let output = parse_write_output(output)?;
            let projection = parse_json_fields(
                json_fields.as_deref(),
                output == WriteOutput::Json,
                "bb commit get",
                COMMIT_JSON_FIELDS,
            )?;
            let query = collect_query([("fields", fields.as_deref())]);
            let value = client_from_profile(request.profile.as_deref())?.request_object(
                Method::GET,
                &format!("{base}/commit/{sha}"),
                &query,
                None,
                StatusCode::OK,
            )?;
            if !is_item(&value, "commit", !query.is_empty())
                || value["hash"].as_str().is_some_and(|hash| {
                    !hash
                        .get(..sha.len())
                        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(sha))
                })
            {
                return Err(CliError::Internal("expected the requested commit".into()));
            }
            return match output {
                WriteOutput::Json => print_json_object(stdout, &value, projection.as_deref()),
                WriteOutput::Text => render::write_commit(stdout, &value, sha),
            };
        }
        CommitReadAction::List { revision, page } => {
            if revision
                .as_deref()
                .is_some_and(|name| !valid_ref_name(name))
            {
                return Err(CliError::InvalidInput(
                    "--revision requires a commit hash or a short Git ref name".into(),
                ));
            }
            ("commits", revision.as_deref(), None, Some(page))
        }
        CommitReadAction::Diffstat { spec, topic, page } => {
            ("diffstat", Some(comparison(spec)?), *topic, Some(page))
        }
        CommitReadAction::Diff { spec, topic } => ("diff", Some(comparison(spec)?), *topic, None),
        CommitReadAction::Patch { spec } => ("patch", Some(comparison(spec)?), None, None),
    };
    let client_and_path = || -> Result<_, CliError> {
        let client = client_from_profile(request.profile.as_deref())?;
        let collection = format!("{base}/{resource}");
        let path = match revision {
            Some(name) => client.ref_url(&collection, name)?.to_string(),
            None => collection,
        };
        Ok((client, path))
    };
    let mut query = Vec::new();
    if let Some(topic) = topic {
        query.push(("topic".into(), topic.to_string()));
    }
    let Some(page) = page else {
        let (client, path) = client_and_path()?;
        return client.get_raw(&path, &query, stdout);
    };
    let history = matches!(request.action, CommitReadAction::List { .. });
    let (command, kind, allowed) = if history {
        ("bb commit list", "commit", COMMIT_JSON_FIELDS)
    } else {
        ("bb commit diffstat", "diffstat", DIFFSTAT_JSON_FIELDS)
    };
    let output = parse_list_output(&page.output)?;
    let projection = parse_json_fields(
        page.json_fields.as_deref(),
        output == ListOutput::Json,
        command,
        allowed,
    )?;
    let fields = optional_trimmed(page.fields.as_deref());
    if let Some(fields) = fields {
        query.push(("fields".into(), fields.into()));
    }
    let (client, path) = client_and_path()?;
    let values = client.list_values(&path, &query, page.all, page.limit)?;
    if !values
        .iter()
        .all(|item| is_item(item, kind, fields.is_some()))
    {
        return Err(CliError::Internal(format!(
            "expected a list of {kind} objects"
        )));
    }
    match output {
        ListOutput::Json => print_json_list(stdout, &values, projection.as_deref()),
        ListOutput::Table => {
            let table = if history {
                render::render_commit_table(&values)
            } else {
                render::render_pr_diffstat_table(&values)
            };
            write!(stdout, "{table}").map_err(CliError::from)
        }
    }
}
