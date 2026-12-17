use std::io::Write;

use reqwest::Method;

use crate::error::CliError;
use crate::{ListOutput, SnippetAction, SnippetRequest, WriteOutput, context, render};

use super::support::{
    client_from_profile, collect_query, parse_json_fields, parse_list_output, parse_write_output,
    print_json_list, print_json_object,
};

const SNIPPET_JSON_FIELDS: &[&str] = &[
    "created_on",
    "creator",
    "files",
    "id",
    "is_private",
    "links",
    "owner",
    "scm",
    "title",
    "type",
    "updated_on",
];

pub(super) fn handle_snippet<O: Write>(
    request: &SnippetRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let target = || {
        let (workspace, _) =
            context::resolve_repo_target(request.workspace.as_deref(), None, false)?;
        let client = client_from_profile(request.profile.as_deref())?;
        Ok::<_, CliError>((workspace, client))
    };
    match &request.action {
        SnippetAction::Help => {
            write!(stdout, "{}", render::snippet_usage()).map_err(CliError::from)
        }
        SnippetAction::List {
            role,
            all,
            output,
            json_fields,
        } => {
            let output = parse_list_output(output)?;
            let fields = parse_json_fields(
                json_fields.as_deref(),
                output == ListOutput::Json,
                "bb snippet list",
                SNIPPET_JSON_FIELDS,
            )?;
            let (workspace, client) = target()?;
            let path = format!("/snippets/{workspace}");
            let query = collect_query([("role", role.as_deref())]);
            let values = if *all {
                client.get_all_values(&path, &query)?
            } else {
                client.get_page(&path, &query)?.0
            };
            match output {
                ListOutput::Json => print_json_list(stdout, &values, fields.as_deref()),
                ListOutput::Table => write!(stdout, "{}", render::render_snippet_table(&values))
                    .map_err(CliError::from),
            }
        }
        SnippetAction::Get {
            id,
            fields,
            output,
            json_fields,
        } => {
            context::validate_target_segment("snippet id", id)?;
            let output = parse_write_output(output)?;
            let projection = parse_json_fields(
                json_fields.as_deref(),
                output == WriteOutput::Json,
                "bb snippet get",
                SNIPPET_JSON_FIELDS,
            )?;
            let (workspace, client) = target()?;
            let query = collect_query([("fields", fields.as_deref())]);
            let value = client.request_value(
                Method::GET,
                &format!("/snippets/{workspace}/{id}"),
                &query,
                None,
            )?;
            match output {
                WriteOutput::Json => print_json_object(stdout, &value, projection.as_deref()),
                WriteOutput::Text => {
                    write!(stdout, "{}", render::render_snippet(&value)).map_err(CliError::from)
                }
            }
        }
        SnippetAction::File { id, path } => {
            context::validate_target_segment("snippet id", id)?;
            validate_file_path(path)?;
            let (workspace, client) = target()?;
            client.get_file(&format!("/snippets/{workspace}/{id}/files"), path, stdout)
        }
    }
}

fn validate_file_path(path: &str) -> Result<(), CliError> {
    if path.contains('\\')
        || path.chars().any(char::is_control)
        || path.split('/').any(|part| matches!(part, "" | "." | ".."))
    {
        return Err(CliError::InvalidInput(
            "expected a relative snippet file path without empty, '.' or '..' segments, backslashes or control characters".to_string(),
        ));
    }
    Ok(())
}
