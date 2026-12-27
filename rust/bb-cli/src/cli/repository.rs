use bb_core::{
    CommitRequest, KeyRequest, KeyTarget, PermissionRequest, PermissionScope, PipelineRequest,
    PrRequest, RepoRequest, Request,
};

#[derive(Debug, Clone)]
pub(super) struct RepositoryTarget {
    pub(super) workspace: String,
    pub(super) repo: String,
}

pub(super) fn parse_repository_target(value: &str) -> Result<RepositoryTarget, String> {
    let mut parts = value.split('/');
    let workspace = parts.next().unwrap_or_default().trim();
    let repo = parts.next().unwrap_or_default().trim();
    if workspace.is_empty()
        || repo.is_empty()
        || parts.next().is_some()
        || workspace.chars().any(char::is_whitespace)
        || repo.chars().any(char::is_whitespace)
    {
        return Err("must use WORKSPACE/REPO with exactly one slash".to_string());
    }
    Ok(RepositoryTarget {
        workspace: workspace.to_string(),
        repo: repo.to_string(),
    })
}

pub(super) fn apply_repository_target(
    request: &mut Request,
    target: RepositoryTarget,
) -> Result<(), clap::Error> {
    match request {
        Request::Key(KeyRequest {
            target: KeyTarget::Repo { workspace, repo },
            ..
        }) => set_repository_target(workspace, repo, target),
        Request::Permission(PermissionRequest {
            workspace,
            scope: PermissionScope::Repo(repo),
            ..
        }) => set_repository_target(workspace, repo, target),
        Request::Repo(RepoRequest::Target(request)) => {
            set_repository_target(&mut request.workspace, &mut request.repo, target)
        }
        Request::Repo(RepoRequest::ForkList { list, repo }) => {
            set_repository_target(&mut list.workspace, repo, target)
        }
        Request::Webhook(request) => {
            set_repository_target(&mut request.workspace, &mut request.repo, target)
        }
        Request::Ref(request) => {
            set_repository_target(&mut request.workspace, &mut request.repo, target)
        }
        Request::Pr(request) => match request {
            PrRequest::Help
            | PrRequest::TaskHelp
            | PrRequest::MergeQueueHelp
            | PrRequest::MergeQueueEntryHelp => unsupported_repository_target(),
            PrRequest::List(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::Create(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::Merge(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::MergeStatus(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::MergeQueue(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::Get(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::Update(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::Approve(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::Unapprove(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::RequestChanges(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::RemoveRequestChanges(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::Decline(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::Comment(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::CommentUpdate(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::CommentDelete(request)
            | PrRequest::CommentResolve(request)
            | PrRequest::CommentReopen(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::Task(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::Comments(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::Diff(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::Diffstat(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::Statuses(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::Mergeability(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PrRequest::Activity(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
        },
        Request::Pipeline(request) => match request {
            PipelineRequest::Help | PipelineRequest::StepHelp | PipelineRequest::RunnerHelp => {
                unsupported_repository_target()
            }
            PipelineRequest::List(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PipelineRequest::Get(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PipelineRequest::Steps(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PipelineRequest::Step(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PipelineRequest::Runner(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PipelineRequest::Log(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PipelineRequest::Run(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            PipelineRequest::Stop(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
        },
        Request::Deployment(request) => {
            set_repository_target(&mut request.workspace, &mut request.repo, target)
        }
        Request::Commit(request) => match request {
            CommitRequest::Help
            | CommitRequest::CommentHelp
            | CommitRequest::ReportHelp
            | CommitRequest::AnnotationHelp
            | CommitRequest::StatusHelp => unsupported_repository_target(),
            CommitRequest::Review(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            CommitRequest::Read(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            CommitRequest::Report(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            CommitRequest::Annotation(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
            CommitRequest::Status(request) => {
                set_repository_target(&mut request.workspace, &mut request.repo, target)
            }
        },
        _ => unsupported_repository_target(),
    }
}

fn set_repository_target(
    workspace: &mut Option<String>,
    repo: &mut Option<String>,
    target: RepositoryTarget,
) -> Result<(), clap::Error> {
    if workspace.is_some() || repo.is_some() {
        return Err(clap::Error::raw(
            clap::error::ErrorKind::ArgumentConflict,
            "-R/--repository cannot be combined with --workspace or --repo",
        ));
    }
    *workspace = Some(target.workspace);
    *repo = Some(target.repo);
    Ok(())
}

fn unsupported_repository_target() -> Result<(), clap::Error> {
    Err(clap::Error::raw(
        clap::error::ErrorKind::ArgumentConflict,
        "-R/--repository is only valid for repository-scoped commands",
    ))
}
