use std::path::PathBuf;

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
    /// Create a private snippet unless --public is set
    Create {
        /// Upload a local file under its basename (repeatable)
        #[arg(long = "file", value_name = "PATH", required = true)]
        files: Vec<PathBuf>,
        /// Snippet title
        #[arg(long)]
        title: Option<String>,
        /// Allow anyone, including anonymous users, to read this snippet
        #[arg(long)]
        public: bool,
        /// Output format (text or json)
        #[arg(long, default_value = "text")]
        output: String,
    },
    /// Update snippet metadata or files
    #[command(visible_alias = "edit")]
    Update {
        id: String,
        /// New snippet title
        #[arg(long)]
        title: Option<String>,
        /// Add or replace a file under its basename (repeatable)
        #[arg(long = "file", value_name = "PATH")]
        files: Vec<PathBuf>,
        /// Remove an existing snippet file (repeatable)
        #[arg(long = "remove-file", value_name = "NAME")]
        remove_files: Vec<String>,
        /// Allow anyone, including anonymous users, to read this snippet
        #[arg(long, conflicts_with = "private")]
        public: bool,
        /// Restrict this snippet to workspace members
        #[arg(long)]
        private: bool,
        /// Output format (text or json)
        #[arg(long, default_value = "text")]
        output: String,
    },
    /// Delete a snippet without prompting
    Delete {
        id: String,
        /// Output format (text or json)
        #[arg(long, default_value = "text")]
        output: String,
    },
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
        Some(SnippetCommands::Create {
            files,
            title,
            public,
            output,
        }) => SnippetAction::Create {
            files,
            title,
            is_private: !public,
            output,
        },
        Some(SnippetCommands::Update {
            id,
            title,
            files,
            remove_files,
            public,
            private,
            output,
        }) => SnippetAction::Update {
            id,
            title,
            files,
            remove_files,
            is_private: (public || private).then_some(private),
            output,
        },
        Some(SnippetCommands::Delete { id, output }) => SnippetAction::Delete { id, output },
    };
    Request::Snippet(SnippetRequest {
        workspace: args.workspace,
        profile,
        action,
    })
}
