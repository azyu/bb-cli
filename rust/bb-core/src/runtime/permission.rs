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

fn username(value: &str) -> bool {
    value.len() <= 128 && slug(value)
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

    fn validate(self, id: &str, scope: &PermissionScope) -> Result<(), CliError> {
        match self {
            Self::User
                if account_id(id)
                    || braced_uuid(id)
                    || (matches!(scope, PermissionScope::Project(_)) && username(id)) =>
            {
                Ok(())
            }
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
    fn matches_resource(&self, value: &Value) -> bool {
        let Some(workspace) = self.workspace.as_deref() else {
            return false;
        };
        match &self.scope {
            PermissionScope::Project(key) => {
                value.get("repository").is_none()
                    && value
                        .get("project")
                        .is_none_or(|item| project::is_project(item, workspace, Some(key), true))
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
        let invalid = || match self.action {
            PermissionAction::Set { .. } => CliError::Api {
                status: 200,
                body: "unconfirmed direct permission. Check the grant before retrying".into(),
            },
            _ => CliError::Internal("expected a direct permission for the selected target".into()),
        };
        let kind = self.kind.name();
        let expected_type = format!("{}_{kind}_permission", self.scope.name());
        let level = value["permission"].as_str().ok_or_else(invalid)?;
        if value.get("error").is_some()
            || !self.matches_resource(value)
            || value.get("type").is_some_and(|t| t != &expected_type)
            || (level != "none" && !self.scope.grantable(level))
            || value
                .get(if kind == "user" { "group" } else { "user" })
                .is_some()
        {
            return Err(invalid());
        }
        let selected = match &self.action {
            PermissionAction::Set { id, permission } => {
                if level != permission {
                    return Err(invalid());
                }
                Some(id)
            }
            PermissionAction::Get { id } => Some(id),
            _ => None,
        };
        // Profiles and links can include personal data or signed URLs.
        let mut grant = json!({"permission":level});
        if let Some(t) = value.get("type") {
            grant["type"] = t.clone();
        }
        if level == "none" && selected.is_some() && value.get(kind).is_none() {
            return Ok(grant);
        }
        let fields: &[&str] = match (self.kind, &self.scope) {
            (PrincipalKind::User, PermissionScope::Project(_)) => {
                &["account_id", "uuid", "username"]
            }
            (PrincipalKind::User, _) => &["account_id", "uuid"],
            (PrincipalKind::Group, _) => &["slug"],
        };
        let mut identity = json!({});
        let mut matched = false;
        for &field in fields {
            if let Some(raw) = value[kind].get(field) {
                let valid = match field {
                    "account_id" => account_id,
                    "uuid" => braced_uuid,
                    "username" => username,
                    _ => slug,
                };
                let id = raw
                    .as_str()
                    .filter(|id| valid(id) && !id.contains(token))
                    .ok_or_else(invalid)?;
                matched |= selected.is_none_or(|expected| {
                    if field == "uuid" {
                        id.eq_ignore_ascii_case(expected)
                    } else {
                        id == expected
                    }
                });
                identity[field] = raw.clone();
            }
        }
        if !matched {
            return Err(invalid());
        }
        grant[kind] = identity;
        Ok(grant)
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
    request.kind.validate(id, &request.scope)?;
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
        .map_err(check_access)?;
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
