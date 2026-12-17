use bb_core::{ApiRequest, Request};
use clap::Args;

#[derive(Debug, Args)]
pub(super) struct ApiArgs {
    #[arg(long, default_value = "GET")]
    /// HTTP method
    pub(super) method: String,
    /// Request body file ("-" for stdin)
    #[arg(long)]
    pub(super) input: Option<String>,
    #[arg(long)]
    /// Follow pagination links (GET only, no --input; include next in --fields)
    pub(super) paginate: bool,
    #[arg(long)]
    /// Bitbucket Cloud API filter expression
    pub(super) q: Option<String>,
    #[arg(long)]
    /// Bitbucket Cloud API sort expression
    pub(super) sort: Option<String>,
    #[arg(long)]
    /// Bitbucket Cloud API partial-response fields
    pub(super) fields: Option<String>,
    /// Required endpoint, either a relative API path or an absolute URL on the configured API origin
    pub(super) endpoint: Option<String>,
}

pub(super) fn map_request(args: ApiArgs, profile: Option<String>) -> Request {
    Request::Api(ApiRequest {
        method: args.method,
        input: args.input,
        paginate: args.paginate,
        profile,
        q: args.q,
        sort: args.sort,
        fields: args.fields,
        endpoint: args.endpoint,
    })
}
