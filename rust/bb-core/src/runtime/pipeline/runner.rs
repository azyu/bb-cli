use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::Path;

use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::super::repo::validate_slug;
use super::super::support::{
    bare_uuid, parse_list_output, parse_write_output, profile_from_config, validate_workspace,
};
use crate::client::Client;
use crate::{CliError, ListOutput, RunnerAction, RunnerRequest, WriteOutput, render};

fn platform_label(label: &str) -> bool {
    matches!(
        label,
        "linux" | "linux.arm64" | "linux.shell" | "windows" | "macos"
    )
}

fn system_label(label: &str) -> bool {
    label == "self.hosted" || platform_label(label)
}

fn valid_labels(labels: &[String]) -> bool {
    labels.iter().filter(|s| !system_label(s)).count() <= 10
        && labels.iter().enumerate().all(|(i, label)| {
            label.bytes().any(|c| c.is_ascii_alphanumeric())
                && label
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'.')
                && !labels[..i].contains(label)
        })
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && !name.chars().any(char::is_control) && !name.contains("://")
}

// Names come from Bitbucket and can contain terminal control characters.
fn printable(name: &str) -> String {
    name.replace(char::is_control, " ")
}

fn validate_changes(name: Option<&str>, labels: &[String]) -> Result<(), CliError> {
    if name.is_none() && labels.is_empty() {
        return Err(CliError::InvalidInput("supply --name or --label".into()));
    }
    if name.is_some_and(|name| !valid_name(name)) {
        return Err(CliError::InvalidInput(
            "--name must be nonblank and contain no URLs or control characters".into(),
        ));
    }
    if name.is_some_and(|name| name.encode_utf16().count() > 50) {
        return Err(CliError::InvalidInput(
            "--name must have at most 50 characters. An emoji can count as two".into(),
        ));
    }
    if labels.iter().filter(|s| platform_label(s)).count() > 1 {
        return Err(CliError::InvalidInput(
            "a runner has one platform label: linux, linux.arm64, linux.shell, windows or macos"
                .into(),
        ));
    }
    if !valid_labels(labels) {
        return Err(CliError::InvalidInput(
            "use --label once per distinct label with lowercase letters, digits and dots (up to 10 custom labels)".into(),
        ));
    }
    Ok(())
}

#[derive(Deserialize, Serialize)]
struct Runner {
    uuid: String,
    name: String,
    labels: Vec<String>,
    state: State,
}

#[derive(Deserialize, Serialize)]
struct State {
    status: String,
}

// A visible field can echo the OAuth client of a different runner or page.
fn private_values<'a>(
    values: impl IntoIterator<Item = &'a Value>,
    token: &'a str,
) -> HashSet<&'a str> {
    fn collect<'a>(value: &'a Value, private: &mut HashSet<&'a str>) {
        match value {
            Value::String(text) if !text.is_empty() => {
                private.insert(text);
            }
            Value::Array(items) => items.iter().for_each(|item| collect(item, private)),
            Value::Object(fields) => fields.values().for_each(|field| collect(field, private)),
            _ => {}
        }
    }

    let mut private = HashSet::from([token]);
    for value in values {
        collect(&value["oauth_client"], &mut private);
    }
    private
}

/// Bitbucket shows the secret of a runner once. Reserve the file before the request, so that a
/// bad path cannot cost the secret. The file is removed on drop unless `save` succeeds.
struct CredentialsFile<'a> {
    file: File,
    path: &'a Path,
    saved: bool,
}

impl<'a> CredentialsFile<'a> {
    fn create(path: &'a Path) -> Result<Self, CliError> {
        if path == Path::new("-") {
            return Err(CliError::InvalidInput(
                "--credentials-file requires the path of a new file".into(),
            ));
        }
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        match options.open(path) {
            Ok(file) => Ok(Self {
                file,
                path,
                saved: false,
            }),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => Err(CliError::InvalidInput(
                "--credentials-file already exists. Choose a new path".into(),
            )),
            Err(error) => Err(CliError::Io(format!(
                "create --credentials-file: {}",
                error.kind()
            ))),
        }
    }

    /// Another process can move or replace the reserved file during the request.
    #[cfg(unix)]
    fn in_place(&self) -> bool {
        use std::os::unix::fs::MetadataExt;
        let id = |file: std::fs::Metadata| (file.dev(), file.ino());
        match (self.file.metadata(), std::fs::symlink_metadata(self.path)) {
            (Ok(open), Ok(named)) => id(open) == id(named),
            _ => false,
        }
    }

    // The standard library has no stable file identity on Windows.
    #[cfg(not(unix))]
    fn in_place(&self) -> bool {
        true
    }

    fn save(mut self, runner: &Value, token: &str) -> Result<(), CliError> {
        let private = private_values([runner], token);
        let label = runner["uuid"]
            .as_str()
            .filter(|uuid| !private.iter().any(|&text| uuid.contains(text)))
            .and_then(bare_uuid)
            .map(|uuid| format!("runner {uuid}"))
            .unwrap_or_else(|| "a runner".into());
        let failed = |reason: &str| CliError::Api {
            status: 200,
            body: format!(
                "Bitbucket created {label}, but {reason}. It cannot be installed. Delete it before you create another"
            ),
        };
        let client = &runner["oauth_client"];
        let missing = |key: &str| client[key].as_str().is_none_or(str::is_empty);
        if missing("secret") {
            return Err(failed("returned no credentials"));
        }
        let body = json!({"uuid":runner["uuid"], "oauth_client":client});
        let body = format!("{body:#}\n");
        let unsaved = |reason: &str| {
            failed(&format!(
                "the CLI could not save its credentials ({reason})"
            ))
        };
        let replaced = || unsaved("another process replaced the file");
        if !self.in_place() {
            return Err(replaced());
        }
        self.file
            .set_len(0)
            .and_then(|()| self.file.write_all(body.as_bytes()))
            .and_then(|()| self.file.sync_all())
            .map_err(|error| unsaved(&error.kind().to_string()))?;
        if !self.in_place() {
            return Err(replaced());
        }
        self.saved = true;
        // Later reads show the ID but never the secret.
        if missing("id") {
            return Err(CliError::Api {
                status: 200,
                body: format!(
                    "Bitbucket created {label}, but returned no OAuth client ID. The secret was saved in --credentials-file"
                ),
            });
        }
        Ok(())
    }
}

impl Drop for CredentialsFile<'_> {
    fn drop(&mut self) {
        if !self.saved && self.in_place() {
            let _ = std::fs::remove_file(self.path);
        }
    }
}

impl Runner {
    fn parse(
        value: &Value,
        selected: Option<&str>,
        private: &HashSet<&str>,
    ) -> Result<Self, CliError> {
        let invalid = || CliError::Internal("expected the selected runner and its settings".into());
        if !value.is_object()
            || value.get("error").is_some()
            || value
                .get("type")
                .is_some_and(|kind| kind != "pipeline_runner")
            || !value["state"].is_object()
        {
            return Err(invalid());
        }
        let runner = Self::deserialize(value).map_err(|_| invalid())?;
        let uuid = bare_uuid(&runner.uuid).ok_or_else(invalid)?;
        if selected.is_some_and(|id| !id.eq_ignore_ascii_case(uuid))
            || !valid_labels(&runner.labels)
            || !matches!(
                runner.state.status.as_str(),
                "UNREGISTERED" | "ONLINE" | "OFFLINE" | "DISABLED" | "ENABLED" | "UNHEALTHY"
            )
        {
            return Err(invalid());
        }
        if runner.echoes(private) {
            return Err(invalid());
        }
        Ok(runner)
    }

    fn echoes(&self, private: &HashSet<&str>) -> bool {
        private.iter().any(|&text| {
            !text.is_empty()
                && (self.uuid.contains(text)
                    || self.name.contains(text)
                    || self.state.status.contains(text)
                    || self.labels.iter().any(|label| label.contains(text)))
        })
    }
}

pub(super) fn handle(
    request: &RunnerRequest,
    stdout: &mut impl Write,
    stderr: &mut impl Write,
) -> Result<(), CliError> {
    let workspace = request.workspace.as_deref().ok_or_else(|| {
        CliError::InvalidInput(
            "select a repository with -R WORKSPACE/REPO or specify --workspace".into(),
        )
    })?;
    validate_workspace(workspace)?;
    let (target, collection) = if let Some(repo) = &request.repo {
        validate_slug("--repo", repo)?;
        (
            format!("{workspace}/{repo}"),
            format!("/repositories/{workspace}/{repo}/pipelines-config/runners"),
        )
    } else {
        (
            workspace.to_owned(),
            format!("/workspaces/{workspace}/pipelines-config/runners"),
        )
    };
    let selected = match &request.action {
        RunnerAction::Get { uuid }
        | RunnerAction::Update { uuid, .. }
        | RunnerAction::Delete { uuid, .. } => Some(bare_uuid(uuid).ok_or_else(|| {
            CliError::InvalidInput("expected a hyphenated runner UUID with optional braces".into())
        })?),
        _ => None,
    };
    let path = match selected {
        Some(uuid) => format!("{collection}/{{{uuid}}}"),
        None => collection,
    };
    let json_output = match request.action {
        RunnerAction::List { .. } => parse_list_output(&request.output)? == ListOutput::Json,
        _ => parse_write_output(&request.output)? == WriteOutput::Json,
    };
    match &request.action {
        RunnerAction::Create { name, labels, .. } => validate_changes(Some(name), labels)?,
        RunnerAction::Update { name, labels, .. } => validate_changes(name.as_deref(), labels)?,
        RunnerAction::Delete { uuid, confirm } if confirm != &format!("{target}/{uuid}") => {
            return Err(CliError::InvalidInput(
                "--confirm must exactly match WORKSPACE/UUID or WORKSPACE/REPO/UUID".into(),
            ));
        }
        _ => {}
    }

    let profile = profile_from_config(request.profile.as_deref())?;
    let token = profile.token.trim();
    let client = Client::from_profile(&profile)?.without_redirects_or_error_details();
    let parse = |value: &Value| Runner::parse(value, selected, &private_values([value], token));
    let read = || client.request_object(Method::GET, &path, &[], None, StatusCode::OK);
    let unconfirmed = || CliError::Api {
        status: 200,
        body: "unexpected runner response. Check the runner before retrying".into(),
    };
    let send = |name: &str, labels: &[String]| {
        let method = if selected.is_some() {
            Method::PUT
        } else {
            Method::POST
        };
        let body = json!({"name":name, "labels":labels});
        client
            .request_object(method, &path, &[], Some(body), StatusCode::OK)
            .map_err(|error| match error {
                // Bitbucket has already accepted the write when only its body is unusable.
                CliError::Internal(_) => unconfirmed(),
                other => other,
            })
    };
    let confirm = |value: &Value, name: &str, labels: &[String], prior: &HashSet<&str>| {
        let checked = |value: &Value| parse(value).ok().filter(|runner| !runner.echoes(prior));
        let matches = |runner: &Runner| {
            name == runner.name
                && labels.iter().all(|s| runner.labels.contains(s))
                && runner
                    .labels
                    .iter()
                    .all(|s| labels.contains(s) || (selected.is_none() && system_label(s)))
        };
        let runner = checked(value).ok_or_else(unconfirmed)?;
        if matches(&runner) {
            return Ok(runner);
        }
        if selected.is_none() {
            return Err(unconfirmed());
        }
        // Bitbucket can answer a successful PUT with the runner as it was before the update.
        let answered = private_values([value], token);
        read()
            .ok()
            .and_then(|value| checked(&value))
            .filter(|runner| matches(runner) && !runner.echoes(&answered))
            .ok_or_else(|| CliError::Api {
                status: 200,
                body: "Bitbucket accepted the update, but another read did not show it. Check the runner before retrying".into(),
            })
    };
    let (title, runner) = match &request.action {
        RunnerAction::List { all } => {
            let values = client.list_values(&path, &[], *all, None)?;
            let private = private_values(&values, token);
            let runners = values
                .iter()
                .map(|value| Runner::parse(value, None, &private))
                .collect::<Result<Vec<_>, _>>()?;
            if json_output {
                return render::print_json(stdout, &runners);
            }
            let rows = runners
                .into_iter()
                .map(|r| {
                    let name = printable(&r.name);
                    vec![r.uuid, name, r.state.status, r.labels.join(", ")]
                })
                .collect::<Vec<_>>();
            let table = render::render_table(&["UUID", "NAME", "STATUS", "LABELS"], &rows);
            return writeln!(stdout, "{table}").map_err(CliError::from);
        }
        RunnerAction::Get { .. } => ("Runner", parse(&read()?)?),
        RunnerAction::Create {
            name,
            labels,
            credentials_file,
        } => {
            let file = credentials_file
                .as_deref()
                .map(CredentialsFile::create)
                .transpose()?;
            // After HTTP 200 the runner can exist, and no later response contains its secret.
            let explain = |error: CliError, saved: bool| match error {
                CliError::Api {
                    status: 200,
                    mut body,
                } => {
                    body.push_str(if saved {
                        ". The credentials were saved in --credentials-file"
                    } else {
                        ". A runner from this request cannot be installed, because the CLI did not keep its one-time credentials. Delete it and create another one with --credentials-file PATH"
                    });
                    CliError::Api { status: 200, body }
                }
                other => other,
            };
            let value = send(name, labels).map_err(|error| explain(error, false))?;
            let saved = file
                .map(|file| file.save(&value, token))
                .transpose()?
                .is_some();
            let runner = confirm(&value, name, labels, &HashSet::new())
                .map_err(|error| explain(error, saved))?;
            ("Created runner", runner)
        }
        RunnerAction::Update { name, labels, .. } => {
            let lookup = read()?;
            let private = private_values([&lookup], token);
            let mut current = Runner::parse(&lookup, selected, &private)?;
            if let Some(name) = name {
                current.name.clone_from(name);
            }
            if !labels.is_empty() {
                let new_platform = labels.iter().any(|s| platform_label(s));
                current.labels.retain(|s| {
                    system_label(s) && !labels.contains(s) && !(new_platform && platform_label(s))
                });
                current.labels.extend_from_slice(labels);
            }
            if current.echoes(&private) {
                return Err(CliError::InvalidInput(
                    "runner settings must not contain private runner data".into(),
                ));
            }
            let value = send(&current.name, &current.labels)?;
            (
                "Updated runner",
                confirm(&value, &current.name, &current.labels, &private)?,
            )
        }
        RunnerAction::Delete { confirm, .. } => {
            client.delete_without_redirects(&path, StatusCode::NO_CONTENT)?;
            if json_output {
                return render::print_json(
                    stdout,
                    &json!({"target":confirm, "action":"deleted", "ok":true}),
                );
            }
            return writeln!(stdout, "Deleted runner {confirm}").map_err(CliError::from);
        }
    };
    let credentials_file = match &request.action {
        RunnerAction::Create {
            credentials_file, ..
        } => Some(credentials_file.as_deref()),
        _ => None,
    };
    if credentials_file == Some(None) {
        // A closed stderr must not hide the runner that now exists.
        let _ = writeln!(
            stderr,
            "This runner cannot be installed, because the CLI discarded its one-time credentials. Delete it and use --credentials-file PATH to create one that can be installed."
        );
    }
    if json_output {
        return render::print_json(stdout, &runner);
    }
    writeln!(stdout, "{title} {}", runner.uuid)?;
    writeln!(stdout, "Name: {}", printable(&runner.name))?;
    writeln!(stdout, "Status: {}", runner.state.status)?;
    writeln!(stdout, "Labels: {}", runner.labels.join(", "))?;
    if let Some(Some(file)) = credentials_file {
        writeln!(stdout, "Credentials: {}", file.display())?;
    }
    Ok(())
}
