use std::io::Write;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::support::{
    client_from_profile, collect_query, is_relative_file_path, parse_list_output,
    parse_write_output,
};
use crate::{CliError, ListOutput, RefAction, RefKind, RefRequest, WriteOutput, context, render};

pub(super) fn valid_ref_name(name: &str) -> bool {
    // Match Git's short ref syntax without normalizing any part of a write target.
    is_relative_file_path(name)
        && name != "@"
        && !name.starts_with("refs/heads/")
        && !name.starts_with("refs/tags/")
        && !name.contains("..")
        && !name.contains("@{")
        && !name.ends_with('.')
        && name
            .split('/')
            .all(|part| !part.starts_with('.') && !part.ends_with(".lock"))
        && name.chars().all(|ch| {
            !ch.is_ascii()
                || ch.is_ascii_alphanumeric()
                || "!\"#$%&'()+,-./;<=>@]_`{|}".contains(ch)
        })
}

fn is_ref(value: &Value, kind: &str) -> bool {
    value.is_object()
        && value.get("error").is_none()
        && value.get("type").is_none_or(|actual| actual == kind)
}

pub(super) fn handle_ref(request: &RefRequest, stdout: &mut impl Write) -> Result<(), CliError> {
    let (kind, collection) = match request.kind {
        RefKind::Branch => ("branch", "branches"),
        RefKind::Tag => ("tag", "tags"),
    };
    let (workspace, repo) =
        context::resolve_repo_target(request.workspace.as_deref(), request.repo.as_deref(), true)?;
    let base = format!("/repositories/{workspace}/{repo}/refs/{collection}");
    let client = || client_from_profile(request.profile.as_deref());
    let named_output = |name: &str| {
        if !valid_ref_name(name)
            || (request.kind == RefKind::Branch && (name.starts_with('-') || name == "HEAD"))
        {
            return Err(CliError::InvalidInput(format!(
                "invalid {kind} name. Use a short Git name without refs/heads/ or refs/tags/"
            )));
        }
        parse_write_output(&request.output)
    };
    let (value, title, output) = match &request.action {
        RefAction::List {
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
            let values = client()?.list_values(&base, &query, *all, None)?;
            let partial = query.iter().any(|(key, _)| key == "fields");
            if !values.iter().all(|value| {
                is_ref(value, kind)
                    && (partial || value["name"].as_str().is_some_and(|name| !name.is_empty()))
            }) {
                return Err(CliError::Internal(format!(
                    "expected an array of {collection}"
                )));
            }
            return match output {
                ListOutput::Json => render::print_json(stdout, &values),
                ListOutput::Table => {
                    write!(stdout, "{}", render::ref_table(&values)).map_err(CliError::from)
                }
            };
        }
        RefAction::Get { name, fields } => {
            let output = named_output(name)?;
            let query = collect_query([("fields", fields.as_deref())]);
            let client = client()?;
            let url = client.ref_url(&base, name)?;
            let value =
                client.request_object(Method::GET, url.as_str(), &query, None, StatusCode::OK)?;
            if !is_ref(&value, kind)
                || ((query.is_empty() || value.get("name").is_some()) && value["name"] != *name)
            {
                return Err(CliError::Internal(format!("expected the requested {kind}")));
            }
            (value, format!("{kind} {name}"), output)
        }
        RefAction::Create {
            name,
            target,
            message,
        } => {
            let output = named_output(name)?;
            // Bitbucket creates such a ref but answers HTTP 400 to any path that contains it.
            if name.contains(';') {
                return Err(CliError::InvalidInput(format!(
                    "a {kind} name must not contain ';', because Bitbucket cannot read or delete that {kind} through its API"
                )));
            }
            if !valid_ref_name(target) {
                return Err(CliError::InvalidInput(
                    "--target requires a commit hash or a Git ref name".into(),
                ));
            }
            let mut body = json!({"name":name,"target":{"hash":target}});
            if let Some(message) = message {
                body["message"] = json!(message);
            }
            let value = match client()?.request_object(
                Method::POST,
                &base,
                &[],
                Some(body),
                StatusCode::CREATED,
            ) {
                Ok(value) if is_ref(&value, kind) && value["name"] == *name => value,
                // request_object decodes the body only after confirming the status.
                Ok(_) | Err(CliError::Internal(_)) => {
                    return Err(CliError::Api {
                        status: 201,
                        body: format!("expected the created {kind}. Check the ref before retrying"),
                    });
                }
                Err(error) => return Err(error),
            };
            (value, format!("Created {kind} {name}"), output)
        }
        RefAction::Delete { name } => {
            let output = named_output(name)?;
            let client = client()?;
            let url = client.ref_url(&base, name)?;
            client.delete_without_redirects(url.as_str(), StatusCode::NO_CONTENT)?;
            return match output {
                WriteOutput::Json => render::print_json(
                    stdout,
                    &json!({
                        "workspace": workspace, "repo": repo, "type": kind,
                        "name": name, "action": "deleted", "ok": true
                    }),
                ),
                WriteOutput::Text => {
                    writeln!(stdout, "Deleted {kind} {name} in {workspace}/{repo}")
                        .map_err(CliError::from)
                }
            };
        }
    };
    if output == WriteOutput::Json {
        return render::print_json(stdout, &value);
    }
    writeln!(stdout, "{title}")?;
    if let Some(hash) = value["target"]["hash"].as_str() {
        writeln!(stdout, "Target: {hash}")?;
    }
    if let Some(message) = value["message"].as_str() {
        writeln!(stdout, "Message: {message}")?;
    }
    if let Some(url) = value["links"]["html"]["href"].as_str() {
        writeln!(stdout, "URL: {url}")?;
    }
    Ok(())
}
