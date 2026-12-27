use std::io::Write;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::support::{
    bare_uuid, client_from_profile, collect_query, parse_json_fields, parse_list_output,
    parse_write_output, print_json_list, print_json_object,
};
use crate::{CliError, ListOutput, ProjectAction, ProjectRequest, WriteOutput, context, render};

const PROJECT_FIELDS: &[&str] = &[
    "created_on",
    "description",
    "enforced_signed_commits",
    "has_publicly_visible_repos",
    "is_private",
    "key",
    "links",
    "name",
    "owner",
    "type",
    "updated_on",
    "uuid",
];

fn validate_key(key: &str) -> Result<(), CliError> {
    if matches!(key, "" | "." | "..")
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b))
    {
        return Err(CliError::InvalidInput(
            "use a project key with ASCII letters, digits, '-', '_', '.' or '~' excluding '.' and '..'".into(),
        ));
    }
    Ok(())
}

fn is_project(value: &Value, workspace: &str, key: Option<&str>, partial: bool) -> bool {
    let workspace_field = if workspace.starts_with('{') {
        "uuid"
    } else {
        "slug"
    };
    value.is_object()
        && value.get("error").is_none()
        && value.get("type").is_none_or(|kind| kind == "project")
        && value["workspace"]
            .get(workspace_field)
            .is_none_or(|actual| {
                actual
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(workspace))
            })
        && value.get("is_private").is_none_or(Value::is_boolean)
        && value
            .get("uuid")
            .is_none_or(|id| id.as_str().is_some_and(|s| !s.trim().is_empty()))
        && match value.get("key") {
            Some(actual) => actual
                .as_str()
                .is_some_and(|s| !s.trim().is_empty() && key.is_none_or(|expected| s == expected)),
            None => partial,
        }
}

fn settings(
    name: Option<&str>,
    description: Option<&str>,
    is_private: Option<bool>,
) -> Result<Value, CliError> {
    let mut body = json!({});
    if let Some(name) = name {
        if name.trim().is_empty() {
            return Err(CliError::InvalidInput("--name must not be blank".into()));
        }
        body["name"] = json!(name);
    }
    if let Some(description) = description {
        body["description"] = json!(description);
    }
    if let Some(private) = is_private {
        body["is_private"] = json!(private);
    }
    if body == json!({}) {
        return Err(CliError::InvalidInput(
            "provide --name, --description, --public or --private".into(),
        ));
    }
    Ok(body)
}

pub(super) fn handle_project(
    request: &ProjectRequest,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let workspace = match &request.workspace {
        Some(id) => id.clone(),
        None if matches!(request.action, ProjectAction::Delete { .. }) => {
            return Err(CliError::InvalidInput(
                "project delete requires an explicit --workspace".into(),
            ));
        }
        None => context::resolve_repo_target(None, None, false)?.0,
    };
    let workspace_uuid = workspace.starts_with('{') && bare_uuid(&workspace).is_some();
    if !context::valid_workspace_id(&workspace) && !workspace_uuid {
        return Err(CliError::InvalidInput(
            "expected a workspace ID or brace-wrapped UUID".into(),
        ));
    }
    let collection = format!("/workspaces/{workspace}/projects");
    let client = || client_from_profile(request.profile.as_deref());
    let select = |key: &str| -> Result<_, CliError> {
        validate_key(key)?;
        let output = parse_write_output(&request.output)?;
        Ok((
            output,
            format!("{workspace}/{key}"),
            format!("{collection}/{key}"),
        ))
    };
    let (key, mut body) = match &request.action {
        ProjectAction::List {
            all,
            fields,
            json_fields,
        } => {
            let output = parse_list_output(&request.output)?;
            let projection = parse_json_fields(
                json_fields.as_deref(),
                output == ListOutput::Json,
                "bb project list",
                PROJECT_FIELDS,
            )?;
            let query = collect_query([("fields", fields.as_deref())]);
            let values = client()?.list_values(&collection, &query, *all, None)?;
            if !values
                .iter()
                .all(|value| is_project(value, &workspace, None, !query.is_empty()))
            {
                return Err(CliError::Internal("expected an array of projects".into()));
            }
            return match output {
                ListOutput::Json => print_json_list(stdout, &values, projection.as_deref()),
                ListOutput::Table => {
                    write!(stdout, "{}", render::project_table(&values)).map_err(CliError::from)
                }
            };
        }
        ProjectAction::Get {
            key,
            fields,
            json_fields,
        } => {
            let (output, target, path) = select(key)?;
            let projection = parse_json_fields(
                json_fields.as_deref(),
                output == WriteOutput::Json,
                "bb project get",
                PROJECT_FIELDS,
            )?;
            let query = collect_query([("fields", fields.as_deref())]);
            let value =
                client()?.request_object(Method::GET, &path, &query, None, StatusCode::OK)?;
            if !is_project(&value, &workspace, Some(key), !query.is_empty()) {
                return Err(CliError::Internal("expected the selected project".into()));
            }
            return match output {
                WriteOutput::Json => print_json_object(stdout, &value, projection.as_deref()),
                WriteOutput::Text => show_project(stdout, "Project", &target, &value),
            };
        }
        ProjectAction::Delete { key, confirm } => {
            let (output, target, path) = select(key)?;
            if confirm != &target {
                return Err(CliError::InvalidInput(
                    "--confirm must exactly match the selected WORKSPACE/KEY".into(),
                ));
            }
            client()?.delete_without_redirects(&path, StatusCode::NO_CONTENT)?;
            return match output {
                WriteOutput::Json => render::print_json(
                    stdout,
                    &json!({"workspace":workspace,"key":key,"action":"deleted","ok":true}),
                ),
                WriteOutput::Text => {
                    writeln!(stdout, "Deleted project {target}").map_err(CliError::from)
                }
            };
        }
        ProjectAction::Create {
            key,
            name,
            description,
            is_private,
        } => (
            key,
            settings(Some(name), description.as_deref(), Some(*is_private))?,
        ),
        ProjectAction::Update {
            key,
            name,
            description,
            is_private,
        } => (
            key,
            settings(name.as_deref(), description.as_deref(), *is_private)?,
        ),
    };
    let (output, target, path) = select(key)?;
    let client = client()?;
    let (method, endpoint, status, title, previous) =
        if matches!(request.action, ProjectAction::Update { .. }) {
            let current = client.get_for_update(&path)?;
            if !is_project(&current, &workspace, Some(key), false) {
                return Err(CliError::Internal(
                    "could not confirm the selected project before update".into(),
                ));
            }
            (
                Method::PUT,
                path,
                StatusCode::OK,
                "Updated project",
                current,
            )
        } else {
            body["key"] = json!(key);
            (
                Method::POST,
                collection,
                StatusCode::CREATED,
                "Created project",
                Value::Null,
            )
        };
    let (value, _) = client.write_resource("project", method, &endpoint, body.clone(), status)?;
    let text = |value: &Value| value.as_str().unwrap_or_default().trim().to_string();
    let conflicting = ["uuid", "name", "description", "is_private"]
        .iter()
        .any(|field| {
            let expected = body.get(field).or_else(|| previous.get(field));
            expected
                .zip(value.get(field))
                .is_some_and(|(expected, actual)| match *field {
                    // Saved text can come back trimmed, and an empty description as null.
                    "name" | "description" => text(expected) != text(actual),
                    _ => expected != actual,
                })
        });
    if !is_project(&value, &workspace, Some(key), false) || conflicting {
        return Err(CliError::Api {
            status: status.as_u16(),
            body: "unexpected project in the response. Check the project before retrying".into(),
        });
    }
    match output {
        WriteOutput::Json => render::print_json(stdout, &value),
        WriteOutput::Text => show_project(stdout, title, &target, &value),
    }
}

fn show_project(
    stdout: &mut impl Write,
    title: &str,
    target: &str,
    value: &Value,
) -> Result<(), CliError> {
    writeln!(stdout, "{title} {target}")?;
    for (label, field) in [
        ("Name", value["name"].as_str()),
        (
            "Visibility",
            value["is_private"]
                .as_bool()
                .map(|private| if private { "private" } else { "public" }),
        ),
        ("Description", value["description"].as_str()),
        ("URL", value["links"]["html"]["href"].as_str()),
    ] {
        if let Some(text) = field.filter(|s| !s.is_empty()) {
            writeln!(stdout, "{label}: {text}")?;
        }
    }
    Ok(())
}
