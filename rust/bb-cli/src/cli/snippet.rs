use bb_core::{Request, SnippetAction, SnippetRequest};
use clap::{Args, Subcommand};

#[derive(Debug, Args)]
pub(super) struct SnippetArgs {
    /// Workspace slug (defaults to the Git origin's workspace)
    #[arg(long, global = true)]
    workspace: Option<String>,
    #[command(subcommand)]
    command: Option<SnippetCommands>,
}

#[derive(Debug, Subcommand)]
enum SnippetCommands {
    /// List snippets in a workspace
    List {
        /// Filter by the current user's role
        #[arg(long, value_parser = ["owner", "contributor", "member"])]
        role: Option<String>,
        /// Fetch all pages instead of the first page only
        #[arg(long)]
        all: bool,
        /// Output format (table or json)
        #[arg(long, default_value = "table")]
        output: String,
        /// Comma-separated fields to include in JSON output
        #[arg(long)]
        json_fields: Option<String>,
    },
    /// Show snippet metadata and file names
    #[command(visible_alias = "view")]
    Get {
        id: String,
        /// Bitbucket Cloud API partial-response fields
        #[arg(long)]
        fields: Option<String>,
        /// Output format (text or json)
        #[arg(long, default_value = "text")]
        output: String,
        /// Comma-separated fields to include in JSON output
        #[arg(long)]
        json_fields: Option<String>,
    },
    /// Write a snippet file's original bytes to stdout
    File { id: String, path: String },
}

pub(super) fn map_request(args: SnippetArgs, profile: Option<String>) -> Request {
    let action = match args.command {
        None => SnippetAction::Help,
        Some(SnippetCommands::List {
            role,
            all,
            output,
            json_fields,
        }) => SnippetAction::List {
            role,
            all,
            output,
            json_fields,
        },
        Some(SnippetCommands::Get {
            id,
            fields,
            output,
            json_fields,
        }) => SnippetAction::Get {
            id,
            fields,
            output,
            json_fields,
        },
        Some(SnippetCommands::File { id, path }) => SnippetAction::File { id, path },
    };
    Request::Snippet(SnippetRequest {
        workspace: args.workspace,
        profile,
        action,
    })
}
