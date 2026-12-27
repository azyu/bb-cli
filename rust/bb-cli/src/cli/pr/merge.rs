use bb_core::{MergeQueueAction, PrMergeQueueRequest, PrMergeStatusRequest, PrRequest};
use clap::{Args, Subcommand};

#[derive(Debug, Args)]
struct PullRequestArgs {
    /// Pull request ID
    #[arg(long, value_name = "PR_ID")]
    id: Option<String>,
    /// Pull request ID (omit when using --id)
    #[arg(value_name = "PR_ID", conflicts_with = "id")]
    pr_id: Option<String>,
    /// Output format (text or json)
    #[arg(long, default_value = "text")]
    output: String,
}

#[derive(Debug, Args)]
pub(crate) struct MergeStatusArgs {
    #[arg(long)]
    workspace: Option<String>,
    #[arg(long)]
    repo: Option<String>,
    #[command(flatten)]
    pr: PullRequestArgs,
    /// Merge task ID from the status URL
    #[arg(long)]
    task_id: String,
}

impl MergeStatusArgs {
    pub(super) fn into_request(self, profile: Option<String>) -> PrRequest {
        PrRequest::MergeStatus(PrMergeStatusRequest {
            workspace: self.workspace,
            repo: self.repo,
            profile,
            id: super::resolve_pr_id(self.pr.id, self.pr.pr_id),
            task_id: self.task_id,
            output: self.pr.output,
        })
    }
}

#[derive(Debug, Args)]
pub(crate) struct MergeQueueArgs {
    #[arg(long, global = true)]
    workspace: Option<String>,
    #[arg(long, global = true)]
    repo: Option<String>,
    #[command(subcommand)]
    command: Option<QueueCommand>,
}

#[derive(Debug, Subcommand)]
enum QueueCommand {
    /// List merge queues in the repository
    List {
        /// Filter queues by destination branch
        #[arg(long, value_name = "BRANCH")]
        target_branch: Option<String>,
        #[command(flatten)]
        list: ListArgs,
    },
    /// Show a merge queue's name and state
    Get {
        #[command(flatten)]
        queue: QueueArgs,
        /// Output format (text or json)
        #[arg(long, default_value = "text")]
        output: String,
    },
    /// Inspect or remove queued pull requests
    Entry {
        #[command(subcommand)]
        command: Option<EntryCommand>,
    },
}

#[derive(Debug, Args)]
struct QueueArgs {
    /// Merge queue UUID with or without braces
    #[arg(long, value_name = "UUID")]
    queue_uuid: String,
}

#[derive(Debug, Args)]
struct ListArgs {
    /// Fetch all pages instead of the first page only
    #[arg(long)]
    all: bool,
    /// Output format (table or json)
    #[arg(long, default_value = "table")]
    output: String,
}

#[derive(Debug, Args)]
struct EntryArgs {
    #[command(flatten)]
    queue: QueueArgs,
    #[command(flatten)]
    pr: PullRequestArgs,
}

#[derive(Debug, Subcommand)]
enum EntryCommand {
    /// List queued pull requests with their rank and status
    List {
        #[command(flatten)]
        queue: QueueArgs,
        #[command(flatten)]
        list: ListArgs,
    },
    /// Get one queued pull request
    Get(EntryArgs),
    /// Request asynchronous removal of one pull request from the queue
    #[command(after_help = "HTTP 202 means removal is pending. Check the queue before retrying.")]
    Remove(EntryArgs),
}

impl MergeQueueArgs {
    pub(super) fn into_request(self, profile: Option<String>) -> PrRequest {
        let (action, output) = match self.command {
            None => return PrRequest::MergeQueueHelp,
            Some(QueueCommand::List {
                target_branch,
                list,
            }) => (
                MergeQueueAction::List {
                    target_branch,
                    all: list.all,
                },
                list.output,
            ),
            Some(QueueCommand::Get { queue, output }) => (
                MergeQueueAction::Get {
                    queue_uuid: queue.queue_uuid,
                },
                output,
            ),
            Some(QueueCommand::Entry { command }) => match command {
                None => return PrRequest::MergeQueueEntryHelp,
                Some(EntryCommand::List { queue, list }) => (
                    MergeQueueAction::ListEntries {
                        queue_uuid: queue.queue_uuid,
                        all: list.all,
                    },
                    list.output,
                ),
                Some(EntryCommand::Get(args)) => (
                    MergeQueueAction::GetEntry {
                        queue_uuid: args.queue.queue_uuid,
                        id: super::resolve_pr_id(args.pr.id, args.pr.pr_id),
                    },
                    args.pr.output,
                ),
                Some(EntryCommand::Remove(args)) => (
                    MergeQueueAction::RemoveEntry {
                        queue_uuid: args.queue.queue_uuid,
                        id: super::resolve_pr_id(args.pr.id, args.pr.pr_id),
                    },
                    args.pr.output,
                ),
            },
        };
        PrRequest::MergeQueue(PrMergeQueueRequest {
            workspace: self.workspace,
            repo: self.repo,
            profile,
            action,
            output,
        })
    }
}
