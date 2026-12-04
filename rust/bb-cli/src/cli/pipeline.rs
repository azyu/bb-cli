use bb_core::{
    PipelineGetRequest, PipelineListRequest, PipelineLogRequest, PipelineRequest,
    PipelineRunRequest, PipelineStepsRequest, PipelineStopRequest, Request,
};
use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub(super) enum PipelineCommands {
    /// List pipelines
    List(PipelineListArgs),
    /// Get a pipeline
    Get(PipelineGetArgs),
    /// List steps for a pipeline
    Steps(PipelineStepsArgs),
    /// Get a pipeline step log
    Log(PipelineLogArgs),
    /// Run a pipeline for a branch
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
    #[arg(long)]
    pub(super) branch: Option<String>,
    #[arg(
        long,
        default_value = "-created_on",
        help = "Sort expression passed to the API (default: newest-first by creation time)"
    )]
    pub(super) sort: Option<String>,
    #[arg(long)]
    pub(super) fields: Option<String>,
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
pub(super) struct PipelineRunArgs {
    #[arg(long)]
    pub(super) workspace: Option<String>,
    #[arg(long)]
    pub(super) repo: Option<String>,
    #[arg(long)]
    pub(super) branch: Option<String>,
    /// Run the custom pipeline with this name from bitbucket-pipelines.yml
    #[arg(long, value_name = "PATTERN")]
    pub(super) custom: Option<String>,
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
            profile,
            branch: args.branch,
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
            custom: args.custom,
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
