use bb_core::{
    PipelineGetRequest, PipelineListRequest, PipelineLogRequest, PipelineRequest,
    PipelineRunRequest, PipelineStepAction, PipelineStepRequest, PipelineStepsRequest,
    PipelineStopRequest, Request,
};
use clap::{Args, Subcommand};

mod runner;

#[derive(Debug, Subcommand)]
pub(super) enum PipelineCommands {
    /// List pipelines by branch, status, commit or trigger
    #[command(after_help = "\
With --commit, bb requests 100 pipelines on the first page and compares hashes
locally, ignoring case. A stored short hash matches as a prefix. A commit with
fewer than 10 pipelines makes the default search read every page. Use --limit 1
for the latest pipeline only. Other filters narrow the search on Bitbucket.

When combining --fields and --commit, include next and one of values,
values.target, values.target.commit or values.target.commit.hash. Selectors with
-, + or * are not supported.
bb adds the hash if a nested selector such as values.build_number leaves it out.")]
    List(PipelineListArgs),
    /// Get a pipeline
    Get(PipelineGetArgs),
    /// List steps for a pipeline
    Steps(PipelineStepsArgs),
    /// Inspect a step, read its test results or request a start
    Step {
        #[command(subcommand)]
        command: Option<StepCommands>,
    },
    /// Manage repository or workspace runners without installing or starting them
    #[command(after_help = "\
Choose a target explicitly. Use -R WORKSPACE/REPO or both --workspace and --repo
for a repository. Use --workspace alone for the workspace. Git inference is disabled.
Bitbucket returns the credentials of a runner once, at creation. Save them with
create --credentials-file PATH. Otherwise the CLI discards them.

Examples
  bb pipeline runner list -R acme/widgets --all
  bb pipeline runner list --workspace acme --output json
  bb pipeline runner get b0aa2ab8-41ee-44c9-b211-6449464f9e31 -R acme/widgets")]
    Runner(runner::RunnerArgs),
    /// Read a step or container log, optionally by byte range
    #[command(after_help = "\
Offsets start at zero and include both ends. Use --range=-4096 for the last 4096 bytes.
Text output preserves range bytes. JSON requires the range to contain valid UTF-8.

Examples
  bb pipeline log 123 --step \"{step-uuid}\" --range 0-4095
  bb pipeline log 123 --step \"{step-uuid}\" --log-uuid \"{service-uuid}\" --range=-4096")]
    Log {
        #[command(flatten)]
        args: StepArgs,
        /// Step UUID for the build container or service container UUID for its log
        #[arg(long, value_name = "UUID")]
        log_uuid: Option<String>,
        /// Request one byte range (START-END, START- or -COUNT)
        #[arg(long, value_name = "RANGE", allow_negative_numbers = true)]
        range: Option<String>,
    },
    /// Run a pipeline from the repository or supply YAML with --yaml
    #[command(after_help = "\
Custom pipeline variables
  Supply a JSON array of objects with string key and value fields.
  Set the optional boolean secured to true for secrets. It defaults to false.
  With variables, output includes only the UUID, build number and state.

On-demand YAML
  Select an existing branch with --branch. Supply --yaml FILE or use
  --yaml - to read from stdin. The definition applies to this run only.
  Use --custom to select a pipeline in the supplied YAML.
  Omit --tag, --commit, --pr and --variables.
  Output includes only the UUID, build number and state.

Examples
  bb pipeline run --branch main --yaml build.yml
  bb pipeline run --branch main --custom test --yaml -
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
        help = "Fetch all pages. The default is the first API page (typically 10 pipelines) or up to 10 matches with --commit"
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
    /// Match a full commit hash (40 hexadecimal characters)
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
    /// Bitbucket Cloud API partial-response fields (include next with --all, --limit or --commit)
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
pub(super) struct StepTarget {
    #[arg(long)]
    workspace: Option<String>,
    #[arg(long)]
    repo: Option<String>,
    /// Pipeline UUID
    #[arg(long, conflicts_with = "build")]
    uuid: Option<String>,
    /// Pipeline build number
    #[arg(long, conflicts_with = "uuid")]
    build: Option<String>,
    /// Build number or {pipeline-uuid} (omit with --uuid or --build)
    #[arg(index = 1, value_name = "SELECTOR", conflicts_with_all = ["uuid", "build"])]
    selector: Option<String>,
    /// Required step UUID from bb pipeline steps
    #[arg(long, value_name = "UUID")]
    step: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct StepArgs {
    #[command(flatten)]
    target: StepTarget,
    /// Output format (text or json)
    #[arg(long, default_value = "text")]
    output: String,
}

#[derive(Debug, Subcommand)]
pub(super) enum StepCommands {
    /// Show a step's state, stage and execution details
    #[command(visible_alias = "view")]
    Get(StepArgs),
    /// Show the test report summary for this step
    TestReport(StepArgs),
    /// List test cases for this step
    TestCases {
        #[command(flatten)]
        target: StepTarget,
        /// Follow all pages instead of returning just the first page
        #[arg(long)]
        all: bool,
        /// Output format (table or json)
        #[arg(long, default_value = "table")]
        output: String,
    },
    /// Show the output for a single test case
    TestCaseReasons {
        #[command(flatten)]
        args: StepArgs,
        /// Required test case UUID from bb pipeline step test-cases
        #[arg(long, value_name = "UUID")]
        test_case: Option<String>,
    },
    /// Request a start for a PENDING step at stage PAUSED or HALTED
    #[command(after_help = "\
HTTP 202 means Bitbucket accepted the request. Check the step with bb pipeline step get.
The CLI does not poll or retry the request.

Example
  bb pipeline step start 123 --step \"{step-uuid}\" --output json")]
    Start(StepArgs),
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
    /// Select a custom pipeline from the repository configuration or supplied YAML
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
    /// Read an on-demand pipeline definition from a YAML file or stdin (-)
    #[arg(
        long,
        value_name = "FILE|-",
        requires = "branch",
        conflicts_with_all = ["tag", "commit", "pr_target", "variables"]
    )]
    pub(super) yaml: Option<std::path::PathBuf>,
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

fn step_request(command: StepCommands, profile: Option<String>) -> PipelineStepRequest {
    let (args, action) = match command {
        StepCommands::Get(args) => (args, PipelineStepAction::Get),
        StepCommands::TestReport(args) => (args, PipelineStepAction::TestReport),
        StepCommands::TestCases {
            target,
            all,
            output,
        } => (
            StepArgs { target, output },
            PipelineStepAction::TestCases { all },
        ),
        StepCommands::TestCaseReasons { args, test_case } => {
            (args, PipelineStepAction::TestCaseReasons { test_case })
        }
        StepCommands::Start(args) => (args, PipelineStepAction::Start),
    };
    PipelineStepRequest {
        workspace: args.target.workspace,
        repo: args.target.repo,
        uuid: args.target.uuid,
        build: args.target.build,
        positional_selector: args.target.selector,
        step: args.target.step,
        output: args.output,
        profile,
        action,
    }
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
        Some(PipelineCommands::Step { command: None }) => PipelineRequest::StepHelp,
        Some(PipelineCommands::Step {
            command: Some(command),
        }) => PipelineRequest::Step(step_request(command, profile)),
        Some(PipelineCommands::Runner(args)) => runner::map_request(args, profile),
        Some(PipelineCommands::Log {
            args,
            log_uuid,
            range,
        }) => PipelineRequest::Log(PipelineLogRequest {
            workspace: args.target.workspace,
            repo: args.target.repo,
            uuid: args.target.uuid,
            build: args.target.build,
            positional_selector: args.target.selector,
            step: args.target.step,
            log_uuid,
            range,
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
            yaml: args.yaml,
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
