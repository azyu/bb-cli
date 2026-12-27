use bb_core::{
    AuthListRequest, AuthLoginRequest, AuthLogoutRequest, AuthRequest, AuthStatusRequest,
    AuthSwitchRequest, Request,
};
use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub(super) enum AuthCommands {
    /// Save a Bitbucket Cloud authentication profile
    Login(AuthLoginArgs),
    /// Inspect a profile offline or check access to GET /user with --verify
    #[command(
        after_help = "GET /user requires read:user:bitbucket for API tokens or account for OAuth.\nA resource token can lack access even when it works for its repository.\n\nExamples:\n  bb auth status\n  bb auth status --verify --profile work"
    )]
    Status {
        /// Send one GET /user to the selected profile's API. This checks only current-user access
        #[arg(long)]
        verify: bool,
    },
    /// Remove a saved authentication profile
    Logout,
    /// Set the active authentication profile (requires --profile)
    #[command(
        override_usage = "bb auth switch --profile <NAME>",
        after_help = "Example:\n  bb auth switch --profile work"
    )]
    Switch,
    /// List saved authentication profiles
    List(AuthListArgs),
}

#[derive(Debug, Args)]
pub(super) struct AuthLoginArgs {
    #[arg(long)]
    /// API token value (prefer --with-token to keep it out of command arguments)
    pub(super) token: Option<String>,
    #[arg(long)]
    /// Atlassian account email for Basic auth (or BITBUCKET_USERNAME). Omit both for Bearer
    pub(super) username: Option<String>,
    #[arg(long)]
    /// Read the API token from stdin
    pub(super) with_token: bool,
    /// Store the token in macOS Keychain (new profiles otherwise use a plaintext file)
    #[arg(long)]
    pub(super) keychain: bool,
    #[arg(long)]
    /// Bitbucket API base URL
    pub(super) base_url: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct AuthListArgs {
    #[arg(long, default_value = "table")]
    /// Output format
    pub(super) output: String,
}

pub(super) fn map_request(command: Option<AuthCommands>, profile: Option<String>) -> Request {
    Request::Auth(match command {
        None => AuthRequest::Help,
        Some(AuthCommands::Login(args)) => AuthRequest::Login(AuthLoginRequest {
            profile: profile.unwrap_or_else(|| "default".to_string()),
            token: args.token,
            username: args.username,
            with_token: args.with_token,
            keychain: args.keychain,
            base_url: args.base_url,
        }),
        Some(AuthCommands::Status { verify }) => {
            AuthRequest::Status(AuthStatusRequest { profile, verify })
        }
        Some(AuthCommands::Logout) => AuthRequest::Logout(AuthLogoutRequest { profile }),
        Some(AuthCommands::Switch) => AuthRequest::Switch(AuthSwitchRequest {
            profile: profile.unwrap_or_default(),
        }),
        Some(AuthCommands::List(args)) => AuthRequest::List(AuthListRequest {
            output: args.output,
        }),
    })
}
