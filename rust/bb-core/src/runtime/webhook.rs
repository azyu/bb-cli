use std::io::Write;

use percent_encoding::percent_decode_str;
use reqwest::{Method, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::repo::validate_slug;
use super::support::{
    bare_uuid, parse_list_output, parse_write_output, profile_from_config, validate_workspace,
};
use crate::client::Client;
use crate::{CliError, ListOutput, WebhookAction, WebhookRequest, WriteOutput, render};

// The Cloud webhook_subscription schema defines these event keys for both collections.
const EVENTS: &[&str] = &[
    "issue:comment_created",
    "issue:created",
    "issue:updated",
    "pipeline:span_created",
    "project:updated",
    "pullrequest:approved",
    "pullrequest:changes_request_created",
    "pullrequest:changes_request_removed",
    "pullrequest:comment_created",
    "pullrequest:comment_deleted",
    "pullrequest:comment_reopened",
    "pullrequest:comment_resolved",
    "pullrequest:comment_updated",
    "pullrequest:created",
    "pullrequest:fulfilled",
    "pullrequest:push",
    "pullrequest:rejected",
    "pullrequest:unapproved",
    "pullrequest:updated",
    "repo:commit_comment_created",
    "repo:commit_status_created",
    "repo:commit_status_updated",
    "repo:created",
    "repo:deleted",
    "repo:fork",
    "repo:imported",
    "repo:push",
    "repo:transfer",
    "repo:updated",
];

fn valid_events(events: &[String]) -> bool {
    !events.is_empty()
        && events
            .iter()
            .enumerate()
            .all(|(i, event)| EVENTS.contains(&event.as_str()) && !events[..i].contains(event))
}

/// Bitbucket can add event keys, so a response is not limited to `EVENTS`.
fn is_event_key(event: &str) -> bool {
    event.split_once(':').is_some_and(|(subject, action)| {
        [subject, action].iter().all(|part| {
            !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        })
    })
}

fn callback_url(raw: &str, existing: bool) -> Option<Url> {
    let (scheme, authority) = raw.split_once("://")?;
    let url = Url::parse(raw).ok()?;
    (!authority.starts_with('/')
        && !raw.contains('\\')
        && !raw.chars().any(|c| c.is_whitespace() || c.is_control())
        && scheme.eq_ignore_ascii_case(url.scheme())
        && matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.port() != Some(0)
        && url.fragment().is_none()
        && (existing || (url.username().is_empty() && url.password().is_none())))
    .then_some(url)
}

fn echoes_callback(label: &str, raw: &str) -> bool {
    let Some(url) = callback_url(raw, true) else {
        return true;
    };
    let component = |raw: &str| {
        let Ok(decoded) = percent_decode_str(raw).decode_utf8() else {
            return true;
        };
        !decoded.trim().is_empty() && (label.contains(raw) || label.contains(decoded.as_ref()))
    };
    // Only form decoding treats '+' as a space. Keep the literal value as well.
    let fields = url
        .query()
        .unwrap_or_default()
        .split('&')
        .filter(|s| !s.is_empty());
    component(url.username())
        || url.password().is_some_and(component)
        || url
            .host_str()
            .is_some_and(|host| label.to_ascii_lowercase().contains(host))
        || url
            .path_segments()
            .is_some_and(|mut path| path.any(component))
        || fields.zip(url.query_pairs()).any(|(field, (key, value))| {
            let (raw, form) = match field.split_once('=') {
                Some((_, raw)) => (raw, value),
                None => (field, key),
            };
            !form.trim().is_empty() && (component(raw) || label.contains(form.as_ref()))
        })
}

#[derive(Deserialize, Serialize)]
struct Hook {
    uuid: String,
    active: bool,
    description: Option<String>,
    events: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subject_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    secret_set: Option<bool>,
    #[serde(skip_serializing)]
    url: Option<String>,
    #[serde(skip_serializing)]
    secret: Option<String>,
    // `Value` accepts any type, so an unexpected one cannot hide the hook.
    #[serde(default, skip_serializing)]
    skip_cert_verification: Value,
    #[serde(default, skip_serializing)]
    history_enabled: Value,
}

impl Hook {
    /// Settings without a flag. Bitbucket can reset one that PUT omits.
    fn kept_settings(&self) -> impl Iterator<Item = (&'static str, &Value)> {
        [
            ("skip_cert_verification", &self.skip_cert_verification),
            ("history_enabled", &self.history_enabled),
        ]
        .into_iter()
        .filter(|(_, value)| value.is_boolean())
    }

    fn parse(value: Value, subject: &str, id: Option<&str>) -> Result<Self, CliError> {
        let invalid =
            || CliError::Internal("expected the selected webhook and its settings".into());
        if !value.is_object() || value.get("error").is_some() {
            return Err(invalid());
        }
        let hook: Self = serde_json::from_value(value).map_err(|_| invalid())?;
        let uuid = bare_uuid(&hook.uuid).ok_or_else(invalid)?;
        if id.is_some_and(|id| !id.eq_ignore_ascii_case(uuid))
            || hook
                .subject_type
                .as_deref()
                .is_some_and(|kind| kind != subject)
            || hook.events.is_empty()
            || !hook.events.iter().all(|event| is_event_key(event))
        {
            return Err(invalid());
        }
        Ok(hook)
    }

    fn redact(&mut self, token: &str, previous: Option<&Hook>) {
        let sensitive = |label: &str| {
            let echoed = |value: &str| !value.trim().is_empty() && label.contains(value);
            let exposes = |hook: &Hook| {
                hook.secret.as_deref().is_some_and(echoed)
                    || hook
                        .url
                        .as_deref()
                        .is_some_and(|url| echoes_callback(label, url))
            };
            label.contains("://")
                || label.chars().any(char::is_control)
                || echoed(token)
                || exposes(self)
                || previous.is_some_and(exposes)
        };
        if self.description.as_deref().is_some_and(|label| {
            sensitive(label)
                || (label.contains('%')
                    && sensitive(&percent_decode_str(label).decode_utf8_lossy()))
        }) {
            self.description = Some("[redacted]".into());
        }
    }
}

pub(super) fn handle_webhook(
    request: &WebhookRequest,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let workspace = request.workspace.as_deref().ok_or_else(|| {
        CliError::InvalidInput(
            "select a repository with -R WORKSPACE/REPO or specify --workspace".into(),
        )
    })?;
    validate_workspace(workspace)?;
    let (subject, target, collection) = if let Some(repo) = request.repo.as_deref() {
        validate_slug("--repo", repo)?;
        (
            "repository",
            format!("{workspace}/{repo}"),
            format!("/repositories/{workspace}/{repo}/hooks"),
        )
    } else {
        (
            "workspace",
            workspace.to_owned(),
            format!("/workspaces/{workspace}/hooks"),
        )
    };
    let selected = match &request.action {
        WebhookAction::Get { uuid }
        | WebhookAction::Update { uuid, .. }
        | WebhookAction::Delete { uuid, .. } => Some(bare_uuid(uuid).ok_or_else(|| {
            CliError::InvalidInput("expected a hyphenated webhook UUID with optional braces".into())
        })?),
        _ => None,
    };
    let path = selected.map_or(collection.clone(), |id| format!("{collection}/{{{id}}}"));
    let profile = profile_from_config(request.profile.as_deref())?;
    let client = Client::from_profile(&profile)?.without_redirects_or_error_details();
    if let WebhookAction::List { all } = &request.action {
        let output = parse_list_output(&request.output)?;
        let mut hooks = client
            .list_values(&collection, &[], *all, None)?
            .into_iter()
            .map(|v| Hook::parse(v, subject, None))
            .collect::<Result<Vec<_>, _>>()?;
        for hook in &mut hooks {
            hook.redact(profile.token.trim(), None);
        }
        return match output {
            ListOutput::Json => render::print_json(stdout, &hooks),
            ListOutput::Table => {
                let rows = hooks
                    .iter()
                    .map(|hook| {
                        vec![
                            hook.uuid.clone(),
                            hook.active.to_string(),
                            hook.events.join(", "),
                            render::compact_text(
                                hook.description.as_deref().unwrap_or_default(),
                                80,
                            ),
                        ]
                    })
                    .collect::<Vec<_>>();
                writeln!(
                    stdout,
                    "{}",
                    render::render_table(&["UUID", "ACTIVE", "EVENTS", "DESCRIPTION"], &rows)
                )?;
                Ok(())
            }
        };
    }
    let output = parse_write_output(&request.output)?;
    if let WebhookAction::Delete { uuid, confirm } = &request.action {
        if confirm != &format!("{target}/{uuid}") {
            return Err(CliError::InvalidInput(
                "--confirm must exactly match WORKSPACE/UUID or WORKSPACE/REPO/UUID".into(),
            ));
        }
        client.delete_without_redirects(&path, StatusCode::NO_CONTENT)?;
        return match output {
            WriteOutput::Json => {
                let mut result =
                    json!({"workspace":workspace,"uuid":uuid,"action":"deleted","ok":true});
                if let Some(repo) = &request.repo {
                    result["repo"] = json!(repo);
                }
                render::print_json(stdout, &result)
            }
            WriteOutput::Text => {
                writeln!(stdout, "Deleted webhook {target}/{uuid}").map_err(CliError::from)
            }
        };
    }
    let read = || {
        let value = client.request_object(Method::GET, &path, &[], None, StatusCode::OK)?;
        Hook::parse(value, subject, selected)
    };
    let (title, mut hook, previous) = match &request.action {
        WebhookAction::Get { .. } => ("Webhook", read()?, None),
        WebhookAction::Create { .. } | WebhookAction::Update { .. } => {
            let (body, previous) = settings(&request.action, read)?;
            let (method, status, title) = if selected.is_some() {
                (Method::PUT, StatusCode::OK, "Updated webhook")
            } else {
                (Method::POST, StatusCode::CREATED, "Created webhook")
            };
            let unconfirmed = || CliError::Api {
                status: status.as_u16(),
                body: "unexpected webhook response. Check the webhook before retrying".into(),
            };
            let value = client
                .request_object(method, &path, &[], Some(body.clone()), status)
                .map_err(|error| match error {
                    // Bitbucket has already accepted the write when only its body is unusable.
                    CliError::Internal(_) => unconfirmed(),
                    other => other,
                })?;
            let mut hook = Hook::parse(value, subject, selected).map_err(|_| unconfirmed())?;
            // Bitbucket can trim the description or return null for an empty one.
            let trimmed = |text: Option<&str>| text.unwrap_or_default().trim().to_owned();
            if body
                .get("description")
                .is_some_and(|sent| trimmed(sent.as_str()) != trimmed(hook.description.as_deref()))
                || body["active"] != hook.active
                || previous
                    .as_ref()
                    .and_then(|old| old.secret_set)
                    .zip(hook.secret_set)
                    .is_some_and(|(before, after)| before != after)
                || hook.url.as_ref().is_some_and(|url| body["url"] != *url)
                || hook
                    .kept_settings()
                    .any(|(key, saved)| body.get(key).is_some_and(|sent| sent != saved))
                || !body["events"].as_array().is_some_and(|sent| {
                    sent.len() == hook.events.len()
                        && sent.iter().all(|v| hook.events.iter().any(|e| v == e))
                })
            {
                return Err(unconfirmed());
            }
            if hook.url.is_none() {
                hook.url = body["url"].as_str().map(str::to_owned);
            }
            (title, hook, previous)
        }
        _ => unreachable!(),
    };
    hook.redact(profile.token.trim(), previous.as_ref());
    match output {
        WriteOutput::Json => render::print_json(stdout, &hook),
        WriteOutput::Text => {
            writeln!(stdout, "{title} {target}/{}", hook.uuid)?;
            writeln!(
                stdout,
                "Description: {}",
                hook.description.as_deref().unwrap_or_default()
            )?;
            writeln!(stdout, "Active: {}", hook.active)?;
            writeln!(stdout, "Events: {}", hook.events.join(", "))?;
            Ok(())
        }
    }
}

fn settings(
    action: &WebhookAction,
    read: impl FnOnce() -> Result<Hook, CliError>,
) -> Result<(Value, Option<Hook>), CliError> {
    let (url, description, active, events) = match action {
        WebhookAction::Create {
            url,
            description,
            active,
            events,
        } => (Some(url), Some(description), Some(*active), events),
        WebhookAction::Update {
            url,
            description,
            active,
            events,
            ..
        } => (url.as_ref(), description.as_ref(), *active, events),
        _ => unreachable!(),
    };
    if url.is_some_and(|s| callback_url(s, false).is_none()) {
        return Err(CliError::InvalidInput(
            "--url requires an absolute HTTP(S) URL without credentials or a fragment".into(),
        ));
    }
    if description.is_some_and(|s| s.trim().is_empty() || s.chars().any(char::is_control)) {
        return Err(CliError::InvalidInput(
            "--description must be nonblank and free of control characters".into(),
        ));
    }
    if (!events.is_empty() || matches!(action, WebhookAction::Create { .. }))
        && !valid_events(events)
    {
        return Err(CliError::InvalidInput(
            "pass each --event once, with an event key that this CLI version supports, such as repo:push"
                .into(),
        ));
    }
    if url.is_none() && description.is_none() && active.is_none() && events.is_empty() {
        return Err(CliError::InvalidInput(
            "supply --url, --description, --active or --event".into(),
        ));
    }
    if matches!(action, WebhookAction::Create { .. }) {
        return Ok((
            json!({"url":url,"description":description,"active":active,"events":events}),
            None,
        ));
    }
    // Cloud clears the signing key on null or "". Never copy it.
    let current = read()?;
    let url = url
        .or(current.url.as_ref())
        .filter(|s| callback_url(s, true).is_some())
        .ok_or_else(|| CliError::Internal("could not preserve the webhook callback URL".into()))?;
    let mut body = json!({
        "url": url,
        "active": active.unwrap_or(current.active),
        "events": if events.is_empty() { &current.events } else { events },
    });
    if let Some(description) = description.or(current.description.as_ref()) {
        body["description"] = json!(description);
    }
    for (key, value) in current.kept_settings() {
        body[key] = value.clone();
    }
    Ok((body, Some(current)))
}
