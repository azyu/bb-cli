use std::io::{BufRead, Write};

use crate::error::CliError;
use crate::render::{self, ErrorEnvelope, ErrorPayload};
use crate::version;
use crate::{
    AuthRequest, CommitReadAction, CommitRequest, CompletionShell, PipelineRequest, PrRequest,
    RepoRequest, Request, SearchRequest, SnippetAction,
};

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
mod search;
mod snippet;
mod support;
mod webhook;

pub const STDIN_TOKEN_SENTINEL: &str = "__bb_stdin_token__";

pub fn run<R: BufRead, O: Write, E: Write>(
    request: Request,
    stdin: &mut R,
    stdout: &mut O,
    stderr: &mut E,
    stdout_is_tty: bool,
    stderr_is_tty: bool,
) -> u8 {
    match dispatch(
        &request,
        stdin,
        stdout,
        stderr,
        stdout_is_tty,
        stderr_is_tty,
    ) {
        Ok(()) => 0,
        Err(error) => {
            let _ = emit_error(&request, &error, stdout, stderr);
            1
        }
    }
}

fn dispatch<R: BufRead, O: Write, E: Write>(
    request: &Request,
    stdin: &mut R,
    stdout: &mut O,
    stderr: &mut E,
    stdout_is_tty: bool,
    stderr_is_tty: bool,
) -> Result<(), CliError> {
    match request {
        Request::RootHelp => {
            write!(stdout, "{}", render::root_usage())?;
        }
        Request::Version => {
            write!(
                stdout,
                "bb version {}\ncommit: {}\nbuilt: {}\n",
                version::display_version(),
                version::short_commit(),
                version::BUILD_DATE
            )?;
        }
        Request::Skill => {
            write!(stdout, "{}", render::skill())?;
        }
        Request::Completion(shell) => {
            let Some(shell) = shell.as_deref() else {
                write!(stdout, "{}", render::completion_usage())?;
                return Ok(());
            };
            let script = match normalize_completion_shell(shell)? {
                CompletionShell::Bash => render::bash_completion_script(),
                CompletionShell::Zsh => render::zsh_completion_script(),
                CompletionShell::Fish => render::fish_completion_script(),
                CompletionShell::Powershell => render::powershell_completion_script(),
            };
            writeln!(stdout, "{script}")?;
        }
        Request::Auth(auth) => auth::handle_auth(auth, stdin, stdout)?,
        Request::Api(api) => api::handle_api(api, stdin, stdout, stderr)?,
        Request::Repo(repo) => repo::handle_repo(repo, stdout)?,
        Request::ProjectHelp => write!(stdout, "{}", render::project_usage())?,
        Request::Project(project) => project::handle_project(project, stdout)?,
        Request::PermissionHelp => write!(stdout, "{}", render::permission_usage())?,
        Request::Permission(request) => permission::handle_permission(request, stdout)?,
        Request::KeyHelp => write!(stdout, "{}", render::key_usage())?,
        Request::Key(request) => keys::handle_key(request, stdin, stdout)?,
        Request::WebhookHelp => write!(stdout, "{}", render::webhook_usage())?,
        Request::Webhook(req) => webhook::handle_webhook(req, stdout)?,
        Request::RefHelp(kind) => write!(stdout, "{}", render::ref_usage(*kind))?,
        Request::Ref(request) => refs::handle_ref(request, stdout)?,
        Request::Search(search) => search::handle_search(search, stdout)?,
        Request::Snippet(snippet) => snippet::handle_snippet(snippet, stdout)?,
        Request::Pr(pr) => pr::handle_pr(pr, stdout, stderr, stdout_is_tty, stderr_is_tty)?,
        Request::Pipeline(pipeline) => pipeline::handle_pipeline(pipeline, stdin, stdout, stderr)?,
        Request::DeploymentHelp(resource) => {
            write!(stdout, "{}", render::deployment_usage(*resource))?
        }
        Request::Deployment(req) => deployment::handle_deployment(req, stdin, stdout)?,
        Request::Commit(commit) => commit::handle_commit(commit, stdin, stdout)?,
    }

    Ok(())
}

fn emit_error<O: Write, E: Write>(
    request: &Request,
    error: &CliError,
    stdout: &mut O,
    stderr: &mut E,
) -> Result<(), CliError> {
    if wants_json_errors(request) {
        return render::print_json(
            stdout,
            &ErrorEnvelope {
                error: ErrorPayload {
                    code: error.code(),
                    message: error.message(),
                },
            },
        );
    }
    writeln!(stderr, "{}", error.message()).map_err(CliError::from)
}

fn wants_json_errors(request: &Request) -> bool {
    match request {
        Request::Api(_) => true,
        Request::Auth(AuthRequest::List(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Repo(RepoRequest::List(req) | RepoRequest::ForkList { list: req, .. }) => {
            req.output.trim().eq_ignore_ascii_case("json")
        }
        Request::Repo(RepoRequest::Target(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Project(req) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Permission(req) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Key(req) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Webhook(req) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Ref(req) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Deployment(req) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Search(SearchRequest::Code(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Snippet(req) => match &req.action {
            SnippetAction::List { output, .. }
            | SnippetAction::Get { output, .. }
            | SnippetAction::Create { output, .. }
            | SnippetAction::Update { output, .. }
            | SnippetAction::Delete { output, .. } => output.trim().eq_ignore_ascii_case("json"),
            SnippetAction::Help | SnippetAction::File { .. } => false,
        },
        Request::Pr(PrRequest::List(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Pr(PrRequest::Create(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Pr(PrRequest::Merge(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Pr(PrRequest::MergeStatus(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Pr(PrRequest::MergeQueue(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Pr(PrRequest::Get(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Pr(PrRequest::Update(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Pr(PrRequest::Approve(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Pr(PrRequest::Unapprove(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Pr(PrRequest::RequestChanges(req)) => {
            req.output.trim().eq_ignore_ascii_case("json")
        }
        Request::Pr(PrRequest::RemoveRequestChanges(req)) => {
            req.output.trim().eq_ignore_ascii_case("json")
        }
        Request::Pr(PrRequest::Decline(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Pr(PrRequest::Comment(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Pr(PrRequest::CommentUpdate(req)) => {
            req.output.trim().eq_ignore_ascii_case("json")
        }
        Request::Pr(
            PrRequest::CommentDelete(req)
            | PrRequest::CommentResolve(req)
            | PrRequest::CommentReopen(req),
        ) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Pr(PrRequest::Task(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Pr(PrRequest::Comments(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Pr(PrRequest::Diff(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Pr(PrRequest::Diffstat(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Pr(PrRequest::Statuses(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Pr(PrRequest::Mergeability(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Pr(PrRequest::Activity(req)) => req.output.trim().eq_ignore_ascii_case("json"),
        Request::Pipeline(PipelineRequest::List(req)) => {
            req.output.trim().eq_ignore_ascii_case("json")
        }
        Request::Pipeline(PipelineRequest::Get(req)) => {
            req.output.trim().eq_ignore_ascii_case("json")
        }
        Request::Pipeline(PipelineRequest::Steps(req)) => {
            req.output.trim().eq_ignore_ascii_case("json")
        }
        Request::Pipeline(PipelineRequest::Step(req)) => {
            req.output.trim().eq_ignore_ascii_case("json")
        }
        Request::Pipeline(PipelineRequest::Runner(req)) => {
            req.output.trim().eq_ignore_ascii_case("json")
        }
        Request::Pipeline(PipelineRequest::Log(req)) => {
            req.output.trim().eq_ignore_ascii_case("json")
        }
        Request::Pipeline(PipelineRequest::Run(req)) => {
            req.output.trim().eq_ignore_ascii_case("json")
        }
        Request::Pipeline(PipelineRequest::Stop(req)) => {
            req.output.trim().eq_ignore_ascii_case("json")
        }
        Request::Commit(CommitRequest::Read(req)) => match &req.action {
            CommitReadAction::List { page, .. } | CommitReadAction::Diffstat { page, .. } => {
                page.output.trim().eq_ignore_ascii_case("json")
            }
            CommitReadAction::Get { output, .. } => output.trim().eq_ignore_ascii_case("json"),
            CommitReadAction::Diff { .. } | CommitReadAction::Patch { .. } => false,
        },
        Request::Commit(CommitRequest::Review(req)) => {
            req.output.trim().eq_ignore_ascii_case("json")
        }
        Request::Commit(CommitRequest::Report(req)) => {
            req.output.trim().eq_ignore_ascii_case("json")
        }
        Request::Commit(CommitRequest::Annotation(req)) => {
            req.output.trim().eq_ignore_ascii_case("json")
        }
        Request::Commit(CommitRequest::Status(req)) => {
            req.output.trim().eq_ignore_ascii_case("json")
        }
        _ => false,
    }
}

fn normalize_completion_shell(value: &str) -> Result<CompletionShell, CliError> {
    match value.trim().to_lowercase().as_str() {
        "bash" => Ok(CompletionShell::Bash),
        "zsh" => Ok(CompletionShell::Zsh),
        "fish" => Ok(CompletionShell::Fish),
        "powershell" => Ok(CompletionShell::Powershell),
        other => Err(CliError::InvalidInput(format!(
            "unsupported shell: {other}"
        ))),
    }
}
