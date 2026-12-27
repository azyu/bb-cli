use std::collections::HashSet;
use std::io::Write;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::support::{client_from_profile, parse_list_output};
use crate::{CliError, ListOutput, SearchCodeRequest, SearchRequest, context, render};

pub(super) fn handle_search(
    request: &SearchRequest,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let SearchRequest::Code(request) = request else {
        return write!(stdout, "{}", render::search_usage()).map_err(CliError::from);
    };
    let output = parse_list_output(&request.output)?;
    let files = search_code(request)?;
    match output {
        ListOutput::Json => render::print_json(stdout, &files),
        ListOutput::Table => {
            write!(stdout, "{}", render::search_code_table(&files)).map_err(CliError::from)
        }
    }
}

fn search_code(request: &SearchCodeRequest) -> Result<Vec<Value>, CliError> {
    if request.term.trim().is_empty() || request.term.chars().count() > 1024 {
        return Err(CliError::InvalidInput(
            "search term must be nonblank and at most 1024 characters".into(),
        ));
    }
    let mut body = json!({"query":{"search_term":request.term}});
    if let Some(raw) = &request.filters {
        let filters = serde_json::from_str(raw)
            .map_err(|_| CliError::InvalidInput("--filters requires a JSON object".into()))?;
        validate_filter(&filters, 0)?;
        body["query"]["filters"] = filters;
    }
    let (workspace, _) = context::resolve_repo_target(request.workspace.as_deref(), None, false)?;
    let path = format!("/workspaces/{workspace}/codesearch");
    let client = client_from_profile(request.profile.as_deref())?;
    let limit = request.limit.map(|n| n.get());
    let mut files = Vec::new();
    let mut cursors = HashSet::new();
    loop {
        let remaining = limit.map(|n| n - files.len());
        if let Some(remaining) = remaining {
            body["config"] = json!({"max_results":remaining.min(100)});
        }
        let mut page =
            client.request_object(Method::POST, &path, &[], Some(body.clone()), StatusCode::OK)?;
        // Bitbucket returns HTTP 200 without matches when code search cannot access the workspace.
        if page["metadata"]["empty_result_cause"]["reason"] == "REQUESTED_WORKSPACES_NOT_ACCESSIBLE"
        {
            return Err(CliError::Internal(format!(
                "Bitbucket code search cannot access workspace {workspace}, so nothing was searched"
            )));
        }
        let matches = page
            .get_mut("matched_files")
            .and_then(Value::as_array_mut)
            .filter(|items| items.iter().all(Value::is_object))
            .ok_or_else(|| {
                CliError::Internal("expected a matched_files array of objects".into())
            })?;
        files.extend(matches.drain(..).take(remaining.unwrap_or(usize::MAX)));
        if (!request.all && limit.is_none()) || limit == Some(files.len()) {
            break;
        }
        let has_more = page["pagination"]["has_more"].as_bool().ok_or_else(|| {
            CliError::Internal(
                "expected a boolean pagination.has_more in code search results".into(),
            )
        })?;
        if !has_more {
            break;
        }
        let id = continuation(&page["id"], "id")?;
        let cursor = continuation(&page["pagination"]["next_cursor"], "pagination.next_cursor")?;
        if !cursors.insert(cursor.to_owned()) {
            return Err(CliError::Internal(
                "code search returned a repeated pagination.next_cursor".into(),
            ));
        }
        body["request_id"] = json!(id);
        body["pagination"] = json!({"next_cursor":cursor});
    }
    Ok(files)
}

fn continuation<'a>(value: &'a Value, field: &str) -> Result<&'a str, CliError> {
    value
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            CliError::Internal(format!(
                "code search requires a nonblank {field} for the next page"
            ))
        })
}

fn validate_filter(filter: &Value, depth: usize) -> Result<(), CliError> {
    let invalid = || {
        CliError::InvalidInput(
            "--filters expects one attribute comparison or one logical operator (and, or, not)"
                .into(),
        )
    };
    let object = filter.as_object().ok_or_else(invalid)?;
    if object.len() == 1 {
        if depth >= 3 {
            return Err(CliError::InvalidInput(
                "--filters allows at most 3 nested logical operators".into(),
            ));
        }
        if let Some(child) = object.get("not") {
            return validate_filter(child, depth + 1);
        }
        let children = object
            .get("and")
            .or_else(|| object.get("or"))
            .and_then(Value::as_array)
            .filter(|items| !items.is_empty())
            .ok_or_else(invalid)?;
        return children
            .iter()
            .try_for_each(|child| validate_filter(child, depth + 1));
    }
    let attribute = filter["attribute"].as_str().ok_or_else(invalid)?;
    let (operator, value) = match (filter["eq"].as_str(), filter["wildcard"].as_str()) {
        (Some(value), None) => ("eq", value),
        (None, Some(value)) => ("wildcard", value),
        _ => return Err(invalid()),
    };
    if object.len() != 2 || value.trim().is_empty() {
        return Err(invalid());
    }
    match (attribute, operator) {
        ("repository" | "path", _) | ("language" | "project", "eq") => Ok(()),
        ("extension", "eq") if !value.starts_with('.') => Ok(()),
        ("branches", "eq") if depth == 0 && value == "true" => Ok(()),
        ("forks", "eq") if depth == 0 && matches!(value, "true" | "false") => Ok(()),
        _ => Err(CliError::InvalidInput(
            "unsupported --filters expression. See bb search code --help for attributes and operators".into(),
        )),
    }
}
