use bb_core::{Request, WebhookAction, WebhookRequest};
use clap::{Args, Subcommand};

#[derive(Debug, Args)]
pub(super) struct WebhookArgs {
    /// Explicit workspace ID or {UUID}. Without --repo this selects the whole workspace
    #[arg(long, global = true)]
    workspace: Option<String>,
    /// Repository slug within --workspace (or use -R WORKSPACE/REPO)
    #[arg(long, global = true)]
    repo: Option<String>,
    #[command(subcommand)]
    command: Option<WebhookCommand>,
}

#[derive(Debug, Subcommand)]
enum WebhookCommand {
    /// List the first page of webhooks on the explicit target
    List {
        /// Follow all pages
        #[arg(long)]
        all: bool,
        #[arg(long, value_name = "table|json", default_value = "table")]
        output: String,
    },
    /// Inspect a webhook without exposing its callback URL or signing key
    #[command(visible_alias = "view")]
    Get {
        /// Hook UUID from list, with or without braces
        uuid: String,
        #[arg(long, value_name = "text|json", default_value = "text")]
        output: String,
    },
    /// Register a webhook without a signing key. Only owners can install workspace hooks
    Create {
        /// Public HTTP(S) callback URL without embedded credentials or a fragment
        #[arg(long)]
        url: String,
        /// Nonblank label for this webhook
        #[arg(long)]
        description: String,
        /// Enable or disable delivery
        #[arg(long, action = clap::ArgAction::Set, required = true, value_name = "true|false")]
        active: bool,
        /// Subscribe to an event such as repo:push or pullrequest:created (repeatable)
        #[arg(long = "event", required = true, value_name = "EVENT")]
        events: Vec<String>,
        #[arg(long, value_name = "text|json", default_value = "text")]
        output: String,
    },
    /// Change at least one setting. Omitted settings and the signing key stay unchanged
    #[command(visible_alias = "edit")]
    Update {
        /// Hook UUID from list, with or without braces
        uuid: String,
        /// Public HTTP(S) callback URL without embedded credentials or a fragment
        #[arg(long)]
        url: Option<String>,
        /// Nonblank label for this webhook
        #[arg(long)]
        description: Option<String>,
        /// Enable or disable delivery
        #[arg(long, value_name = "true|false")]
        active: Option<bool>,
        /// Replace the whole event list (repeat once per event)
        #[arg(long = "event", value_name = "EVENT")]
        events: Vec<String>,
        #[arg(long, value_name = "text|json", default_value = "text")]
        output: String,
    },
    /// Permanently delete the selected webhook without a prompt
    #[command(
        after_help = "Repeat the exact target and UUID, including any braces.\n\n  bb webhook delete d40eb921-2a54-46c9-a7b4-5678abcdef01 -R acme/widgets --confirm acme/widgets/d40eb921-2a54-46c9-a7b4-5678abcdef01"
    )]
    Delete {
        /// Hook UUID from list, with or without braces
        uuid: String,
        /// Repeat WORKSPACE/UUID or WORKSPACE/REPO/UUID
        #[arg(long, value_name = "TARGET/UUID")]
        confirm: String,
        #[arg(long, value_name = "text|json", default_value = "text")]
        output: String,
    },
}

pub(super) fn map_request(args: WebhookArgs, profile: Option<String>) -> Request {
    let (action, output) = match args.command {
        None => return Request::WebhookHelp,
        Some(WebhookCommand::List { all, output }) => (WebhookAction::List { all }, output),
        Some(WebhookCommand::Get { uuid, output }) => (WebhookAction::Get { uuid }, output),
        Some(WebhookCommand::Create {
            url,
            description,
            active,
            events,
            output,
        }) => (
            WebhookAction::Create {
                url,
                description,
                active,
                events,
            },
            output,
        ),
        Some(WebhookCommand::Update {
            uuid,
            url,
            description,
            active,
            events,
            output,
        }) => (
            WebhookAction::Update {
                uuid,
                url,
                description,
                active,
                events,
            },
            output,
        ),
        Some(WebhookCommand::Delete {
            uuid,
            confirm,
            output,
        }) => (WebhookAction::Delete { uuid, confirm }, output),
    };
    Request::Webhook(WebhookRequest {
        workspace: args.workspace,
        repo: args.repo,
        profile,
        output,
        action,
    })
}
