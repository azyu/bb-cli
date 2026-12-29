use std::path::PathBuf;

use bb_core::{PipelineRequest, RunnerAction, RunnerRequest};
use clap::{Args, Subcommand};

#[derive(Debug, Args)]
pub(crate) struct RunnerArgs {
    /// Explicit workspace ID or {UUID}. Without --repo this selects the whole workspace
    #[arg(long, global = true)]
    workspace: Option<String>,
    /// Repository slug within --workspace (or use -R WORKSPACE/REPO)
    #[arg(long, global = true)]
    repo: Option<String>,
    #[command(subcommand)]
    command: Option<RunnerCommand>,
}

#[derive(Debug, Args)]
struct Item {
    /// Runner UUID from list, with or without braces
    uuid: String,
    #[arg(long, value_name = "text|json", default_value = "text")]
    output: String,
}

#[derive(Debug, Subcommand)]
enum RunnerCommand {
    /// List runner names, UUIDs, statuses and labels (first page by default)
    List {
        /// Follow all pages
        #[arg(long)]
        all: bool,
        #[arg(long, value_name = "table|json", default_value = "table")]
        output: String,
    },
    /// Show one runner's status and labels
    #[command(visible_alias = "view")]
    Get(Item),
    /// Create a runner. Use --credentials-file to keep its one-time credentials
    #[command(after_help = "\
Bitbucket returns the credentials only once. Without --credentials-file, the CLI discards them
and the runner can never be installed. The file contains the runner UUID and its OAuth client.

Example
  bb pipeline runner create -R acme/widgets --name Builder --label self.hosted --label linux --credentials-file builder.json")]
    Create {
        /// Nonblank runner name of at most 50 characters
        #[arg(long)]
        name: String,
        /// Repeat per label. Use one platform label and up to 10 custom labels of lowercase letters, digits and dots
        #[arg(long = "label", value_name = "LABEL")]
        labels: Vec<String>,
        /// Save the one-time credentials in a new file that only you can read (mode 0600 on Unix)
        #[arg(long, value_name = "PATH")]
        credentials_file: Option<PathBuf>,
        #[arg(long, value_name = "text|json", default_value = "text")]
        output: String,
    },
    /// Read the runner and change its name, custom labels or both
    #[command(visible_alias = "edit")]
    Update {
        #[command(flatten)]
        item: Item,
        /// New nonblank name. Omit to keep the current name
        #[arg(long)]
        name: Option<String>,
        /// Replace custom labels (repeatable). Omit to keep all labels. System labels stay. A platform label replaces the current one
        #[arg(long = "label", value_name = "LABEL")]
        labels: Vec<String>,
    },
    /// Delete a runner without a prompt
    #[command(after_help = "\
Repeat the exact target and UUID, including any braces.

Example
  bb pipeline runner delete b0aa2ab8-41ee-44c9-b211-6449464f9e31 --workspace acme --confirm acme/b0aa2ab8-41ee-44c9-b211-6449464f9e31")]
    Delete {
        #[command(flatten)]
        item: Item,
        /// Repeat WORKSPACE/UUID or WORKSPACE/REPO/UUID
        #[arg(long, value_name = "TARGET/UUID")]
        confirm: String,
    },
}

pub(super) fn map_request(args: RunnerArgs, profile: Option<String>) -> PipelineRequest {
    let (action, output) = match args.command {
        None => return PipelineRequest::RunnerHelp,
        Some(RunnerCommand::List { all, output }) => (RunnerAction::List { all }, output),
        Some(RunnerCommand::Get(item)) => (RunnerAction::Get { uuid: item.uuid }, item.output),
        Some(RunnerCommand::Create {
            name,
            labels,
            credentials_file,
            output,
        }) => (
            RunnerAction::Create {
                name,
                labels,
                credentials_file,
            },
            output,
        ),
        Some(RunnerCommand::Update { item, name, labels }) => (
            RunnerAction::Update {
                uuid: item.uuid,
                name,
                labels,
            },
            item.output,
        ),
        Some(RunnerCommand::Delete { item, confirm }) => (
            RunnerAction::Delete {
                uuid: item.uuid,
                confirm,
            },
            item.output,
        ),
    };
    PipelineRequest::Runner(RunnerRequest {
        workspace: args.workspace,
        repo: args.repo,
        profile,
        output,
        action,
    })
}
