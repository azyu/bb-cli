use bb_core::{
    CommitPageOptions, CommitReadAction, CommitReadRequest, CommitReportAction,
    CommitReportRequest, CommitRequest, CommitReviewAction, CommitReviewRequest,
    CommitStatusAction, CommitStatusRequest, Request,
};
use clap::{Args, Subcommand};

mod annotation;

#[derive(Debug, Subcommand)]
pub(super) enum CommitCommands {
    /// List repository history across all branches and tags or from one revision
    #[command(after_help = "Example\n  bb commit list --revision feature/widgets --limit 10")]
    List {
        #[command(flatten)]
        target: ReadTarget,
        /// Start at a commit hash, branch or tag (use the original name, including slashes)
        #[arg(long)]
        revision: Option<String>,
        #[command(flatten)]
        page: PageArgs,
    },
    /// Show one commit by hexadecimal hash
    #[command(
        visible_alias = "view",
        after_help = "Example\n  bb commit get 110daa97 --output json"
    )]
    Get {
        #[command(flatten)]
        target: ReadTarget,
        sha: String,
        /// Bitbucket API partial-response fields
        #[arg(long)]
        fields: Option<String>,
        /// Comma-separated fields to keep in JSON output
        #[arg(long)]
        json_fields: Option<String>,
        #[arg(long, value_name = "text|json", default_value = "text")]
        output: String,
    },
    /// Write raw diff bytes to stdout
    #[command(
        after_help = "Cloud puts the source first, opposite to git diff. The diff endpoint defaults to --topic true.\n\nExample\n  bb commit diff 3a8b42..9ff173 --topic false"
    )]
    Diff(DiffArgs),
    /// List changed files and line counts
    #[command(
        after_help = "Cloud puts the source first, opposite to git diff. Omit --topic to use the server default.\n\nExample\n  bb commit diffstat 3a8b42..9ff173 --all"
    )]
    Diffstat {
        #[command(flatten)]
        diff: DiffArgs,
        #[command(flatten)]
        page: PageArgs,
    },
    /// Write raw patch bytes or a series of source-side patches to stdout
    #[command(after_help = "Example\n  bb commit patch 3a8b42..9ff173")]
    Patch(Comparison),
    /// Manage comments on a specific commit
    Comment {
        #[command(subcommand)]
        command: Option<CommentCommands>,
    },
    /// Approve a commit as the authenticated user
    Approve(ReviewArgs),
    /// Withdraw your approval of a commit
    Unapprove(ReviewArgs),
    /// Manage Code Insights reports on a commit
    Report {
        #[command(subcommand)]
        command: Option<ReportCommands>,
    },
    /// Manage build statuses on a commit
    Status {
        #[command(subcommand)]
        command: Option<StatusCommands>,
    },
}

#[derive(Debug, Args)]
pub(super) struct ReadTarget {
    #[arg(long)]
    workspace: Option<String>,
    #[arg(long)]
    repo: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct PageArgs {
    /// Fetch every page (default is the first page)
    #[arg(long)]
    all: bool,
    /// Maximum number of items across pages (positive, conflicts with --all)
    #[arg(short = 'L', long, value_name = "N", conflicts_with = "all")]
    limit: Option<std::num::NonZeroUsize>,
    /// Bitbucket API partial-response fields (include next with --all or --limit)
    #[arg(long)]
    fields: Option<String>,
    /// Comma-separated fields to keep in JSON output
    #[arg(long)]
    json_fields: Option<String>,
    #[arg(long, value_name = "table|json", default_value = "table")]
    output: String,
}

impl From<PageArgs> for CommitPageOptions {
    fn from(args: PageArgs) -> Self {
        Self {
            all: args.all,
            limit: args.limit.map(std::num::NonZeroUsize::get),
            fields: args.fields,
            json_fields: args.json_fields,
            output: args.output,
        }
    }
}

#[derive(Debug, Args)]
pub(super) struct Comparison {
    #[command(flatten)]
    target: ReadTarget,
    /// One revision against its first parent, or SOURCE..DESTINATION
    spec: String,
}

#[derive(Debug, Args)]
pub(super) struct DiffArgs {
    #[command(flatten)]
    comparison: Comparison,
    /// Compare the source against the merge base (true) or the destination (false)
    #[arg(long)]
    topic: Option<bool>,
}

#[derive(Debug, Args)]
pub(super) struct ReviewArgs {
    #[command(flatten)]
    target: CommitTarget,
    #[arg(long, default_value = "text", value_name = "text|json")]
    output: String,
}

#[derive(Debug, Args)]
pub(super) struct CommentTarget {
    #[command(flatten)]
    review: ReviewArgs,
    /// Positive ID from commit comment list (required)
    #[arg(long)]
    comment_id: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct CommentBody {
    /// Comment text with original whitespace
    #[arg(long, visible_alias = "body", conflicts_with = "input")]
    content: Option<String>,
    /// Read plain UTF-8 text from a file or "-" for stdin
    #[arg(long, value_name = "FILE")]
    input: Option<std::path::PathBuf>,
}

#[derive(Debug, Subcommand)]
pub(super) enum CommentCommands {
    /// List commit comments, oldest first by default
    List {
        #[command(flatten)]
        target: CommitTarget,
        /// Follow every page instead of returning only the first
        #[arg(long)]
        all: bool,
        /// Bitbucket filter expression
        #[arg(long)]
        q: Option<String>,
        /// Bitbucket sort expression (use --sort=-created_on for newest first)
        #[arg(long)]
        sort: Option<String>,
        /// API response fields (include next with --all)
        #[arg(long)]
        fields: Option<String>,
        #[arg(long, default_value = "table", value_name = "table|json")]
        output: String,
    },
    /// Show one commit comment
    #[command(visible_alias = "view")]
    Get {
        #[command(flatten)]
        item: CommentTarget,
        /// API response fields
        #[arg(long)]
        fields: Option<String>,
    },
    /// Post a comment or reply using --content or --input
    Create {
        #[command(flatten)]
        review: ReviewArgs,
        #[command(flatten)]
        body: CommentBody,
        /// Reply to this positive comment ID
        #[arg(long, value_name = "COMMENT_ID")]
        parent: Option<String>,
    },
    /// Replace the comment text using --content or --input
    #[command(visible_alias = "edit")]
    Update {
        #[command(flatten)]
        item: CommentTarget,
        #[command(flatten)]
        body: CommentBody,
    },
    /// Delete a commit comment without prompting
    Delete(CommentTarget),
}

#[derive(Debug, Subcommand)]
pub(super) enum ReportCommands {
    /// List reports on a commit
    List(ReportListArgs),
    /// Get a report
    Get(ReportGetArgs),
    /// Create or update a report from a JSON body
    Put(ReportPutArgs),
    /// Delete a report
    Delete(ReportDeleteArgs),
    /// Manage findings on an existing Code Insights report
    Annotation(annotation::AnnotationArgs),
}

#[derive(Debug, Subcommand)]
pub(super) enum StatusCommands {
    /// List commit statuses
    List(StatusListArgs),
    /// Get a build status by key
    #[command(visible_alias = "view")]
    Get(StatusGetArgs),
    /// Create a build status on a commit
    Create(StatusCreateArgs),
    /// Update a build status by key
    #[command(visible_alias = "edit")]
    Update(StatusUpdateArgs),
}

#[derive(Debug, Args)]
pub(super) struct CommitTarget {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    /// Hexadecimal commit hash (required)
    #[arg(long, value_name = "SHA")]
    pub(super) commit: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct ReportListArgs {
    #[command(flatten)]
    pub(super) target: CommitTarget,
    #[arg(long, default_value = "table")]
    pub(super) output: String,
    #[arg(long)]
    pub(super) all: bool,
    #[arg(long)]
    pub(super) fields: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct ReportGetArgs {
    #[command(flatten)]
    pub(super) target: CommitTarget,
    /// Report id (external id or UUID)
    #[arg(long)]
    pub(super) id: Option<String>,
    #[arg(long, default_value = "text")]
    pub(super) output: String,
    #[arg(long)]
    pub(super) fields: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct ReportPutArgs {
    #[command(flatten)]
    pub(super) target: CommitTarget,
    /// Report id (external id or UUID)
    #[arg(long)]
    pub(super) id: Option<String>,
    /// Report JSON body file ("-" for stdin)
    #[arg(long)]
    pub(super) input: Option<String>,
    #[arg(long, default_value = "text")]
    pub(super) output: String,
}

#[derive(Debug, Args)]
pub(super) struct ReportDeleteArgs {
    #[command(flatten)]
    pub(super) target: CommitTarget,
    /// Report id (external id or UUID)
    #[arg(long)]
    pub(super) id: Option<String>,
    #[arg(long, default_value = "text")]
    pub(super) output: String,
}

#[derive(Debug, Args)]
pub(super) struct StatusListArgs {
    #[command(flatten)]
    pub(super) target: CommitTarget,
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
pub(super) struct StatusGetArgs {
    #[command(flatten)]
    pub(super) target: CommitTarget,
    /// Build status key
    #[arg(long)]
    pub(super) key: Option<String>,
    #[arg(long, default_value = "text")]
    pub(super) output: String,
    #[arg(long)]
    pub(super) fields: Option<String>,
    #[arg(long)]
    pub(super) json_fields: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct StatusCreateArgs {
    #[command(flatten)]
    pub(super) target: CommitTarget,
    /// Build status key
    #[arg(long, conflicts_with = "input")]
    pub(super) key: Option<String>,
    /// Build status state: INPROGRESS, SUCCESSFUL, FAILED, or STOPPED
    #[arg(long, conflicts_with = "input")]
    pub(super) state: Option<String>,
    /// URL linking to the build result
    #[arg(long, conflicts_with = "input")]
    pub(super) url: Option<String>,
    /// Display name for the build status
    #[arg(long, conflicts_with = "input")]
    pub(super) name: Option<String>,
    /// Short description of the build status
    #[arg(long, conflicts_with = "input")]
    pub(super) description: Option<String>,
    /// Branch or ref name associated with the build
    #[arg(long, conflicts_with = "input")]
    pub(super) refname: Option<String>,
    /// Build status JSON body file ("-" for stdin)
    #[arg(long, conflicts_with_all = ["key", "state", "url", "name", "description", "refname"])]
    pub(super) input: Option<String>,
    #[arg(long, default_value = "text")]
    pub(super) output: String,
}

#[derive(Debug, Args)]
pub(super) struct StatusUpdateArgs {
    #[command(flatten)]
    pub(super) target: CommitTarget,
    /// Build status key
    #[arg(long)]
    pub(super) key: Option<String>,
    /// Build status state: INPROGRESS, SUCCESSFUL, FAILED, or STOPPED
    #[arg(long, conflicts_with = "input")]
    pub(super) state: Option<String>,
    /// URL linking to the build result
    #[arg(long, conflicts_with = "input")]
    pub(super) url: Option<String>,
    /// Display name for the build status
    #[arg(long, conflicts_with = "input")]
    pub(super) name: Option<String>,
    /// Short description of the build status
    #[arg(long, conflicts_with = "input")]
    pub(super) description: Option<String>,
    /// Branch or ref name associated with the build
    #[arg(long, conflicts_with = "input")]
    pub(super) refname: Option<String>,
    /// Build status JSON body file ("-" for stdin)
    #[arg(long, conflicts_with_all = ["state", "url", "name", "description", "refname"])]
    pub(super) input: Option<String>,
    #[arg(long, default_value = "text")]
    pub(super) output: String,
}

pub(super) fn map_request(command: Option<CommitCommands>, profile: Option<String>) -> Request {
    let Some(command) = command else {
        return Request::Commit(CommitRequest::Help);
    };
    let (target, action) = match command {
        CommitCommands::List {
            target,
            revision,
            page,
        } => (
            target,
            CommitReadAction::List {
                revision,
                page: page.into(),
            },
        ),
        CommitCommands::Get {
            target,
            sha,
            fields,
            json_fields,
            output,
        } => (
            target,
            CommitReadAction::Get {
                sha,
                fields,
                json_fields,
                output,
            },
        ),
        CommitCommands::Diff(diff) => (
            diff.comparison.target,
            CommitReadAction::Diff {
                spec: diff.comparison.spec,
                topic: diff.topic,
            },
        ),
        CommitCommands::Diffstat { diff, page } => (
            diff.comparison.target,
            CommitReadAction::Diffstat {
                spec: diff.comparison.spec,
                topic: diff.topic,
                page: page.into(),
            },
        ),
        CommitCommands::Patch(Comparison { target, spec }) => {
            (target, CommitReadAction::Patch { spec })
        }
        CommitCommands::Comment { command } => return map_comment_request(command, profile),
        CommitCommands::Approve(args) => return args.request(CommitReviewAction::Approve, profile),
        CommitCommands::Unapprove(args) => {
            return args.request(CommitReviewAction::Unapprove, profile);
        }
        CommitCommands::Report { command } => return map_report_request(command, profile),
        CommitCommands::Status { command } => return map_status_request(command, profile),
    };
    Request::Commit(CommitRequest::Read(CommitReadRequest {
        workspace: target.workspace,
        repo: target.repo,
        profile,
        action,
    }))
}

impl ReviewArgs {
    fn request(self, action: CommitReviewAction, profile: Option<String>) -> Request {
        Request::Commit(CommitRequest::Review(CommitReviewRequest {
            workspace: self.target.workspace,
            repo: self.target.repo,
            commit: self.target.commit,
            profile,
            output: self.output,
            action,
        }))
    }
}

fn map_comment_request(command: Option<CommentCommands>, profile: Option<String>) -> Request {
    let Some(command) = command else {
        return Request::Commit(CommitRequest::CommentHelp);
    };
    let (review, action) = match command {
        CommentCommands::List {
            target,
            all,
            q,
            sort,
            fields,
            output,
        } => (
            ReviewArgs { target, output },
            CommitReviewAction::List {
                all,
                q,
                sort,
                fields,
            },
        ),
        CommentCommands::Get { item, fields } => (
            item.review,
            CommitReviewAction::Get {
                comment_id: item.comment_id,
                fields,
            },
        ),
        CommentCommands::Create {
            review,
            body,
            parent,
        } => (
            review,
            CommitReviewAction::Create {
                content: body.content,
                input: body.input,
                parent,
            },
        ),
        CommentCommands::Update { item, body } => (
            item.review,
            CommitReviewAction::Update {
                comment_id: item.comment_id,
                content: body.content,
                input: body.input,
            },
        ),
        CommentCommands::Delete(item) => (
            item.review,
            CommitReviewAction::Delete {
                comment_id: item.comment_id,
            },
        ),
    };
    review.request(action, profile)
}

fn map_report_request(command: Option<ReportCommands>, profile: Option<String>) -> Request {
    let Some(command) = command else {
        return Request::Commit(CommitRequest::ReportHelp);
    };
    let (action, target, id, input, output, all, fields) = match command {
        ReportCommands::Annotation(args) => return Request::Commit(args.into_request(profile)),
        ReportCommands::List(args) => (
            CommitReportAction::List,
            args.target,
            None,
            None,
            args.output,
            args.all,
            args.fields,
        ),
        ReportCommands::Get(args) => (
            CommitReportAction::Get,
            args.target,
            args.id,
            None,
            args.output,
            false,
            args.fields,
        ),
        ReportCommands::Put(args) => (
            CommitReportAction::Put,
            args.target,
            args.id,
            args.input,
            args.output,
            false,
            None,
        ),
        ReportCommands::Delete(args) => (
            CommitReportAction::Delete,
            args.target,
            args.id,
            None,
            args.output,
            false,
            None,
        ),
    };
    Request::Commit(CommitRequest::Report(CommitReportRequest {
        action,
        workspace: target.workspace,
        repo: target.repo,
        commit: target.commit,
        id,
        input,
        output,
        all,
        fields,
        profile,
    }))
}

fn map_status_request(command: Option<StatusCommands>, profile: Option<String>) -> Request {
    let Some(command) = command else {
        return Request::Commit(CommitRequest::StatusHelp);
    };
    let request = match command {
        StatusCommands::List(args) => CommitStatusRequest {
            action: CommitStatusAction::List,
            workspace: args.target.workspace,
            repo: args.target.repo,
            commit: args.target.commit,
            key: None,
            state: None,
            url: None,
            name: None,
            description: None,
            refname: None,
            input: None,
            output: args.output,
            all: args.all,
            q: args.q,
            sort: args.sort,
            fields: args.fields,
            json_fields: args.json_fields,
            profile,
        },
        StatusCommands::Get(args) => CommitStatusRequest {
            action: CommitStatusAction::Get,
            workspace: args.target.workspace,
            repo: args.target.repo,
            commit: args.target.commit,
            key: args.key,
            state: None,
            url: None,
            name: None,
            description: None,
            refname: None,
            input: None,
            output: args.output,
            all: false,
            q: None,
            sort: None,
            fields: args.fields,
            json_fields: args.json_fields,
            profile,
        },
        StatusCommands::Create(args) => CommitStatusRequest {
            action: CommitStatusAction::Create,
            workspace: args.target.workspace,
            repo: args.target.repo,
            commit: args.target.commit,
            key: args.key,
            state: args.state,
            url: args.url,
            name: args.name,
            description: args.description,
            refname: args.refname,
            input: args.input,
            output: args.output,
            all: false,
            q: None,
            sort: None,
            fields: None,
            json_fields: None,
            profile,
        },
        StatusCommands::Update(args) => CommitStatusRequest {
            action: CommitStatusAction::Update,
            workspace: args.target.workspace,
            repo: args.target.repo,
            commit: args.target.commit,
            key: args.key,
            state: args.state,
            url: args.url,
            name: args.name,
            description: args.description,
            refname: args.refname,
            input: args.input,
            output: args.output,
            all: false,
            q: None,
            sort: None,
            fields: None,
            json_fields: None,
            profile,
        },
    };
    Request::Commit(CommitRequest::Status(request))
}
