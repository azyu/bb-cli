use std::collections::HashSet;
use std::io::Write;
use std::path::PathBuf;

use reqwest::Method;
use reqwest::blocking::multipart::Form;
use serde_json::{Map, Value, json};

use crate::error::CliError;
use crate::{ListOutput, SnippetAction, SnippetRequest, WriteOutput, context, render};

use super::support::{
    client_from_profile, collect_query, is_relative_file_path, parse_json_fields,
    parse_list_output, parse_write_output, print_json_list, print_json_object, upload_name,
    upload_part,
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
    let target = || -> Result<_, CliError> {
        let (workspace, _) =
            context::resolve_repo_target(request.workspace.as_deref(), None, false)?;
        let client = client_from_profile(request.profile.as_deref())?;
        Ok((workspace, client))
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
            if let Some(value) = values.iter().find(|value| !value.is_object()) {
                // On the Free plan, values contains a notice instead of snippets.
                let notice = value
                    .as_str()
                    .map(|text| text.replace(char::is_control, " "))
                    .filter(|text| !text.trim().is_empty());
                return Err(CliError::Internal(match notice {
                    Some(text) => {
                        format!("Bitbucket returned a message instead of a snippet: {text}")
                    }
                    None => "expected a values array of snippets".into(),
                }));
            }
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
        SnippetAction::Create {
            files,
            title,
            is_private,
            output,
        } => {
            let output = parse_write_output(output)?;
            let form = snippet_form(files, &[], title.as_deref(), Some(*is_private))?;
            let (workspace, client) = target()?;
            let value =
                client.request_multipart(Method::POST, &format!("/snippets/{workspace}"), form)?;
            print_write(stdout, output, &workspace, &value)
        }
        SnippetAction::Update {
            id,
            title,
            files,
            remove_files,
            is_private,
            output,
        } => {
            context::validate_target_segment("snippet id", id)?;
            let output = parse_write_output(output)?;
            let (workspace, client) = target()?;
            let path = format!("/snippets/{workspace}/{id}");
            let value = if files.is_empty() && remove_files.is_empty() {
                let mut body = Map::new();
                if let Some(title) = title {
                    body.insert("title".into(), Value::String(title.clone()));
                }
                if let Some(private) = is_private {
                    body.insert("is_private".into(), Value::Bool(*private));
                }
                if body.is_empty() {
                    return Err(CliError::InvalidInput(
                        "provide at least one of --title, --file, --remove-file, --public or --private".into(),
                    ));
                }
                client.request_value(Method::PUT, &path, &[], Some(Value::Object(body)))?
            } else {
                let form = snippet_form(files, remove_files, title.as_deref(), *is_private)?;
                client.request_multipart(Method::PUT, &path, form)?
            };
            print_write(stdout, output, &workspace, &value)
        }
        SnippetAction::Delete { id, output } => {
            context::validate_target_segment("snippet id", id)?;
            let output = parse_write_output(output)?;
            let (workspace, client) = target()?;
            client
                .request_no_content(Method::DELETE, &format!("/snippets/{workspace}/{id}"), &[])
                .map_err(|mut error| {
                    if let CliError::Api { status: 403, body } = &mut error {
                        body.push_str(". Deleting a snippet requires delete:snippet:bitbucket");
                    }
                    error
                })?;
            match output {
                WriteOutput::Text => {
                    writeln!(stdout, "Deleted snippet {id} in workspace {workspace}")
                        .map_err(CliError::from)
                }
                WriteOutput::Json => render::print_json(
                    stdout,
                    &json!({ "workspace": workspace, "id": id, "action": "deleted", "ok": true }),
                ),
            }
        }
    }
}

fn snippet_form(
    files: &[PathBuf],
    remove_files: &[String],
    title: Option<&str>,
    is_private: Option<bool>,
) -> Result<Form, CliError> {
    let mut form = Form::new();
    if let Some(title) = title {
        form = form.text("title", title.to_owned());
    }
    if let Some(private) = is_private {
        form = form.text("is_private", private.to_string());
    }
    let mut names = HashSet::new();
    for path in files {
        let name = upload_name(path)?;
        validate_file_path(name)?;
        if !names.insert(name) {
            return Err(CliError::InvalidInput(format!(
                "duplicate snippet file name: {name}"
            )));
        }
        form = form.part("file", upload_part(path)?);
    }
    for name in remove_files {
        validate_file_path(name)?;
        if !names.insert(name.as_str()) {
            return Err(CliError::InvalidInput(format!(
                "duplicate snippet file name: {name}"
            )));
        }
        // Bitbucket removes a file when a "files" field has no matching "file" part.
        form = form.text("files", name.clone());
    }
    Ok(form)
}

fn print_write(
    stdout: &mut impl Write,
    output: WriteOutput,
    workspace: &str,
    value: &Value,
) -> Result<(), CliError> {
    match output {
        WriteOutput::Json => render::print_json(stdout, value),
        WriteOutput::Text => {
            writeln!(stdout, "Workspace: {workspace}")?;
            write!(stdout, "{}", render::render_snippet(value)).map_err(CliError::from)
        }
    }
}

fn validate_file_path(path: &str) -> Result<(), CliError> {
    if !is_relative_file_path(path) {
        return Err(CliError::InvalidInput(
            "expected a relative snippet file path without empty, '.' or '..' segments, backslashes or control characters".to_string(),
        ));
    }
    Ok(())
}
