use std::collections::HashSet;
use std::ffi::OsString;

use bb_core::{AuthRequest, Request};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};

mod api;
mod auth;
mod commit;
mod deployment;
mod keys;
mod permission;
mod pipeline;
mod pr;
mod project;
mod refs;
mod repo;
mod repository;
mod search;
mod snippet;
mod webhook;

#[cfg(test)]
mod tests;

const STDIN_TOKEN_SENTINEL: &str = bb_core::runtime::STDIN_TOKEN_SENTINEL;

#[derive(Debug, Parser)]
#[command(
    name = "bb",
    disable_version_flag = true,
    disable_help_subcommand = true
)]
struct Cli {
    #[arg(short = 'v', long = "version", global = true)]
    pub version: bool,

    /// Select WORKSPACE/REPO instead of --workspace and --repo
    #[arg(
        short = 'R',
        long = "repository",
        global = true,
        value_name = "WORKSPACE/REPO",
        value_parser = repository::parse_repository_target
    )]
    repository: Option<repository::RepositoryTarget>,

    /// Authentication profile name
    #[arg(long, global = true, value_name = "NAME")]
    profile: Option<String>,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Authenticate and manage saved profiles
    Auth {
        #[command(subcommand)]
        command: Option<auth::AuthCommands>,
    },
    /// Call the Bitbucket Cloud REST API directly
    #[command(
        override_usage = "bb api [OPTIONS] <ENDPOINT>",
        after_help = "Use a relative API path or an absolute URL on the configured API origin.\n\
            For uploads, use an endpoint without a query or fragment. Omit --input and --paginate.\n\
            Uploads to Downloads replace files with the same name. An empty HTTP 201 prints nothing.\n\n\
            Examples:\n  bb api repositories/acme/widgets/pullrequests --paginate --fields values.id,next\n  bb api repositories/acme/widgets/src --method POST --file docs/guide.md=guide.md --branch docs --message \"Update guide\"\n  bb api repositories/acme/widgets/downloads --method POST --file app.zip --file checksums.txt"
    )]
    Api(api::ApiArgs),
    /// Work with Bitbucket repositories
    #[command(
        after_help = "Use --workspace alone for list. Select one repository with -R WORKSPACE/REPO or both --workspace and --repo. Specify both values explicitly for repo create, repo delete, repo permission and repo deploy-key.\n\nExamples:\n  bb repo list --workspace acme\n  bb repo create -R acme/widgets --project-key APP\n  bb repo get -R acme/widgets\n  bb repo update -R acme/widgets --description \"Widget library\"\n  bb repo fork create -R acme/widgets --name widgets-fork\n  bb repo fork list -R acme/widgets --all"
    )]
    Repo {
        #[command(subcommand)]
        command: Option<repo::RepoCommands>,
    },
    /// Manage projects in a Bitbucket Cloud workspace
    #[command(
        after_help = "Use the project key shown by list. Supply --workspace for delete, permission and deploy-key. Other commands can infer the workspace from the local Bitbucket origin. For deletion, repeat WORKSPACE/KEY with --confirm.\n\nExamples:\n  bb project list --workspace acme --all\n  bb project create --workspace acme --key APP --name Apps\n  bb project get APP --workspace acme\n  bb project update APP --workspace acme --description \"Mobile apps\""
    )]
    Project(project::ProjectArgs),
    /// Manage SSH public keys on an explicit Bitbucket user account
    #[command(
        after_help = "Pass --user with the account ID or brace-wrapped account UUID. Use the key UUID from list for one key.\n\nExamples:\n  bb ssh-key list --user 557058:12345 --all\n  bb ssh-key add --user 557058:12345 --input laptop.pub --label Laptop\n  bb ssh-key delete cef87f8d-59c1-4144-8872-113344556677 --user 557058:12345 --confirm user/557058:12345/cef87f8d-59c1-4144-8872-113344556677"
    )]
    SshKey {
        #[command(subcommand)]
        command: Option<keys::UserCommand>,
    },
    /// Manage repository or workspace webhooks on Bitbucket Cloud
    #[command(
        after_help = "Select a repository with -R WORKSPACE/REPO or both --workspace and --repo.\nUse --workspace alone for the entire workspace. Git inference is disabled.\nCommand output never includes the callback URL. The CLI never visits it.\n\nExamples:\n  bb webhook list -R acme/widgets --all\n  bb webhook list --workspace acme --output json\n  bb webhook create -R acme/widgets --url https://example.org/events --description Builds --active false --event repo:push"
    )]
    Webhook(webhook::WebhookArgs),
    /// Manage repository branches on Bitbucket Cloud
    #[command(
        after_help = "Examples:\n  bb branch list --all -R acme/widgets\n  bb branch create feature/one --target main"
    )]
    Branch(refs::BranchArgs),
    /// Manage repository tags on Bitbucket Cloud
    #[command(
        after_help = "Examples:\n  bb tag get v1.0 -R acme/widgets --output json\n  bb tag create v1.0 --target 1234abcd --message \"Release 1.0\""
    )]
    Tag(refs::TagArgs),
    /// Search a Bitbucket workspace
    Search {
        #[command(subcommand)]
        command: Option<search::SearchCommands>,
    },
    /// Work with workspace snippets
    Snippet(snippet::SnippetArgs),
    /// Work with pull requests
    Pr {
        #[command(subcommand)]
        command: Option<pr::PrCommands>,
    },
    /// Inspect and run Pipelines
    Pipeline {
        #[command(subcommand)]
        command: Option<pipeline::PipelineCommands>,
    },
    /// Inspect deployments and manage deployment environments
    #[command(
        after_help = "Use -R WORKSPACE/REPO or the local Bitbucket origin. Reads need read:pipeline:bitbucket (API tokens) or pipeline (access tokens).\n\nExamples:\n  bb deployment list -R acme/widgets --all --output json\n  bb deployment environment list -R acme/widgets"
    )]
    Deployment(deployment::DeploymentArgs),
    /// Inspect history and comparisons, review commits and manage reports and build statuses
    Commit {
        #[command(subcommand)]
        command: Option<commit::CommitCommands>,
    },
    /// Generate shell completion scripts
    Completion(CompletionArgs),
    /// Show build version metadata
    Version,
    /// Print the agent skill (Markdown) for coding agents
    Skill,
}

#[derive(Debug, clap::Args)]
struct CompletionArgs {
    /// Target shell (bash, zsh, fish, or powershell)
    pub shell: Option<String>,
}

pub fn parse_from<I, T>(args: I) -> Result<Request, clap::Error>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString>,
{
    let normalized = normalize_args(args.into_iter().map(Into::into).collect());
    if normalized.len() == 2 {
        let arg = normalized[1].to_string_lossy();
        if arg == "help" || arg == "--help" || arg == "-h" {
            return Ok(Request::RootHelp);
        }
    }

    // Keep -R global so it can precede the command, but hide it in unsupported groups.
    let command = Cli::command();
    let hidden_repository = command
        .get_arguments()
        .find(|arg| arg.get_id() == "repository")
        .expect("global repository selector")
        .clone()
        .hide(true);
    let mut matches = command
        .mut_subcommands(|group| match group.get_name() {
            "repo" => group.mut_subcommand("list", |list| list.arg(hidden_repository.clone())),
            "webhook" | "branch" | "tag" | "pr" | "pipeline" | "deployment" | "commit" => group,
            _ => group.arg(hidden_repository.clone()),
        })
        .try_get_matches_from(&normalized)?;
    let mut cli = Cli::from_arg_matches_mut(&mut matches)?;
    let repository = cli.repository.take();
    let mut request = map_request(cli);
    match &request {
        Request::Permission(_) => check_selectors(&normalized, "permission")?,
        Request::Key(_) => check_selectors(&normalized, "key")?,
        Request::Webhook(_) => check_selectors(&normalized, "webhook")?,
        Request::Pipeline(bb_core::PipelineRequest::Runner(_)) => {
            check_selectors(&normalized, "pipeline runner")?
        }
        Request::Deployment(_) => check_selectors(&normalized, "deployment")?,
        _ => {}
    }
    if let Some(repository) = repository {
        repository::apply_repository_target(&mut request, repository)?;
    }
    require_switch_profile(&request)?;
    Ok(request)
}

// Clap propagates just the last global value across subcommand boundaries.
fn check_selectors(args: &[OsString], group: &str) -> Result<(), clap::Error> {
    let mut seen = HashSet::new();
    let mut args = args.iter().skip(1).filter_map(|arg| arg.to_str());
    while let Some(arg) = args.next() {
        let (flag, attached) = if let Some(rest) = arg.strip_prefix("-R") {
            ("--repository", (!rest.is_empty()).then_some(rest))
        } else {
            arg.split_once('=')
                .map_or((arg, None), |(flag, value)| (flag, Some(value)))
        };
        if !matches!(
            flag,
            "--repository" | "--workspace" | "--repo" | "--profile"
        ) {
            continue;
        }
        if !seen.insert(flag) {
            return Err(clap::Error::raw(
                clap::error::ErrorKind::ArgumentConflict,
                format!("provide {flag} only once for {group} commands\n"),
            ));
        }
        let value = attached.or_else(|| args.next()).unwrap_or_default();
        if flag == "--repository" && value.contains(char::is_whitespace) {
            return Err(clap::Error::raw(
                clap::error::ErrorKind::InvalidValue,
                "use -R WORKSPACE/REPO without whitespace\n",
            ));
        }
    }
    Ok(())
}

fn normalize_args(args: Vec<OsString>) -> Vec<OsString> {
    let mut out = Vec::with_capacity(args.len());
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if index > 0 && arg == "--" {
            out.extend_from_slice(&args[index..]);
            break;
        }
        if index > 0 && arg.to_string_lossy() == "--token" {
            let next_is_value = args
                .get(index + 1)
                .map(|value| !value.to_string_lossy().starts_with('-'))
                .unwrap_or(false);
            if next_is_value {
                out.push(arg.clone());
            } else {
                out.push(OsString::from(format!("--token={STDIN_TOKEN_SENTINEL}")));
            }
            index += 1;
            continue;
        }
        out.push(arg.clone());
        index += 1;
    }
    out
}

/// `--profile` is global, so clap cannot mark it required for `auth switch` alone.
/// Check it here to keep the missing-value failure a clap error rather than a runtime one.
fn require_switch_profile(request: &Request) -> Result<(), clap::Error> {
    if let Request::Auth(AuthRequest::Switch(request)) = request
        && request.profile.trim().is_empty()
    {
        return Err(clap::Error::raw(
            clap::error::ErrorKind::MissingRequiredArgument,
            "bb auth switch requires --profile <NAME>\n",
        ));
    }
    Ok(())
}

fn map_request(cli: Cli) -> Request {
    if cli.version {
        return Request::Version;
    }

    let profile = cli.profile;
    match cli.command {
        None => Request::RootHelp,
        Some(Commands::Version) => Request::Version,
        Some(Commands::Skill) => Request::Skill,
        Some(Commands::Completion(args)) => Request::Completion(args.shell),
        Some(Commands::Auth { command }) => auth::map_request(command, profile),
        Some(Commands::Api(args)) => api::map_request(args, profile),
        Some(Commands::Repo { command }) => repo::map_request(command, profile),
        Some(Commands::Project(args)) => project::map_request(args, profile),
        Some(Commands::SshKey { command }) => keys::user_request(command, profile),
        Some(Commands::Webhook(args)) => webhook::map_request(args, profile),
        Some(Commands::Branch(args)) => refs::branch_request(args, profile),
        Some(Commands::Tag(args)) => refs::tag_request(args, profile),
        Some(Commands::Search { command }) => search::map_request(command, profile),
        Some(Commands::Snippet(args)) => snippet::map_request(args, profile),
        Some(Commands::Pr { command }) => pr::map_request(command, profile),
        Some(Commands::Pipeline { command }) => pipeline::map_request(command, profile),
        Some(Commands::Deployment(args)) => deployment::map_request(args, profile),
        Some(Commands::Commit { command }) => commit::map_request(command, profile),
    }
}
