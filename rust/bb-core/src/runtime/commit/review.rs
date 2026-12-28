use std::io::{Read, Write};
use std::path::Path;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::super::support::{
    client_from_profile, collect_query, parse_list_output, parse_write_output, required_string,
    review_id,
};
use super::{matches_sha, valid_sha};
use crate::client::Client;
use crate::{
    CliError, CommitReviewAction, CommitReviewRequest, ListOutput, WriteOutput, context, render,
};

const FULL_SHA_LEN: usize = 40;

fn comment_body(
    content: Option<&str>,
    input: Option<&Path>,
    stdin: &mut impl Read,
) -> Result<Value, CliError> {
    let text = match (content, input) {
        (Some(text), None) => text.to_owned(),
        (None, Some(path)) if path == Path::new("-") => std::io::read_to_string(stdin)?,
        (None, Some(path)) => std::fs::read_to_string(path)
            .map_err(|error| CliError::Io(format!("read --input: {error}")))?,
        _ => {
            return Err(CliError::InvalidInput(
                "provide --content or --input".into(),
            ));
        }
    };
    if text.trim().is_empty() {
        return Err(CliError::InvalidInput(
            "comment text must not be blank".into(),
        ));
    }
    Ok(json!({"content":{"raw":text}}))
}

fn is_comment(value: &Value, commit: &str, expected: Option<u64>, partial: bool) -> bool {
    value.is_object()
        && value.get("error").is_none()
        && value
            .get("type")
            .is_none_or(|kind| matches!(kind.as_str(), Some("commit_comment" | "comment")))
        && value["commit"].get("hash").is_none_or(|hash| {
            hash.as_str()
                .is_some_and(|hash| valid_sha(hash) && matches_sha(hash, commit))
        })
        && match value.get("id") {
            Some(id) => id
                .as_u64()
                .is_some_and(|n| n > 0 && expected.is_none_or(|e| n == e)),
            None => partial,
        }
}

/// The commit path for a write. Bitbucket also resolves branch names in this path, so a short
/// hash such as `feed` can select the tip of a branch. Only a full hash is safe to write to.
fn write_path(client: &Client, commits: &str, commit: &str) -> Result<String, CliError> {
    if commit.len() == FULL_SHA_LEN {
        return Ok(format!("{commits}/{commit}"));
    }
    let value = client.get_for_update(&format!("{commits}/{commit}"))?;
    match value["hash"].as_str() {
        Some(hash)
            if hash.len() == FULL_SHA_LEN && valid_sha(hash) && matches_sha(hash, commit) =>
        {
            Ok(format!("{commits}/{hash}"))
        }
        _ => Err(CliError::Internal(format!(
            "Bitbucket did not resolve {commit} to a commit with that hash prefix. A branch can have the same name. Nothing was written. Pass the 40-character hash"
        ))),
    }
}

pub(super) fn handle_review(
    request: &CommitReviewRequest,
    stdin: &mut impl Read,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let commit = required_string("--commit is required", request.commit.as_deref())?;
    if !valid_sha(commit) {
        return Err(CliError::InvalidInput(
            "--commit requires a hexadecimal SHA-1 or prefix".into(),
        ));
    }
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let commits = format!("/repositories/{workspace}/{repo}/commit");
    let base = format!("{commits}/{commit}");
    let client = || client_from_profile(request.profile.as_deref());
    match &request.action {
        CommitReviewAction::List {
            all,
            q,
            sort,
            fields,
        } => {
            let output = parse_list_output(&request.output)?;
            let query = collect_query([
                ("q", q.as_deref()),
                ("sort", sort.as_deref()),
                ("fields", fields.as_deref()),
            ]);
            let comments =
                client()?.list_values(&format!("{base}/comments"), &query, *all, None)?;
            let partial = query.iter().any(|(key, _)| key == "fields");
            if !comments
                .iter()
                .all(|value| is_comment(value, commit, None, partial))
            {
                return Err(CliError::Internal(
                    "expected an array of commit comments".into(),
                ));
            }
            match output {
                ListOutput::Table => {
                    writeln!(stdout, "{}", render::commit_comments_table(&comments))?
                }
                ListOutput::Json => return render::print_json(stdout, &comments),
            }
        }
        CommitReviewAction::Get { comment_id, fields } => {
            let output = parse_write_output(&request.output)?;
            let id = review_id("--comment-id", comment_id.as_deref())?;
            let query = collect_query([("fields", fields.as_deref())]);
            let comment = client()?.request_object(
                Method::GET,
                &format!("{base}/comments/{id}"),
                &query,
                None,
                StatusCode::OK,
            )?;
            if !is_comment(&comment, commit, Some(id), !query.is_empty()) {
                return Err(CliError::Internal(format!("expected commit comment #{id}")));
            }
            if output == WriteOutput::Json {
                return render::print_json(stdout, &comment);
            }
            writeln!(stdout, "Comment #{id} on commit {commit}")?;
            if let Some(author) = comment["user"]["display_name"].as_str() {
                writeln!(stdout, "Author: {author}")?;
            }
            if let Some(parent) = comment["parent"]["id"].as_u64() {
                writeln!(stdout, "Parent: #{parent}")?;
            }
            if let Some(path) = comment["inline"]["path"].as_str() {
                writeln!(stdout, "Path: {path}")?;
            }
            if let Some(url) = comment["links"]["html"]["href"].as_str() {
                writeln!(stdout, "URL: {url}")?;
            }
            writeln!(stdout, "\n{}", render::commit_comment_content(&comment))?;
        }
        CommitReviewAction::Create {
            content,
            input,
            parent,
        } => {
            let output = parse_write_output(&request.output)?;
            let parent = parent
                .as_deref()
                .map(|id| review_id("--parent", Some(id)))
                .transpose()?;
            let mut body = comment_body(content.as_deref(), input.as_deref(), stdin)?;
            if let Some(id) = parent {
                body["parent"] = json!({"id":id});
            }
            let client = client()?;
            let base = write_path(&client, &commits, commit)?;
            let result =
                client.write_commit_comment(Method::POST, &format!("{base}/comments"), body)?;
            return write_saved_comment(stdout, output, commit, None, result);
        }
        CommitReviewAction::Update {
            comment_id,
            content,
            input,
        } => {
            let output = parse_write_output(&request.output)?;
            let id = review_id("--comment-id", comment_id.as_deref())?;
            let body = comment_body(content.as_deref(), input.as_deref(), stdin)?;
            let client = client()?;
            let base = write_path(&client, &commits, commit)?;
            // Cloud documents HTTP 201, but it returns 200 with the comment (checked 2026-12-27).
            let comment = match client.request_object(
                Method::PUT,
                &format!("{base}/comments/{id}"),
                &[],
                Some(body),
                StatusCode::OK,
            ) {
                Ok(comment) => comment,
                Err(CliError::Internal(_)) => {
                    return Err(CliError::Api {
                        status: 200,
                        body: "could not read the comment. Check the commit before retrying".into(),
                    });
                }
                Err(error) => return Err(error),
            };
            let result = (Some(comment), None);
            return write_saved_comment(stdout, output, commit, Some(id), result);
        }
        CommitReviewAction::Delete { comment_id } => {
            let output = parse_write_output(&request.output)?;
            let id = review_id("--comment-id", comment_id.as_deref())?;
            let client = client()?;
            let base = write_path(&client, &commits, commit)?;
            client.delete_without_redirects(
                &format!("{base}/comments/{id}"),
                StatusCode::NO_CONTENT,
            )?;
            if output == WriteOutput::Json {
                return render::print_json(
                    stdout,
                    &json!({
                        "commit": commit, "comment_id": id, "action": "deleted", "ok": true
                    }),
                );
            }
            writeln!(stdout, "Deleted comment #{id} on commit {commit}")?;
        }
        CommitReviewAction::Approve => {
            let output = parse_write_output(&request.output)?;
            let client = client()?;
            let base = write_path(&client, &commits, commit)?;
            let participant = match client.request_object(
                Method::POST,
                &format!("{base}/approve"),
                &[],
                None,
                StatusCode::OK,
            ) {
                Ok(value)
                    if value["approved"] == true
                        && value.get("error").is_none()
                        && value.get("type").is_none_or(|t| t == "participant")
                        && value
                            .get("state")
                            .is_none_or(|state| state.is_null() || state == "approved") =>
                {
                    value
                }
                Ok(_) | Err(CliError::Internal(_)) => {
                    return Err(CliError::Api {
                        status: 200,
                        body: "expected an approved participant. Check the commit before retrying"
                            .into(),
                    });
                }
                Err(error) => return Err(error),
            };
            if output == WriteOutput::Json {
                return render::print_json(stdout, &participant);
            }
            writeln!(stdout, "Approved commit {commit}")?;
        }
        CommitReviewAction::Unapprove => {
            let output = parse_write_output(&request.output)?;
            let client = client()?;
            let base = write_path(&client, &commits, commit)?;
            client.delete_without_redirects(&format!("{base}/approve"), StatusCode::NO_CONTENT)?;
            if output == WriteOutput::Json {
                return render::print_json(
                    stdout,
                    &json!({
                        "commit": commit, "action": "unapproved", "ok": true
                    }),
                );
            }
            writeln!(stdout, "Removed approval from commit {commit}")?;
        }
    }
    Ok(())
}

fn write_saved_comment(
    stdout: &mut impl Write,
    output: WriteOutput,
    commit: &str,
    id: Option<u64>,
    (comment, location): (Option<Value>, Option<String>),
) -> Result<(), CliError> {
    let action = if id.is_some() { "Updated" } else { "Created" };
    if let Some(value) = &comment
        && !is_comment(value, commit, id, false)
    {
        return Err(CliError::Api {
            status: if id.is_some() { 200 } else { 201 },
            body:
                "expected a saved comment on the selected commit. Check the commit before retrying"
                    .into(),
        });
    }
    if output == WriteOutput::Json {
        if let Some(value) = comment {
            return render::print_json(stdout, &value);
        }
        return render::print_json(
            stdout,
            &json!({
                "commit":commit, "action":"created", "ok":true, "location":location
            }),
        );
    }
    let id = id.or_else(|| comment.as_ref()?["id"].as_u64());
    let label = id.map(|id| format!(" #{id}")).unwrap_or_default();
    writeln!(stdout, "{action} comment{label} on commit {commit}")?;
    if let Some(location) = location {
        writeln!(stdout, "Location: {location}")?;
    }
    Ok(())
}
