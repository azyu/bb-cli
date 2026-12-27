use bb_core::{RefAction, RefKind, RefRequest, Request};
use clap::{Args, Subcommand};

pub(super) type BranchArgs = RefArgs<CreateArgs>;
pub(super) type TagArgs = RefArgs<CreateTagArgs>;

#[derive(Debug, Args)]
pub(super) struct RefArgs<C: Args> {
    /// Bitbucket workspace slug
    #[arg(long, global = true)]
    workspace: Option<String>,
    /// Repository slug
    #[arg(long, global = true)]
    repo: Option<String>,
    #[command(subcommand)]
    command: Option<RefCommand<C>>,
}

#[derive(Debug, Subcommand)]
enum RefCommand<C: Args> {
    /// List names and target commits
    List {
        /// Fetch all pages instead of the first page only
        #[arg(long)]
        all: bool,
        /// Bitbucket filter expression
        #[arg(long)]
        q: Option<String>,
        /// Sort expression (use name for natural ordering)
        #[arg(long)]
        sort: Option<String>,
        /// API response fields (include next with --all)
        #[arg(long)]
        fields: Option<String>,
        #[arg(long, value_name = "table|json", default_value = "table")]
        output: String,
    },
    /// Show one ref and its target commit
    #[command(visible_alias = "view")]
    Get {
        #[command(flatten)]
        item: NamedRef,
        /// Bitbucket Cloud API partial-response fields
        #[arg(long)]
        fields: Option<String>,
    },
    /// Create a ref at an explicit revision
    Create(C),
    /// Delete one named ref from Bitbucket without prompting
    Delete(NamedRef),
}

#[derive(Debug, Args)]
struct NamedRef {
    /// Exact name, such as feature/one, without a refs/heads/ or refs/tags/ prefix
    name: String,
    #[arg(long, value_name = "text|json", default_value = "text")]
    output: String,
}

#[derive(Debug, Args)]
pub(super) struct CreateArgs {
    #[command(flatten)]
    item: NamedRef,
    /// Target revision to send as target.hash (prefer a full commit hash)
    #[arg(long, value_name = "REVISION")]
    target: String,
}

#[derive(Debug, Args)]
pub(super) struct CreateTagArgs {
    #[command(flatten)]
    create: CreateArgs,
    /// Tag annotation (Bitbucket supplies a default when omitted or empty)
    #[arg(long)]
    message: Option<String>,
}

pub(super) fn branch_request(args: BranchArgs, profile: Option<String>) -> Request {
    args.into_request(RefKind::Branch, profile, |create| (create, None))
}

pub(super) fn tag_request(args: TagArgs, profile: Option<String>) -> Request {
    args.into_request(RefKind::Tag, profile, |tag| (tag.create, tag.message))
}

impl<C: Args> RefArgs<C> {
    fn into_request(
        self,
        kind: RefKind,
        profile: Option<String>,
        create: impl FnOnce(C) -> (CreateArgs, Option<String>),
    ) -> Request {
        let (action, output) = match self.command {
            None => return Request::RefHelp(kind),
            Some(RefCommand::List {
                all,
                q,
                sort,
                fields,
                output,
            }) => (
                RefAction::List {
                    all,
                    q,
                    sort,
                    fields,
                },
                output,
            ),
            Some(RefCommand::Get { item, fields }) => (
                RefAction::Get {
                    name: item.name,
                    fields,
                },
                item.output,
            ),
            Some(RefCommand::Create(args)) => {
                let (CreateArgs { item, target }, message) = create(args);
                (
                    RefAction::Create {
                        name: item.name,
                        target,
                        message,
                    },
                    item.output,
                )
            }
            Some(RefCommand::Delete(item)) => (RefAction::Delete { name: item.name }, item.output),
        };
        Request::Ref(RefRequest {
            kind,
            workspace: self.workspace,
            repo: self.repo,
            profile,
            output,
            action,
        })
    }
}
