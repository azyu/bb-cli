use std::path::PathBuf;

use bb_core::{KeyAction, KeyRequest, KeyTarget, Request};
use clap::{Args, Subcommand};

#[derive(Debug, Args)]
pub(super) struct Repository {
    /// Explicit workspace ID or brace-wrapped UUID (or use -R)
    #[arg(long)]
    workspace: Option<String>,
    /// Explicit repository slug or brace-wrapped UUID (or use -R)
    #[arg(long)]
    repo: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct Project {
    /// Exact project key from bb project list
    #[arg(long)]
    key: String,
}

#[derive(Debug, Args)]
pub(super) struct User {
    /// Atlassian account ID or brace-wrapped Bitbucket account UUID
    #[arg(long, value_name = "ACCOUNT")]
    user: String,
}

#[derive(Debug, Args)]
pub(super) struct Item<T: Args> {
    #[command(flatten)]
    target: T,
    /// Key UUID for a user, deploy key ID for a repository or project
    #[arg(value_name = "KEY_ID")]
    id: String,
    #[arg(long, value_name = "text|json", default_value = "text")]
    output: String,
}

#[derive(Debug, Subcommand)]
pub(super) enum KeyCommand<T: Args> {
    /// List public keys on the explicit target (first page by default)
    List {
        #[command(flatten)]
        target: T,
        /// Follow all pages
        #[arg(long)]
        all: bool,
        #[arg(long, value_name = "table|json", default_value = "table")]
        output: String,
    },
    /// Inspect a key by ID. JSON includes the public key when available
    #[command(visible_alias = "view")]
    Get(Item<T>),
    /// Add one OpenSSH public key. Never supply a private key
    Add {
        #[command(flatten)]
        target: T,
        /// Public key file, or - to read one line from stdin
        #[arg(long, value_name = "FILE")]
        input: PathBuf,
        /// Optional label, separate from the public key comment
        #[arg(long)]
        label: Option<String>,
        #[arg(long, value_name = "text|json", default_value = "text")]
        output: String,
    },
    /// Delete the selected key without a prompt
    Delete {
        #[command(flatten)]
        item: Item<T>,
        /// Repeat user/ACCOUNT/UUID, repo/WORKSPACE/REPO/ID or project/WORKSPACE/KEY/ID exactly
        #[arg(long, value_name = "TARGET/KEY_ID")]
        confirm: String,
    },
}

#[derive(Debug, Subcommand)]
pub(super) enum UserCommand {
    #[command(flatten)]
    Key(KeyCommand<User>),
    /// Change only the label of an existing user SSH key
    #[command(visible_alias = "edit")]
    Update {
        #[command(flatten)]
        item: Item<User>,
        /// New label
        #[arg(long)]
        label: String,
    },
}

#[derive(Debug, Subcommand)]
pub(super) enum RepoCommand {
    #[command(flatten)]
    Key(KeyCommand<Repository>),
    /// Read the existing deploy key and update its label or comment
    #[command(visible_alias = "edit")]
    Update {
        #[command(flatten)]
        item: Item<Repository>,
        /// New label
        #[arg(long, required_unless_present = "comment")]
        label: Option<String>,
        /// New public key comment. Pass an empty string to clear it
        #[arg(long)]
        comment: Option<String>,
    },
}

impl<T: Args> KeyCommand<T> {
    fn into_parts(self) -> (T, KeyAction, String) {
        match self {
            Self::List {
                target,
                all,
                output,
            } => (target, KeyAction::List { all }, output),
            Self::Get(item) => (item.target, KeyAction::Get { id: item.id }, item.output),
            Self::Add {
                target,
                input,
                label,
                output,
            } => (target, KeyAction::Add { input, label }, output),
            Self::Delete { item, confirm } => (
                item.target,
                KeyAction::Delete {
                    id: item.id,
                    confirm,
                },
                item.output,
            ),
        }
    }
}

pub(super) fn user_request(command: Option<UserCommand>, profile: Option<String>) -> Request {
    let (target, action, output) = match command {
        None => return Request::KeyHelp,
        Some(UserCommand::Key(command)) => command.into_parts(),
        Some(UserCommand::Update { item, label }) => (
            item.target,
            KeyAction::Update {
                id: item.id,
                label: Some(label),
                comment: None,
            },
            item.output,
        ),
    };
    Request::Key(KeyRequest {
        target: KeyTarget::User(target.user),
        action,
        output,
        profile,
    })
}

pub(super) fn repo_request(command: Option<RepoCommand>, profile: Option<String>) -> Request {
    let (target, action, output) = match command {
        None => return Request::KeyHelp,
        Some(RepoCommand::Key(command)) => command.into_parts(),
        Some(RepoCommand::Update {
            item,
            label,
            comment,
        }) => (
            item.target,
            KeyAction::Update {
                id: item.id,
                label,
                comment,
            },
            item.output,
        ),
    };
    Request::Key(KeyRequest {
        target: KeyTarget::Repo {
            workspace: target.workspace,
            repo: target.repo,
        },
        action,
        output,
        profile,
    })
}

pub(super) fn project_request(
    command: Option<KeyCommand<Project>>,
    workspace: Option<String>,
    profile: Option<String>,
) -> Request {
    let Some(command) = command else {
        return Request::KeyHelp;
    };
    let (target, action, output) = command.into_parts();
    Request::Key(KeyRequest {
        target: KeyTarget::Project {
            workspace,
            key: target.key,
        },
        action,
        output,
        profile,
    })
}
