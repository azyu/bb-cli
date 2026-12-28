use bb_core::{
    PrActivityRequest, PrApproveRequest, PrCommentRequest, PrCommentTargetRequest,
    PrCommentUpdateRequest, PrCommentsRequest, PrCreateRequest, PrDeclineRequest, PrDiffRequest,
    PrDiffstatRequest, PrGetRequest, PrListRequest, PrMergeRequest, PrMergeabilityRequest,
    PrRemoveRequestChangesRequest, PrRequest, PrRequestChangesRequest, PrStatusesRequest,
    PrTaskAction, PrTaskRequest, PrUnapproveRequest, PrUpdateRequest, Request,
};
use clap::{Args, Subcommand};

mod merge;

#[derive(Debug, Subcommand)]
pub(super) enum PrCommands {
    /// List pull requests
    List(PrListArgs),
    /// Create a pull request or draft from a branch or fork
    #[command(
        override_usage = "bb pr create --title <TITLE> --source <BRANCH> --destination <BRANCH> [OPTIONS]",
        after_help = "Use -R for the destination repository. With --source-repo, the destination must be explicit, because the origin of a fork checkout is the fork.\n\nIf an open PR already has the same source and destination, the command fails and shows that PR. To change it, use bb pr update.\n\nWithout --reviewer, bb sends no reviewers. Do not rely on Bitbucket to add the default reviewers. List them with:\n  bb api repositories/acme/widgets/effective-default-reviewers --paginate\n\nExample:\n  bb pr create -R acme/widgets --title \"Add widgets\" --source-repo acme/widgets-fork --source feature/widgets --destination main --draft --reviewer 504c3b62-8120-4f0c-a7bc-87800b9d6f70"
    )]
    Create(PrCreateArgs),
    /// Merge a pull request
    #[command(
        after_help = "Exit 0 can mean a pending merge. Use the task ID from the status URL with bb pr merge-status or check the PR. Do not resubmit a pending merge."
    )]
    Merge(PrMergeArgs),
    /// Check a merge task once without submitting a merge
    #[command(
        after_help = "Use the last path segment of the status URL from bb pr merge. Unknown or expired tasks can also return PENDING.\n\n  bb pr merge-status 42 --task-id job-123 -R acme/widgets --output json"
    )]
    MergeStatus(merge::MergeStatusArgs),
    /// Inspect merge queues and manage queued pull requests
    MergeQueue(merge::MergeQueueArgs),
    /// Get a pull request
    #[command(visible_alias = "view")]
    Get(PrGetArgs),
    /// Update a pull request
    #[command(visible_alias = "edit")]
    Update(PrUpdateArgs),
    /// Approve a pull request
    Approve(PrApproveArgs),
    /// Remove your pull request approval
    Unapprove(PrUnapproveArgs),
    /// Request changes on a pull request
    RequestChanges(PrRequestChangesArgs),
    /// Remove your change request
    RemoveRequestChanges(PrRemoveRequestChangesArgs),
    /// Decline a pull request
    #[command(visible_alias = "close")]
    Decline(PrDeclineArgs),
    /// Create a new pull request comment
    #[command(
        long_about = "Create a new pull request comment. This command does not edit existing comments. Use comment-update for that.",
        after_help = "Use --path alone for a file, --from for an old line or --to for a new line. Replies use only --parent.\n\n  bb pr comment 42 --path src/lib.rs --to 17 --content 'Check this line'"
    )]
    Comment(PrCommentArgs),
    /// Update an existing pull request comment
    CommentUpdate(PrCommentUpdateArgs),
    /// Delete a pull request comment without prompting
    CommentDelete(PrCommentTargetArgs),
    /// Resolve a top-level pull request comment thread
    CommentResolve(PrCommentTargetArgs),
    /// Reopen a resolved pull request comment thread
    CommentReopen(PrCommentTargetArgs),
    /// List pull request comments or get one comment
    Comments(PrCommentsArgs),
    /// Manage review tasks on a pull request
    Task(PrTaskArgs),
    /// Get the raw pull request diff
    Diff(PrDiffArgs),
    /// List pull request file changes and line counts
    Diffstat(PrDiffstatArgs),
    /// List pull request commit statuses
    #[command(visible_alias = "checks")]
    Statuses(PrStatusesArgs),
    /// Show pull request mergeability checks and blocking reasons
    #[command(
        after_help = "Exit 0 means the query succeeded. Only blocking=true identifies a blocker.\nBitbucket cannot evaluate every condition before a merge.\n\n  bb pr mergeability 42 -R acme/widgets --output json"
    )]
    Mergeability(PrMergeabilityArgs),
    /// List pull request activity
    Activity(PrActivityArgs),
}

#[derive(Debug, Args)]
pub(super) struct PrListArgs {
    #[arg(long)]
    /// Bitbucket workspace slug
    pub(super) workspace: Option<String>,
    #[arg(long)]
    /// Bitbucket repository slug
    pub(super) repo: Option<String>,
    #[arg(long, default_value = "table")]
    /// Output format
    pub(super) output: String,
    #[arg(long)]
    /// Fetch all pages instead of the first page only
    pub(super) all: bool,
    /// Maximum number of pull requests to fetch
    #[arg(
        short = 'L',
        long,
        value_name = "N",
        conflicts_with = "all",
        value_parser = parse_positive_usize
    )]
    pub(super) limit: Option<usize>,
    /// Filter by OPEN (default without --q), MERGED, DECLINED or SUPERSEDED. Repeat --state to include multiple states
    #[arg(long = "state", value_name = "STATE")]
    pub(super) states: Vec<String>,
    #[arg(long)]
    /// Bitbucket Cloud API filter expression. Searches every state unless you add --state
    pub(super) q: Option<String>,
    #[arg(long)]
    /// Bitbucket Cloud API sort expression
    pub(super) sort: Option<String>,
    #[arg(long)]
    /// Bitbucket Cloud API partial-response fields (include next with --all or --limit)
    pub(super) fields: Option<String>,
    #[arg(long)]
    /// Comma-separated fields to include in JSON output
    pub(super) json_fields: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct PrCreateArgs {
    /// Destination workspace
    #[arg(long)]
    pub(super) workspace: Option<String>,
    /// Destination repository slug
    #[arg(long)]
    pub(super) repo: Option<String>,
    /// Pull request title
    #[arg(long)]
    pub(super) title: Option<String>,
    /// Source branch
    #[arg(long, value_name = "BRANCH")]
    pub(super) source: Option<String>,
    /// Fork that contains the source branch. Requires an explicit destination repository
    #[arg(long, value_name = "WORKSPACE/REPO")]
    pub(super) source_repo: Option<String>,
    /// Destination branch
    #[arg(long, value_name = "BRANCH")]
    pub(super) destination: Option<String>,
    /// Create a draft pull request
    #[arg(long)]
    pub(super) draft: bool,
    /// Bitbucket user UUID with or without braces. Repeat --reviewer for each user. Not the PR author
    #[arg(long = "reviewer", value_name = "UUID")]
    pub(super) reviewers: Vec<String>,
    /// Pull request description
    #[arg(long, visible_alias = "body")]
    pub(super) description: Option<String>,
    /// Delete the source branch after merge
    #[arg(long)]
    pub(super) close_branch: bool,
    /// Output format (text or json)
    #[arg(long, default_value = "text")]
    pub(super) output: String,
}

#[derive(Debug, Args)]
pub(super) struct PrMergeArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long)]
    pub(super) id: Option<String>,
    #[arg(index = 1, value_name = "ID", conflicts_with = "id")]
    pub(super) pr_id: Option<String>,
    #[arg(long)]
    pub(super) message: Option<String>,
    /// Use merge_commit, squash, fast_forward, squash_fast_forward, rebase_fast_forward or rebase_merge. Omit for Bitbucket's default
    #[arg(long)]
    pub(super) strategy: Option<String>,
    #[arg(long)]
    pub(super) close_branch: bool,
    #[arg(long, default_value = "text")]
    pub(super) output: String,
}

#[derive(Debug, Args)]
pub(super) struct PrGetArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long)]
    pub(super) id: Option<String>,
    #[arg(index = 1, value_name = "ID", conflicts_with = "id")]
    pub(super) pr_id: Option<String>,
    #[arg(long, default_value = "text")]
    pub(super) output: String,
    #[arg(long)]
    pub(super) fields: Option<String>,
    #[arg(long)]
    pub(super) json_fields: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct PrUpdateArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long)]
    pub(super) id: Option<String>,
    #[arg(index = 1, value_name = "ID", conflicts_with = "id")]
    pub(super) pr_id: Option<String>,
    #[arg(long)]
    pub(super) title: Option<String>,
    #[arg(long, visible_alias = "body")]
    pub(super) description: Option<String>,
    #[arg(long)]
    pub(super) source: Option<String>,
    #[arg(long)]
    pub(super) destination: Option<String>,
    #[arg(long, default_value = "text")]
    pub(super) output: String,
}

#[derive(Debug, Args)]
pub(super) struct PrApproveArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long)]
    pub(super) id: Option<String>,
    #[arg(index = 1, value_name = "ID", conflicts_with = "id")]
    pub(super) pr_id: Option<String>,
    #[arg(long, default_value = "text")]
    pub(super) output: String,
}

#[derive(Debug, Args)]
pub(super) struct PrUnapproveArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long)]
    pub(super) id: Option<String>,
    #[arg(index = 1, value_name = "ID", conflicts_with = "id")]
    pub(super) pr_id: Option<String>,
    #[arg(long, default_value = "text")]
    pub(super) output: String,
}

#[derive(Debug, Args)]
pub(super) struct PrRequestChangesArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long)]
    pub(super) id: Option<String>,
    #[arg(index = 1, value_name = "ID", conflicts_with = "id")]
    pub(super) pr_id: Option<String>,
    #[arg(long, default_value = "text")]
    pub(super) output: String,
}

#[derive(Debug, Args)]
pub(super) struct PrRemoveRequestChangesArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long)]
    pub(super) id: Option<String>,
    #[arg(index = 1, value_name = "ID", conflicts_with = "id")]
    pub(super) pr_id: Option<String>,
    #[arg(long, default_value = "text")]
    pub(super) output: String,
}

#[derive(Debug, Args)]
pub(super) struct PrDeclineArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long)]
    pub(super) id: Option<String>,
    #[arg(index = 1, value_name = "ID", conflicts_with = "id")]
    pub(super) pr_id: Option<String>,
    #[arg(long, default_value = "text")]
    pub(super) output: String,
}

#[derive(Debug, Args)]
pub(super) struct PrCommentArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long, value_name = "PR_ID", help = "Pull request ID")]
    pub(super) id: Option<String>,
    #[arg(index = 1, value_name = "PR_ID", conflicts_with = "id")]
    pub(super) pr_id: Option<String>,
    /// Required comment text
    #[arg(long, visible_alias = "body")]
    pub(super) content: Option<String>,
    /// Parent comment ID for replies
    #[arg(long, conflicts_with_all = ["path", "from", "to"])]
    pub(super) parent: Option<String>,
    /// File path relative to the repository root
    #[arg(long)]
    path: Option<String>,
    /// Positive line number in the old file
    #[arg(long, value_name = "LINE", requires = "path", conflicts_with = "to")]
    from: Option<std::num::NonZeroU32>,
    /// Positive line number in the new file
    #[arg(long, value_name = "LINE", requires = "path")]
    to: Option<std::num::NonZeroU32>,
    #[arg(long, default_value = "text")]
    pub(super) output: String,
}

#[derive(Debug, Args)]
pub(super) struct PrCommentUpdateArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long, value_name = "PR_ID", help = "Pull request ID")]
    pub(super) id: Option<String>,
    #[arg(index = 1, value_name = "PR_ID", conflicts_with = "id")]
    pub(super) pr_id: Option<String>,
    #[arg(long, value_name = "COMMENT_ID")]
    pub(super) comment_id: Option<String>,
    #[arg(long, visible_alias = "body")]
    pub(super) content: Option<String>,
    #[arg(long, default_value = "text")]
    pub(super) output: String,
}

#[derive(Debug, Args)]
pub(super) struct PrCommentTargetArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long, value_name = "PR_ID", help = "Pull request ID")]
    pub(super) id: Option<String>,
    #[arg(index = 1, value_name = "PR_ID", conflicts_with = "id")]
    pub(super) pr_id: Option<String>,
    /// Required comment ID
    #[arg(long, value_name = "COMMENT_ID")]
    pub(super) comment_id: Option<String>,
    /// Output format (text or json)
    #[arg(long, default_value = "text")]
    pub(super) output: String,
}

#[derive(Debug, Args)]
pub(super) struct PrCommentsArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long, value_name = "PR_ID", help = "Pull request ID")]
    pub(super) id: Option<String>,
    #[arg(index = 1, value_name = "PR_ID", conflicts_with = "id")]
    pub(super) pr_id: Option<String>,
    #[arg(long, value_name = "COMMENT_ID")]
    pub(super) comment_id: Option<String>,
    #[arg(long, default_value = "table")]
    pub(super) output: String,
    #[arg(long, help = "Fetch all comment pages instead of the first page only")]
    pub(super) all: bool,
    #[arg(long)]
    pub(super) q: Option<String>,
    #[arg(long)]
    pub(super) sort: Option<String>,
    #[arg(long)]
    pub(super) fields: Option<String>,
    #[arg(long)]
    pub(super) json_fields: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct PrTaskArgs {
    #[command(subcommand)]
    command: Option<TaskCommands>,
}

#[derive(Debug, Args)]
struct TaskTarget {
    #[arg(long)]
    workspace: Option<String>,
    #[arg(long)]
    repo: Option<String>,
    /// Pull request ID
    #[arg(long, value_name = "PR_ID")]
    id: Option<String>,
    /// Pull request ID (omit when using --id)
    #[arg(index = 1, value_name = "PR_ID", conflicts_with = "id")]
    pr_id: Option<String>,
}

#[derive(Debug, Subcommand)]
enum TaskCommands {
    /// List review tasks on a pull request
    List {
        #[command(flatten)]
        target: TaskTarget,
        /// Follow all pages instead of returning the first page
        #[arg(long)]
        all: bool,
        /// Bitbucket Cloud API filter expression
        #[arg(long)]
        q: Option<String>,
        /// Bitbucket Cloud API sort expression
        #[arg(long)]
        sort: Option<String>,
        /// Bitbucket response fields (include next with --all)
        #[arg(long)]
        fields: Option<String>,
        /// Output format (table or json)
        #[arg(long, default_value = "table")]
        output: String,
    },
    /// Get one review task by ID
    #[command(visible_alias = "view")]
    Get {
        #[command(flatten)]
        target: TaskTarget,
        /// Required review task ID
        #[arg(long)]
        task_id: Option<String>,
        /// Bitbucket response fields
        #[arg(long)]
        fields: Option<String>,
        /// Output format (text or json)
        #[arg(long, default_value = "text")]
        output: String,
    },
    /// Create a review task, optionally linked to a comment
    Create {
        #[command(flatten)]
        target: TaskTarget,
        /// Required task text
        #[arg(long, visible_alias = "body")]
        content: Option<String>,
        /// Link the task to this comment
        #[arg(long)]
        comment_id: Option<String>,
        /// Output format (text or json)
        #[arg(long, default_value = "text")]
        output: String,
    },
    /// Change the task content, state or both
    #[command(visible_alias = "edit")]
    Update {
        #[command(flatten)]
        target: TaskTarget,
        /// Required review task ID
        #[arg(long)]
        task_id: Option<String>,
        /// New task text
        #[arg(long, visible_alias = "body")]
        content: Option<String>,
        /// Set RESOLVED to complete a task or UNRESOLVED to reopen it
        #[arg(long)]
        state: Option<String>,
        /// Output format (text or json)
        #[arg(long, default_value = "text")]
        output: String,
    },
    /// Delete a review task without prompting
    Delete {
        #[command(flatten)]
        target: TaskTarget,
        /// Required review task ID
        #[arg(long)]
        task_id: Option<String>,
        /// Output format (text or json)
        #[arg(long, default_value = "text")]
        output: String,
    },
}

#[derive(Debug, Args)]
pub(super) struct PrDiffArgs {
    /// Bitbucket workspace slug
    #[arg(long)]
    pub(super) workspace: Option<String>,
    /// Bitbucket repository slug
    #[arg(long)]
    pub(super) repo: Option<String>,
    /// Pull request ID
    #[arg(long)]
    pub(super) id: Option<String>,
    #[arg(index = 1, value_name = "ID", conflicts_with = "id")]
    pub(super) pr_id: Option<String>,
    /// Print changed file paths instead of the raw diff
    #[arg(long)]
    pub(super) name_only: bool,
    /// Output format
    #[arg(long, default_value = "text")]
    pub(super) output: String,
}

#[derive(Debug, Args)]
pub(super) struct PrDiffstatArgs {
    /// Bitbucket workspace slug
    #[arg(long)]
    pub(super) workspace: Option<String>,
    /// Bitbucket repository slug
    #[arg(long)]
    pub(super) repo: Option<String>,
    /// Pull request ID
    #[arg(long)]
    pub(super) id: Option<String>,
    #[arg(index = 1, value_name = "ID", conflicts_with = "id")]
    pub(super) pr_id: Option<String>,
    /// Output format
    #[arg(long, default_value = "table")]
    pub(super) output: String,
    /// Fetch all pages instead of the first page only
    #[arg(long)]
    pub(super) all: bool,
    /// Bitbucket Cloud API filter expression
    #[arg(long)]
    pub(super) q: Option<String>,
    /// Bitbucket Cloud API sort expression
    #[arg(long)]
    pub(super) sort: Option<String>,
    /// Bitbucket Cloud API partial-response fields
    #[arg(long)]
    pub(super) fields: Option<String>,
    /// Comma-separated fields to include in JSON output
    #[arg(long)]
    pub(super) json_fields: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct PrStatusesArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long)]
    pub(super) id: Option<String>,
    #[arg(index = 1, value_name = "ID", conflicts_with = "id")]
    pub(super) pr_id: Option<String>,
    #[arg(long, default_value = "table")]
    pub(super) output: String,
    #[arg(long)]
    pub(super) all: bool,
    #[arg(long)]
    pub(super) q: Option<String>,
    #[arg(long)]
    pub(super) sort: Option<String>,
    #[arg(long)]
    pub(super) fields: Option<String>,
    #[arg(long)]
    pub(super) json_fields: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct PrMergeabilityArgs {
    /// Bitbucket workspace slug
    #[arg(long)]
    pub(super) workspace: Option<String>,
    /// Bitbucket repository slug
    #[arg(long)]
    pub(super) repo: Option<String>,
    /// Pull request ID
    #[arg(long)]
    pub(super) id: Option<String>,
    /// Pull request ID (omit when using --id)
    #[arg(index = 1, value_name = "ID", conflicts_with = "id")]
    pub(super) pr_id: Option<String>,
    /// Output format (table or json)
    #[arg(long, default_value = "table")]
    pub(super) output: String,
    /// Exclude checks with 'type!="git_mergeability_check"' or 'check.kind!="maximum_commits_behind"'. Join both expressions with AND
    #[arg(long)]
    pub(super) q: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct PrActivityArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long)]
    pub(super) id: Option<String>,
    #[arg(index = 1, value_name = "ID", conflicts_with = "id")]
    pub(super) pr_id: Option<String>,
    #[arg(long, default_value = "table")]
    pub(super) output: String,
    #[arg(long)]
    pub(super) all: bool,
    #[arg(long)]
    pub(super) q: Option<String>,
    #[arg(long)]
    pub(super) sort: Option<String>,
    #[arg(long)]
    pub(super) fields: Option<String>,
    #[arg(long)]
    pub(super) json_fields: Option<String>,
}

fn parse_positive_usize(value: &str) -> Result<usize, String> {
    let parsed = value
        .parse::<usize>()
        .map_err(|_| "must be a positive integer".to_string())?;
    if parsed == 0 {
        return Err("must be greater than zero".to_string());
    }
    Ok(parsed)
}

fn comment_target_request(
    args: PrCommentTargetArgs,
    profile: Option<String>,
) -> PrCommentTargetRequest {
    PrCommentTargetRequest {
        workspace: args.workspace,
        repo: args.repo,
        id: resolve_pr_id(args.id, args.pr_id),
        comment_id: args.comment_id,
        profile,
        output: args.output,
    }
}

fn task_request(args: PrTaskArgs, profile: Option<String>) -> PrRequest {
    let Some(command) = args.command else {
        return PrRequest::TaskHelp;
    };
    let (target, output, action) = match command {
        TaskCommands::List {
            target,
            all,
            q,
            sort,
            fields,
            output,
        } => (
            target,
            output,
            PrTaskAction::List {
                all,
                q,
                sort,
                fields,
            },
        ),
        TaskCommands::Get {
            target,
            task_id,
            fields,
            output,
        } => (target, output, PrTaskAction::Get { task_id, fields }),
        TaskCommands::Create {
            target,
            content,
            comment_id,
            output,
        } => (
            target,
            output,
            PrTaskAction::Create {
                content,
                comment_id,
            },
        ),
        TaskCommands::Update {
            target,
            task_id,
            content,
            state,
            output,
        } => (
            target,
            output,
            PrTaskAction::Update {
                task_id,
                content,
                state,
            },
        ),
        TaskCommands::Delete {
            target,
            task_id,
            output,
        } => (target, output, PrTaskAction::Delete { task_id }),
    };
    PrRequest::Task(PrTaskRequest {
        workspace: target.workspace,
        repo: target.repo,
        id: resolve_pr_id(target.id, target.pr_id),
        profile,
        output,
        action,
    })
}

fn resolve_pr_id(id: Option<String>, pr_id: Option<String>) -> Option<String> {
    id.or(pr_id)
}

pub(super) fn map_request(command: Option<PrCommands>, profile: Option<String>) -> Request {
    Request::Pr(match command {
        None => PrRequest::Help,
        Some(PrCommands::List(args)) => PrRequest::List(PrListRequest {
            workspace: args.workspace,
            repo: args.repo,
            output: args.output,
            all: args.all,
            limit: args.limit,
            profile,
            states: args.states,
            q: args.q,
            sort: args.sort,
            fields: args.fields,
            json_fields: args.json_fields,
        }),
        Some(PrCommands::Create(args)) => PrRequest::Create(PrCreateRequest {
            workspace: args.workspace,
            repo: args.repo,
            title: args.title,
            source: args.source,
            source_repo: args.source_repo,
            destination: args.destination,
            draft: args.draft,
            reviewers: args.reviewers,
            description: args.description,
            close_branch: args.close_branch,
            profile,
            output: args.output,
        }),
        Some(PrCommands::Merge(args)) => PrRequest::Merge(PrMergeRequest {
            workspace: args.workspace,
            repo: args.repo,
            id: resolve_pr_id(args.id, args.pr_id),
            message: args.message,
            strategy: args.strategy,
            close_branch: args.close_branch,
            profile,
            output: args.output,
        }),
        Some(PrCommands::MergeStatus(args)) => args.into_request(profile),
        Some(PrCommands::MergeQueue(args)) => args.into_request(profile),
        Some(PrCommands::Get(args)) => PrRequest::Get(PrGetRequest {
            workspace: args.workspace,
            repo: args.repo,
            id: resolve_pr_id(args.id, args.pr_id),
            profile,
            output: args.output,
            fields: args.fields,
            json_fields: args.json_fields,
        }),
        Some(PrCommands::Update(args)) => PrRequest::Update(PrUpdateRequest {
            workspace: args.workspace,
            repo: args.repo,
            id: resolve_pr_id(args.id, args.pr_id),
            title: args.title,
            description: args.description,
            source: args.source,
            destination: args.destination,
            profile,
            output: args.output,
        }),
        Some(PrCommands::Approve(args)) => PrRequest::Approve(PrApproveRequest {
            workspace: args.workspace,
            repo: args.repo,
            id: resolve_pr_id(args.id, args.pr_id),
            profile,
            output: args.output,
        }),
        Some(PrCommands::Unapprove(args)) => PrRequest::Unapprove(PrUnapproveRequest {
            workspace: args.workspace,
            repo: args.repo,
            id: resolve_pr_id(args.id, args.pr_id),
            profile,
            output: args.output,
        }),
        Some(PrCommands::RequestChanges(args)) => {
            PrRequest::RequestChanges(PrRequestChangesRequest {
                workspace: args.workspace,
                repo: args.repo,
                id: resolve_pr_id(args.id, args.pr_id),
                profile,
                output: args.output,
            })
        }
        Some(PrCommands::RemoveRequestChanges(args)) => {
            PrRequest::RemoveRequestChanges(PrRemoveRequestChangesRequest {
                workspace: args.workspace,
                repo: args.repo,
                id: resolve_pr_id(args.id, args.pr_id),
                profile,
                output: args.output,
            })
        }
        Some(PrCommands::Decline(args)) => PrRequest::Decline(PrDeclineRequest {
            workspace: args.workspace,
            repo: args.repo,
            id: resolve_pr_id(args.id, args.pr_id),
            profile,
            output: args.output,
        }),
        Some(PrCommands::Comment(args)) => PrRequest::Comment(PrCommentRequest {
            workspace: args.workspace,
            repo: args.repo,
            id: resolve_pr_id(args.id, args.pr_id),
            content: args.content,
            parent: args.parent,
            path: args.path,
            from: args.from,
            to: args.to,
            profile,
            output: args.output,
        }),
        Some(PrCommands::CommentUpdate(args)) => PrRequest::CommentUpdate(PrCommentUpdateRequest {
            workspace: args.workspace,
            repo: args.repo,
            id: resolve_pr_id(args.id, args.pr_id),
            comment_id: args.comment_id,
            content: args.content,
            profile,
            output: args.output,
        }),
        Some(PrCommands::CommentDelete(args)) => {
            PrRequest::CommentDelete(comment_target_request(args, profile))
        }
        Some(PrCommands::CommentResolve(args)) => {
            PrRequest::CommentResolve(comment_target_request(args, profile))
        }
        Some(PrCommands::CommentReopen(args)) => {
            PrRequest::CommentReopen(comment_target_request(args, profile))
        }
        Some(PrCommands::Task(args)) => task_request(args, profile),
        Some(PrCommands::Comments(args)) => PrRequest::Comments(PrCommentsRequest {
            workspace: args.workspace,
            repo: args.repo,
            id: resolve_pr_id(args.id, args.pr_id),
            comment_id: args.comment_id,
            output: args.output,
            all: args.all,
            profile,
            q: args.q,
            sort: args.sort,
            fields: args.fields,
            json_fields: args.json_fields,
        }),
        Some(PrCommands::Diff(args)) => PrRequest::Diff(PrDiffRequest {
            workspace: args.workspace,
            repo: args.repo,
            id: resolve_pr_id(args.id, args.pr_id),
            profile,
            output: args.output,
            name_only: args.name_only,
        }),
        Some(PrCommands::Diffstat(args)) => PrRequest::Diffstat(PrDiffstatRequest {
            workspace: args.workspace,
            repo: args.repo,
            id: resolve_pr_id(args.id, args.pr_id),
            output: args.output,
            all: args.all,
            profile,
            q: args.q,
            sort: args.sort,
            fields: args.fields,
            json_fields: args.json_fields,
        }),
        Some(PrCommands::Statuses(args)) => PrRequest::Statuses(PrStatusesRequest {
            workspace: args.workspace,
            repo: args.repo,
            id: resolve_pr_id(args.id, args.pr_id),
            output: args.output,
            all: args.all,
            profile,
            q: args.q,
            sort: args.sort,
            fields: args.fields,
            json_fields: args.json_fields,
        }),
        Some(PrCommands::Mergeability(args)) => PrRequest::Mergeability(PrMergeabilityRequest {
            workspace: args.workspace,
            repo: args.repo,
            id: resolve_pr_id(args.id, args.pr_id),
            profile,
            output: args.output,
            q: args.q,
        }),
        Some(PrCommands::Activity(args)) => PrRequest::Activity(PrActivityRequest {
            workspace: args.workspace,
            repo: args.repo,
            id: resolve_pr_id(args.id, args.pr_id),
            output: args.output,
            all: args.all,
            profile,
            q: args.q,
            sort: args.sort,
            fields: args.fields,
            json_fields: args.json_fields,
        }),
    })
}
