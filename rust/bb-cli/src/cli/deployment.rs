use bb_core::{DeploymentAction, DeploymentRequest, DeploymentResource, Request};
use clap::{Args, Subcommand};

#[derive(Debug, Args)]
pub(super) struct DeploymentArgs {
    /// Bitbucket workspace ID or brace-wrapped UUID
    #[arg(long, global = true)]
    workspace: Option<String>,
    /// Repository slug or brace-wrapped UUID
    #[arg(long, global = true)]
    repo: Option<String>,
    #[command(subcommand)]
    command: Option<DeploymentCommand>,
}

#[derive(Debug, Subcommand)]
enum DeploymentCommand {
    /// List deployments in the repository
    List(List),
    /// Show one deployment
    #[command(visible_alias = "view")]
    Get(Get),
    /// Inspect or manage deployment environments
    #[command(after_help = "\
Reads need read:pipeline:bitbucket (API tokens) or pipeline (access tokens).
Writes need admin:pipeline:bitbucket (API tokens) or repository:admin (access tokens).
Deletion needs the read scope as well. Check the scope on HTTP 403 or 410. The CLI never retries a write.

Examples:
  bb deployment environment list --all -R acme/widgets
  bb deployment environment create --name Preview --type TEST -R acme/widgets
  bb deployment environment update e5244b8e-4f92-4cf4-a184-ff2a8189a021 --input change.json -R acme/widgets")]
    Environment {
        #[command(subcommand)]
        command: Option<EnvironmentCommand>,
    },
}

#[derive(Debug, Args)]
struct List {
    /// Follow all pages instead of returning the first page
    #[arg(long)]
    all: bool,
    /// Bitbucket API fields (include next with --all)
    #[arg(long)]
    fields: Option<String>,
    #[arg(long, value_name = "table|json", default_value = "table")]
    output: String,
}

#[derive(Debug, Args)]
struct Get {
    /// Hyphenated UUID from list, with or without braces
    uuid: String,
    /// Bitbucket API partial-response fields
    #[arg(long)]
    fields: Option<String>,
    #[arg(long, value_name = "text|json", default_value = "text")]
    output: String,
}

#[derive(Debug, Subcommand)]
enum EnvironmentCommand {
    /// List deployment environments
    List(List),
    /// Show one deployment environment
    #[command(visible_alias = "view")]
    Get(Get),
    /// Create a deployment environment with a name and type
    Create {
        /// Environment name
        #[arg(long)]
        name: String,
        /// Environment type
        #[arg(long = "type", value_parser = ["TEST", "STAGING", "PRODUCTION"], ignore_case = true)]
        environment_type: String,
        #[arg(long, value_name = "text|json", default_value = "text")]
        output: String,
    },
    /// Submit a change once. HTTP 202 confirms acceptance only
    #[command(
        visible_alias = "edit",
        after_help = "Supply the complete JSON document for POST /changes. Bitbucket validates the change fields. Use environment get to check the result."
    )]
    Update {
        /// Environment UUID with or without braces
        uuid: String,
        /// Nonempty JSON object from a file or stdin (-)
        #[arg(long, value_name = "FILE")]
        input: String,
        #[arg(long, value_name = "text|json", default_value = "text")]
        output: String,
    },
    /// Delete an environment without prompting. Supply -R or both --workspace and --repo
    #[command(
        after_help = "The CLI first reads the environment with read:pipeline:bitbucket (API tokens) or pipeline (access tokens). It sends DELETE only when that environment exists."
    )]
    Delete {
        /// Environment UUID with or without braces
        uuid: String,
        /// Repeat the explicit repository and UUID exactly, including any braces
        #[arg(long, value_name = "WORKSPACE/REPO/UUID")]
        confirm: String,
        #[arg(long, value_name = "text|json", default_value = "text")]
        output: String,
    },
}

pub(super) fn map_request(args: DeploymentArgs, profile: Option<String>) -> Request {
    use DeploymentResource::{Deployment, Environment};
    let list = |resource, args: List| {
        (
            DeploymentAction::List {
                resource,
                all: args.all,
                fields: args.fields,
            },
            args.output,
        )
    };
    let get = |resource, args: Get| {
        (
            DeploymentAction::Get {
                resource,
                uuid: args.uuid,
                fields: args.fields,
            },
            args.output,
        )
    };
    let (action, output) = match args.command {
        None => return Request::DeploymentHelp(Deployment),
        Some(DeploymentCommand::List(args)) => list(Deployment, args),
        Some(DeploymentCommand::Get(args)) => get(Deployment, args),
        Some(DeploymentCommand::Environment { command }) => match command {
            None => return Request::DeploymentHelp(Environment),
            Some(EnvironmentCommand::List(args)) => list(Environment, args),
            Some(EnvironmentCommand::Get(args)) => get(Environment, args),
            Some(EnvironmentCommand::Create {
                name,
                environment_type,
                output,
            }) => (
                DeploymentAction::Create {
                    name,
                    environment_type: environment_type.to_ascii_uppercase(),
                },
                output,
            ),
            Some(EnvironmentCommand::Update {
                uuid,
                input,
                output,
            }) => (DeploymentAction::Update { uuid, input }, output),
            Some(EnvironmentCommand::Delete {
                uuid,
                confirm,
                output,
            }) => (DeploymentAction::Delete { uuid, confirm }, output),
        },
    };
    Request::Deployment(DeploymentRequest {
        workspace: args.workspace,
        repo: args.repo,
        profile,
        output,
        action,
    })
}
