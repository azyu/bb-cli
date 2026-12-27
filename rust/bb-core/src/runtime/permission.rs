use std::io::Write;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::support::{
    braced_uuid, parse_list_output, parse_write_output, profile_from_config, validate_workspace,
};
use super::{project, repo};
use crate::client::Client;
use crate::{
    CliError, ListOutput, PermissionAction, PermissionRequest, PermissionScope, PrincipalKind,
    WriteOutput, render,
};

fn account_id(value: &str) -> bool {
    (1..=128).contains(&value.len())
        && value.bytes().any(|b| b.is_ascii_alphanumeric())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b':'))
}

fn slug(value: &str) -> bool {
    !matches!(value, "" | "." | "..")
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

impl PermissionScope {
    fn grantable(&self, permission: &str) -> bool {
        matches!(permission, "read" | "write" | "admin")
            || (matches!(self, Self::Project(_)) && permission == "create-repo")
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Repo(_) => "repository",
            Self::Project(_) => "project",
        }
    }
}

impl PrincipalKind {
    fn name(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Group => "group",
        }
    }

    fn validate(self, id: &str) -> Result<(), CliError> {
        match self {
            Self::User if account_id(id) || braced_uuid(id) => Ok(()),
            Self::Group if slug(id) => Ok(()),
            Self::User => Err(CliError::InvalidInput(
                "use an Atlassian account ID or brace-wrapped user UUID for --user".into(),
            )),
            Self::Group => Err(CliError::InvalidInput(
                "use a group slug without a workspace prefix for --group".into(),
            )),
        }
    }
}

impl PermissionRequest {
    /// Bitbucket also resolves legacy usernames in the user path, and an account ID without a
    /// colon can look like one.
    fn ambiguous_user(&self, id: &str) -> bool {
        self.kind == PrincipalKind::User && !id.contains(':') && !braced_uuid(id)
    }

    fn unverified_user(&self, status: u16) -> CliError {
        let mut body =
            "could not verify the account ID. Use the brace-wrapped user UUID for --user"
                .to_string();
        let name = self.scope.name();
        match status {
            403 => body.push_str(&format!(
                ". Check {name} administrator access and read:{name}:bitbucket"
            )),
            404 => body.push_str(&format!(". Check that the {name} exists")),
            _ => {}
        }
        CliError::Api { status, body }
    }

    fn matches_resource(&self, value: &Value) -> bool {
        let Some(workspace) = self.workspace.as_deref() else {
            return false;
        };
        match &self.scope {
            PermissionScope::Project(key) => {
                value.get("repository").is_none()
                    && value.get("project").is_none_or(|item| {
                        project::is_project(item, workspace, Some(key), true)
                            && item.get("workspace").is_none_or(Value::is_object)
                    })
            }
            PermissionScope::Repo(Some(slug)) => {
                value.get("project").is_none()
                    && value.get("repository").is_none_or(|item| {
                        let field = |id: &str| if braced_uuid(id) { "uuid" } else { "slug" };
                        let matches_id = |record: &Value, id: &str| {
                            record.get(field(id)).is_none_or(|s| {
                                s.as_str().is_some_and(|s| s.eq_ignore_ascii_case(id))
                            })
                        };
                        repo::is_repository(item, None, true)
                            && matches_id(item, slug)
                            && matches_id(&item["workspace"], workspace)
                            && item["full_name"].as_str().is_none_or(|name| {
                                name.split_once('/').is_some_and(|(ws, repo)| {
                                    (braced_uuid(workspace) || ws.eq_ignore_ascii_case(workspace))
                                        && (braced_uuid(slug) || repo.eq_ignore_ascii_case(slug))
                                })
                            })
                    })
            }
            PermissionScope::Repo(None) => false,
        }
    }

    fn grant(&self, value: &Value, token: &str) -> Result<Value, CliError> {
        let invalid = || match &self.action {
            PermissionAction::Set { .. } => unconfirmed_grant(),
            PermissionAction::Get { id } if self.ambiguous_user(id) => self.unverified_user(200),
            _ => CliError::Internal("expected a direct permission for the selected target".into()),
        };
        let grant = self.parse_grant(value, token).ok_or_else(invalid)?;
        if let PermissionAction::Set { permission, .. } = &self.action
            && grant["permission"] != permission.as_str()
        {
            return Err(invalid());
        }
        Ok(grant)
    }

    fn parse_grant(&self, value: &Value, token: &str) -> Option<Value> {
        let kind = self.kind.name();
        let expected_type = format!("{}_{kind}_permission", self.scope.name());
        let level = value["permission"].as_str()?;
        if value.get("error").is_some()
            || !self.matches_resource(value)
            || value.get("type").is_some_and(|t| t != &expected_type)
            || (level != "none" && !self.scope.grantable(level))
            || value
                .get(if kind == "user" { "group" } else { "user" })
                .is_some()
        {
            return None;
        }
        // Profiles and links can include personal data or signed URLs.
        let mut grant = json!({"permission":level});
        if let Some(t) = value.get("type") {
            grant["type"] = t.clone();
        }
        if level == "none"
            && matches!(self.action, PermissionAction::Get { .. })
            && value.get(kind).is_none()
        {
            return Some(grant);
        }
        let principal = value.get(kind)?;
        if self.kind == PrincipalKind::User
            && (principal.get("error").is_some()
                || principal
                    .get("type")
                    .is_some_and(|ty| ty != "user" && ty != "account"))
        {
            return None;
        }
        if let PermissionAction::Get { id }
        | PermissionAction::Set { id, .. }
        | PermissionAction::Remove { id, .. } = &self.action
        {
            let matches = match self.kind {
                PrincipalKind::User if braced_uuid(id) => {
                    principal["uuid"].as_str()?.eq_ignore_ascii_case(id)
                }
                PrincipalKind::User => principal["account_id"] == id.as_str(),
                PrincipalKind::Group => principal["slug"].as_str()?.eq_ignore_ascii_case(id),
            };
            if !matches {
                return None;
            }
        }
        let fields: &[&str] = match self.kind {
            PrincipalKind::User => &["account_id", "uuid"],
            PrincipalKind::Group => &["slug"],
        };
        let mut identity = serde_json::Map::new();
        for &field in fields {
            if let Some(raw) = principal.get(field) {
                let valid = match field {
                    "account_id" => account_id,
                    "uuid" => braced_uuid,
                    _ => slug,
                };
                raw.as_str().filter(|id| valid(id) && !id.contains(token))?;
                identity.insert(field.into(), raw.clone());
            }
        }
        if identity.is_empty() {
            return None;
        }
        grant[kind] = Value::Object(identity);
        Some(grant)
    }
}

fn unconfirmed_grant() -> CliError {
    CliError::Api {
        status: 200,
        body: "unconfirmed direct permission. Check the grant before retrying".into(),
    }
}

pub(super) fn handle_permission(
    request: &PermissionRequest,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let workspace = request.workspace.as_deref().ok_or_else(|| {
        CliError::InvalidInput("permission commands require an explicit workspace".into())
    })?;
    validate_workspace(workspace)?;
    let (scope, resource, field, base) = match &request.scope {
        PermissionScope::Repo(repo) => {
            let repo = repo.as_deref().ok_or_else(|| {
                CliError::InvalidInput(
                    "select a repository with -R WORKSPACE/REPO or both --workspace and --repo"
                        .into(),
                )
            })?;
            if !braced_uuid(repo) {
                repo::validate_slug("--repo", repo)?;
            }
            (
                "repo",
                repo,
                "repo",
                format!("/repositories/{workspace}/{repo}"),
            )
        }
        PermissionScope::Project(key) => {
            project::validate_key(key)?;
            (
                "project",
                key.as_str(),
                "key",
                format!("/workspaces/{workspace}/projects/{key}"),
            )
        }
    };
    let kind = request.kind.name();
    let collection = format!("{base}/permissions-config/{kind}s");
    let check_access = |mut error: CliError| {
        if let CliError::Api { status: 403, body } = &mut error {
            let name = request.scope.name();
            let scopes = match request.action {
                PermissionAction::Set { .. } => {
                    format!("admin:{name}:bitbucket and write:permission:bitbucket")
                }
                PermissionAction::Remove { .. } => {
                    format!("admin:{name}:bitbucket and delete:permission:bitbucket")
                }
                _ => format!("read:{name}:bitbucket"),
            };
            body.push_str(&format!(
                ". Check {name} administrator access and API token scopes ({scopes})"
            ));
        }
        error
    };
    let id = match &request.action {
        PermissionAction::List { all } => {
            let output = parse_list_output(&request.output)?;
            let profile = profile_from_config(request.profile.as_deref())?;
            let values = Client::from_profile(&profile)?
                .list_values(&collection, &[], *all, None)
                .map_err(check_access)?;
            let grants = values
                .iter()
                .map(|value| request.grant(value, profile.token.trim()))
                .collect::<Result<Vec<_>, _>>()?;
            return match output {
                ListOutput::Json => render::print_json(stdout, &grants),
                ListOutput::Table => {
                    writeln!(stdout, "{}", render::permission_table(kind, &grants))
                        .map_err(CliError::from)
                }
            };
        }
        PermissionAction::Get { id }
        | PermissionAction::Set { id, .. }
        | PermissionAction::Remove { id, .. } => id,
    };
    let output = parse_write_output(&request.output)?;
    request.kind.validate(id)?;
    let target = format!("{scope}/{workspace}/{resource}/{kind}/{id}");
    let path = format!("{collection}/{id}");
    let (method, body) = match &request.action {
        PermissionAction::Set { permission, .. } => {
            if !request.scope.grantable(permission) {
                return Err(CliError::InvalidInput(
                    "use --permission read, write or admin, or create-repo on a project".into(),
                ));
            }
            (Method::PUT, Some(json!({"permission":permission})))
        }
        PermissionAction::Remove { confirm, .. } => {
            if confirm != &target {
                return Err(CliError::InvalidInput(
                    "--confirm must exactly match SCOPE/WORKSPACE/RESOURCE/KIND/ID".into(),
                ));
            }
            (Method::DELETE, None)
        }
        _ => (Method::GET, None),
    };
    let profile = profile_from_config(request.profile.as_deref())?;
    if [workspace, resource, id]
        .iter()
        .any(|s| s.contains(profile.token.trim()))
    {
        return Err(CliError::InvalidInput(
            "permission target contains the configured token".into(),
        ));
    }
    let client = Client::from_profile(&profile)?;
    if method != Method::GET && request.ambiguous_user(id) {
        let current = client.get_for_update(&path).map_err(|error| match error {
            // A UUID would not solve a network, sign-in, rate limit or server problem.
            CliError::Api {
                status: 0 | 401 | 429 | 500..,
                ..
            } => error,
            CliError::Api { status, .. } => request.unverified_user(status),
            CliError::Internal(_) => request.unverified_user(200),
            other => other,
        })?;
        request
            .parse_grant(&current, profile.token.trim())
            .ok_or_else(|| request.unverified_user(200))?;
    }
    if method == Method::DELETE {
        client
            .delete_without_redirects(&path, StatusCode::NO_CONTENT)
            .map_err(check_access)?;
        return match output {
            WriteOutput::Json => render::print_json(
                stdout,
                &json!({"workspace":workspace,field:resource,kind:id,"ok":true,"action":"removed"}),
            ),
            WriteOutput::Text => writeln!(
                stdout,
                "Removed direct permission for {target}. Inherited access may remain."
            )
            .map_err(CliError::from),
        };
    }
    let value = client
        .request_object(method, &path, &[], body, StatusCode::OK)
        .map_err(|error| match (&request.action, error) {
            // Bitbucket has already accepted the PUT when only its body is unusable.
            (PermissionAction::Set { .. }, CliError::Internal(_)) => unconfirmed_grant(),
            (_, error) => check_access(error),
        })?;
    let grant = request.grant(&value, profile.token.trim())?;
    match output {
        WriteOutput::Json => render::print_json(stdout, &grant),
        WriteOutput::Text => writeln!(
            stdout,
            "Direct permission for {target}: {}",
            grant["permission"].as_str().unwrap()
        )
        .map_err(CliError::from),
    }
}
