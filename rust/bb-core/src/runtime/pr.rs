use std::io::Write;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::client::{Client, MergeResponse};
use crate::context;
use crate::error::CliError;
use crate::render::{self, PrTableRow};
use crate::{
    ListOutput, PrActivityRequest, PrApproveRequest, PrCommentRequest, PrCommentTargetRequest,
    PrCommentUpdateRequest, PrCommentsRequest, PrCreateRequest, PrDeclineRequest, PrDiffRequest,
    PrDiffstatRequest, PrGetRequest, PrListRequest, PrMergeRequest, PrMergeabilityRequest,
    PrRemoveRequestChangesRequest, PrRequest, PrRequestChangesRequest, PrStatusesRequest,
    PrTaskAction, PrTaskRequest, PrUnapproveRequest, PrUpdateRequest, WriteOutput,
};

use super::support::{
    DIFFSTAT_JSON_FIELDS, STATUS_JSON_FIELDS, bare_uuid, client_from_profile, collect_query,
    is_relative_file_path, optional_trimmed, parse_json_fields, parse_list_output,
    parse_write_output, print_json_list, print_json_object, required_string, review_id,
    set_optional_string,
};

mod merge;

const PR_STATES: &[&str] = &["OPEN", "MERGED", "DECLINED", "SUPERSEDED"];
const MERGE_STRATEGIES: &[&str] = &[
    "merge_commit",
    "squash",
    "fast_forward",
    "squash_fast_forward",
    "rebase_fast_forward",
    "rebase_merge",
];

const PR_JSON_FIELDS: &[&str] = &[
    "author",
    "close_source_branch",
    "comment_count",
    "created_on",
    "description",
    "destination",
    "draft",
    "id",
    "links",
    "participants",
    "reason",
    "reviewers",
    "source",
    "state",
    "summary",
    "task_count",
    "title",
    "updated_on",
];

const PR_COMMENTS_JSON_FIELDS: &[&str] = &[
    "content",
    "created_on",
    "deleted",
    "id",
    "inline",
    "links",
    "parent",
    "pullrequest",
    "updated_on",
    "user",
];

const PR_ACTIVITY_JSON_FIELDS: &[&str] = &[
    "approval",
    "changes_request",
    "comment",
    "created_on",
    "decline",
    "merge",
    "request_changes",
    "task",
    "type",
    "update",
    "user",
];

pub(super) fn handle_pr<O: Write, E: Write>(
    request: &PrRequest,
    stdout: &mut O,
    stderr: &mut E,
    stdout_is_tty: bool,
    stderr_is_tty: bool,
) -> Result<(), CliError> {
    match request {
        PrRequest::Help => write!(stdout, "{}", render::pr_usage()).map_err(CliError::from),
        PrRequest::List(request) => {
            handle_pr_list(request, stdout, stderr, stdout_is_tty, stderr_is_tty)
        }
        PrRequest::Create(request) => handle_pr_create(request, stdout),
        PrRequest::Merge(request) => handle_pr_merge(request, stdout),
        PrRequest::MergeStatus(request) => merge::status(request, stdout),
        PrRequest::MergeQueueHelp => {
            write!(stdout, "{}", render::merge_queue_usage()).map_err(CliError::from)
        }
        PrRequest::MergeQueueEntryHelp => {
            write!(stdout, "{}", render::merge_queue_entry_usage()).map_err(CliError::from)
        }
        PrRequest::MergeQueue(request) => merge::queue(request, stdout),
        PrRequest::Get(request) => handle_pr_get(request, stdout),
        PrRequest::Update(request) => handle_pr_update(request, stdout),
        PrRequest::Approve(request) => handle_pr_approve(request, stdout),
        PrRequest::Unapprove(request) => handle_pr_unapprove(request, stdout),
        PrRequest::RequestChanges(request) => handle_pr_request_changes(request, stdout),
        PrRequest::RemoveRequestChanges(request) => {
            handle_pr_remove_request_changes(request, stdout)
        }
        PrRequest::Decline(request) => handle_pr_decline(request, stdout),
        PrRequest::Comment(request) => handle_pr_comment(request, stdout),
        PrRequest::CommentUpdate(request) => handle_pr_comment_update(request, stdout),
        PrRequest::CommentDelete(request) => handle_pr_comment_delete(request, stdout),
        PrRequest::CommentResolve(request) => handle_pr_comment_resolve(request, stdout),
        PrRequest::CommentReopen(request) => handle_pr_comment_reopen(request, stdout),
        PrRequest::Comments(request) => handle_pr_comments(request, stdout),
        PrRequest::TaskHelp => {
            write!(stdout, "{}", render::pr_task_usage()).map_err(CliError::from)
        }
        PrRequest::Task(request) => handle_pr_task(request, stdout),
        PrRequest::Diff(request) => handle_pr_diff(request, stdout),
        PrRequest::Diffstat(request) => handle_pr_diffstat(request, stdout),
        PrRequest::Statuses(request) => handle_pr_statuses(request, stdout),
        PrRequest::Mergeability(request) => handle_pr_mergeability(request, stdout),
        PrRequest::Activity(request) => handle_pr_activity(request, stdout),
    }
}

fn handle_pr_list<O: Write, E: Write>(
    request: &PrListRequest,
    stdout: &mut O,
    stderr: &mut E,
    stdout_is_tty: bool,
    stderr_is_tty: bool,
) -> Result<(), CliError> {
    let output = parse_list_output(&request.output)?;
    let json_fields = parse_json_fields(
        request.json_fields.as_deref(),
        output == ListOutput::Json,
        "bb pr list",
        PR_JSON_FIELDS,
    )?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let mut query = Vec::new();
    let mut state_label = "pull requests".to_string();
    for state in &request.states {
        let state = normalize_pr_option("--state", state, PR_STATES)?;
        if request.states.len() == 1 {
            state_label = format!("{} pull requests", state.to_ascii_lowercase());
        }
        query.push(("state".to_string(), state));
    }
    let mut q = optional_trimmed(request.q.as_deref()).map(str::to_string);
    if let Some(filter) = &mut q
        && !query.is_empty()
    {
        // Bitbucket ignores `state` parameters when `q` is present.
        let states: Vec<_> = query
            .drain(..)
            .map(|(_, state)| format!(r#"state="{state}""#))
            .collect();
        *filter = format!("({}) AND ({filter})", states.join(" OR "));
    }
    query.extend(collect_query([
        ("q", q.as_deref()),
        ("sort", request.sort.as_deref()),
        ("fields", request.fields.as_deref()),
    ]));
    let client = client_from_profile(request.profile.as_deref())?;
    let path = format!("/repositories/{workspace}/{repo}/pullrequests");

    let (values, total_count) = if request.all {
        (
            fetch_all_prs(&client, &path, &query, stderr, stderr_is_tty)?,
            None,
        )
    } else if let Some(limit) = request.limit {
        (client.get_values_up_to(&path, &query, limit)?, None)
    } else {
        let (values, total) = client.get_page(&path, &query)?;
        (values, total.map(|value| value as usize))
    };

    if output == ListOutput::Json {
        return print_json_list(stdout, &values, json_fields.as_deref());
    }
    let rows = values
        .iter()
        .map(|value| PrTableRow {
            id: render::int_field(value, &["id"]).unwrap_or_default() as u64,
            title: render::string_field(value, &["title"])
                .unwrap_or("-")
                .to_string(),
            branch: render::string_field(value, &["source", "branch", "name"])
                .unwrap_or("-")
                .to_string(),
            created_on: render::string_field(value, &["created_on"])
                .unwrap_or_default()
                .to_string(),
        })
        .collect::<Vec<_>>();
    write!(
        stdout,
        "{}",
        render::render_pr_table(
            &rows,
            &workspace,
            &repo,
            &state_label,
            total_count,
            render::should_use_color(stdout_is_tty)
        )
    )
    .map_err(CliError::from)
}
fn fetch_all_prs<E: Write>(
    client: &Client,
    path: &str,
    query: &[(String, String)],
    stderr: &mut E,
    show_progress: bool,
) -> Result<Vec<Value>, CliError> {
    if !show_progress {
        return client.get_all_values(path, query);
    }

    let mut wrote_progress = false;
    let result = client.get_all_values_with_progress(path, query, |fetched, total| {
        wrote_progress = true;
        write_pr_progress(stderr, fetched, total)?;
        stderr.flush().map_err(CliError::from)
    });
    if wrote_progress {
        writeln!(stderr)?;
    }
    result
}

fn write_pr_progress<E: Write>(
    stderr: &mut E,
    fetched: usize,
    total: Option<u64>,
) -> Result<(), CliError> {
    match total {
        Some(total) => write!(stderr, "\rFetched {fetched}/{total} pull requests"),
        None => write!(stderr, "\rFetched {fetched} pull requests"),
    }
    .map_err(CliError::from)
}

fn handle_pr_create<O: Write>(request: &PrCreateRequest, stdout: &mut O) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    if request.source_repo.is_some() && (request.workspace.is_none() || request.repo.is_none()) {
        // In a fork checkout, the origin is the fork.
        return Err(CliError::InvalidInput(
            "--source-repo requires an explicit destination repository. Use -R WORKSPACE/REPO, or both --workspace and --repo"
                .into(),
        ));
    }
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let title = required_string("--title is required", request.title.as_deref())?;
    let source = required_string("--source is required", request.source.as_deref())?;
    let destination = required_string("--destination is required", request.destination.as_deref())?;
    let mut body = json!({
        "title": title,
        "source": { "branch": { "name": source } },
        "destination": { "branch": { "name": destination } },
    });
    if let Some(full_name) = &request.source_repo {
        validate_source_repo(full_name)?;
        body["source"]["repository"] = json!({"full_name": full_name});
    }
    if request.draft {
        body["draft"] = Value::Bool(true);
    }
    if !request.reviewers.is_empty() {
        let mut reviewers: Vec<String> = Vec::with_capacity(request.reviewers.len());
        for reviewer in &request.reviewers {
            let uuid = normalize_reviewer_uuid(reviewer)?;
            if !reviewers.iter().any(|r| r.eq_ignore_ascii_case(&uuid)) {
                reviewers.push(uuid);
            }
        }
        body["reviewers"] = reviewers.iter().map(|uuid| json!({"uuid": uuid})).collect();
    }
    if let Some(description) = optional_trimmed(request.description.as_deref()) {
        body["description"] = Value::String(description.to_string());
    }
    if request.close_branch {
        body["close_source_branch"] = Value::Bool(true);
    }

    let client = client_from_profile(request.profile.as_deref())?;
    let path = format!("/repositories/{workspace}/{repo}/pullrequests");
    // Bitbucket overwrites an open pull request that has the same branches.
    // It also ignores a separate `state` parameter when `q` is present.
    let q = format!(
        r#"state="OPEN" AND source.branch.name={} AND destination.branch.name={}"#,
        query_string(source),
        query_string(destination)
    );
    let open = client.list_values(&path, &collect_query([("q", Some(&q))]), true, None)?;
    if let Some(pr) = open
        .iter()
        .find(|pr| has_source_repo(pr, request.source_repo.as_deref()))
    {
        let id = render::int_field(pr, &["id"]).unwrap_or_default();
        let url = render::string_field(pr, &["links", "html", "href"]).unwrap_or("-");
        return Err(CliError::InvalidInput(format!(
            "PR #{id} is already open for these branches: {url}. To change it, use bb pr update {id} -R {workspace}/{repo}"
        )));
    }

    let (value, _) = client.write_resource(
        "pull request",
        Method::POST,
        &path,
        body,
        StatusCode::CREATED,
    )?;
    if value["id"].as_u64().is_none_or(|id| id == 0) {
        return Err(CliError::Api {
            status: 201,
            body: "expected a pull request ID. Check the pull requests before retrying".into(),
        });
    }

    match output {
        WriteOutput::Json => render::print_json(stdout, &value),
        WriteOutput::Text => {
            writeln!(
                stdout,
                "Created PR #{} ({}): {}",
                render::int_field(&value, &["id"]).unwrap_or_default(),
                render::string_field(&value, &["state"]).unwrap_or("-"),
                render::string_field(&value, &["title"]).unwrap_or("-")
            )?;
            if let Some(url) = render::string_field(&value, &["links", "html", "href"]) {
                if !url.trim().is_empty() {
                    writeln!(stdout, "URL: {url}")?;
                }
            }
            Ok(())
        }
    }
}

fn validate_source_repo(full_name: &str) -> Result<(), CliError> {
    if !full_name.split_once('/').is_some_and(|(workspace, slug)| {
        context::valid_workspace_id(workspace) && context::valid_repo_slug(slug)
    }) {
        return Err(CliError::InvalidInput(
            "--source-repo must be WORKSPACE/REPO with a valid workspace ID and repository slug"
                .to_string(),
        ));
    }
    Ok(())
}

/// Quote a value for the Bitbucket `q` filter language.
fn query_string(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', r"\\").replace('"', r#"\""#))
}

/// Compare the source repository with `source_repo`, or with the destination if that is absent.
fn has_source_repo(pr: &Value, source_repo: Option<&str>) -> bool {
    let full_name = |side| render::string_field(pr, &[side, "repository", "full_name"]);
    full_name("source").is_some_and(|source| {
        source_repo
            .or_else(|| full_name("destination"))
            .is_some_and(|expected| source.eq_ignore_ascii_case(expected))
    })
}

fn normalize_reviewer_uuid(value: &str) -> Result<String, CliError> {
    let uuid = bare_uuid(value).ok_or_else(|| {
        CliError::InvalidInput(
            "--reviewer must be a Bitbucket user UUID with or without braces".to_string(),
        )
    })?;
    Ok(format!("{{{uuid}}}"))
}

fn is_merged_pr(value: &Value, pr_number: u64) -> bool {
    value["id"].as_u64() == Some(pr_number) && value["state"] == "MERGED"
}

fn handle_pr_merge<O: Write>(request: &PrMergeRequest, stdout: &mut O) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let id = parse_pr_numeric_id(request.id.as_deref())?;
    let mut body = json!({});
    if let Some(message) = optional_trimmed(request.message.as_deref()) {
        body["message"] = Value::String(message.to_string());
    }
    if let Some(strategy) = &request.strategy {
        body["merge_strategy"] = Value::String(normalize_pr_option(
            "--strategy",
            strategy,
            MERGE_STRATEGIES,
        )?);
    }
    if request.close_branch {
        body["close_source_branch"] = Value::Bool(true);
    }

    let client = client_from_profile(request.profile.as_deref())?;
    let pr_number = id.parse::<u64>().expect("validated PR id");
    let value = match client.merge_pull_request(
        &format!("/repositories/{workspace}/{repo}/pullrequests/{id}/merge"),
        body,
    )? {
        MergeResponse::Completed(value) => {
            if !is_merged_pr(&value, pr_number) {
                return Err(CliError::Api {
                    status: 200,
                    body: format!("expected confirmation that PR #{id} was merged"),
                });
            }
            value
        }
        MergeResponse::Pending(status_url) => {
            return match output {
                WriteOutput::Json => render::print_json(
                    stdout,
                    &json!({
                        "id": pr_number,
                        "state": "PENDING",
                        "status_url": status_url,
                    }),
                ),
                WriteOutput::Text => {
                    writeln!(stdout, "Merge pending for PR #{id}")?;
                    if let Some(url) = status_url {
                        writeln!(stdout, "Status: {url}")?;
                    }
                    Ok(())
                }
            };
        }
    };

    match output {
        WriteOutput::Json => render::print_json(stdout, &value),
        WriteOutput::Text => {
            writeln!(
                stdout,
                "Merged PR #{} ({}): {}",
                render::int_field(&value, &["id"]).unwrap_or_default(),
                render::string_field(&value, &["state"]).unwrap_or("-"),
                render::string_field(&value, &["title"]).unwrap_or("-")
            )?;
            if let Some(url) = render::string_field(&value, &["links", "html", "href"]) {
                if !url.trim().is_empty() {
                    writeln!(stdout, "URL: {url}")?;
                }
            }
            Ok(())
        }
    }
}

fn handle_pr_get<O: Write>(request: &PrGetRequest, stdout: &mut O) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    let json_fields = parse_json_fields(
        request.json_fields.as_deref(),
        output == WriteOutput::Json,
        "bb pr get",
        PR_JSON_FIELDS,
    )?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let id = parse_pr_numeric_id(request.id.as_deref())?;
    let client = client_from_profile(request.profile.as_deref())?;
    let value = client.request_value(
        Method::GET,
        &format!("/repositories/{workspace}/{repo}/pullrequests/{id}"),
        &collect_query([("fields", request.fields.as_deref())]),
        None,
    )?;

    match output {
        WriteOutput::Json => print_json_object(stdout, &value, json_fields.as_deref()),
        WriteOutput::Text => {
            writeln!(
                stdout,
                "PR #{} ({})",
                render::int_field(&value, &["id"]).unwrap_or_default(),
                render::string_field(&value, &["state"]).unwrap_or("-")
            )?;
            writeln!(
                stdout,
                "Title: {}",
                render::string_field(&value, &["title"]).unwrap_or("-")
            )?;
            writeln!(
                stdout,
                "Source: {}",
                render::string_field(&value, &["source", "branch", "name"]).unwrap_or("-")
            )?;
            writeln!(
                stdout,
                "Destination: {}",
                render::string_field(&value, &["destination", "branch", "name"]).unwrap_or("-")
            )?;
            if let Some(author) = render::string_field(&value, &["author", "display_name"]) {
                if !author.trim().is_empty() {
                    writeln!(stdout, "Author: {author}")?;
                }
            }
            if let Some(description) = render::string_field(&value, &["description"]) {
                if !description.trim().is_empty() {
                    writeln!(stdout, "Description: {description}")?;
                }
            }
            if let Some(url) = render::string_field(&value, &["links", "html", "href"]) {
                if !url.trim().is_empty() {
                    writeln!(stdout, "URL: {url}")?;
                }
            }
            Ok(())
        }
    }
}

fn handle_pr_update<O: Write>(request: &PrUpdateRequest, stdout: &mut O) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let id = parse_pr_numeric_id(request.id.as_deref())?;
    let client = client_from_profile(request.profile.as_deref())?;
    let mut body = json!({});

    set_optional_string(&mut body, "title", request.title.as_deref());
    set_optional_string(&mut body, "description", request.description.as_deref());
    if let Some(source) = optional_trimmed(request.source.as_deref()) {
        body["source"] = json!({ "branch": { "name": source } });
    }
    if let Some(destination) = optional_trimmed(request.destination.as_deref()) {
        body["destination"] = json!({ "branch": { "name": destination } });
    }

    if body
        .as_object()
        .map(|value| value.is_empty())
        .unwrap_or(false)
    {
        return Err(CliError::InvalidInput(
            "at least one of --title, --description, --source, --destination is required"
                .to_string(),
        ));
    }

    let value = client.request_value(
        Method::PUT,
        &format!("/repositories/{workspace}/{repo}/pullrequests/{id}"),
        &[],
        Some(body),
    )?;

    match output {
        WriteOutput::Json => render::print_json(stdout, &value),
        WriteOutput::Text => write_pr_response_text(stdout, "Updated", &value),
    }
}

fn handle_pr_approve<O: Write>(request: &PrApproveRequest, stdout: &mut O) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let id = parse_pr_numeric_id(request.id.as_deref())?;
    let client = client_from_profile(request.profile.as_deref())?;
    let value = client.request_value(
        Method::POST,
        &format!("/repositories/{workspace}/{repo}/pullrequests/{id}/approve"),
        &[],
        None,
    )?;

    match output {
        WriteOutput::Json => render::print_json(stdout, &value),
        WriteOutput::Text => write_pr_participant_action_text(stdout, "Approved", &id, &value),
    }
}

fn handle_pr_unapprove<O: Write>(
    request: &PrUnapproveRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let id = parse_pr_numeric_id(request.id.as_deref())?;
    let client = client_from_profile(request.profile.as_deref())?;
    client.request_no_content(
        Method::DELETE,
        &format!("/repositories/{workspace}/{repo}/pullrequests/{id}/approve"),
        &[],
    )?;
    write_pr_no_content_action(stdout, output, &id, "Removed approval from")?;
    Ok(())
}

fn handle_pr_request_changes<O: Write>(
    request: &PrRequestChangesRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let id = parse_pr_numeric_id(request.id.as_deref())?;
    let client = client_from_profile(request.profile.as_deref())?;
    let value = client.request_value(
        Method::POST,
        &format!("/repositories/{workspace}/{repo}/pullrequests/{id}/request-changes"),
        &[],
        None,
    )?;

    match output {
        WriteOutput::Json => render::print_json(stdout, &value),
        WriteOutput::Text => {
            write_pr_participant_action_text(stdout, "Requested changes on", &id, &value)
        }
    }
}

fn handle_pr_remove_request_changes<O: Write>(
    request: &PrRemoveRequestChangesRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let id = parse_pr_numeric_id(request.id.as_deref())?;
    let client = client_from_profile(request.profile.as_deref())?;
    client.request_no_content(
        Method::DELETE,
        &format!("/repositories/{workspace}/{repo}/pullrequests/{id}/request-changes"),
        &[],
    )?;
    write_pr_no_content_action(stdout, output, &id, "Removed change request from")?;
    Ok(())
}

fn handle_pr_decline<O: Write>(request: &PrDeclineRequest, stdout: &mut O) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let id = parse_pr_numeric_id(request.id.as_deref())?;
    let client = client_from_profile(request.profile.as_deref())?;
    let value = client.request_value(
        Method::POST,
        &format!("/repositories/{workspace}/{repo}/pullrequests/{id}/decline"),
        &[],
        None,
    )?;

    match output {
        WriteOutput::Json => render::print_json(stdout, &value),
        WriteOutput::Text => write_pr_response_text(stdout, "Declined", &value),
    }
}

fn handle_pr_comment<O: Write>(request: &PrCommentRequest, stdout: &mut O) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let id = review_id("pull request id", request.id.as_deref())?;
    let content = required_string("--content is required", request.content.as_deref())?;
    let mut body = json!({"content": {"raw": content}});
    if let Some(parent) = request.parent.as_deref() {
        let parent = review_id("--parent", Some(parent)).map_err(|_| {
            CliError::InvalidInput("--parent must be a numeric comment ID".to_string())
        })?;
        body["parent"] = json!({ "id": parent });
    }
    if let Some(path) = request.path.as_deref() {
        if path.trim().is_empty() || !is_relative_file_path(path) {
            return Err(CliError::InvalidInput(
                "--path must be a repository-relative file path".into(),
            ));
        }
        let mut inline = json!({"path": path});
        if let Some(from) = request.from {
            inline["from"] = json!(from);
        }
        if let Some(to) = request.to {
            inline["to"] = json!(to);
        }
        body["inline"] = inline;
    }
    let client = client_from_profile(request.profile.as_deref())?;
    let value = client.request_object(
        Method::POST,
        &format!("/repositories/{workspace}/{repo}/pullrequests/{id}/comments"),
        &[],
        Some(body),
        StatusCode::CREATED,
    )?;
    let comment_id = created_review_id(&value, "comment")?;

    match output {
        WriteOutput::Json => render::print_json(stdout, &value),
        WriteOutput::Text => {
            writeln!(stdout, "Created comment #{comment_id} on PR #{id}")?;
            if let Some(url) = render::string_field(&value, &["links", "html", "href"]) {
                if !url.trim().is_empty() {
                    writeln!(stdout, "URL: {url}")?;
                }
            }
            Ok(())
        }
    }
}

fn handle_pr_comment_update<O: Write>(
    request: &PrCommentUpdateRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let pr_id = parse_pr_numeric_id(request.id.as_deref())?;
    let comment_id = parse_comment_numeric_id(request.comment_id.as_deref())?;
    let content = required_string("--content is required", request.content.as_deref())?;
    let client = client_from_profile(request.profile.as_deref())?;
    let body = json!({
        "content": {
            "raw": content,
        }
    });
    let value = client.request_value(
        Method::PUT,
        &format!("/repositories/{workspace}/{repo}/pullrequests/{pr_id}/comments/{comment_id}"),
        &[],
        Some(body),
    )?;

    match output {
        WriteOutput::Json => render::print_json(stdout, &value),
        WriteOutput::Text => {
            writeln!(stdout, "Updated comment #{comment_id} on PR #{pr_id}")?;
            if let Some(url) = render::string_field(&value, &["links", "html", "href"]) {
                if !url.trim().is_empty() {
                    writeln!(stdout, "URL: {url}")?;
                }
            }
            Ok(())
        }
    }
}

fn handle_pr_comment_delete<O: Write>(
    request: &PrCommentTargetRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    let pr_id = review_id("pull request id", request.id.as_deref())?;
    let comment_id = review_id("--comment-id", request.comment_id.as_deref())?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let client = client_from_profile(request.profile.as_deref())?;
    client.delete_without_redirects(
        &format!("/repositories/{workspace}/{repo}/pullrequests/{pr_id}/comments/{comment_id}"),
        StatusCode::NO_CONTENT,
    )?;
    match output {
        WriteOutput::Text => {
            writeln!(stdout, "Deleted comment #{comment_id} on PR #{pr_id}").map_err(CliError::from)
        }
        WriteOutput::Json => render::print_json(
            stdout,
            &json!({"id":pr_id, "comment_id":comment_id, "action":"Deleted comment", "ok":true}),
        ),
    }
}

fn handle_pr_comment_resolve<O: Write>(
    request: &PrCommentTargetRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let pr_id = parse_pr_numeric_id(request.id.as_deref())?;
    let comment_id = parse_comment_numeric_id(request.comment_id.as_deref())?;
    let client = client_from_profile(request.profile.as_deref())?;
    let value = client.request_value(
        Method::POST,
        &format!(
            "/repositories/{workspace}/{repo}/pullrequests/{pr_id}/comments/{comment_id}/resolve"
        ),
        &[],
        None,
    )?;

    match output {
        WriteOutput::Json => render::print_json(stdout, &value),
        WriteOutput::Text => writeln!(stdout, "Resolved comment #{comment_id} on PR #{pr_id}")
            .map_err(CliError::from),
    }
}

fn handle_pr_comment_reopen<O: Write>(
    request: &PrCommentTargetRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let pr_id = parse_pr_numeric_id(request.id.as_deref())?;
    let comment_id = parse_comment_numeric_id(request.comment_id.as_deref())?;
    let client = client_from_profile(request.profile.as_deref())?;
    client.request_no_content(
        Method::DELETE,
        &format!(
            "/repositories/{workspace}/{repo}/pullrequests/{pr_id}/comments/{comment_id}/resolve"
        ),
        &[],
    )?;

    match output {
        WriteOutput::Text => writeln!(stdout, "Reopened comment #{comment_id} on PR #{pr_id}")
            .map_err(CliError::from),
        WriteOutput::Json => render::print_json(
            stdout,
            &json!({
                "id": pr_id.parse::<u64>().unwrap_or_default(),
                "comment_id": comment_id.parse::<u64>().unwrap_or_default(),
                "action": "Reopened comment",
                "ok": true,
            }),
        ),
    }
}

fn handle_pr_comments<O: Write>(
    request: &PrCommentsRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    validate_pr_comment_lookup_options(request)?;
    let output = parse_list_output(&request.output)?;
    let json_fields = parse_json_fields(
        request.json_fields.as_deref(),
        output == ListOutput::Json,
        "bb pr comments",
        PR_COMMENTS_JSON_FIELDS,
    )?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let pr_id = parse_pr_numeric_id(request.id.as_deref())?;
    let client = client_from_profile(request.profile.as_deref())?;
    let query = collect_query([("fields", request.fields.as_deref())]);

    if let Some(comment_id) = request.comment_id.as_deref() {
        let comment_id = parse_comment_numeric_id(Some(comment_id))?;
        let value = client.request_value(
            Method::GET,
            &format!("/repositories/{workspace}/{repo}/pullrequests/{pr_id}/comments/{comment_id}"),
            &query,
            None,
        )?;

        return match output {
            ListOutput::Json => print_json_object(stdout, &value, json_fields.as_deref()),
            ListOutput::Table => write!(stdout, "{}", render::render_pr_comment_detail(&value))
                .map_err(CliError::from),
        };
    }

    let path = format!("/repositories/{workspace}/{repo}/pullrequests/{pr_id}/comments");
    let list_query = collect_query([
        ("q", request.q.as_deref()),
        ("sort", request.sort.as_deref()),
        ("fields", request.fields.as_deref()),
    ]);
    let values = fetch_values(&client, &path, &list_query, request.all)?;

    match output {
        ListOutput::Json => print_json_list(stdout, &values, json_fields.as_deref()),
        ListOutput::Table => {
            write!(stdout, "{}", render::render_pr_comments_table(&values)).map_err(CliError::from)
        }
    }
}

fn handle_pr_task<O: Write>(request: &PrTaskRequest, stdout: &mut O) -> Result<(), CliError> {
    let pr_id = review_id("pull request id", request.id.as_deref())?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let base = format!("/repositories/{workspace}/{repo}/pullrequests/{pr_id}/tasks");
    let client = || client_from_profile(request.profile.as_deref());
    match &request.action {
        PrTaskAction::List {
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
            let values = fetch_values(&client()?, &base, &query, *all)?;
            if !values.iter().all(Value::is_object) {
                return Err(CliError::Internal(
                    "expected a values array of tasks".into(),
                ));
            }
            match output {
                ListOutput::Json => render::print_json(stdout, &values),
                ListOutput::Table => write!(stdout, "{}", render::render_pr_tasks_table(&values))
                    .map_err(CliError::from),
            }
        }
        PrTaskAction::Get { task_id, fields } => {
            let output = parse_write_output(&request.output)?;
            let id = review_id("--task-id", task_id.as_deref())?;
            let query = collect_query([("fields", fields.as_deref())]);
            let value = client()?.request_object(
                Method::GET,
                &format!("{base}/{id}"),
                &query,
                None,
                StatusCode::OK,
            )?;
            if query.is_empty() || value.get("id").is_some() {
                check_task_id(&value, id)?;
            }
            write_task(stdout, output, pr_id, &format!("Task #{id}"), &value)
        }
        PrTaskAction::Create {
            content,
            comment_id,
        } => {
            let output = parse_write_output(&request.output)?;
            let mut body = json!({"content": {"raw": task_content(content.as_deref())?}});
            let comment_id = comment_id
                .as_deref()
                .map(|id| review_id("--comment-id", Some(id)))
                .transpose()?;
            if let Some(comment_id) = comment_id {
                body["comment"] = json!({"id": comment_id});
            }
            let value = client()?.request_object(
                Method::POST,
                &base,
                &[],
                Some(body),
                StatusCode::CREATED,
            )?;
            let id = created_review_id(&value, "task")?;
            if let Some(comment_id) = comment_id
                && value["comment"]["id"].as_u64() != Some(comment_id)
            {
                return Err(CliError::Api {
                    status: 201,
                    body: format!(
                        "expected task #{id} to be linked to comment #{comment_id}. Check the task before retrying"
                    ),
                });
            }
            write_task(
                stdout,
                output,
                pr_id,
                &format!("Created task #{id}"),
                &value,
            )
        }
        PrTaskAction::Update {
            task_id,
            content,
            state,
        } => {
            let output = parse_write_output(&request.output)?;
            let id = review_id("--task-id", task_id.as_deref())?;
            if content.is_none() && state.is_none() {
                return Err(CliError::InvalidInput(
                    "provide --content, --state or both".into(),
                ));
            }
            let mut body = json!({});
            if let Some(content) = content {
                body["content"] = json!({"raw": task_content(Some(content))?});
            }
            let state = state
                .as_deref()
                .map(|state| normalize_pr_option("--state", state, &["RESOLVED", "UNRESOLVED"]))
                .transpose()?;
            if let Some(state) = &state {
                body["state"] = json!(state);
            }
            let value = client()?.request_object(
                Method::PUT,
                &format!("{base}/{id}"),
                &[],
                Some(body),
                StatusCode::OK,
            )?;
            check_task_id(&value, id)?;
            if let Some(state) = state
                && value["state"] != state
            {
                return Err(CliError::Api {
                    status: 200,
                    body: format!(
                        "expected task #{id} to be {state}. Check the task before retrying"
                    ),
                });
            }
            write_task(
                stdout,
                output,
                pr_id,
                &format!("Updated task #{id}"),
                &value,
            )
        }
        PrTaskAction::Delete { task_id } => {
            let output = parse_write_output(&request.output)?;
            let id = review_id("--task-id", task_id.as_deref())?;
            client()?.delete_without_redirects(&format!("{base}/{id}"), StatusCode::NO_CONTENT)?;
            match output {
                WriteOutput::Text => {
                    writeln!(stdout, "Deleted task #{id} on PR #{pr_id}").map_err(CliError::from)
                }
                WriteOutput::Json => render::print_json(
                    stdout,
                    &json!({"id": pr_id, "task_id": id, "action": "Deleted task", "ok": true}),
                ),
            }
        }
    }
}

fn check_task_id(value: &Value, id: u64) -> Result<(), CliError> {
    if value["id"].as_u64() != Some(id) {
        return Err(CliError::Api {
            status: 200,
            body: format!("expected task #{id}"),
        });
    }
    Ok(())
}

fn write_task<O: Write>(
    stdout: &mut O,
    output: WriteOutput,
    pr_id: u64,
    label: &str,
    value: &Value,
) -> Result<(), CliError> {
    match output {
        WriteOutput::Json => render::print_json(stdout, value),
        WriteOutput::Text => {
            writeln!(stdout, "{label} on PR #{pr_id}")?;
            if let Some(state) = value["state"].as_str() {
                writeln!(stdout, "State: {state}")?;
            }
            if let Some(comment_id) = value["comment"]["id"].as_u64() {
                writeln!(stdout, "Comment: #{comment_id}")?;
            }
            if let Some(url) = value["links"]["html"]["href"].as_str() {
                writeln!(stdout, "URL: {url}")?;
            }
            if let Some(content) = value["content"]["raw"].as_str() {
                writeln!(stdout, "\n{content}")?;
            }
            Ok(())
        }
    }
}

fn task_content(value: Option<&str>) -> Result<&str, CliError> {
    value
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| CliError::InvalidInput("--content must contain task text".into()))
}

fn handle_pr_diff<O: Write>(request: &PrDiffRequest, stdout: &mut O) -> Result<(), CliError> {
    let output = parse_write_output(&request.output)?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let id = parse_pr_numeric_id(request.id.as_deref())?;
    let client = client_from_profile(request.profile.as_deref())?;
    if request.name_only {
        let values = client.get_all_values(
            &format!("/repositories/{workspace}/{repo}/pullrequests/{id}/diffstat"),
            &[],
        )?;
        return match output {
            WriteOutput::Json => {
                let paths = values
                    .iter()
                    .filter_map(render::pr_diffstat_path)
                    .collect::<Vec<_>>();
                render::print_json(stdout, &paths)
            }
            WriteOutput::Text => {
                for value in &values {
                    if let Some(path) = render::pr_diffstat_path(value) {
                        writeln!(stdout, "{path}")?;
                    }
                }
                Ok(())
            }
        };
    }
    let diff = client.request_text(
        Method::GET,
        &format!("/repositories/{workspace}/{repo}/pullrequests/{id}/diff"),
        &[],
    )?;

    match output {
        WriteOutput::Json => render::print_json(stdout, &json!({ "diff": diff })),
        WriteOutput::Text => {
            write!(stdout, "{diff}")?;
            if !diff.ends_with('\n') {
                writeln!(stdout)?;
            }
            Ok(())
        }
    }
}

fn handle_pr_diffstat<O: Write>(
    request: &PrDiffstatRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let output = parse_list_output(&request.output)?;
    let json_fields = parse_json_fields(
        request.json_fields.as_deref(),
        output == ListOutput::Json,
        "bb pr diffstat",
        DIFFSTAT_JSON_FIELDS,
    )?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let id = parse_pr_numeric_id(request.id.as_deref())?;
    let client = client_from_profile(request.profile.as_deref())?;
    let path = format!("/repositories/{workspace}/{repo}/pullrequests/{id}/diffstat");
    let query = collect_query([
        ("q", request.q.as_deref()),
        ("sort", request.sort.as_deref()),
        ("fields", request.fields.as_deref()),
    ]);
    let values = fetch_values(&client, &path, &query, request.all)?;

    match output {
        ListOutput::Json => print_json_list(stdout, &values, json_fields.as_deref()),
        ListOutput::Table => {
            write!(stdout, "{}", render::render_pr_diffstat_table(&values)).map_err(CliError::from)
        }
    }
}

fn handle_pr_statuses<O: Write>(
    request: &PrStatusesRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let output = parse_list_output(&request.output)?;
    let json_fields = parse_json_fields(
        request.json_fields.as_deref(),
        output == ListOutput::Json,
        "bb pr statuses",
        STATUS_JSON_FIELDS,
    )?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let id = parse_pr_numeric_id(request.id.as_deref())?;
    let client = client_from_profile(request.profile.as_deref())?;
    let path = format!("/repositories/{workspace}/{repo}/pullrequests/{id}/statuses");
    let query = collect_query([
        ("q", request.q.as_deref()),
        ("sort", request.sort.as_deref()),
        ("fields", request.fields.as_deref()),
    ]);
    let values = fetch_values(&client, &path, &query, request.all)?;

    match output {
        ListOutput::Json => print_json_list(stdout, &values, json_fields.as_deref()),
        ListOutput::Table => {
            write!(stdout, "{}", render::render_pr_statuses_table(&values)).map_err(CliError::from)
        }
    }
}

fn handle_pr_mergeability<O: Write>(
    request: &PrMergeabilityRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let output = parse_list_output(&request.output)?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let id = parse_pr_numeric_id(request.id.as_deref())?;
    let client = client_from_profile(request.profile.as_deref())?;
    let response = client.request_value(
        Method::GET,
        &format!("/repositories/{workspace}/{repo}/pullrequests/{id}/mergeability/checks"),
        &collect_query([("q", request.q.as_deref())]),
        None,
    )?;
    let values = response["values"]
        .as_array()
        .filter(|checks| checks.iter().all(Value::is_object))
        .ok_or_else(|| {
            CliError::Internal("expected a values array of mergeability checks".to_string())
        })?;

    match output {
        ListOutput::Json => render::print_json(stdout, &response),
        ListOutput::Table => write!(stdout, "{}", render::render_pr_mergeability_table(values))
            .map_err(CliError::from),
    }
}

fn handle_pr_activity<O: Write>(
    request: &PrActivityRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let output = parse_list_output(&request.output)?;
    let json_fields = parse_json_fields(
        request.json_fields.as_deref(),
        output == ListOutput::Json,
        "bb pr activity",
        PR_ACTIVITY_JSON_FIELDS,
    )?;
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let id = parse_pr_numeric_id(request.id.as_deref())?;
    let client = client_from_profile(request.profile.as_deref())?;
    let path = format!("/repositories/{workspace}/{repo}/pullrequests/{id}/activity");
    let query = collect_query([
        ("q", request.q.as_deref()),
        ("sort", request.sort.as_deref()),
        ("fields", request.fields.as_deref()),
    ]);
    let values = fetch_values(&client, &path, &query, request.all)?;

    match output {
        ListOutput::Json => print_json_list(stdout, &values, json_fields.as_deref()),
        ListOutput::Table => {
            write!(stdout, "{}", render::render_pr_activity_table(&values)).map_err(CliError::from)
        }
    }
}

fn fetch_values(
    client: &Client,
    path: &str,
    query: &[(String, String)],
    all: bool,
) -> Result<Vec<Value>, CliError> {
    if all {
        client.get_all_values(path, query)
    } else {
        Ok(client.get_page(path, query)?.0)
    }
}

fn write_pr_response_text<O: Write>(
    stdout: &mut O,
    action: &str,
    value: &Value,
) -> Result<(), CliError> {
    writeln!(
        stdout,
        "{action} PR #{} ({}): {}",
        render::int_field(value, &["id"]).unwrap_or_default(),
        render::string_field(value, &["state"]).unwrap_or("-"),
        render::string_field(value, &["title"]).unwrap_or("-")
    )?;
    if let Some(url) = render::string_field(value, &["links", "html", "href"]) {
        if !url.trim().is_empty() {
            writeln!(stdout, "URL: {url}")?;
        }
    }
    Ok(())
}

fn write_pr_participant_action_text<O: Write>(
    stdout: &mut O,
    action: &str,
    pr_id: &str,
    value: &Value,
) -> Result<(), CliError> {
    let actor = render::string_field(value, &["user", "display_name"])
        .filter(|value| !value.trim().is_empty())
        .map(|value| format!(" by {value}"))
        .unwrap_or_default();
    writeln!(stdout, "{action} PR #{pr_id}{actor}")?;
    Ok(())
}

fn write_pr_no_content_action<O: Write>(
    stdout: &mut O,
    output: WriteOutput,
    pr_id: &str,
    action: &str,
) -> Result<(), CliError> {
    match output {
        WriteOutput::Text => writeln!(stdout, "{action} PR #{pr_id}").map_err(CliError::from),
        WriteOutput::Json => render::print_json(
            stdout,
            &json!({
                "id": pr_id.parse::<u64>().unwrap_or_default(),
                "action": action,
                "ok": true,
            }),
        ),
    }
}

fn created_review_id(value: &Value, resource: &str) -> Result<u64, CliError> {
    value["id"]
        .as_u64()
        .filter(|id| *id > 0)
        .ok_or_else(|| CliError::Api {
            status: 201,
            body: format!("expected a created {resource} with an ID"),
        })
}

fn normalize_pr_option(flag: &str, value: &str, choices: &[&str]) -> Result<String, CliError> {
    let value = value.trim();
    choices
        .iter()
        .find(|choice| choice.eq_ignore_ascii_case(value))
        .map(|choice| choice.to_string())
        .ok_or_else(|| {
            CliError::InvalidInput(format!("{flag} must be one of {}", choices.join(", ")))
        })
}

fn parse_pr_numeric_id(value: Option<&str>) -> Result<String, CliError> {
    let value = required_string("pull request id is required: pass <id> or --id", value)?;
    value
        .parse::<u64>()
        .map(|_| value.to_string())
        .map_err(|_| CliError::InvalidInput(format!("pull request id must be a number: {value}")))
}

fn parse_comment_numeric_id(value: Option<&str>) -> Result<String, CliError> {
    let value = required_string("comment id is required: pass --comment-id", value)?;
    value
        .parse::<u64>()
        .map(|_| value.to_string())
        .map_err(|_| {
            CliError::InvalidInput("--comment-id must be a numeric comment ID".to_string())
        })
}

fn validate_pr_comment_lookup_options(request: &PrCommentsRequest) -> Result<(), CliError> {
    if request.comment_id.is_some()
        && (request.all || request.q.is_some() || request.sort.is_some())
    {
        return Err(CliError::InvalidInput(
            "--comment-id cannot be combined with --all, --q, or --sort".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::config::Profile;
    use httpmock::Method::GET;
    use httpmock::MockServer;

    use serde_json::json;

    use super::*;

    #[test]
    fn pr_create_limits_the_source_slug_to_62_characters() {
        let full_name = format!("my_team/{}", "a".repeat(62));
        assert!(validate_source_repo(&full_name).is_ok());
        assert!(validate_source_repo(&format!("{full_name}a")).is_err());
    }

    #[test]
    fn write_pr_progress_uses_total_when_available() {
        let mut stderr = Vec::new();
        write_pr_progress(&mut stderr, 25, Some(100)).expect("progress should render");
        assert_eq!(stderr, b"\rFetched 25/100 pull requests");
    }

    #[test]
    fn fetch_all_prs_writes_each_page_when_progress_is_enabled() {
        let server = MockServer::start();
        let page2 = server.mock(|when, then| {
            when.method(GET).path("/page2");
            then.json_body(json!({"values":[{"id":2}],"size":2}));
        });
        let path = "/repositories/acme/widgets/pullrequests";
        let page1 = server.mock(|when, then| {
            when.method(GET).path(path).query_param("pagelen", "50");
            then.json_body(json!({
                "values":[{"id":1}],
                "size":2,
                "next": format!("{}/page2", server.base_url())
            }));
        });
        let client = Client::from_profile(&Profile {
            base_url: server.base_url(),
            token: "token".to_string(),
            keychain_id: None,
            username: String::new(),
        })
        .unwrap();
        let mut stderr = Vec::new();

        let values = fetch_all_prs(&client, path, &[], &mut stderr, true)
            .expect("paginated fetch should succeed");

        assert_eq!(values.len(), 2);
        assert_eq!(
            stderr,
            b"\rFetched 1/2 pull requests\rFetched 2/2 pull requests\n"
        );
        page1.assert();
        page2.assert();
    }
}
