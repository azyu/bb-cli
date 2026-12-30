use std::io::{Read, Write};

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::support::{
    account_id, bare_uuid, braced_uuid, parse_list_output, parse_write_output, profile_from_config,
    validate_workspace,
};
use super::{project, repo};
use crate::client::Client;
use crate::{CliError, KeyAction, KeyRequest, KeyTarget, ListOutput, WriteOutput, render};

mod input;
use input::{read_key, split_key, valid_comment};

fn deploy_id(id: &str) -> bool {
    !matches!(id, "" | "." | "..")
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.~".contains(&c))
}

fn invalid_key() -> CliError {
    CliError::Internal("expected a public key for the selected target".into())
}

impl KeyTarget {
    fn collection(&self) -> Result<(String, String), CliError> {
        fn workspace(value: &Option<String>) -> Result<&str, CliError> {
            let workspace = value.as_deref().ok_or_else(|| {
                CliError::InvalidInput("deploy keys require an explicit workspace".into())
            })?;
            validate_workspace(workspace)?;
            Ok(workspace)
        }
        match self {
            Self::User(user) => {
                if !(braced_uuid(user) || (account_id(user) && bare_uuid(user).is_none())) {
                    return Err(CliError::InvalidInput(
                        "use an Atlassian account ID or brace-wrapped account UUID for --user"
                            .into(),
                    ));
                }
                Ok((format!("/users/{user}/ssh-keys"), format!("user/{user}")))
            }
            Self::Repo {
                workspace: ws,
                repo,
            } => {
                let ws = workspace(ws)?;
                let repo = repo.as_deref().ok_or_else(|| {
                    CliError::InvalidInput(
                        "select a repository with -R WORKSPACE/REPO or both --workspace and --repo"
                            .into(),
                    )
                })?;
                if !braced_uuid(repo) {
                    repo::validate_slug("--repo", repo)?;
                }
                Ok((
                    format!("/repositories/{ws}/{repo}/deploy-keys"),
                    format!("repo/{ws}/{repo}"),
                ))
            }
            Self::Project { workspace: ws, key } => {
                let ws = workspace(ws)?;
                project::validate_key(key)?;
                Ok((
                    format!("/workspaces/{ws}/projects/{key}/deploy-keys"),
                    format!("project/{ws}/{key}"),
                ))
            }
        }
    }

    fn path_id(&self, id: &str) -> Result<String, CliError> {
        match self {
            Self::User(_) => bare_uuid(id)
                .map(|uuid| format!("{{{uuid}}}"))
                .ok_or_else(|| {
                    CliError::InvalidInput(
                        "expected a hyphenated SSH key UUID with optional braces".into(),
                    )
                }),
            _ if deploy_id(id) => Ok(id.to_owned()),
            _ => Err(CliError::InvalidInput(
                "expected a deploy key ID from list".into(),
            )),
        }
    }

    fn matches_owner(&self, value: &Value) -> bool {
        let kind = |expected: &str| value.get("type").is_none_or(|v| v == expected);
        match self {
            Self::User(user) => {
                kind("ssh_key")
                    && value.get("repository").is_none()
                    && value.get("project").is_none()
                    && value.get("owner").is_none_or(|owner| {
                        owner.is_object()
                            && if braced_uuid(user) {
                                owner.get("uuid").is_none_or(|uuid| {
                                    uuid.as_str()
                                        .is_some_and(|id| id.eq_ignore_ascii_case(user))
                                })
                            } else {
                                owner.get("account_id").is_none_or(|id| id == user)
                            }
                    })
            }
            Self::Repo {
                workspace: Some(ws),
                repo: Some(slug),
            } => {
                kind("deploy_key")
                    && value.get("project").is_none()
                    && value
                        .get("repository")
                        .is_none_or(|item| repo::matches_target(item, ws, slug))
            }
            Self::Project {
                workspace: Some(ws),
                key,
            } => {
                kind("project_deploy_key")
                    && value.get("repository").is_none()
                    && value
                        .get("project")
                        .is_none_or(|item| project::is_project(item, ws, Some(key), true))
            }
            _ => false,
        }
    }

    fn key(
        &self,
        mut value: Value,
        selected: Option<&str>,
        token: &str,
    ) -> Result<Value, CliError> {
        let account = matches!(self, Self::User(_));
        let id = if account {
            let actual = value["uuid"]
                .as_str()
                .and_then(bare_uuid)
                .ok_or_else(invalid_key)?;
            if selected
                .is_some_and(|id| !bare_uuid(id).is_some_and(|id| id.eq_ignore_ascii_case(actual)))
            {
                return Err(invalid_key());
            }
            "uuid"
        } else {
            let actual = match &value["id"] {
                Value::Number(n) if n.is_u64() => n.to_string(),
                Value::String(s) if deploy_id(s) => s.clone(),
                _ => return Err(invalid_key()),
            };
            if selected.is_some_and(|id| id != actual) {
                return Err(invalid_key());
            }
            "id"
        };
        if value.get("error").is_some() || !self.matches_owner(&value) {
            return Err(invalid_key());
        }
        // Never copy arbitrary API fields, signed links or account details into key output.
        let object = value.as_object_mut().ok_or_else(invalid_key)?;
        object.retain(|name, _| {
            name == id
                || matches!(
                    name.as_str(),
                    "type"
                        | "key"
                        | "label"
                        | "comment"
                        | "fingerprint"
                        | "created_on"
                        | "added_on"
                        | "last_used"
                        | "expires_on"
                )
        });
        for (name, raw) in object.iter() {
            if (name == "id" && raw.is_u64()) || (raw.is_null() && name != "key") {
                continue;
            }
            let text = raw.as_str().ok_or_else(invalid_key)?;
            if text.contains(token) || (name == "key" && split_key(text.trim()).is_none()) {
                return Err(invalid_key());
            }
        }
        Ok(value)
    }
}

// Bitbucket can return the comment on the key line, in its own field or in both.
// The comment is None if both are present and differ.
fn stored_key(value: &Value) -> Option<(&str, Option<&str>)> {
    let (material, inline) = split_key(value["key"].as_str()?.trim())?;
    let inline = inline.trim();
    let comment = value["comment"].as_str().unwrap_or(inline).trim();
    let known = inline.is_empty() || inline == comment;
    Some((material, known.then_some(comment)))
}

fn matches_write(saved: &Value, body: &Value) -> bool {
    let label = |value: &Value| {
        value["label"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    if body.get("label").is_some() && label(saved) != label(body) {
        return false;
    }
    let Some(line) = body["key"].as_str() else {
        return true;
    };
    split_key(line).zip(stored_key(saved)).is_some_and(
        |((original, requested), (material, comment))| {
            original
                .split_ascii_whitespace()
                .eq(material.split_ascii_whitespace())
                && comment == Some(requested.trim())
        },
    )
}

// Labels and comments come from Bitbucket and can contain terminal control characters.
fn printable(key: &Value, field: &str) -> Option<String> {
    let text = key[field].as_str().filter(|s| !s.is_empty())?;
    Some(text.replace(char::is_control, " "))
}

fn identifier(key: &Value) -> String {
    match key.get("uuid").unwrap_or(&key["id"]) {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

pub(super) fn handle_key(
    request: &KeyRequest,
    stdin: &mut impl Read,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let (collection, target) = request.target.collection()?;
    let selected = match &request.action {
        KeyAction::Get { id } | KeyAction::Update { id, .. } | KeyAction::Delete { id, .. } => {
            Some(id.as_str())
        }
        _ => None,
    };
    let path = if let Some(id) = selected {
        format!("{collection}/{}", request.target.path_id(id)?)
    } else {
        collection
    };
    let json_output = match request.action {
        KeyAction::List { .. } => parse_list_output(&request.output)? == ListOutput::Json,
        _ => parse_write_output(&request.output)? == WriteOutput::Json,
    };
    let label = match &request.action {
        KeyAction::Add { label, .. } => label.as_deref(),
        KeyAction::Update { label, .. } => Some(label.as_str()),
        _ => None,
    };
    if label.is_some_and(|s| s.trim().is_empty() || !valid_comment(s)) {
        return Err(CliError::InvalidInput(
            "use a nonblank single-line --label".into(),
        ));
    }
    if matches!(request.action, KeyAction::Update { .. })
        && !matches!(request.target, KeyTarget::User(_))
    {
        return Err(CliError::InvalidInput(
            "Bitbucket cannot change a deploy key".into(),
        ));
    }
    if let KeyAction::Delete { id, confirm } = &request.action
        && confirm != &format!("{target}/{id}")
    {
        return Err(CliError::InvalidInput(
            "--confirm must exactly match user/ACCOUNT/UUID, repo/WORKSPACE/REPO/ID or project/WORKSPACE/KEY/ID".into(),
        ));
    }
    let profile = profile_from_config(request.profile.as_deref())?;
    let token = profile.token.trim();
    if target.contains(token) || selected.is_some_and(|s| s.contains(token)) {
        return Err(CliError::InvalidInput(
            "key target contains the configured token".into(),
        ));
    }
    let client = Client::from_profile(&profile)?.without_redirects_or_error_details();
    let save = |method: Method, status: StatusCode, body: Value| {
        let unconfirmed = || CliError::Api {
            status: status.as_u16(),
            body: "unconfirmed key change. Check the key before retrying".into(),
        };
        let value = client
            .request_object(method, &path, &[], Some(body.clone()), status)
            .map_err(|error| match error {
                // Bitbucket has already accepted the write when only its body is unusable.
                CliError::Internal(_) => unconfirmed(),
                other => other,
            })?;
        let saved = request
            .target
            .key(value, selected, token)
            .map_err(|_| unconfirmed())?;
        if !matches_write(&saved, &body) {
            return Err(unconfirmed());
        }
        Ok(saved)
    };
    let (title, key) = match &request.action {
        KeyAction::List { all } => {
            let keys = client
                .list_values(&path, &[], *all, None)?
                .into_iter()
                .map(|v| request.target.key(v, None, token))
                .collect::<Result<Vec<_>, _>>()?;
            if json_output {
                return render::print_json(stdout, &keys);
            }
            let rows = keys
                .iter()
                .map(|key| {
                    let cell = |field| {
                        render::compact_text(&printable(key, field).unwrap_or_default(), 60)
                    };
                    vec![identifier(key), cell("label"), cell("comment")]
                })
                .collect::<Vec<_>>();
            let id = if matches!(request.target, KeyTarget::User(_)) {
                "UUID"
            } else {
                "ID"
            };
            return writeln!(
                stdout,
                "{}",
                render::render_table(&[id, "LABEL", "COMMENT"], &rows)
            )
            .map_err(CliError::from);
        }
        KeyAction::Get { .. } => {
            let value = client.request_object(Method::GET, &path, &[], None, StatusCode::OK)?;
            ("Public key", request.target.key(value, selected, token)?)
        }
        KeyAction::Add { input, .. } => {
            let mut body = json!({"key":read_key(input, stdin)?});
            if let Some(label) = label {
                body["label"] = json!(label);
            }
            let expected = if matches!(request.target, KeyTarget::User(_)) {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            };
            ("Added public key", save(Method::POST, expected, body)?)
        }
        KeyAction::Update { .. } => {
            let value = client.request_object(Method::GET, &path, &[], None, StatusCode::OK)?;
            let stored = request.target.key(value, selected, token)?;
            let (material, comment) = stored_key(&stored).ok_or_else(invalid_key)?;
            let comment = comment.ok_or_else(invalid_key)?;
            let mut body = json!({"label":label});
            // Bitbucket clears the comment unless PUT repeats it on the key line.
            // It ignores a separate `comment` field.
            if !comment.is_empty() {
                body["key"] = json!(format!("{material} {comment}"));
            }
            (
                "Updated public key",
                save(Method::PUT, StatusCode::OK, body)?,
            )
        }
        KeyAction::Delete { confirm, .. } => {
            client.delete_without_redirects(&path, StatusCode::NO_CONTENT)?;
            if json_output {
                return render::print_json(
                    stdout,
                    &json!({"target":confirm, "ok":true, "action":"deleted"}),
                );
            }
            return writeln!(stdout, "Deleted public key {confirm}").map_err(CliError::from);
        }
    };
    if json_output {
        return render::print_json(stdout, &key);
    }
    writeln!(stdout, "{title} {target}/{}", identifier(&key))?;
    for (field, name) in [
        ("label", "Label"),
        ("comment", "Comment"),
        ("fingerprint", "Fingerprint"),
        ("last_used", "Last used"),
        ("expires_on", "Expires"),
    ] {
        if let Some(value) = printable(&key, field) {
            writeln!(stdout, "{name}: {value}")?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deploy_keys_reject_an_update_before_the_profile_is_read() {
        let workspace = Some("acme".to_owned());
        for target in [
            KeyTarget::Repo {
                workspace: workspace.clone(),
                repo: Some("widgets".into()),
            },
            KeyTarget::Project {
                workspace,
                key: "APP".into(),
            },
        ] {
            let request = KeyRequest {
                target,
                action: KeyAction::Update {
                    id: "25".into(),
                    label: "CI".into(),
                },
                output: "text".into(),
                profile: Some("no-such-profile".into()),
            };
            let error = handle_key(&request, &mut std::io::empty(), &mut Vec::new()).unwrap_err();
            assert!(
                matches!(&error, CliError::InvalidInput(text) if text.contains("deploy key")),
                "{error:?}"
            );
        }
    }
}
