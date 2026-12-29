pub mod client;
pub mod config;
pub mod context;
mod credentials;
pub mod error;
pub mod render;
pub mod runtime;
pub mod version;

use std::io::{BufRead, Write};
use std::path::PathBuf;

pub use error::CliError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteOutput {
    Text,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListOutput {
    Table,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionShell {
    Bash,
    Zsh,
    Fish,
    Powershell,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrState {
    Open,
    Merged,
    Declined,
    Superseded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeStrategy {
    MergeCommit,
    Squash,
    FastForward,
    SquashFastForward,
    RebaseFastForward,
    RebaseMerge,
}

#[derive(Debug, Clone)]
pub struct AuthLoginRequest {
    pub profile: String,
    pub token: Option<String>,
    pub username: Option<String>,
    pub with_token: bool,
    pub keychain: bool,
    pub base_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AuthStatusRequest {
    pub profile: Option<String>,
    pub verify: bool,
}

#[derive(Debug, Clone)]
pub struct AuthLogoutRequest {
    pub profile: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AuthSwitchRequest {
    pub profile: String,
}

#[derive(Debug, Clone)]
pub struct AuthListRequest {
    pub output: String,
}

#[derive(Debug, Clone)]
pub struct ApiRequest {
    pub method: String,
    pub input: Option<String>,
    pub files: Vec<String>,
    pub branch: Option<String>,
    pub message: Option<String>,
    pub paginate: bool,
    pub profile: Option<String>,
    pub q: Option<String>,
    pub sort: Option<String>,
    pub fields: Option<String>,
    pub endpoint: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RepoListRequest {
    pub workspace: Option<String>,
    pub output: String,
    pub all: bool,
    pub profile: Option<String>,
    pub q: Option<String>,
    pub sort: Option<String>,
    pub fields: Option<String>,
    pub json_fields: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RepoTargetRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub profile: Option<String>,
    pub output: String,
    pub action: RepoAction,
}

#[derive(Debug, Clone)]
pub struct RepoSettings {
    pub description: Option<String>,
    pub project_key: Option<String>,
    pub is_private: Option<bool>,
}

#[derive(Debug, Clone)]
pub enum RepoAction {
    Get {
        fields: Option<String>,
        json_fields: Option<String>,
    },
    Create(RepoSettings),
    Update {
        name: Option<String>,
        settings: RepoSettings,
    },
    Delete {
        confirm: String,
    },
    Fork {
        name: String,
        settings: RepoSettings,
    },
}

#[derive(Debug, Clone)]
pub struct ProjectRequest {
    pub workspace: Option<String>,
    pub profile: Option<String>,
    pub output: String,
    pub action: ProjectAction,
}

#[derive(Debug, Clone)]
pub enum ProjectAction {
    List {
        all: bool,
        fields: Option<String>,
        json_fields: Option<String>,
    },
    Get {
        key: String,
        fields: Option<String>,
        json_fields: Option<String>,
    },
    Create {
        key: String,
        name: String,
        description: Option<String>,
        is_private: bool,
    },
    Update {
        key: String,
        name: Option<String>,
        description: Option<String>,
        is_private: Option<bool>,
    },
    Delete {
        key: String,
        confirm: String,
    },
}

#[derive(Debug, Clone)]
pub struct PermissionRequest {
    pub workspace: Option<String>,
    pub scope: PermissionScope,
    pub kind: PrincipalKind,
    pub action: PermissionAction,
    pub output: String,
    pub profile: Option<String>,
}

#[derive(Debug, Clone)]
pub enum PermissionScope {
    Repo(Option<String>),
    Project(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrincipalKind {
    User,
    Group,
}

#[derive(Debug, Clone)]
pub enum PermissionAction {
    List { all: bool },
    Get { id: String },
    Set { id: String, permission: String },
    Remove { id: String, confirm: String },
}

#[derive(Debug, Clone)]
pub struct KeyRequest {
    pub target: KeyTarget,
    pub action: KeyAction,
    pub output: String,
    pub profile: Option<String>,
}

#[derive(Debug, Clone)]
pub enum KeyTarget {
    User(String),
    Repo {
        workspace: Option<String>,
        repo: Option<String>,
    },
    Project {
        workspace: Option<String>,
        key: String,
    },
}

#[derive(Debug, Clone)]
pub enum KeyAction {
    List {
        all: bool,
    },
    Get {
        id: String,
    },
    Add {
        input: PathBuf,
        label: Option<String>,
    },
    Update {
        id: String,
        label: Option<String>,
        comment: Option<String>,
    },
    Delete {
        id: String,
        confirm: String,
    },
}

#[derive(Debug, Clone)]
pub struct WebhookRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub profile: Option<String>,
    pub output: String,
    pub action: WebhookAction,
}

#[derive(Debug, Clone)]
pub enum WebhookAction {
    List {
        all: bool,
    },
    Get {
        uuid: String,
    },
    Create {
        url: String,
        description: String,
        active: bool,
        events: Vec<String>,
    },
    Update {
        uuid: String,
        url: Option<String>,
        description: Option<String>,
        active: Option<bool>,
        events: Vec<String>,
    },
    Delete {
        uuid: String,
        confirm: String,
    },
}

#[derive(Debug, Clone)]
pub struct RefRequest {
    pub kind: RefKind,
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub profile: Option<String>,
    pub output: String,
    pub action: RefAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    Branch,
    Tag,
}

#[derive(Debug, Clone)]
pub enum RefAction {
    List {
        all: bool,
        q: Option<String>,
        sort: Option<String>,
        fields: Option<String>,
    },
    Get {
        name: String,
        fields: Option<String>,
    },
    Create {
        name: String,
        target: String,
        message: Option<String>,
    },
    Delete {
        name: String,
    },
}

#[derive(Debug, Clone)]
pub struct DeploymentRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub profile: Option<String>,
    pub output: String,
    pub action: DeploymentAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeploymentResource {
    Deployment,
    Environment,
}

#[derive(Debug, Clone)]
pub enum DeploymentAction {
    List {
        resource: DeploymentResource,
        all: bool,
        fields: Option<String>,
    },
    Get {
        resource: DeploymentResource,
        uuid: String,
        fields: Option<String>,
    },
    Create {
        name: String,
        environment_type: String,
    },
    Update {
        uuid: String,
        input: String,
    },
    Delete {
        uuid: String,
        confirm: String,
    },
}

#[derive(Debug, Clone)]
pub struct PrListRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub output: String,
    pub all: bool,
    pub limit: Option<usize>,
    pub profile: Option<String>,
    pub states: Vec<String>,
    pub q: Option<String>,
    pub sort: Option<String>,
    pub fields: Option<String>,
    pub json_fields: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PrCreateRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub title: Option<String>,
    pub source: Option<String>,
    pub source_repo: Option<String>,
    pub destination: Option<String>,
    pub draft: bool,
    pub reviewers: Vec<String>,
    pub description: Option<String>,
    pub close_branch: bool,
    pub profile: Option<String>,
    pub output: String,
}

#[derive(Debug, Clone)]
pub struct PrMergeRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub id: Option<String>,
    pub message: Option<String>,
    pub strategy: Option<String>,
    pub close_branch: bool,
    pub profile: Option<String>,
    pub output: String,
}

#[derive(Debug, Clone)]
pub struct PrMergeStatusRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub id: Option<String>,
    pub task_id: String,
    pub profile: Option<String>,
    pub output: String,
}

#[derive(Debug, Clone)]
pub struct PrMergeQueueRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub profile: Option<String>,
    pub action: MergeQueueAction,
    pub output: String,
}

#[derive(Debug, Clone)]
pub enum MergeQueueAction {
    List {
        target_branch: Option<String>,
        all: bool,
    },
    Get {
        queue_uuid: String,
    },
    ListEntries {
        queue_uuid: String,
        all: bool,
    },
    GetEntry {
        queue_uuid: String,
        id: Option<String>,
    },
    RemoveEntry {
        queue_uuid: String,
        id: Option<String>,
    },
}

#[derive(Debug, Clone)]
pub struct PrGetRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub id: Option<String>,
    pub profile: Option<String>,
    pub output: String,
    pub fields: Option<String>,
    pub json_fields: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PrUpdateRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub id: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub source: Option<String>,
    pub destination: Option<String>,
    pub profile: Option<String>,
    pub output: String,
}

#[derive(Debug, Clone)]
pub struct PrApproveRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub id: Option<String>,
    pub profile: Option<String>,
    pub output: String,
}

#[derive(Debug, Clone)]
pub struct PrUnapproveRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub id: Option<String>,
    pub profile: Option<String>,
    pub output: String,
}

#[derive(Debug, Clone)]
pub struct PrRequestChangesRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub id: Option<String>,
    pub profile: Option<String>,
    pub output: String,
}

#[derive(Debug, Clone)]
pub struct PrRemoveRequestChangesRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub id: Option<String>,
    pub profile: Option<String>,
    pub output: String,
}

#[derive(Debug, Clone)]
pub struct PrDeclineRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub id: Option<String>,
    pub profile: Option<String>,
    pub output: String,
}

#[derive(Debug, Clone)]
pub struct PrCommentRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub id: Option<String>,
    pub content: Option<String>,
    pub parent: Option<String>,
    pub path: Option<String>,
    pub from: Option<std::num::NonZeroU32>,
    pub to: Option<std::num::NonZeroU32>,
    pub profile: Option<String>,
    pub output: String,
}

#[derive(Debug, Clone)]
pub struct PrCommentUpdateRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub id: Option<String>,
    pub comment_id: Option<String>,
    pub content: Option<String>,
    pub profile: Option<String>,
    pub output: String,
}

#[derive(Debug, Clone)]
pub struct PrCommentTargetRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub id: Option<String>,
    pub comment_id: Option<String>,
    pub profile: Option<String>,
    pub output: String,
}

#[derive(Debug, Clone)]
pub struct PrTaskRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub id: Option<String>,
    pub profile: Option<String>,
    pub output: String,
    pub action: PrTaskAction,
}

#[derive(Debug, Clone)]
pub enum PrTaskAction {
    List {
        all: bool,
        q: Option<String>,
        sort: Option<String>,
        fields: Option<String>,
    },
    Get {
        task_id: Option<String>,
        fields: Option<String>,
    },
    Create {
        content: Option<String>,
        comment_id: Option<String>,
    },
    Update {
        task_id: Option<String>,
        content: Option<String>,
        state: Option<String>,
    },
    Delete {
        task_id: Option<String>,
    },
}

#[derive(Debug, Clone)]
pub struct PrCommentsRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub id: Option<String>,
    pub comment_id: Option<String>,
    pub output: String,
    pub all: bool,
    pub profile: Option<String>,
    pub q: Option<String>,
    pub sort: Option<String>,
    pub fields: Option<String>,
    pub json_fields: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PrDiffRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub id: Option<String>,
    pub profile: Option<String>,
    pub output: String,
    pub name_only: bool,
}

#[derive(Debug, Clone)]
pub struct PrDiffstatRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub id: Option<String>,
    pub output: String,
    pub all: bool,
    pub profile: Option<String>,
    pub q: Option<String>,
    pub sort: Option<String>,
    pub fields: Option<String>,
    pub json_fields: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PrStatusesRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub id: Option<String>,
    pub output: String,
    pub all: bool,
    pub profile: Option<String>,
    pub q: Option<String>,
    pub sort: Option<String>,
    pub fields: Option<String>,
    pub json_fields: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PrMergeabilityRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub id: Option<String>,
    pub profile: Option<String>,
    pub output: String,
    pub q: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PrActivityRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub id: Option<String>,
    pub output: String,
    pub all: bool,
    pub profile: Option<String>,
    pub q: Option<String>,
    pub sort: Option<String>,
    pub fields: Option<String>,
    pub json_fields: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PipelineListRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub output: String,
    pub all: bool,
    pub limit: Option<usize>,
    pub profile: Option<String>,
    pub branch: Option<String>,
    pub status: Option<String>,
    pub commit: Option<String>,
    pub ref_name: Option<String>,
    pub selector_pattern: Option<String>,
    pub trigger_type: Option<String>,
    pub sort: Option<String>,
    pub fields: Option<String>,
    pub json_fields: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PipelineGetRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub uuid: Option<String>,
    pub build: Option<String>,
    pub positional_selector: Option<String>,
    pub profile: Option<String>,
    pub output: String,
    pub fields: Option<String>,
    pub json_fields: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PipelineStepsRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub uuid: Option<String>,
    pub build: Option<String>,
    pub positional_selector: Option<String>,
    pub output: String,
    pub all: bool,
    pub profile: Option<String>,
    pub sort: Option<String>,
    pub fields: Option<String>,
    pub json_fields: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PipelineStepRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub uuid: Option<String>,
    pub build: Option<String>,
    pub positional_selector: Option<String>,
    pub step: Option<String>,
    pub profile: Option<String>,
    pub output: String,
    pub action: PipelineStepAction,
}

#[derive(Debug, Clone)]
pub enum PipelineStepAction {
    Get,
    TestReport,
    TestCases { all: bool },
    TestCaseReasons { test_case: Option<String> },
    Start,
}

#[derive(Debug, Clone)]
pub struct RunnerRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub profile: Option<String>,
    pub output: String,
    pub action: RunnerAction,
}

#[derive(Debug, Clone)]
pub enum RunnerAction {
    List {
        all: bool,
    },
    Get {
        uuid: String,
    },
    Create {
        name: String,
        labels: Vec<String>,
        credentials_file: Option<PathBuf>,
    },
    Update {
        uuid: String,
        name: Option<String>,
        labels: Vec<String>,
    },
    Delete {
        uuid: String,
        confirm: String,
    },
}

#[derive(Debug, Clone)]
pub struct PipelineLogRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub uuid: Option<String>,
    pub build: Option<String>,
    pub positional_selector: Option<String>,
    pub step: Option<String>,
    pub log_uuid: Option<String>,
    pub range: Option<String>,
    pub profile: Option<String>,
    pub output: String,
}

#[derive(Debug, Clone)]
pub struct PipelineRunRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub branch: Option<String>,
    pub tag: Option<String>,
    pub commit: Option<String>,
    pub custom: Option<String>,
    pub pr: Option<std::num::NonZeroU64>,
    pub source: Option<String>,
    pub destination: Option<String>,
    pub destination_commit: Option<String>,
    pub selector_pattern: Option<String>,
    pub variables: Option<String>,
    pub yaml: Option<PathBuf>,
    pub profile: Option<String>,
    pub output: String,
}

#[derive(Debug, Clone)]
pub struct PipelineStopRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub uuid: Option<String>,
    pub build: Option<String>,
    pub positional_selector: Option<String>,
    pub profile: Option<String>,
    pub output: String,
}

#[derive(Debug, Clone)]
pub enum AuthRequest {
    Help,
    Login(AuthLoginRequest),
    Status(AuthStatusRequest),
    Logout(AuthLogoutRequest),
    Switch(AuthSwitchRequest),
    List(AuthListRequest),
}

#[derive(Debug, Clone)]
pub enum RepoRequest {
    Help,
    List(RepoListRequest),
    Target(RepoTargetRequest),
    ForkHelp,
    ForkList {
        list: RepoListRequest,
        repo: Option<String>,
    },
}

#[derive(Debug, Clone)]
pub enum SearchRequest {
    Help,
    Code(SearchCodeRequest),
}

#[derive(Debug, Clone)]
pub struct SearchCodeRequest {
    pub term: String,
    pub workspace: Option<String>,
    pub filters: Option<String>,
    pub all: bool,
    pub limit: Option<std::num::NonZeroUsize>,
    pub output: String,
    pub profile: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SnippetRequest {
    pub workspace: Option<String>,
    pub profile: Option<String>,
    pub action: SnippetAction,
}

#[derive(Debug, Clone)]
pub enum SnippetAction {
    Help,
    List {
        role: Option<String>,
        all: bool,
        output: String,
        json_fields: Option<String>,
    },
    Get {
        id: String,
        fields: Option<String>,
        output: String,
        json_fields: Option<String>,
    },
    File {
        id: String,
        path: String,
    },
    Create {
        files: Vec<PathBuf>,
        title: Option<String>,
        is_private: bool,
        output: String,
    },
    Update {
        id: String,
        title: Option<String>,
        files: Vec<PathBuf>,
        remove_files: Vec<String>,
        is_private: Option<bool>,
        output: String,
    },
    Delete {
        id: String,
        output: String,
    },
}

#[derive(Debug, Clone)]
pub enum PrRequest {
    Help,
    List(PrListRequest),
    Create(PrCreateRequest),
    Merge(PrMergeRequest),
    MergeStatus(PrMergeStatusRequest),
    MergeQueueHelp,
    MergeQueueEntryHelp,
    MergeQueue(PrMergeQueueRequest),
    Get(PrGetRequest),
    Update(PrUpdateRequest),
    Approve(PrApproveRequest),
    Unapprove(PrUnapproveRequest),
    RequestChanges(PrRequestChangesRequest),
    RemoveRequestChanges(PrRemoveRequestChangesRequest),
    Decline(PrDeclineRequest),
    Comment(PrCommentRequest),
    CommentUpdate(PrCommentUpdateRequest),
    CommentDelete(PrCommentTargetRequest),
    CommentResolve(PrCommentTargetRequest),
    CommentReopen(PrCommentTargetRequest),
    Comments(PrCommentsRequest),
    TaskHelp,
    Task(PrTaskRequest),
    Diff(PrDiffRequest),
    Diffstat(PrDiffstatRequest),
    Statuses(PrStatusesRequest),
    Mergeability(PrMergeabilityRequest),
    Activity(PrActivityRequest),
}

#[derive(Debug, Clone)]
pub enum PipelineRequest {
    Help,
    List(PipelineListRequest),
    Get(PipelineGetRequest),
    Steps(PipelineStepsRequest),
    StepHelp,
    Step(PipelineStepRequest),
    RunnerHelp,
    Runner(RunnerRequest),
    Log(PipelineLogRequest),
    Run(PipelineRunRequest),
    Stop(PipelineStopRequest),
}

#[derive(Debug, Clone)]
pub struct CommitReadRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub profile: Option<String>,
    pub action: CommitReadAction,
}

#[derive(Debug, Clone)]
pub enum CommitReadAction {
    List {
        revision: Option<String>,
        page: CommitPageOptions,
    },
    Get {
        sha: String,
        fields: Option<String>,
        json_fields: Option<String>,
        output: String,
    },
    Diff {
        spec: String,
        topic: Option<bool>,
    },
    Diffstat {
        spec: String,
        topic: Option<bool>,
        page: CommitPageOptions,
    },
    Patch {
        spec: String,
    },
}

#[derive(Debug, Clone)]
pub struct CommitPageOptions {
    pub all: bool,
    pub limit: Option<usize>,
    pub fields: Option<String>,
    pub json_fields: Option<String>,
    pub output: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitReportAction {
    List,
    Get,
    Put,
    Delete,
}

/// One request shape for all report actions; clap restricts which flags each action accepts.
#[derive(Debug, Clone)]
pub struct CommitReportRequest {
    pub action: CommitReportAction,
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub commit: Option<String>,
    pub id: Option<String>,
    pub input: Option<String>,
    pub output: String,
    pub all: bool,
    pub fields: Option<String>,
    pub profile: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CommitAnnotationRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub commit: String,
    pub report_id: String,
    pub profile: Option<String>,
    pub output: String,
    pub action: CommitAnnotationAction,
}

#[derive(Debug, Clone)]
pub enum CommitAnnotationAction {
    List {
        all: bool,
        fields: Option<String>,
    },
    Get {
        annotation_id: String,
        fields: Option<String>,
    },
    Put {
        annotation_id: String,
        input: String,
    },
    Bulk {
        input: String,
    },
    Delete {
        annotation_id: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitStatusAction {
    List,
    Get,
    Create,
    Update,
}

/// One request shape for all commit status actions; clap restricts which flags each action accepts.
#[derive(Debug, Clone)]
pub struct CommitStatusRequest {
    pub action: CommitStatusAction,
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub commit: Option<String>,
    pub key: Option<String>,
    pub state: Option<String>,
    pub url: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub refname: Option<String>,
    pub input: Option<String>,
    pub output: String,
    pub all: bool,
    pub q: Option<String>,
    pub sort: Option<String>,
    pub fields: Option<String>,
    pub json_fields: Option<String>,
    pub profile: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CommitReviewRequest {
    pub workspace: Option<String>,
    pub repo: Option<String>,
    pub commit: Option<String>,
    pub profile: Option<String>,
    pub output: String,
    pub action: CommitReviewAction,
}

#[derive(Debug, Clone)]
pub enum CommitReviewAction {
    List {
        all: bool,
        q: Option<String>,
        sort: Option<String>,
        fields: Option<String>,
    },
    Get {
        comment_id: Option<String>,
        fields: Option<String>,
    },
    Create {
        content: Option<String>,
        input: Option<PathBuf>,
        parent: Option<String>,
    },
    Update {
        comment_id: Option<String>,
        content: Option<String>,
        input: Option<PathBuf>,
    },
    Delete {
        comment_id: Option<String>,
    },
    Approve,
    Unapprove,
}

#[derive(Debug, Clone)]
pub enum CommitRequest {
    Help,
    Read(CommitReadRequest),
    CommentHelp,
    Review(CommitReviewRequest),
    ReportHelp,
    Report(CommitReportRequest),
    AnnotationHelp,
    Annotation(CommitAnnotationRequest),
    StatusHelp,
    Status(CommitStatusRequest),
}

#[derive(Debug, Clone)]
pub enum Request {
    RootHelp,
    Version,
    Skill,
    Completion(Option<String>),
    Auth(AuthRequest),
    Api(ApiRequest),
    Repo(RepoRequest),
    ProjectHelp,
    Project(ProjectRequest),
    PermissionHelp,
    Permission(PermissionRequest),
    KeyHelp,
    Key(KeyRequest),
    WebhookHelp,
    Webhook(WebhookRequest),
    RefHelp(RefKind),
    Ref(RefRequest),
    Search(SearchRequest),
    Snippet(SnippetRequest),
    Pr(PrRequest),
    Pipeline(PipelineRequest),
    DeploymentHelp(DeploymentResource),
    Deployment(DeploymentRequest),
    Commit(CommitRequest),
}

pub fn run<R: BufRead, O: Write, E: Write>(
    request: Request,
    stdin: &mut R,
    stdout: &mut O,
    stderr: &mut E,
    stdout_is_tty: bool,
    stderr_is_tty: bool,
) -> u8 {
    runtime::run(request, stdin, stdout, stderr, stdout_is_tty, stderr_is_tty)
}
