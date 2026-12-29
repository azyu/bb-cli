use bb_core::{ProjectAction, ProjectRequest, Request};
use clap::{Args, Subcommand};

use super::keys;
use super::permission::{self, PermissionCommand};

#[derive(Debug, Args)]
pub(super) struct ProjectArgs {
    /// Workspace ID or brace-wrapped UUID (required for delete, permission and deploy-key)
    #[arg(long, global = true)]
    workspace: Option<String>,
    #[command(subcommand)]
    command: Option<ProjectCommand>,
}

#[derive(Debug, Subcommand)]
enum ProjectCommand {
    /// Manage deploy keys on an explicit project
    #[command(
        after_help = "Supply --workspace and --key. Bitbucket cannot change a deploy key. To change the label or comment, delete the key and add it again. bb cannot add some stored keys again, such as RSA keys under 2048 bits. Add and test a new key before you delete such a key.\n\nExamples:\n  bb project deploy-key list --workspace acme --key APP --all\n  bb project deploy-key add --workspace acme --key APP --input build.pub --label CI\n  bb project deploy-key delete 25 --workspace acme --key APP --confirm project/acme/APP/25"
    )]
    DeployKey {
        #[command(subcommand)]
        command: Option<keys::KeyCommand<keys::Project>>,
    },
    /// Inspect or change direct user and group grants on an explicit project
    #[command(
        after_help = "Supply --workspace and --key. Use an Atlassian account ID or brace-wrapped user UUID for --user. For account IDs without a colon, set and remove first check the grant with read:project:bitbucket. Inherited access can remain after removal.\n\nExamples\n  bb project permission list --workspace acme --key APP --groups --all\n  bb project permission set --workspace acme --key APP --group devs --permission create-repo\n  bb project permission remove --workspace acme --key APP --group devs --confirm project/acme/APP/group/devs"
    )]
    Permission {
        #[command(subcommand)]
        command: Option<PermissionCommand<permission::Project>>,
    },
    /// List workspace projects (first page by default)
    List {
        /// Follow all pages. Include next when using --fields
        #[arg(long)]
        all: bool,
        #[command(flatten)]
        fields: Fields,
        #[arg(long, value_name = "table|json", default_value = "table")]
        output: String,
    },
    /// Show one project by key
    #[command(visible_alias = "view")]
    Get {
        /// Exact project key from bb project list
        key: String,
        #[command(flatten)]
        fields: Fields,
        #[arg(long, value_name = "text|json", default_value = "text")]
        output: String,
    },
    /// Create a private project unless --public is set
    Create {
        /// Project key (ASCII letters, digits, '-', '_', '.' or '~' except '.' and '..')
        #[arg(long)]
        key: String,
        /// Project display name
        #[arg(long)]
        name: String,
        #[command(flatten)]
        settings: Settings,
    },
    /// Check the project exists and update only the supplied settings
    #[command(visible_alias = "edit")]
    Update {
        /// Exact project key from bb project list
        key: String,
        /// New display name (keeps the project key)
        #[arg(long)]
        name: Option<String>,
        #[command(flatten)]
        settings: Settings,
    },
    /// Permanently delete an empty project with an explicit --workspace
    #[command(
        override_usage = "bb project delete [OPTIONS] <KEY> --workspace <WORKSPACE> --confirm <WORKSPACE/KEY>",
        after_help = "Git inference is disabled. Deletion runs without a prompt.\n\n  bb project delete OLD --workspace acme --confirm acme/OLD"
    )]
    Delete {
        /// Exact project key from bb project list
        key: String,
        /// Repeat the exact workspace and project key to confirm deletion
        #[arg(long, value_name = "WORKSPACE/KEY")]
        confirm: String,
        #[arg(long, value_name = "text|json", default_value = "text")]
        output: String,
    },
}

#[derive(Debug, Args)]
struct Fields {
    /// Bitbucket Cloud API partial-response fields
    #[arg(long)]
    fields: Option<String>,
    /// Comma-separated fields to keep locally with --output json
    #[arg(long)]
    json_fields: Option<String>,
}

#[derive(Debug, Args)]
struct Settings {
    /// Project description (pass an empty string to clear it)
    #[arg(long)]
    description: Option<String>,
    /// Make the project publicly visible
    #[arg(long, conflicts_with = "private")]
    public: bool,
    /// Restrict the project to workspace members
    #[arg(long)]
    private: bool,
    #[arg(long, value_name = "text|json", default_value = "text")]
    output: String,
}

pub(super) fn map_request(args: ProjectArgs, profile: Option<String>) -> Request {
    let (action, output) = match args.command {
        None => return Request::ProjectHelp,
        Some(ProjectCommand::DeployKey { command }) => {
            return keys::project_request(command, args.workspace, profile);
        }
        Some(ProjectCommand::Permission { command }) => {
            return permission::map_request(command, profile, |target| {
                (
                    args.workspace,
                    bb_core::PermissionScope::Project(target.key),
                )
            });
        }
        Some(ProjectCommand::List {
            all,
            fields,
            output,
        }) => (
            ProjectAction::List {
                all,
                fields: fields.fields,
                json_fields: fields.json_fields,
            },
            output,
        ),
        Some(ProjectCommand::Get {
            key,
            fields,
            output,
        }) => (
            ProjectAction::Get {
                key,
                fields: fields.fields,
                json_fields: fields.json_fields,
            },
            output,
        ),
        Some(ProjectCommand::Create {
            key,
            name,
            settings,
        }) => (
            ProjectAction::Create {
                key,
                name,
                description: settings.description,
                is_private: !settings.public,
            },
            settings.output,
        ),
        Some(ProjectCommand::Update {
            key,
            name,
            settings,
        }) => (
            ProjectAction::Update {
                key,
                name,
                description: settings.description,
                is_private: (settings.public || settings.private).then_some(settings.private),
            },
            settings.output,
        ),
        Some(ProjectCommand::Delete {
            key,
            confirm,
            output,
        }) => (ProjectAction::Delete { key, confirm }, output),
    };
    Request::Project(ProjectRequest {
        workspace: args.workspace,
        profile,
        output,
        action,
    })
}
