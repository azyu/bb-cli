use std::io::Write;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::super::support::{
    client_from_profile, collect_query, parse_list_output, parse_write_output,
};
use super::{bare_uuid, is_merged_pr, review_id, write_pr_response_text};
use crate::client::Client;
use crate::{
    CliError, ListOutput, MergeQueueAction, PrMergeQueueRequest, PrMergeStatusRequest, WriteOutput,
    context, render,
};

fn queue_uuid(value: &str) -> Result<&str, CliError> {
    bare_uuid(value).ok_or_else(|| {
        CliError::InvalidInput("--queue-uuid must be a UUID with or without braces".into())
    })
}

fn matches_queue(value: &Value, uuid: &str) -> bool {
    value
        .as_str()
        .and_then(bare_uuid)
        .is_some_and(|actual| actual.eq_ignore_ascii_case(uuid))
}

pub(super) fn status(
    request: &PrMergeStatusRequest,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    let id = review_id("pull request id", request.id.as_deref())?;
    let task_id = &request.task_id;
    context::validate_target_segment("--task-id", task_id).map_err(|_| {
        CliError::InvalidInput(
            "pass only the merge task ID from the status URL to --task-id".into(),
        )
    })?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let client = client_from_profile(request.profile.as_deref())?;
    let task = client.merge_task_status(&format!(
        "/repositories/{workspace}/{repo}/pullrequests/{id}/merge/task-status/{task_id}"
    ))?;
    match task["task_status"].as_str() {
        Some("PENDING") => {
            if output == WriteOutput::Text {
                writeln!(stdout, "Merge pending for PR #{id}")?;
                if task["queued_pullrequest"].is_object() {
                    write!(
                        stdout,
                        "{}",
                        render::merge_queue_position(&task["queued_pullrequest"])
                    )?;
                } else {
                    writeln!(stdout, "The task ID may also be unknown or expired.")?;
                }
            }
        }
        Some("SUCCESS") if is_merged_pr(&task["merge_result"], id) => {
            if output == WriteOutput::Text {
                write_pr_response_text(stdout, "Merged", &task["merge_result"])?;
            }
        }
        _ => {
            return Err(CliError::Api {
                status: 200,
                body: format!("expected a pending task or confirmation that PR #{id} was merged"),
            });
        }
    }
    if output == WriteOutput::Json {
        render::print_json(stdout, &task)?;
    }
    Ok(())
}

fn queue_values(
    client: &Client,
    path: &str,
    query: &[(String, String)],
    all: bool,
) -> Result<Vec<Value>, CliError> {
    if !all {
        return Ok(client.get_page(path, query)?.0);
    }
    let mut size = None;
    let values = client.get_all_values_with_progress(path, query, |_, total| {
        size = total;
        Ok(())
    })?;
    // The API schema for these lists omits `next`, so only `size` can reveal a missing page.
    // It is unverified whether `size` counts the items that a filter excludes.
    if let Some(size) = size.filter(|size| query.is_empty() && *size > values.len() as u64) {
        return Err(CliError::Internal(format!(
            "incomplete list: Bitbucket returned {} of {size} items without a next link. Omit --all to show the first page",
            values.len()
        )));
    }
    Ok(values)
}

fn write_list(
    stdout: &mut impl Write,
    output: ListOutput,
    values: &[Value],
    table: fn(&[Value]) -> String,
) -> Result<(), CliError> {
    if !values.iter().all(Value::is_object) {
        return Err(CliError::Internal(
            "expected a values array of objects".into(),
        ));
    }
    match output {
        ListOutput::Json => render::print_json(stdout, values),
        ListOutput::Table => write!(stdout, "{}", table(values)).map_err(CliError::from),
    }
}

pub(super) fn queue(
    request: &PrMergeQueueRequest,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let base = format!("/repositories/{workspace}/{repo}/merge-queues");
    let profile = request.profile.as_deref();
    match &request.action {
        MergeQueueAction::List { target_branch, all } => {
            let output = parse_list_output(&request.output)?;
            if target_branch
                .as_ref()
                .is_some_and(|name| name.trim().is_empty())
            {
                return Err(CliError::InvalidInput(
                    "--target-branch must not be blank".into(),
                ));
            }
            let query = collect_query([("target_branch", target_branch.as_deref())]);
            let client = client_from_profile(profile)?;
            let values = queue_values(&client, &base, &query, *all)?;
            write_list(stdout, output, &values, render::merge_queues_table)
        }
        MergeQueueAction::Get { queue_uuid: uuid } => {
            let output = parse_write_output(&request.output)?;
            let uuid = queue_uuid(uuid)?;
            let client = client_from_profile(profile)?;
            let queue = client.request_object(
                Method::GET,
                &format!("{base}/{{{uuid}}}"),
                &[],
                None,
                StatusCode::OK,
            )?;
            if !matches_queue(&queue["uuid"], uuid) {
                return Err(CliError::Internal(
                    "expected the requested merge queue".into(),
                ));
            }
            match output {
                WriteOutput::Json => render::print_json(stdout, &queue),
                WriteOutput::Text => writeln!(
                    stdout,
                    "Merge queue {uuid} ({}): {}",
                    queue["state"].as_str().unwrap_or("-"),
                    queue["name"].as_str().unwrap_or("-")
                )
                .map_err(CliError::from),
            }
        }
        MergeQueueAction::ListEntries {
            queue_uuid: uuid,
            all,
        } => {
            let output = parse_list_output(&request.output)?;
            let uuid = queue_uuid(uuid)?;
            let client = client_from_profile(profile)?;
            let values = queue_values(&client, &format!("{base}/{{{uuid}}}/queue"), &[], *all)?;
            write_list(stdout, output, &values, render::merge_queue_entries_table)
        }
        MergeQueueAction::GetEntry {
            queue_uuid: uuid,
            id,
        }
        | MergeQueueAction::RemoveEntry {
            queue_uuid: uuid,
            id,
        } => {
            let output = parse_write_output(&request.output)?;
            let uuid = queue_uuid(uuid)?;
            let id = review_id("pull request id", id.as_deref())?;
            let path = format!("{base}/{{{uuid}}}/queue/{id}");
            let client = client_from_profile(profile)?;
            if matches!(request.action, MergeQueueAction::RemoveEntry { .. }) {
                client.delete_without_redirects(&path, StatusCode::ACCEPTED)?;
                return match output {
                    WriteOutput::Json => render::print_json(
                        stdout,
                        &json!({"id":id,"queue_uuid":uuid,"state":"PENDING"}),
                    ),
                    WriteOutput::Text => writeln!(
                        stdout,
                        "Removal pending for PR #{id} from merge queue {uuid}"
                    )
                    .map_err(CliError::from),
                };
            }
            let entry = client.request_object(Method::GET, &path, &[], None, StatusCode::OK)?;
            if entry.get("error").is_some()
                || entry
                    .pointer("/merge_queue/uuid")
                    .is_some_and(|value| !matches_queue(value, uuid))
                || entry
                    .pointer("/pullrequest/id")
                    .is_some_and(|v| v.as_u64() != Some(id))
            {
                return Err(CliError::Internal(
                    "expected the requested queued pull request".into(),
                ));
            }
            match output {
                WriteOutput::Json => render::print_json(stdout, &entry),
                WriteOutput::Text => {
                    writeln!(
                        stdout,
                        "PR #{id}: {}",
                        entry["pullrequest"]["title"].as_str().unwrap_or("-")
                    )?;
                    write!(stdout, "{}", render::merge_queue_position(&entry))?;
                    Ok(())
                }
            }
        }
    }
}
