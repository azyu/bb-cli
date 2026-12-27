use std::io::{Read, Write};

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::api::read_api_input_body_from;
use super::repo::validate_slug;
use super::support::{
    bare_uuid, braced_uuid, client_from_profile, collect_query, parse_list_output,
    parse_write_output, validate_workspace,
};
use crate::{
    CliError, DeploymentAction, DeploymentRequest, DeploymentResource, ListOutput, WriteOutput,
    context, render,
};

impl DeploymentResource {
    fn collection(self) -> &'static str {
        match self {
            Self::Deployment => "deployments",
            Self::Environment => "environments",
        }
    }

    fn matches(self, value: &Value, expected: Option<&str>, partial: bool) -> bool {
        let kind = match self {
            Self::Deployment => "deployment",
            Self::Environment => "deployment_environment",
        };
        value.is_object()
            && value.get("error").is_none()
            && value.get("type").is_none_or(|actual| actual == kind)
            && match value.get("uuid") {
                None => partial,
                Some(id) => id
                    .as_str()
                    .and_then(bare_uuid)
                    .is_some_and(|id| expected.is_none_or(|uuid| id.eq_ignore_ascii_case(uuid))),
            }
    }
}

fn uuid(value: &str) -> Result<&str, CliError> {
    bare_uuid(value).ok_or_else(|| {
        CliError::InvalidInput("expected a hyphenated UUID with or without braces".into())
    })
}

fn read_error(mut error: CliError) -> CliError {
    if let CliError::Api { status: 403, body } = &mut error {
        body.push_str(". Check read:pipeline:bitbucket for API tokens or pipeline for access tokens, OAuth and Connect");
    }
    error
}

fn write_error(mut error: CliError) -> CliError {
    if let CliError::Api {
        status: 403 | 410,
        body,
    } = &mut error
    {
        body.push_str(". Check admin:pipeline:bitbucket for API tokens and Forge or repository:admin for access tokens, OAuth and Connect (CHANGE-3517). The CLI did not retry the write");
    }
    error
}

fn change_body(input: &str, stdin: &mut impl Read) -> Result<Value, CliError> {
    let invalid =
        || CliError::InvalidInput("--input requires a nonempty JSON change object".into());
    let body = read_api_input_body_from(Some(input), stdin)?
        .filter(|v| v.as_object().is_some_and(|obj| !obj.is_empty()))
        .ok_or_else(invalid)?;
    // Cloud publishes no schema for /changes. Keep the caller's document and array order.
    if let Some(change) = body.get("change") {
        if change.as_object().is_none_or(|obj| obj.is_empty()) {
            return Err(invalid());
        }
        if change
            .get("name")
            .is_some_and(|s| s.as_str().is_none_or(|s| s.trim().is_empty()))
        {
            return Err(CliError::InvalidInput(
                "change.name must be a nonblank string".into(),
            ));
        }
    }
    Ok(body)
}

pub(super) fn handle_deployment(
    request: &DeploymentRequest,
    stdin: &mut impl Read,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let (workspace, repo) = match (&request.workspace, &request.repo) {
        (Some(workspace), Some(repo)) => (workspace.clone(), repo.clone()),
        _ if matches!(request.action, DeploymentAction::Delete { .. }) => {
            return Err(CliError::InvalidInput(
                "environment deletion requires -R WORKSPACE/REPO or both --workspace and --repo"
                    .into(),
            ));
        }
        _ => context::resolve_repo_target(
            request.workspace.as_deref(),
            request.repo.as_deref(),
            true,
        )?,
    };
    validate_workspace(&workspace)?;
    if !braced_uuid(&repo) {
        validate_slug("--repo", &repo)?;
    }
    let base = format!("/repositories/{workspace}/{repo}");
    let client = || client_from_profile(request.profile.as_deref());
    match &request.action {
        DeploymentAction::List {
            resource,
            all,
            fields,
        } => {
            let output = parse_list_output(&request.output)?;
            let path = format!("{base}/{}", resource.collection());
            let query = collect_query([("fields", fields.as_deref())]);
            let values = client()?
                .list_values(&path, &query, *all, None)
                .map_err(read_error)?;
            if !values
                .iter()
                .all(|value| resource.matches(value, None, !query.is_empty()))
            {
                return Err(CliError::Internal(format!(
                    "expected an array of {}",
                    resource.collection()
                )));
            }
            match output {
                ListOutput::Json => render::print_json(stdout, &values),
                ListOutput::Table => {
                    writeln!(stdout, "{}", render::deployment_table(*resource, &values))
                        .map_err(CliError::from)
                }
            }
        }
        DeploymentAction::Get {
            resource,
            uuid: id,
            fields,
        } => {
            let output = parse_write_output(&request.output)?;
            let id = uuid(id)?;
            let path = format!("{base}/{}/{{{id}}}", resource.collection());
            let query = collect_query([("fields", fields.as_deref())]);
            let value = client()?
                .request_object(Method::GET, &path, &query, None, StatusCode::OK)
                .map_err(read_error)?;
            if !resource.matches(&value, Some(id), !query.is_empty()) {
                return Err(CliError::Internal(
                    "expected the requested resource and UUID".into(),
                ));
            }
            match output {
                WriteOutput::Json => render::print_json(stdout, &value),
                WriteOutput::Text => render::deployment_detail(stdout, *resource, &value, id),
            }
        }
        DeploymentAction::Create {
            name,
            environment_type,
        } => {
            let output = parse_write_output(&request.output)?;
            if name.trim().is_empty() {
                return Err(CliError::InvalidInput("--name must not be blank".into()));
            }
            let body = json!({
                "name": name,
                "environment_type": {"name": environment_type},
            });
            let (mut value, location) = client()?
                .write_resource(
                    "deployment environment",
                    Method::POST,
                    &format!("{base}/environments"),
                    body,
                    StatusCode::CREATED,
                )
                .map_err(write_error)?;
            if !DeploymentResource::Environment.matches(&value, None, false)
                || value["name"] != *name
                || value.get("environment_type").is_some_and(|kind| {
                    kind["name"]
                        .as_str()
                        .is_none_or(|s| !s.eq_ignore_ascii_case(environment_type))
                })
            {
                return Err(CliError::Api {
                    status: 201,
                    body: "expected the created environment with its UUID. Check the environment before retrying".into(),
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
                    writeln!(
                        stdout,
                        "Created environment {name} ({}) in {workspace}/{repo}",
                        value["uuid"].as_str().expect("validated environment UUID")
                    )?;
                    if let Some(location) = location {
                        writeln!(stdout, "Location: {location}")?;
                    }
                    Ok(())
                }
            }
        }
        DeploymentAction::Update { uuid: id, input } => {
            let output = parse_write_output(&request.output)?;
            let id = uuid(id)?;
            let body = change_body(input, stdin)?;
            client()?
                .submit_environment_change(&format!("{base}/environments/{{{id}}}/changes"), body)
                .map_err(write_error)?;
            match output {
                WriteOutput::Json => render::print_json(
                    stdout,
                    &json!({
                        "workspace": workspace,
                        "repo": repo,
                        "environment_uuid": id,
                        "state": "ACCEPTED",
                        "http_status": 202,
                    }),
                ),
                WriteOutput::Text => writeln!(
                    stdout,
                    "Change accepted for environment {id} in {workspace}/{repo} (HTTP 202). Check the result with bb deployment environment get."
                )
                .map_err(CliError::from),
            }
        }
        DeploymentAction::Delete {
            uuid: supplied,
            confirm,
        } => {
            let output = parse_write_output(&request.output)?;
            let id = uuid(supplied)?;
            if confirm != &format!("{workspace}/{repo}/{supplied}") {
                return Err(CliError::InvalidInput(
                    "--confirm must exactly match WORKSPACE/REPO/UUID".into(),
                ));
            }
            let path = format!("{base}/environments/{{{id}}}");
            let client = client()?;
            // Bitbucket can also answer 204 for a UUID that matches no environment.
            let current = client.get_for_update(&path).map_err(read_error)?;
            if !DeploymentResource::Environment.matches(&current, Some(id), false) {
                return Err(CliError::Internal(
                    "expected the requested environment and UUID. Nothing was deleted".into(),
                ));
            }
            client
                .delete_without_redirects(&path, StatusCode::NO_CONTENT)
                .map_err(write_error)?;
            match output {
                WriteOutput::Json => render::print_json(
                    stdout,
                    &json!({
                        "workspace": workspace,
                        "repo": repo,
                        "environment_uuid": id,
                        "action": "deleted",
                        "ok": true,
                    }),
                ),
                WriteOutput::Text => {
                    writeln!(stdout, "Deleted environment {id} in {workspace}/{repo}")
                        .map_err(CliError::from)
                }
            }
        }
    }
}
