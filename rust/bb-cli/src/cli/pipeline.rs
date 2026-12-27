use bb_core::{
    PipelineGetRequest, PipelineListRequest, PipelineLogRequest, PipelineRequest,
    PipelineRunRequest, PipelineStepsRequest, PipelineStopRequest, Request,
};
use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub(super) enum PipelineCommands {
    /// List pipelines with optional server-side filters
    List(PipelineListArgs),
    /// Get a pipeline
    Get(PipelineGetArgs),
    /// List steps for a pipeline
    Steps(PipelineStepsArgs),
    /// Get a pipeline step log
    Log(PipelineLogArgs),
    /// Run a pipeline for a branch, tag, commit or pull request
    #[command(after_help = "\
Custom pipeline variables
  Supply a JSON array of objects with string key and value fields.
  Set the optional boolean secured to true for secrets. It defaults to false.
  With variables, output includes only the UUID, build number and state.

Examples
  bb pipeline run --branch main --custom build --variables variables.json
  bb pipeline run --tag v1.0 --commit ce5b743
  bb pipeline run --commit a3c4e02 --custom build
  bb pipeline run --pr 3 --source topic --commit 1a372fc --destination main --destination-commit 9f848b7")]
    Run(PipelineRunArgs),
    /// Stop a pipeline
    #[command(visible_alias = "cancel")]
    Stop(PipelineStopArgs),
}

#[derive(Debug, Args)]
pub(super) struct PipelineListArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long, default_value = "table")]
    pub(super) output: String,
    #[arg(
        long,
        help = "Fetch all pages; by default only the first API page (typically 10 pipelines) is returned"
    )]
    pub(super) all: bool,
    /// Maximum number of matching pipelines to return (conflicts with --all)
    #[arg(short = 'L', long, value_name = "N", conflicts_with = "all")]
    pub(super) limit: Option<std::num::NonZeroUsize>,
    /// Filter by branch name (conflicts with --ref-name)
    #[arg(long)]
    pub(super) branch: Option<String>,
    /// Filter by pipeline status
    #[arg(
        long,
        ignore_case = true,
        value_parser = [
            "PARSING", "PENDING", "PAUSED", "HALTED", "BUILDING",
            "ERROR", "PASSED", "FAILED", "STOPPED", "UNKNOWN"
        ]
    )]
    pub(super) status: Option<String>,
    /// Filter by hexadecimal commit hash
    #[arg(long, value_name = "SHA")]
    pub(super) commit: Option<String>,
    /// Filter by reference name (conflicts with --branch)
    #[arg(long, value_name = "NAME", conflicts_with = "branch")]
    pub(super) ref_name: Option<String>,
    /// Filter by the pipeline selector pattern in bitbucket-pipelines.yml
    #[arg(long, value_name = "PATTERN")]
    pub(super) selector_pattern: Option<String>,
    /// Filter by the event that triggered the pipeline
    #[arg(long, ignore_case = true, value_parser = ["PUSH", "MANUAL", "SCHEDULED", "PARENT_STEP"])]
    pub(super) trigger_type: Option<String>,
    #[arg(
        long,
        default_value = "-created_on",
        help = "Sort expression passed to the API (default: newest-first by creation time)"
    )]
    pub(super) sort: Option<String>,
    /// Bitbucket Cloud API partial-response fields (include next with --all or --limit)
    #[arg(long)]
    pub(super) fields: Option<String>,
    /// Comma-separated fields to include in JSON output
    #[arg(long)]
    pub(super) json_fields: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct PipelineGetArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long, conflicts_with = "build")]
    pub(super) uuid: Option<String>,
    #[arg(long, conflicts_with = "uuid")]
    pub(super) build: Option<String>,
    #[arg(index = 1, value_name = "SELECTOR", conflicts_with_all = ["uuid", "build"])]
    pub(super) selector: Option<String>,
    #[arg(long, default_value = "text")]
    pub(super) output: String,
    #[arg(long)]
    pub(super) fields: Option<String>,
    #[arg(long)]
    pub(super) json_fields: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct PipelineStepsArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long, conflicts_with = "build")]
    pub(super) uuid: Option<String>,
    #[arg(long, conflicts_with = "uuid")]
    pub(super) build: Option<String>,
    #[arg(index = 1, value_name = "SELECTOR", conflicts_with_all = ["uuid", "build"])]
    pub(super) selector: Option<String>,
    #[arg(long, default_value = "table")]
    pub(super) output: String,
    #[arg(long)]
    pub(super) all: bool,
    #[arg(long)]
    pub(super) sort: Option<String>,
    #[arg(long)]
    pub(super) fields: Option<String>,
    #[arg(long)]
    pub(super) json_fields: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct PipelineLogArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long, conflicts_with = "build")]
    pub(super) uuid: Option<String>,
    #[arg(long, conflicts_with = "uuid")]
    pub(super) build: Option<String>,
    #[arg(index = 1, value_name = "SELECTOR", conflicts_with_all = ["uuid", "build"])]
    pub(super) selector: Option<String>,
    #[arg(long)]
    pub(super) step: Option<String>,
    #[arg(long, default_value = "text")]
    pub(super) output: String,
}

#[derive(Debug, Args)]
#[command(group(clap::ArgGroup::new("pr_target")
    .multiple(true)
    .args(["pr", "source", "destination", "destination_commit", "selector_pattern"])
    .requires_all(["pr", "source", "commit", "destination", "destination_commit"])
    .conflicts_with_all(["branch", "tag", "custom", "variables"])))]
pub(super) struct PipelineRunArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    /// Run on this branch, optionally pinned with --commit
    #[arg(long, conflicts_with = "tag")]
    pub(super) branch: Option<String>,
    /// Run on this tag, optionally pinned with --commit
    #[arg(long)]
    pub(super) tag: Option<String>,
    /// Hexadecimal commit hash (PR source hash with --pr). Without a ref or PR, supply --custom
    #[arg(long, value_name = "SHA")]
    pub(super) commit: Option<String>,
    /// Run the custom pipeline with this name from bitbucket-pipelines.yml
    #[arg(long, value_name = "PATTERN")]
    pub(super) custom: Option<String>,
    /// Run a pull request pipeline with both branches and commit hashes
    #[arg(long, value_name = "ID")]
    pub(super) pr: Option<std::num::NonZeroU64>,
    /// Source branch for --pr
    #[arg(long, value_name = "BRANCH")]
    pub(super) source: Option<String>,
    /// Destination branch for --pr
    #[arg(long, value_name = "BRANCH")]
    pub(super) destination: Option<String>,
    /// Hexadecimal destination commit hash for --pr
    #[arg(long, value_name = "SHA")]
    pub(super) destination_commit: Option<String>,
    /// Pattern under pull-requests for --pr (default: **)
    #[arg(long, value_name = "PATTERN")]
    pub(super) selector_pattern: Option<String>,
    /// Read variables for --custom from a JSON file or stdin (-)
    #[arg(long, value_name = "FILE|-", requires = "custom")]
    pub(super) variables: Option<String>,
    /// Output format (text or json)
    #[arg(long, default_value = "text")]
    pub(super) output: String,
}

#[derive(Debug, Args)]
pub(super) struct PipelineStopArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long, conflicts_with = "build")]
    pub(super) uuid: Option<String>,
    #[arg(long, conflicts_with = "uuid")]
    pub(super) build: Option<String>,
    #[arg(index = 1, value_name = "SELECTOR", conflicts_with_all = ["uuid", "build"])]
    pub(super) selector: Option<String>,
    #[arg(long, default_value = "text")]
    pub(super) output: String,
}

pub(super) fn map_request(command: Option<PipelineCommands>, profile: Option<String>) -> Request {
    Request::Pipeline(match command {
        None => PipelineRequest::Help,
        Some(PipelineCommands::List(args)) => PipelineRequest::List(PipelineListRequest {
            workspace: args.workspace,
            repo: args.repo,
            output: args.output,
            all: args.all,
            limit: args.limit.map(Into::into),
            profile,
            branch: args.branch,
            status: args.status.map(|value| value.to_ascii_uppercase()),
            commit: args.commit,
            ref_name: args.ref_name,
            selector_pattern: args.selector_pattern,
            trigger_type: args.trigger_type.map(|value| value.to_ascii_uppercase()),
            sort: args.sort,
            fields: args.fields,
            json_fields: args.json_fields,
        }),
        Some(PipelineCommands::Get(args)) => PipelineRequest::Get(PipelineGetRequest {
            workspace: args.workspace,
            repo: args.repo,
            uuid: args.uuid,
            build: args.build,
            positional_selector: args.selector,
            profile,
            output: args.output,
            fields: args.fields,
            json_fields: args.json_fields,
        }),
        Some(PipelineCommands::Steps(args)) => PipelineRequest::Steps(PipelineStepsRequest {
            workspace: args.workspace,
            repo: args.repo,
            uuid: args.uuid,
            build: args.build,
            positional_selector: args.selector,
            output: args.output,
            all: args.all,
            profile,
            sort: args.sort,
            fields: args.fields,
            json_fields: args.json_fields,
        }),
        Some(PipelineCommands::Log(args)) => PipelineRequest::Log(PipelineLogRequest {
            workspace: args.workspace,
            repo: args.repo,
            uuid: args.uuid,
            build: args.build,
            positional_selector: args.selector,
            step: args.step,
            profile,
            output: args.output,
        }),
        Some(PipelineCommands::Run(args)) => PipelineRequest::Run(PipelineRunRequest {
            workspace: args.workspace,
            repo: args.repo,
            branch: args.branch,
            tag: args.tag,
            commit: args.commit,
            custom: args.custom,
            pr: args.pr,
            source: args.source,
            destination: args.destination,
            destination_commit: args.destination_commit,
            selector_pattern: args.selector_pattern,
            variables: args.variables,
            profile,
            output: args.output,
        }),
        Some(PipelineCommands::Stop(args)) => PipelineRequest::Stop(PipelineStopRequest {
            workspace: args.workspace,
            repo: args.repo,
            uuid: args.uuid,
            build: args.build,
            positional_selector: args.selector,
            profile,
            output: args.output,
        }),
    })
}
