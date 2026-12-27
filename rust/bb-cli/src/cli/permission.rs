use std::collections::HashSet;
use std::ffi::OsString;

use bb_core::{PermissionAction, PermissionRequest, PermissionScope, PrincipalKind, Request};
use clap::{Args, Subcommand};

// Clap propagates just the last global value across subcommand boundaries.
// A permission change must have one unambiguous target and account.
pub(super) fn check_selectors(args: &[OsString]) -> Result<(), clap::Error> {
    let mut seen = HashSet::new();
    let mut args = args.iter().skip(1).filter_map(|arg| arg.to_str());
    while let Some(arg) = args.next() {
        let (flag, attached) = if let Some(rest) = arg.strip_prefix("-R") {
            ("--repository", (!rest.is_empty()).then_some(rest))
        } else {
            arg.split_once('=')
                .map_or((arg, None), |(flag, value)| (flag, Some(value)))
        };
        if !matches!(flag, "--repository" | "--workspace" | "--profile") {
            continue;
        }
        if !seen.insert(flag) {
            return Err(clap::Error::raw(
                clap::error::ErrorKind::ArgumentConflict,
                format!("provide {flag} only once for permission commands\n"),
            ));
        }
        let value = attached.or_else(|| args.next()).unwrap_or_default();
        if flag == "--repository" && value.contains(char::is_whitespace) {
            return Err(clap::Error::raw(
                clap::error::ErrorKind::InvalidValue,
                "use -R WORKSPACE/REPO without whitespace\n",
            ));
        }
    }
    Ok(())
}

#[derive(Debug, Args)]
#[command(
    after_help = "For account IDs without a colon, set and remove first verify the user with read:repository:bitbucket. Use the brace-wrapped user UUID if verification fails."
)]
pub(super) struct Repository {
    /// Explicit workspace ID or brace-wrapped UUID (or use -R)
    #[arg(long)]
    pub(super) workspace: Option<String>,
    /// Explicit repository slug or brace-wrapped UUID (or use -R)
    #[arg(long)]
    pub(super) repo: Option<String>,
}

#[derive(Debug, Args)]
#[command(
    after_help = "For account IDs without a colon, set and remove first verify the user with read:project:bitbucket. Use the brace-wrapped user UUID if verification fails."
)]
pub(super) struct Project {
    /// Exact project key from bb project list
    #[arg(long)]
    pub(super) key: String,
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
pub(super) struct Collection {
    /// List direct grants to users
    #[arg(long)]
    users: bool,
    /// List direct grants to groups
    #[arg(long)]
    groups: bool,
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
struct Principal {
    /// Case-sensitive Atlassian account ID or brace-wrapped user UUID. Usernames are unsupported.
    #[arg(long, value_name = "ID")]
    user: Option<String>,
    /// Group slug without a workspace prefix
    #[arg(long, value_name = "SLUG")]
    group: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct Item<T: Args> {
    #[command(flatten)]
    target: T,
    #[command(flatten)]
    principal: Principal,
    #[arg(long, value_name = "text|json", default_value = "text")]
    output: String,
}

#[derive(Debug, Subcommand)]
pub(super) enum PermissionCommand<T: Args> {
    /// List direct permissions only (first page by default)
    List {
        #[command(flatten)]
        target: T,
        #[command(flatten)]
        collection: Collection,
        /// Follow every page
        #[arg(long)]
        all: bool,
        #[arg(long, value_name = "table|json", default_value = "table")]
        output: String,
    },
    /// Show one direct permission. A result of none can still mean inherited access
    Get(Item<T>),
    /// Grant or replace one direct permission with an administrator's API token
    Set {
        #[command(flatten)]
        item: Item<T>,
        /// read, write or admin. Projects also accept create-repo
        #[arg(long, value_name = "LEVEL")]
        permission: String,
    },
    /// Revoke only the direct grant without prompting. Inherited access may remain
    Remove {
        #[command(flatten)]
        item: Item<T>,
        /// Repeat the full target, e.g. repo/acme/widgets/group/devs or project/acme/APP/group/devs
        #[arg(long, value_name = "SCOPE/WORKSPACE/RESOURCE/KIND/ID")]
        confirm: String,
    },
}

impl<T: Args> Item<T> {
    fn action(
        self,
        action: impl FnOnce(String) -> PermissionAction,
    ) -> (T, PrincipalKind, PermissionAction, String) {
        let (kind, id) = match self.principal.user {
            Some(id) => (PrincipalKind::User, id),
            None => (
                PrincipalKind::Group,
                self.principal.group.expect("clap requires a principal"),
            ),
        };
        (self.target, kind, action(id), self.output)
    }
}

pub(super) fn map_request<T: Args>(
    command: Option<PermissionCommand<T>>,
    profile: Option<String>,
    scope: impl FnOnce(T) -> (Option<String>, PermissionScope),
) -> Request {
    let (target, kind, action, output) = match command {
        None => return Request::PermissionHelp,
        Some(PermissionCommand::List {
            target,
            collection,
            all,
            output,
        }) => (
            target,
            if collection.users {
                PrincipalKind::User
            } else {
                PrincipalKind::Group
            },
            PermissionAction::List { all },
            output,
        ),
        Some(PermissionCommand::Get(item)) => item.action(|id| PermissionAction::Get { id }),
        Some(PermissionCommand::Set { item, permission }) => {
            item.action(|id| PermissionAction::Set { id, permission })
        }
        Some(PermissionCommand::Remove { item, confirm }) => {
            item.action(|id| PermissionAction::Remove { id, confirm })
        }
    };
    let (workspace, scope) = scope(target);
    Request::Permission(PermissionRequest {
        workspace,
        scope,
        kind,
        action,
        output,
        profile,
    })
}
