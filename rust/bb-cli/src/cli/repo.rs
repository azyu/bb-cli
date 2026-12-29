use bb_core::{RepoAction, RepoListRequest, RepoRequest, RepoSettings, RepoTargetRequest, Request};
use clap::{Args, Subcommand};

use super::keys;
use super::permission::{self, PermissionCommand};

#[derive(Debug, Subcommand)]
pub(super) enum RepoCommands {
    /// List repositories in a workspace
    List(RepoListArgs),
    /// Show one repository
    #[command(visible_alias = "view")]
    Get {
        #[command(flatten)]
        target: Target,
        /// Bitbucket Cloud API partial-response fields
        #[arg(long)]
        fields: Option<String>,
        /// Comma-separated fields to include in JSON output
        #[arg(long)]
        json_fields: Option<String>,
    },
    /// Create a Git repository at an explicit WORKSPACE/REPO (private by default)
    Create {
        #[command(flatten)]
        target: Target,
        #[command(flatten)]
        settings: Settings,
    },
    /// Check the repository exists and update only the supplied settings
    #[command(visible_alias = "edit")]
    Update {
        #[command(flatten)]
        target: Target,
        /// Rename the repository and change its URL
        #[arg(long, value_name = "SLUG")]
        name: Option<String>,
        #[command(flatten)]
        settings: Settings,
    },
    /// Permanently delete an explicitly selected repository without prompting
    #[command(
        after_help = "Git inference is disabled. Check both values before running.\n\n  bb repo delete -R acme/obsolete --confirm acme/obsolete"
    )]
    Delete {
        #[command(flatten)]
        target: Target,
        /// Repeat the exact target to confirm irreversible deletion
        #[arg(long, value_name = "WORKSPACE/REPO")]
        confirm: String,
    },
    /// List forks or create a fork in the parent workspace
    Fork {
        #[command(subcommand)]
        command: Option<ForkCommands>,
    },
    /// Manage deploy keys on an explicit repository
    #[command(
        after_help = "Supply -R WORKSPACE/REPO or both --workspace and --repo. Use the key ID from list. Bitbucket cannot change a deploy key. To change the label or comment, delete the key and add it again. bb cannot add some stored keys again, such as RSA keys under 2048 bits. Add and test a new key before you delete such a key.\n\nExamples:\n  bb repo deploy-key add -R acme/widgets --input build.pub --label CI\n  bb repo deploy-key delete 25 -R acme/widgets --confirm repo/acme/widgets/25"
    )]
    DeployKey {
        #[command(subcommand)]
        command: Option<keys::KeyCommand<keys::Repository>>,
    },
    /// Inspect or change direct user and group grants on an explicit repository
    #[command(
        after_help = "Supply -R WORKSPACE/REPO or both --workspace and --repo. Use an Atlassian account ID or brace-wrapped user UUID for --user. For account IDs without a colon, set and remove first check the grant with read:repository:bitbucket. Inherited access can remain after removal.\n\nExamples\n  bb repo permission list -R acme/widgets --users --all\n  bb repo permission set -R acme/widgets --group devs --permission write\n  bb repo permission remove -R acme/widgets --group devs --confirm repo/acme/widgets/group/devs"
    )]
    Permission {
        #[command(subcommand)]
        command: Option<PermissionCommand<permission::Repository>>,
    },
}

#[derive(Debug, Subcommand)]
pub(super) enum ForkCommands {
    /// List forks of the selected parent repository
    List {
        #[command(flatten)]
        list: RepoListArgs,
        /// Parent repository slug
        #[arg(long)]
        repo: Option<String>,
    },
    /// Create a private fork in the parent workspace unless --public is set
    #[command(
        after_help = "Select the parent with -R. Bitbucket Cloud limits new forks to the parent workspace.\n\n  bb repo fork create -R acme/widgets --name widgets-fork"
    )]
    Create {
        #[command(flatten)]
        target: Target,
        /// New fork name, distinct from the parent repository slug
        #[arg(long, value_name = "SLUG")]
        name: String,
        #[command(flatten)]
        settings: Settings,
    },
}

#[derive(Debug, Args)]
pub(super) struct Target {
    /// Bitbucket workspace ID
    #[arg(long)]
    workspace: Option<String>,
    /// Repository slug (the parent for a fork)
    #[arg(long)]
    repo: Option<String>,
    #[arg(long, value_name = "text|json", default_value = "text")]
    output: String,
}

#[derive(Debug, Args)]
pub(super) struct Settings {
    /// Repository description (pass an empty string to clear it)
    #[arg(long)]
    description: Option<String>,
    /// Workspace project key
    #[arg(long)]
    project_key: Option<String>,
    /// Allow anyone to read the repository
    #[arg(long, conflicts_with = "private")]
    public: bool,
    /// Restrict access to authorized users
    #[arg(long)]
    private: bool,
}

impl From<Settings> for RepoSettings {
    fn from(settings: Settings) -> Self {
        Self {
            description: settings.description,
            project_key: settings.project_key,
            is_private: (settings.public || settings.private).then_some(settings.private),
        }
    }
}

#[derive(Debug, Args)]
pub(super) struct RepoListArgs {
    #[arg(long)]
    /// Bitbucket workspace slug
    pub(super) workspace: Option<String>,
    #[arg(long, default_value = "table")]
    /// Output format
    pub(super) output: String,
    #[arg(long)]
    /// Fetch all pages instead of the first page only
    pub(super) all: bool,
    #[arg(long)]
    /// Bitbucket Cloud API filter expression
    pub(super) q: Option<String>,
    #[arg(long)]
    /// Bitbucket Cloud API sort expression
    pub(super) sort: Option<String>,
    #[arg(long)]
    /// Bitbucket Cloud API partial-response fields
    pub(super) fields: Option<String>,
    #[arg(long)]
    /// Comma-separated fields to include in JSON output
    pub(super) json_fields: Option<String>,
}

pub(super) fn map_request(command: Option<RepoCommands>, profile: Option<String>) -> Request {
    let (target, action) = match command {
        None => return Request::Repo(RepoRequest::Help),
        Some(RepoCommands::DeployKey { command }) => return keys::repo_request(command, profile),
        Some(RepoCommands::Permission { command }) => {
            return permission::map_request(command, profile, |target| {
                (
                    target.workspace,
                    bb_core::PermissionScope::Repo(target.repo),
                )
            });
        }
        Some(RepoCommands::List(args)) => {
            return Request::Repo(RepoRequest::List(args.into_request(profile)));
        }
        Some(RepoCommands::Get {
            target,
            fields,
            json_fields,
        }) => (
            target,
            RepoAction::Get {
                fields,
                json_fields,
            },
        ),
        Some(RepoCommands::Create { target, settings }) => {
            (target, RepoAction::Create(settings.into()))
        }
        Some(RepoCommands::Update {
            target,
            name,
            settings,
        }) => (
            target,
            RepoAction::Update {
                name,
                settings: settings.into(),
            },
        ),
        Some(RepoCommands::Delete { target, confirm }) => (target, RepoAction::Delete { confirm }),
        Some(RepoCommands::Fork { command }) => match command {
            None => return Request::Repo(RepoRequest::ForkHelp),
            Some(ForkCommands::List { list, repo }) => {
                return Request::Repo(RepoRequest::ForkList {
                    list: list.into_request(profile),
                    repo,
                });
            }
            Some(ForkCommands::Create {
                target,
                name,
                settings,
            }) => (
                target,
                RepoAction::Fork {
                    name,
                    settings: settings.into(),
                },
            ),
        },
    };
    Request::Repo(RepoRequest::Target(RepoTargetRequest {
        workspace: target.workspace,
        repo: target.repo,
        output: target.output,
        profile,
        action,
    }))
}

impl RepoListArgs {
    fn into_request(self, profile: Option<String>) -> RepoListRequest {
        RepoListRequest {
            workspace: self.workspace,
            output: self.output,
            all: self.all,
            profile,
            q: self.q,
            sort: self.sort,
            fields: self.fields,
            json_fields: self.json_fields,
        }
    }
}
