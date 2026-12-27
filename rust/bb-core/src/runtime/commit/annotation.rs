use std::collections::HashSet;
use std::io::{Read, Write};

use reqwest::{Method, StatusCode, Url};
use serde_json::{Value, json};

use super::super::api::read_api_input_body_from;
use super::super::support::{
    bare_uuid, client_from_profile, collect_query, is_relative_file_path, parse_list_output,
    parse_write_output,
};
use super::valid_sha;
use crate::{
    CliError, CommitAnnotationAction, CommitAnnotationRequest, ListOutput, WriteOutput, context,
    render,
};

fn validate_id(flag: &str, id: &str) -> Result<(), CliError> {
    context::validate_target_segment(flag, id)
        .map_err(|_| CliError::InvalidInput(format!("{flag} requires a nonempty, URL-safe ID")))
}

fn validate_annotation(value: &Value) -> Result<(), &'static str> {
    if !value.is_object() {
        return Err("expected an annotation object");
    }
    if !matches!(
        value["annotation_type"].as_str(),
        Some("VULNERABILITY" | "CODE_SMELL" | "BUG")
    ) {
        return Err("annotation_type must be VULNERABILITY, CODE_SMELL or BUG");
    }
    if value["summary"]
        .as_str()
        .is_none_or(|s| s.trim().is_empty())
    {
        return Err("summary must be a nonblank string");
    }
    if let Some(result) = value.get("result")
        && !matches!(
            result.as_str(),
            Some("PASSED" | "FAILED" | "IGNORED" | "SKIPPED")
        )
    {
        return Err("result must be PASSED, FAILED, IGNORED or SKIPPED");
    }
    if let Some(severity) = value.get("severity")
        && !matches!(
            severity.as_str(),
            Some("CRITICAL" | "HIGH" | "MEDIUM" | "LOW")
        )
    {
        return Err("severity must be CRITICAL, HIGH, MEDIUM or LOW");
    }
    if let Some(path) = value.get("path") && !path.as_str().is_some_and(|path| {
        !path.trim().is_empty()
            && is_relative_file_path(path)
            && !matches!(path.as_bytes(), [drive, b':', b'/', ..] if drive.is_ascii_alphabetic())
    }) {
        return Err("path must be a repository-relative file path");
    }
    if value
        .get("line")
        .is_some_and(|line| line.as_u64().is_none_or(|n| n == 0))
    {
        return Err("line must be a positive integer");
    }
    if let Some(id) = value.get("external_id")
        && !id
            .as_str()
            .is_some_and(|id| validate_id("external_id", id).is_ok())
    {
        return Err("external_id must be a safe, nonempty ID");
    }
    if value
        .get("uuid")
        .is_some_and(|id| id.as_str().and_then(bare_uuid).is_none())
    {
        return Err("uuid must be a UUID");
    }
    if value
        .get("link")
        .is_some_and(|link| link.as_str().is_none_or(|s| Url::parse(s).is_err()))
    {
        return Err("link must be a URL");
    }
    if ["title", "details", "type", "created_on", "updated_on"]
        .iter()
        .any(|field| value.get(field).is_some_and(|v| !v.is_string()))
    {
        return Err("title, details, type, created_on and updated_on must be strings");
    }
    Ok(())
}

fn validate_batch(body: &Value) -> Result<HashSet<String>, CliError> {
    let items = body
        .as_array()
        .filter(|items| (1..=100).contains(&items.len()))
        .ok_or_else(|| {
            CliError::InvalidInput("--input must be a JSON array of 1–100 annotations".into())
        })?;
    let mut ids = HashSet::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let invalid =
            |message: &str| CliError::InvalidInput(format!("--input[{index}]: {message}"));
        validate_annotation(item).map_err(invalid)?;
        let id = item["external_id"]
            .as_str()
            .ok_or_else(|| invalid("external_id is required"))?;
        if !ids.insert(id.to_owned()) {
            return Err(invalid("duplicate external_id"));
        }
    }
    Ok(ids)
}

// Cloud accepts either identifier in the URL and can omit the other in a partial response.
fn matches_id(value: &Value, id: &str) -> bool {
    if value["external_id"] == id {
        return true;
    }
    if let Some(uuid) = bare_uuid(id) {
        return value.get("uuid").is_none_or(|actual| {
            actual
                .as_str()
                .and_then(bare_uuid)
                .is_some_and(|s| s.eq_ignore_ascii_case(uuid))
        });
    }
    value.get("external_id").is_none()
}

fn is_annotation(value: &Value, partial: bool) -> bool {
    let external_id = value.get("external_id");
    let uuid = value.get("uuid");
    value.is_object()
        && value.get("error").is_none()
        && value["type"] != "error"
        && (partial || external_id.is_some() || uuid.is_some())
        && [external_id, uuid]
            .into_iter()
            .flatten()
            .all(|id| id.as_str().is_some_and(|s| !s.trim().is_empty()))
}

fn unconfirmed() -> CliError {
    CliError::Api {
        status: 200,
        body: "expected the saved annotations. Check the report before retrying".into(),
    }
}

pub(super) fn handle_annotation(
    request: &CommitAnnotationRequest,
    stdin: &mut impl Read,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let commit = &request.commit;
    let report = &request.report_id;
    if !valid_sha(commit) {
        return Err(CliError::InvalidInput(
            "--commit requires a hexadecimal SHA-1 or prefix".into(),
        ));
    }
    validate_id("--id", report)?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let base =
        format!("/repositories/{workspace}/{repo}/commit/{commit}/reports/{report}/annotations");
    let item_path = |id: &str| -> Result<String, CliError> {
        validate_id("--annotation-id", id)?;
        Ok(format!("{base}/{id}"))
    };
    let client = || client_from_profile(request.profile.as_deref());
    let mut read_body = |input: &str| {
        read_api_input_body_from(Some(input), stdin)?
            .ok_or_else(|| CliError::InvalidInput("--input is required".into()))
    };

    match &request.action {
        CommitAnnotationAction::List { all, fields } => {
            let output = parse_list_output(&request.output)?;
            let query = collect_query([("fields", fields.as_deref())]);
            let values = client()?.list_values(&base, &query, *all, None)?;
            if !values.iter().all(|v| is_annotation(v, !query.is_empty())) {
                return Err(CliError::Internal("expected a list of annotations".into()));
            }
            match output {
                ListOutput::Json => return render::print_json(stdout, &values),
                ListOutput::Table => writeln!(stdout, "{}", render::annotation_table(&values))?,
            }
        }
        CommitAnnotationAction::Get {
            annotation_id,
            fields,
        } => {
            let output = parse_write_output(&request.output)?;
            let path = item_path(annotation_id)?;
            let query = collect_query([("fields", fields.as_deref())]);
            let value =
                client()?.request_object(Method::GET, &path, &query, None, StatusCode::OK)?;
            if !is_annotation(&value, !query.is_empty()) || !matches_id(&value, annotation_id) {
                return Err(CliError::Internal(
                    "expected the requested annotation".into(),
                ));
            }
            if output == WriteOutput::Json {
                return render::print_json(stdout, &value);
            }
            render::write_annotation(stdout, &value, annotation_id, false)?;
        }
        CommitAnnotationAction::Put {
            annotation_id,
            input,
        } => {
            let output = parse_write_output(&request.output)?;
            let path = item_path(annotation_id)?;
            let body = read_body(input)?;
            validate_annotation(&body).map_err(|s| CliError::InvalidInput(s.into()))?;
            if !matches_id(&body, annotation_id) {
                return Err(CliError::InvalidInput(
                    "annotation identifier conflicts with --annotation-id".into(),
                ));
            }
            let value =
                match client()?.request_object(Method::PUT, &path, &[], Some(body), StatusCode::OK)
                {
                    Ok(value)
                        if is_annotation(&value, false) && matches_id(&value, annotation_id) =>
                    {
                        value
                    }
                    Ok(_) | Err(CliError::Internal(_)) => return Err(unconfirmed()),
                    Err(error) => return Err(error),
                };
            if output == WriteOutput::Json {
                return render::print_json(stdout, &value);
            }
            render::write_annotation(stdout, &value, annotation_id, true)?;
        }
        CommitAnnotationAction::Bulk { input } => {
            let output = parse_write_output(&request.output)?;
            let body = read_body(input)?;
            let mut ids = validate_batch(&body)?;
            let values = match client()?.post_annotations(&base, body) {
                Ok(values) => values,
                Err(CliError::Internal(_)) => return Err(unconfirmed()),
                Err(error) => return Err(error),
            };
            let mut uuids = HashSet::new();
            if values.len() != ids.len()
                || !values.iter().all(|v| {
                    is_annotation(v, false)
                        && v["external_id"].as_str().is_none_or(|id| ids.remove(id))
                        && v["uuid"].as_str().is_none_or(|id| {
                            uuids.insert(bare_uuid(id).unwrap_or(id).to_ascii_lowercase())
                        })
                })
            {
                return Err(unconfirmed());
            }
            if output == WriteOutput::Json {
                return render::print_json(stdout, &values);
            }
            let count = values.len();
            let noun = if count == 1 {
                "annotation"
            } else {
                "annotations"
            };
            writeln!(
                stdout,
                "Saved {count} {noun} on report {report} on commit {commit}"
            )?;
        }
        CommitAnnotationAction::Delete { annotation_id } => {
            let output = parse_write_output(&request.output)?;
            let path = item_path(annotation_id)?;
            client()?.delete_without_redirects(&path, StatusCode::NO_CONTENT)?;
            if output == WriteOutput::Json {
                return render::print_json(
                    stdout,
                    &json!({
                        "commit":commit, "id":report, "annotation_id":annotation_id,
                        "action":"deleted", "ok":true
                    }),
                );
            }
            writeln!(
                stdout,
                "Deleted annotation {annotation_id} from report {report} on commit {commit}"
            )?;
        }
    }
    Ok(())
}
