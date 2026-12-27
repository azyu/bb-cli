use std::num::NonZeroUsize;

use bb_core::{Request, SearchCodeRequest, SearchRequest};
use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub(super) enum SearchCommands {
    /// Search code in accessible repositories across a workspace
    #[command(after_help = r#"Filters
  Use eq with repository, path, language, extension (without a dot) or project.
  Only repository and path accept wildcard patterns with * and ?.
  Nest logical operators (and, or, not) up to 3 levels deep.
  Use branches or forks alone with eq. For branches use "true" to include all
  indexed branches. For forks use "true" for forks only or "false" to exclude them.

Examples
  bb search code "http client" --workspace acme --limit 10
  bb search code --workspace acme -- --verbose
  bb search code logr --filters '{"and":[{"attribute":"language","eq":"go"},{"attribute":"path","wildcard":"cmd/*/main.go"}]}' --all --output json"#)]
    Code(CodeArgs),
}

#[derive(Debug, Args)]
pub(super) struct CodeArgs {
    /// Nonblank search text of up to 1024 characters
    term: String,
    /// Workspace ID or UUID (defaults to the workspace of the local Bitbucket origin)
    #[arg(long)]
    workspace: Option<String>,
    /// Bitbucket query.filters object as JSON
    #[arg(long, value_name = "JSON")]
    filters: Option<String>,
    /// Fetch all pages (default is the first page, up to 50 files)
    #[arg(long)]
    all: bool,
    /// Maximum number of files across pages (positive, conflicts with --all)
    #[arg(short = 'L', long, value_name = "N", conflicts_with = "all")]
    limit: Option<NonZeroUsize>,
    /// Show file locations in a table or return matched file objects as JSON
    #[arg(long, value_name = "table|json", default_value = "table")]
    output: String,
}

pub(super) fn map_request(command: Option<SearchCommands>, profile: Option<String>) -> Request {
    Request::Search(match command {
        None => SearchRequest::Help,
        Some(SearchCommands::Code(args)) => SearchRequest::Code(SearchCodeRequest {
            term: args.term,
            workspace: args.workspace,
            filters: args.filters,
            all: args.all,
            limit: args.limit,
            output: args.output,
            profile,
        }),
    })
}
