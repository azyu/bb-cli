use std::env;
use std::io::Write;

use serde::Serialize;
use serde_json::{Map, Value};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use unicode_width::UnicodeWidthStr;

use crate::error::CliError;
use crate::version;
use crate::{DeploymentResource, RefKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorOutput {
    Text,
    Json,
}

#[derive(Debug, Serialize)]
pub struct ErrorEnvelope {
    pub error: ErrorPayload,
}

#[derive(Debug, Serialize)]
pub struct ErrorPayload {
    pub code: &'static str,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct PrTableRow {
    pub id: u64,
    pub title: String,
    pub branch: String,
    pub created_on: String,
}

pub fn print_json<W: Write, T: Serialize + ?Sized>(
    writer: &mut W,
    value: &T,
) -> Result<(), CliError> {
    let payload = serde_json::to_string_pretty(value)
        .map_err(|error| CliError::Internal(error.to_string()))?;
    writer.write_all(payload.as_bytes())?;
    writer.write_all(b"\n")?;
    Ok(())
}

pub fn project_json_object(value: &Value, fields: &[String]) -> Value {
    let object = value.as_object().cloned().unwrap_or_default();
    let mut projected = Map::new();
    for field in fields {
        if let Some(value) = object.get(field) {
            projected.insert(field.clone(), value.clone());
        }
    }
    Value::Object(projected)
}

pub fn project_json_list(values: &[Value], fields: &[String]) -> Vec<Value> {
    values
        .iter()
        .map(|value| project_json_object(value, fields))
        .collect()
}

pub fn root_usage() -> String {
    format!(
        "bb - Bitbucket CLI (Cloud MVP)\nVersion: {}\n\nUsage:\n  bb <command> [subcommand] [flags]\n\nCommands:\n  auth       Authenticate and inspect auth status\n  api        Call Bitbucket Cloud REST endpoints\n  repo       Repository operations\n  project    Manage workspace projects\n  ssh-key    Manage user SSH public keys\n  webhook    Manage repository and workspace webhooks\n  branch     Manage repository branches\n  tag        Manage repository tags\n  search     Search workspace code\n  snippet    Workspace snippets\n  version    Show CLI version metadata\n  pr         Pull request operations\n  pipeline   Pipeline operations\n  deployment Inspect deployments and manage environments\n  commit     Commit history, comparisons, comments, approvals, reports and statuses\n  completion Shell completion\n  skill      Print the agent skill for coding agents\n\nQuick start:\n  printf '%s\\n' \"$BITBUCKET_TOKEN\" | bb auth login --with-token --username you@example.com\n  bb pr create --workspace acme --repo widgets --title \"Add widget support\" --source feature/widgets --destination main\n  bb pr comments 123 --workspace acme --repo widgets\n\nNotes:\n  - Add --output json where supported. bb api uses the response content type.\n  - Use -R WORKSPACE/REPO for a single repo, webhook, branch, tag, pr, pipeline, deployment or commit command. Use --workspace for repo list.\n  - Inside a Bitbucket clone, most commands can infer the repository.\n",
        version::display_version()
    )
}

pub fn auth_usage() -> &'static str {
    "Authenticate and inspect auth status\n\nUsage:\n  bb auth <command>\n\nCommands:\n  login    Authenticate with Bitbucket\n  status   Show local profile settings or verify with GET /user (--verify)\n  list     List saved profiles (--output table|json)\n  switch   Set the active profile (requires --profile <NAME>)\n  logout   Remove stored credentials\n"
}

pub fn repo_usage() -> &'static str {
    "Repository operations\n\nUsage:\n  bb repo <command> [options]\n\nCommands:\n  list            List repositories in a workspace\n  get (view)      Show one repository\n  create          Create a private Git repository unless --public is set\n  update (edit)   Change only the supplied settings\n  delete          Permanently delete an explicit target with --confirm WORKSPACE/REPO\n  fork            List forks or create a fork in the parent workspace\n  permission      Manage direct user and group grants on an explicit repository\n  deploy-key      Manage deploy keys on an explicit repository\n\nUse --workspace for list. For one repository, use -R WORKSPACE/REPO or both --workspace and --repo. Specify both values explicitly for repo create, repo delete, repo permission and repo deploy-key.\n"
}

pub fn repo_fork_usage() -> &'static str {
    "Repository forks\n\nUsage:\n  bb repo fork <command> [options]\n\nCommands:\n  list [--all]          List forks of the selected repository\n  create --name SLUG    Create a fork in the parent workspace (private by default)\n\nExample:\n  bb repo fork create -R acme/widgets --name widgets-fork\n"
}

pub(crate) fn permission_usage() -> &'static str {
    "Direct user and group permissions\n\nUsage:\n  bb repo permission <command> -R WORKSPACE/REPO\n  bb project permission <command> --workspace WORKSPACE --key KEY\n\nCommands:\n  list    --users or --groups [--all]\n  get     --user ID or --group SLUG\n  set     --user ID or --group SLUG, plus --permission LEVEL\n  remove  --user ID or --group SLUG, plus --confirm SCOPE/WORKSPACE/RESOURCE/KIND/ID\n\nUse an Atlassian account ID or brace-wrapped user UUID for --user. Set and remove verify account IDs without a colon first (read:repository:bitbucket or read:project:bitbucket).\nUse read, write or admin. Projects also accept create-repo. A direct grant of none or removal can leave inherited access intact.\n"
}

pub(crate) fn project_usage() -> &'static str {
    "Workspace projects\n\nUsage:\n  bb project <command> [--workspace WORKSPACE] [options]\n\nCommands:\n  list [--all]                   List projects (first page by default)\n  get (view) KEY                 Show a project by key\n  create --key KEY --name NAME   Create a project (private by default)\n  update (edit) KEY              Change only the supplied settings\n  delete KEY                     Delete an empty project with --workspace and --confirm WORKSPACE/KEY\n  permission                     Manage direct user and group grants with --workspace and --key\n  deploy-key                     Manage deploy keys with --workspace and --key\n"
}

pub(crate) fn key_usage() -> &'static str {
    "SSH public keys and deploy keys\n\nUsage:\n  bb ssh-key <command> --user ACCOUNT\n  bb repo deploy-key <command> -R WORKSPACE/REPO\n  bb project deploy-key <command> --workspace WORKSPACE --key KEY\n\nCommands:\n  list [--all]         List the first page or all pages\n  get (view) KEY_ID    Show one key by user key UUID or deploy key ID\n  add --input FILE     Read one OpenSSH public key (- for stdin). Optional --label TEXT\n  update (edit) KEY_ID Change --label on a user or repository key. Repositories also accept --comment\n  delete KEY_ID        Repeat user/ACCOUNT/UUID, repo/WORKSPACE/REPO/ID or project/WORKSPACE/KEY/ID with --confirm\n\nSelect the owner explicitly. Never supply private keys. Use --output json for public key data.\n"
}

pub(crate) fn webhook_usage() -> &'static str {
    "Repository and workspace webhooks\n\nUsage:\n  bb webhook <command> [options]\n\nCommands:\n  list [--all]        List webhooks (first page by default)\n  get (view) UUID     Show a webhook without its callback URL or signing key\n  create              Supply --url, --description, --active true|false and one or more --event flags\n  update (edit) UUID  Change at least one setting. Repeat --event to replace the event list\n  delete UUID         Delete without a prompt after --confirm TARGET/UUID\n\nUse -R WORKSPACE/REPO or --workspace WORKSPACE --repo REPO for a repository.\nUse --workspace WORKSPACE alone for the entire workspace. Git inference is disabled.\n"
}

pub fn ref_usage(kind: RefKind) -> String {
    let (name, message) = match kind {
        RefKind::Branch => ("branch", ""),
        RefKind::Tag => ("tag", " [--message <TEXT>]"),
    };
    format!(
        "Repository {name} operations\n\nUsage:\n  bb {name} <command> [options]\n\nCommands:\n  list [--all]    List names and target commits\n  get <NAME>      Show one {name} (alias: view)\n  create <NAME> --target <REVISION>{message}\n  delete <NAME>   Delete one {name} without prompting\n"
    )
}

pub fn search_usage() -> &'static str {
    "Search a Bitbucket workspace\n\nUsage:\n  bb search <command>\n\nCommands:\n  code <TERM>   Find matching files across repositories\n"
}

pub fn snippet_usage() -> &'static str {
    "Workspace snippets\n\nUsage:\n  bb snippet <command> [--workspace WORKSPACE]\n\nCommands:\n  list            List snippets in a workspace\n  get (view)      Show metadata and file names\n  file            Write the original file bytes to stdout\n  create          Upload files to a new snippet (private by default)\n  update (edit)   Update metadata or files\n  delete          Delete a snippet without prompting\n"
}

pub fn pr_usage() -> &'static str {
    "Pull request operations\n\nUsage:\n  bb pr <command>\n\nCommands:\n  list                    List pull requests\n  create                  Create a pull request or draft from a branch or fork\n  merge                   Merge a pull request\n  merge-status            Check a merge task once by --task-id\n  merge-queue             Inspect merge queues and manage queued pull requests\n  get                     Get a pull request (alias: view)\n  update                  Update a pull request (alias: edit)\n  approve                 Approve a pull request\n  unapprove               Unapprove a pull request\n  request-changes         Request changes on a pull request\n  remove-request-changes  Remove change request for a pull request\n  decline                 Decline a pull request (alias: close)\n  comment                 Create a new pull request comment\n  comment-update          Update an existing pull request comment\n  comment-delete          Delete a pull request comment without prompting\n  comment-resolve         Resolve a pull request comment thread\n  comment-reopen          Reopen a resolved pull request comment thread\n  comments                List pull request comments\n  task                    Manage review tasks on a pull request\n  diff                    Get the diff for a pull request\n  diffstat                List pull request file changes and line counts\n  statuses                List commit statuses for a pull request (alias: checks)\n  mergeability            Show pull request mergeability checks and blocking reasons\n  activity                List pull request activity\n"
}

pub fn pr_task_usage() -> &'static str {
    "Pull request review tasks\n\nUsage:\n  bb pr task <command> <PR_ID> [options]\n\nCommands:\n  list           List review tasks\n  get (view)     Get a task by --task-id\n  create         Create a task with --content and optional --comment-id\n  update (edit)  Change --content or --state by --task-id\n  delete         Delete a task by --task-id without prompting\n"
}

pub fn merge_queue_usage() -> &'static str {
    "Merge queues\n\nUsage:\n  bb pr merge-queue <command>\n\nCommands:\n  list   List queues, optionally filtered by --target-branch\n  get    Show a queue by --queue-uuid\n  entry  List, inspect or remove queued pull requests\n"
}

pub fn merge_queue_entry_usage() -> &'static str {
    "Queued pull requests\n\nUsage:\n  bb pr merge-queue entry <command> --queue-uuid <UUID>\n\nCommands:\n  list    List queued pull requests\n  get     Show one queued PR by ID\n  remove  Request asynchronous removal of one PR by ID\n"
}

pub fn pipeline_usage() -> &'static str {
    "Pipeline operations\n\nUsage:\n  bb pipeline <command>\n\nCommands:\n  list   List pipelines by branch, status, commit or trigger\n  get    Get a pipeline\n  steps  List pipeline steps\n  step   Inspect a step, read its test results or request a start\n  runner Manage repository and workspace runners\n  log    Read a step or container log, optionally by byte range\n  run    Run a pipeline from the repository or supply YAML with --yaml\n  stop   Stop a pipeline (alias: cancel)\n"
}

pub fn pipeline_runner_usage() -> &'static str {
    "Pipeline runners\n\nUsage:\n  bb pipeline runner <command> [options]\n\nCommands:\n  list [--all]          List runners (first page by default)\n  get (view) UUID       Show a runner's status and labels\n  create --name NAME    Create a runner with optional --label values\n                        Keep its credentials with --credentials-file PATH\n  update (edit) UUID    Change --name or replace custom labels with repeated --label\n  delete UUID           Repeat the exact target and UUID with --confirm TARGET/UUID\n\nUse -R WORKSPACE/REPO or both --workspace and --repo for a repository.\nUse --workspace alone for the workspace. Bitbucket returns credentials only at creation.\n"
}

pub fn pipeline_step_usage() -> &'static str {
    "Pipeline step operations\n\nUsage:\n  bb pipeline step <command> <selector> --step <UUID> [options]\n\nCommands:\n  get (view)         Show step details\n  test-report        Show the test report summary\n  test-cases         List test cases (first page by default, --all for every page)\n  test-case-reasons  Show test output for --test-case <UUID>\n  start              Request a start for a paused or halted step (HTTP 202)\n"
}

pub(crate) fn deployment_usage(resource: DeploymentResource) -> &'static str {
    match resource {
        DeploymentResource::Deployment => "\
Repository deployments

Usage:
  bb deployment <command> [options]

Commands:
  list [--all]    Show the first page or all deployments
  get UUID        Show one deployment (alias: view)
  environment     Inspect or manage deployment environments

Select the repository with -R WORKSPACE/REPO or use the local Bitbucket origin.
",
        DeploymentResource::Environment => "\
Deployment environments

Usage:
  bb deployment environment <command> [options]

Commands:
  list [--all]                    Show the first page or all environments
  get UUID                        Show one environment (alias: view)
  create --name NAME --type TYPE  Use TEST, STAGING or PRODUCTION
  update UUID --input FILE        Submit a JSON change (alias: edit, - for stdin). HTTP 202 confirms acceptance only.
  delete UUID                     Require an explicit repository and --confirm WORKSPACE/REPO/UUID

Reads need read:pipeline:bitbucket or pipeline. Writes need admin:pipeline:bitbucket
for API tokens or repository:admin for access tokens. Deletion needs the read scope as well.
Check scopes on HTTP 403 or 410.
",
    }
}

pub fn commit_usage() -> &'static str {
    "Commit operations\n\nUsage:\n  bb commit <command>\n\nCommands:\n  list       List history across all refs or from --revision\n  get        Show a commit by hash (alias: view)\n  diff       Write raw diff bytes\n  diffstat   List changed files and line counts\n  patch      Write raw patch bytes or a patch series\n  comment    Manage comments on a specific commit\n  approve    Approve a commit with --commit <SHA>\n  unapprove  Withdraw your approval with --commit <SHA>\n  report     Manage Code Insights reports on a commit\n  status     Manage build statuses on a commit\n\nCompare one revision with its first parent or pass SOURCE..DESTINATION (source first).\n"
}

pub fn commit_comment_usage() -> &'static str {
    "Commit comments\n\nUsage:\n  bb commit comment <command> --commit <SHA> [options]\n\nCommands:\n  list [--all]                            List comments, oldest first by default\n  get --comment-id <ID>                   Show one comment (alias: view)\n  create [--parent <ID>]                  Post a comment or reply\n  update --comment-id <ID>                Replace comment text (alias: edit)\n  delete --comment-id <ID>                Delete a comment without prompting\n\nFor create and update, use --content <TEXT> or --input <FILE> (- for stdin).\n"
}

pub fn commit_report_usage() -> &'static str {
    "Code Insights report operations\n\nUsage:\n  bb commit report <command> --commit <SHA> [--id <REPORT_ID>]\n\nCommands:\n  list        List reports on a commit\n  get         Get a report\n  put         Create or update a report from a JSON body\n  delete      Delete a report\n  annotation  Manage findings on an existing report\n"
}

pub(crate) fn commit_annotation_usage() -> &'static str {
    "Code Insights report annotations\n\nUsage:\n  bb commit report annotation <command> --commit <SHA> --id <REPORT_ID> [options]\n\nCommands:\n  list [--all]                 List findings (first page by default)\n  get --annotation-id <ID>     Show one annotation\n  put --annotation-id <ID>     Save one JSON object\n  bulk                         Submit an array of 1–100 annotations with unique external_id values\n  delete --annotation-id <ID>  Delete one annotation without prompting\n\nFor put and bulk, use --input <FILE> (- for stdin). Each annotation needs annotation_type and summary.\n"
}

pub fn commit_status_usage() -> &'static str {
    "Commit build status operations\n\nUsage:\n  bb commit status <command> --commit <SHA> [--key <KEY>]\n\nCommands:\n  list    List statuses on a commit\n  get     Get a build status (alias: view)\n  create  Create a build status\n  update  Update a build status (alias: edit)\n"
}

pub fn completion_usage() -> &'static str {
    "Generate shell completion scripts\n\nUsage:\n  bb completion <shell>\n\nShells:\n  bash         Bash completion\n  zsh          Zsh completion\n  fish         Fish completion\n  powershell   PowerShell completion\n"
}

/// Agent skill printed by `bb skill`; compiled in so it always matches this binary.
pub fn skill() -> &'static str {
    include_str!("SKILL.md")
}

pub fn bash_completion_script() -> &'static str {
    r#"_bb_complete() {
  local cur="${COMP_WORDS[COMP_CWORD]}"
  local prev="${COMP_WORDS[COMP_CWORD-1]}"
  local cmd="${COMP_WORDS[1]}"
  if [[ "${cmd}" == pipeline && "${COMP_WORDS[2]}" == list && COMP_CWORD -ge 3 ]]; then
    case "${prev}" in
      --status)       COMPREPLY=($(compgen -W "PARSING PENDING PAUSED HALTED BUILDING ERROR PASSED FAILED STOPPED UNKNOWN" -- "${cur}"));;
      --trigger-type) COMPREPLY=($(compgen -W "PUSH MANUAL SCHEDULED PARENT_STEP" -- "${cur}"));;
      *)              COMPREPLY=($(compgen -W "--status --commit --ref-name --selector-pattern --trigger-type --branch --all --limit --sort --fields --output --json-fields --workspace --repo --repository --profile --help" -- "${cur}"));;
    esac
    return
  fi
  local i choices group="" action="" sub=""
  for ((i=1; i<COMP_CWORD; i++)); do
    # Bash 4+ splits --repo=value into three words.
    if [[ "${COMP_WORDS[i+1]}" == "=" ]]; then ((i+=2)); continue; fi
    case "${COMP_WORDS[i]}" in
      -R|--repository|--profile|--workspace|--repo) ((i+=1)); continue;;
      --*=*|-R?*) continue;;
    esac
    if [[ -z "$group" ]]; then group="${COMP_WORDS[i]}"; continue; fi
    if [[ "$action" == report && "${COMP_WORDS[i]}" == annotation ]]; then action=report:annotation; continue; fi
    if [[ -n "$action" ]]; then sub="${COMP_WORDS[i]}"; break; fi
    action="${COMP_WORDS[i]}"
    [[ "$group:$action" == pipeline:runner || "$group:$action" == commit:comment || "$group:$action" == commit:report || "$group:$action" == repo:fork || "$group:$action" == repo:permission || "$group:$action" == project:permission || "$group:$action" == repo:deploy-key || "$group:$action" == project:deploy-key || "$group:$action" == deployment:environment ]] || break
  done
  if [[ "$group:$action" == pipeline:runner ]]; then
    choices="--workspace --repo -R --repository --profile --help"
    case "$sub:$prev" in
      list:--output) choices="table json";;
      *:--output) choices="text json";;
      list:*) choices+=" --all --output";;
      get:*|view:*) choices+=" --output";;
      create:--credentials-file)
        local file
        COMPREPLY=()
        while IFS= read -r file; do COMPREPLY+=("$file"); done < <(compgen -f -- "$cur")
        return;;
      create:*) choices+=" --name --label --credentials-file --output";;
      update:*|edit:*) choices+=" --name --label --output";;
      delete:*) choices+=" --confirm --output";;
      *) choices+=" list get view create update edit delete";;
    esac
    COMPREPLY=($(compgen -W "$choices" -- "$cur"))
    return
  fi
  if [[ "$group" == pipeline && "$action" == run ]]; then
    case "${prev}" in
      --variables|--yaml)
        local file
        COMPREPLY=()
        while IFS= read -r file; do COMPREPLY+=("$file"); done < <(compgen -f -- "${cur}")
        ;;
      --output) COMPREPLY=($(compgen -W "text json" -- "${cur}"));;
      *) COMPREPLY=($(compgen -W "--branch --tag --commit --custom --pr --source --destination --destination-commit --selector-pattern --variables --yaml --output --workspace --repo --repository --profile --help" -- "${cur}"));;
    esac
    return
  fi
  if [[ "$group" == auth && "$action" == status ]]; then
    COMPREPLY=($(compgen -W "--verify --profile --help" -- "$cur"))
    return
  fi
  if [[ "$group" == ssh-key || "$action" == deploy-key && ( "$group" == repo || "$group" == project ) ]]; then
    choices="--output --profile --help"
    case "$group" in
      ssh-key) sub="$action"; choices+=" --user";;
      repo) choices+=" --workspace --repo -R --repository";;
      project) choices+=" --workspace --key";;
    esac
    case "$sub:$prev" in
      list:--output) choices="table json";;
      *:--output) choices="text json";;
      add:--input)
        local file
        COMPREPLY=()
        while IFS= read -r file; do COMPREPLY+=("$file"); done < <(compgen -f -- "$cur")
        return;;
      list:*) choices+=" --all";;
      get:*|view:*) ;;
      add:*) choices+=" --input --label";;
      update:*|edit:*) choices+=" --label"; [[ "$group" == repo ]] && choices+=" --comment";;
      delete:*) choices+=" --confirm";;
      *) choices="list get view add delete"; [[ "$group" == project ]] || choices+=" update edit";;
    esac
    COMPREPLY=($(compgen -W "$choices" -- "$cur"))
    return
  fi
  if [[ ( "$group" == repo || "$group" == project ) && "$action" == permission ]]; then
    choices="--workspace --output --profile --help"
    if [[ "$group" == repo ]]; then choices+=" --repo -R --repository"; else choices+=" --key"; fi
    case "$sub:$prev" in
      list:--output) choices="table json";;
      *:--output) choices="text json";;
      set:--permission) choices="read write admin"; [[ "$group" == project ]] && choices+=" create-repo";;
      list:*) choices+=" --users --groups --all";;
      get:*) choices+=" --user --group";;
      set:*) choices+=" --user --group --permission";;
      remove:*) choices+=" --user --group --confirm";;
      *) choices="list get set remove";;
    esac
    COMPREPLY=($(compgen -W "$choices" -- "$cur"))
    return
  fi
  if [[ "$group" == deployment ]]; then
    [[ "$action" == environment ]] && action="environment:$sub"
    choices="--workspace --repo -R --repository --profile --help"
    case "$action:$prev" in
      list:--output|environment:list:--output) choices="table json";;
      *:--output) choices="text json";;
      environment:create:--type) choices="TEST STAGING PRODUCTION";;
      environment:update:--input|environment:edit:--input)
        local file
        COMPREPLY=()
        while IFS= read -r file; do COMPREPLY+=("$file"); done < <(compgen -f -- "$cur")
        return
        ;;
      list:*|environment:list:*) choices+=" --all --fields --output";;
      get:*|view:*|environment:get:*|environment:view:*) choices+=" --fields --output";;
      environment:create:*) choices+=" --name --type --output";;
      environment:update:*|environment:edit:*) choices+=" --input --output";;
      environment:delete:*) choices+=" --confirm --output";;
      environment:*) choices+=" list get view create update edit delete";;
      *) choices+=" list get view environment";;
    esac
    COMPREPLY=($(compgen -W "$choices" -- "$cur"))
    return
  fi
  if [[ "$group" == project ]]; then
    choices="--workspace --output --profile --help"
    case "$action:$prev" in
      list:--output) choices="table json";;
      *:--output) choices="text json";;
      list:*) choices+=" --all --fields --json-fields";;
      get:*|view:*) choices+=" --fields --json-fields";;
      create:*) choices+=" --key --name --description --public --private";;
      update:*|edit:*) choices+=" --name --description --public --private";;
      delete:*) choices+=" --confirm";;
      *) choices="list get view create update edit delete permission deploy-key --workspace --profile --help";;
    esac
    COMPREPLY=($(compgen -W "$choices" -- "$cur"))
    return
  fi
  if [[ "$group" == webhook ]]; then
    choices="--workspace --repo -R --repository --profile --help"
    case "$action:$prev" in
      list:--output) choices="table json";;
      *:--output) choices="text json";;
      *:--active) choices="true false";;
      list:*) choices+=" --all --output";;
      get:*|view:*) choices+=" --output";;
      create:*|update:*|edit:*) choices+=" --url --description --active --event --output";;
      delete:*) choices+=" --confirm --output";;
      *) choices+=" list get view create update edit delete";;
    esac
    COMPREPLY=($(compgen -W "$choices" -- "$cur"))
    return
  fi
  if [[ "$group" == repo ]]; then
    [[ "$action" == fork ]] && action="fork:$sub"
    choices="--workspace --output --profile --help"
    [[ "$action" == list ]] || choices+=" --repo -R --repository"
    case "$action:$prev" in
      list:--output|fork:list:--output) choices="table json";;
      *:--output) choices="text json";;
      list:*|fork:list:*) choices+=" --all --q --sort --fields --json-fields";;
      get:*|view:*) choices+=" --fields --json-fields";;
      create:*) choices+=" --description --project-key --public --private";;
      update:*|edit:*|fork:create:*) choices+=" --name --description --project-key --public --private";;
      delete:*) choices+=" --confirm";;
      fork:*) choices="list create";;
      *) choices="list get view create update edit delete fork permission deploy-key";;
    esac
    COMPREPLY=($(compgen -W "$choices" -- "$cur"))
    return
  fi
  if [[ "$group" == api ]]; then
    case "$prev" in
      --file|--input)
        local file
        COMPREPLY=()
        while IFS= read -r file; do COMPREPLY+=("$file"); done < <(compgen -f -- "$cur")
        return
        ;;
      --method) choices="GET POST PUT PATCH DELETE HEAD OPTIONS";;
      *) choices="--method --input --file --branch --message --paginate --q --sort --fields --profile --help";;
    esac
    COMPREPLY=($(compgen -W "$choices" -- "$cur"))
    return
  fi
  if [[ "$group" == commit ]]; then
    choices="--workspace --repo -R --repository --profile --help"
    case "$action:$prev" in
      list:--output|diffstat:--output) choices="table json";;
      get:--output|view:--output)      choices="text json";;
      diff:--topic|diffstat:--topic)   choices="true false";;
      list:*)     choices+=" --revision --all -L --limit --fields --json-fields --output";;
      get:*|view:*) choices+=" --fields --json-fields --output";;
      diff:*)     choices+=" --topic";;
      diffstat:*) choices+=" --topic --all -L --limit --fields --json-fields --output";;
      patch:*)    ;;
      comment:*|approve:*|unapprove:*)
        choices+=" --commit --output"
        case "$sub:$prev" in
          list:--output) choices="table json";;
          *:--output)    choices="text json";;
          *:--input)
            local file
            COMPREPLY=()
            while IFS= read -r file; do COMPREPLY+=("$file"); done < <(compgen -f -- "$cur")
            return
            ;;
          list:*)          choices+=" --all --q --sort --fields";;
          get:*|view:*)    choices+=" --comment-id --fields";;
          create:*)        choices+=" --content --body --input --parent";;
          update:*|edit:*) choices+=" --comment-id --content --body --input";;
          delete:*)        choices+=" --comment-id";;
          *) [[ "$action" == comment ]] && choices="list get view create update edit delete";;
        esac
        ;;
      report:annotation:*)
        choices+=" --commit --id --output"
        case "$sub:$prev" in
          list:--output) choices="table json";;
          *:--output)    choices="text json";;
          *:--input)
            local file
            COMPREPLY=()
            while IFS= read -r file; do COMPREPLY+=("$file"); done < <(compgen -f -- "$cur")
            return
            ;;
          list:*)   choices+=" --all --fields";;
          get:*)    choices+=" --annotation-id --fields";;
          put:*)    choices+=" --annotation-id --input";;
          bulk:*)   choices+=" --input";;
          delete:*) choices+=" --annotation-id";;
          *)        choices="list get put bulk delete";;
        esac
        ;;
      report:*)
        choices+=" --commit --output"
        case "$sub:$prev" in
          list:--output) choices="table json";;
          *:--output)    choices="text json";;
          put:--input)
            local file
            COMPREPLY=()
            while IFS= read -r file; do COMPREPLY+=("$file"); done < <(compgen -f -- "$cur")
            return
            ;;
          list:*)   choices+=" --all --fields";;
          get:*)    choices+=" --id --fields";;
          put:*)    choices+=" --id --input";;
          delete:*) choices+=" --id";;
          *)        choices="list get put delete annotation";;
        esac
        ;;
      status:*)   choices="list get view create update edit";;
      *)          choices="list get view diff diffstat patch report status comment approve unapprove";;
    esac
    COMPREPLY=($(compgen -W "$choices" -- "$cur"))
    return
  fi
  if [[ "$group" == pipeline && "$action" == log ]]; then
    choices="--uuid --build --step --log-uuid --range --output --workspace --repo -R --repository --profile --help"
    [[ "$prev" == --output ]] && choices="text json"
    COMPREPLY=($(compgen -W "$choices" -- "$cur"))
    return
  fi
  if [[ "$group" == branch || "$group" == tag ]]; then
    choices="--workspace --repo -R --repository --profile --help"
    if [[ "$prev" == --output ]]; then
      [[ "$action" == list ]] && choices="table json" || choices="text json"
    else
      case "$action" in
        list)     choices+=" --all --q --sort --fields --output";;
        get|view) choices+=" --fields --output";;
        create)   choices+=" --target --output"; [[ "$group" == tag ]] && choices+=" --message";;
        delete)   choices+=" --output";;
        *)        choices+=" list get view create delete";;
      esac
    fi
    COMPREPLY=($(compgen -W "$choices" -- "$cur"))
    return
  fi
  for ((i=1; i<COMP_CWORD; i++)); do
    case "${COMP_WORDS[i]}:${COMP_WORDS[i+1]}:${prev}:${cur}" in
      pipeline:step:*:*)
        (( COMP_CWORD > i+1 )) || continue
        if (( COMP_CWORD == i+2 )); then
          choices="get view test-report test-cases test-case-reasons start"
        elif [[ "$prev" == --output ]]; then
          [[ "${COMP_WORDS[i+2]}" == test-cases ]] && choices="table json" || choices="text json"
        else
          choices="--uuid --build --step --output --workspace --repo --repository --profile --help"
          case "${COMP_WORDS[i+2]}" in
            test-cases)        choices+=" --all";;
            test-case-reasons) choices+=" --test-case";;
          esac
        fi
        ;;
      search:code:--output:*) choices="table json";;
      search:code:*:-*) choices="--workspace --filters --all -L --limit --output --profile --help";;
      pr:merge-status:--output:*) choices="text json";;
      pr:merge-status:*:--*) choices="--task-id --id --output --workspace --repo --repository --profile --help";;
      pr:merge-queue:*:*)
        (( COMP_CWORD > i+1 )) || continue
        local common="--output --workspace --repo --repository --profile --help"
        case "${COMP_WORDS[i+2]}:${COMP_WORDS[i+3]}" in
          list:*)                 choices="--target-branch --all $common";;
          get:*)                  choices="--queue-uuid $common";;
          entry:list)             choices="--queue-uuid --all $common";;
          entry:get|entry:remove) choices="--queue-uuid --id $common";;
          entry:*)                choices="list get remove";;
          *)                      choices="list get entry";;
        esac
        if [[ "$prev" == --output ]]; then
          [[ "$choices" == *--all* ]] && choices="table json" || choices="text json"
        fi
        ;;
      pr:list:--state:*) choices="OPEN MERGED DECLINED SUPERSEDED";;
      pr:merge:--strategy:*) choices="merge_commit squash fast_forward squash_fast_forward rebase_fast_forward rebase_merge";;
      pr:create:*:--*) choices="--title --source --source-repo --destination --draft --reviewer --description --body --close-branch --output --workspace --repo --repository --profile --help";;
      pr:comment:*:--*) choices="--id --content --body --parent --path --from --to --output --workspace --repo --repository --profile --help";;
      pr:comment-delete:*:--*) choices="--id --comment-id --output --workspace --repo --repository --profile --help";;
      pr:task:*:*)
        if (( COMP_CWORD == i + 2 )); then
          choices="list get view create update edit delete"
        elif [[ "${prev}" == --state ]]; then
          choices="RESOLVED UNRESOLVED"
        else
          choices="--id --output --workspace --repo --repository --profile --help"
          case "${COMP_WORDS[i+2]}" in
            list)        choices+=" --all --q --sort --fields";;
            get|view)    choices+=" --task-id --fields";;
            create)      choices+=" --content --body --comment-id";;
            update|edit) choices+=" --task-id --content --body --state";;
            delete)      choices+=" --task-id";;
          esac
        fi
        ;;
      pr:list:*:--*) choices="--state";;
      pr:merge:*:--*) choices="--strategy";;
      *) continue;;
    esac
    COMPREPLY=($(compgen -W "${choices}" -- "${cur}"))
    return
  done
  case "${prev}" in
    auth)       COMPREPLY=($(compgen -W "login status list switch logout" -- "${cur}")); return;;
    search)     COMPREPLY=($(compgen -W "code" -- "$cur")); return;;
    snippet)    COMPREPLY=($(compgen -W "list get view file create update edit delete" -- "${cur}")); return;;
    pr)         COMPREPLY=($(compgen -W "list create merge merge-status merge-queue get view update edit approve unapprove request-changes remove-request-changes decline close comment comment-update comment-delete comment-resolve comment-reopen comments task diff diffstat statuses checks mergeability activity" -- "${cur}")); return;;
    pipeline)   COMPREPLY=($(compgen -W "list get steps step log run runner stop cancel" -- "${cur}")); return;;
    completion) COMPREPLY=($(compgen -W "bash zsh fish powershell" -- "${cur}")); return;;
  esac
  local cmds="auth api repo project ssh-key webhook branch tag search snippet pr pipeline deployment commit completion version skill help"
  COMPREPLY=($(compgen -W "${cmds}" -- "${cur}"))
}
complete -F _bb_complete bb"#
}

pub fn zsh_completion_script() -> &'static str {
    r#"#compdef bb
_bb() {
  local -a commands subcmds
  local group="" action="" sub="" i
  for ((i=2; i<CURRENT; i++)); do
    case "$words[i]" in
      -R|--repository|--profile|--workspace|--repo) ((i+=1)); continue;;
      --*=*|-R?*) continue;;
    esac
    if [[ -z $group ]]; then group=$words[i]; continue; fi
    if [[ $action == report && $words[i] == annotation ]]; then action=report:annotation; continue; fi
    if [[ -n $action ]]; then sub=$words[i]; break; fi
    action=$words[i]
    [[ "$group:$action" == pipeline:runner || "$group:$action" == commit:comment || "$group:$action" == commit:report || "$group:$action" == repo:fork || "$group:$action" == repo:permission || "$group:$action" == project:permission || "$group:$action" == repo:deploy-key || "$group:$action" == project:deploy-key || "$group:$action" == deployment:environment ]] || break
  done
  if [[ $group == auth && $action == status ]]; then
    compadd -- --verify --profile --help
    return
  fi
  if [[ $group == ssh-key || $action == deploy-key && ( $group == repo || $group == project ) ]]; then
    subcmds=(--output --profile --help)
    case "$group" in
      ssh-key) sub=$action; subcmds+=(--user);;
      repo) subcmds+=(--workspace --repo -R --repository);;
      project) subcmds+=(--workspace --key);;
    esac
    case "$sub:$words[CURRENT-1]" in
      list:--output) subcmds=(table json);;
      *:--output) subcmds=(text json);;
      add:--input) _files; return;;
      list:*) subcmds+=(--all);;
      get:*|view:*) ;;
      add:*) subcmds+=(--input --label);;
      update:*|edit:*) subcmds+=(--label); [[ $group == repo ]] && subcmds+=(--comment);;
      delete:*) subcmds+=(--confirm);;
      *) subcmds=(list get view add delete); [[ $group == project ]] || subcmds+=(update edit);;
    esac
    compadd -- $subcmds
    return
  fi
  if [[ ( $group == repo || $group == project ) && $action == permission ]]; then
    subcmds=(--workspace --output --profile --help)
    if [[ $group == repo ]]; then subcmds+=(--repo -R --repository); else subcmds+=(--key); fi
    case "$sub:${words[CURRENT-1]}" in
      list:--output) subcmds=(table json);;
      *:--output) subcmds=(text json);;
      set:--permission) subcmds=(read write admin); [[ $group == project ]] && subcmds+=(create-repo);;
      list:*) subcmds+=(--users --groups --all);;
      get:*) subcmds+=(--user --group);;
      set:*) subcmds+=(--user --group --permission);;
      remove:*) subcmds+=(--user --group --confirm);;
      *) subcmds=(list get set remove);;
    esac
    compadd -- $subcmds
    return
  fi
  if [[ $group == deployment ]]; then
    [[ $action == environment ]] && action="environment:$sub"
    subcmds=(--workspace --repo -R --repository --profile --help)
    case "$action:$words[CURRENT-1]" in
      list:--output|environment:list:--output) subcmds=(table json);;
      *:--output) subcmds=(text json);;
      environment:create:--type) subcmds=(TEST STAGING PRODUCTION);;
      environment:update:--input|environment:edit:--input) _files; return;;
      list:*|environment:list:*) subcmds+=(--all --fields --output);;
      get:*|view:*|environment:get:*|environment:view:*) subcmds+=(--fields --output);;
      environment:create:*) subcmds+=(--name --type --output);;
      environment:update:*|environment:edit:*) subcmds+=(--input --output);;
      environment:delete:*) subcmds+=(--confirm --output);;
      environment:*) subcmds+=(list get view create update edit delete);;
      *) subcmds+=(list get view environment);;
    esac
    compadd -- $subcmds
    return
  fi
  if [[ $group == project ]]; then
    subcmds=(--workspace --output --profile --help)
    case "$action:${words[CURRENT-1]}" in
      list:--output) subcmds=(table json);;
      *:--output) subcmds=(text json);;
      list:*) subcmds+=(--all --fields --json-fields);;
      get:*|view:*) subcmds+=(--fields --json-fields);;
      create:*) subcmds+=(--key --name --description --public --private);;
      update:*|edit:*) subcmds+=(--name --description --public --private);;
      delete:*) subcmds+=(--confirm);;
      *) subcmds=(list get view create update edit delete permission deploy-key --workspace --profile --help);;
    esac
    compadd -- $subcmds
    return
  fi
  if [[ $group == webhook ]]; then
    subcmds=(--workspace --repo -R --repository --profile --help)
    case "$action:${words[CURRENT-1]}" in
      list:--output) subcmds=(table json);;
      *:--output) subcmds=(text json);;
      *:--active) subcmds=(true false);;
      list:*) subcmds+=(--all --output);;
      get:*|view:*) subcmds+=(--output);;
      create:*|update:*|edit:*) subcmds+=(--url --description --active --event --output);;
      delete:*) subcmds+=(--confirm --output);;
      *) subcmds+=(list get view create update edit delete);;
    esac
    compadd -- $subcmds
    return
  fi
  if [[ $group == repo ]]; then
    [[ $action == fork ]] && action="fork:$sub"
    subcmds=(--workspace --output --profile --help)
    [[ $action == list ]] || subcmds+=(--repo -R --repository)
    case "$action:${words[CURRENT-1]}" in
      list:--output|fork:list:--output) subcmds=(table json);;
      *:--output) subcmds=(text json);;
      list:*|fork:list:*) subcmds+=(--all --q --sort --fields --json-fields);;
      get:*|view:*) subcmds+=(--fields --json-fields);;
      create:*) subcmds+=(--description --project-key --public --private);;
      update:*|edit:*|fork:create:*) subcmds+=(--name --description --project-key --public --private);;
      delete:*) subcmds+=(--confirm);;
      fork:*) subcmds=(list create);;
      *) subcmds=(list get view create update edit delete fork permission deploy-key);;
    esac
    compadd -- $subcmds
    return
  fi
  if [[ $group == api ]]; then
    case "$words[CURRENT-1]" in
      --file|--input) _files;;
      --method) compadd -- GET POST PUT PATCH DELETE HEAD OPTIONS;;
      *) compadd -- --method --input --file --branch --message --paginate --q --sort --fields --profile --help;;
    esac
    return
  fi
  if [[ $group == commit ]]; then
    subcmds=(--workspace --repo -R --repository --profile --help)
    case "$action:${words[CURRENT-1]}" in
      list:--output|diffstat:--output) subcmds=(table json);;
      get:--output|view:--output)      subcmds=(text json);;
      diff:--topic|diffstat:--topic)   subcmds=(true false);;
      list:*)     subcmds+=(--revision --all -L --limit --fields --json-fields --output);;
      get:*|view:*) subcmds+=(--fields --json-fields --output);;
      diff:*)     subcmds+=(--topic);;
      diffstat:*) subcmds+=(--topic --all -L --limit --fields --json-fields --output);;
      patch:*)    ;;
      comment:*|approve:*|unapprove:*)
        subcmds+=(--commit --output)
        case "$sub:${words[CURRENT-1]}" in
          list:--output) subcmds=(table json);;
          *:--output)    subcmds=(text json);;
          *:--input)     _files; return;;
          list:*)          subcmds+=(--all --q --sort --fields);;
          get:*|view:*)    subcmds+=(--comment-id --fields);;
          create:*)        subcmds+=(--content --body --input --parent);;
          update:*|edit:*) subcmds+=(--comment-id --content --body --input);;
          delete:*)        subcmds+=(--comment-id);;
          *) [[ $action == comment ]] && subcmds=(list get view create update edit delete);;
        esac
        ;;
      report:annotation:*)
        subcmds+=(--commit --id --output)
        case "$sub:${words[CURRENT-1]}" in
          list:--output) subcmds=(table json);;
          *:--output)    subcmds=(text json);;
          *:--input)     _files; return;;
          list:*)   subcmds+=(--all --fields);;
          get:*)    subcmds+=(--annotation-id --fields);;
          put:*)    subcmds+=(--annotation-id --input);;
          bulk:*)   subcmds+=(--input);;
          delete:*) subcmds+=(--annotation-id);;
          *)        subcmds=(list get put bulk delete);;
        esac
        ;;
      report:*)
        subcmds+=(--commit --output)
        case "$sub:${words[CURRENT-1]}" in
          list:--output) subcmds=(table json);;
          *:--output)    subcmds=(text json);;
          put:--input)   _files; return;;
          list:*)   subcmds+=(--all --fields);;
          get:*)    subcmds+=(--id --fields);;
          put:*)    subcmds+=(--id --input);;
          delete:*) subcmds+=(--id);;
          *)        subcmds=(list get put delete annotation);;
        esac
        ;;
      status:*)   subcmds=(list get view create update edit);;
      *)          subcmds=(list get view diff diffstat patch report status comment approve unapprove);;
    esac
    compadd -- $subcmds
    return
  fi
  if [[ $group == branch || $group == tag ]]; then
    subcmds=(--workspace --repo -R --repository --profile --help)
    if [[ $words[CURRENT-1] == --output ]]; then
      if [[ $action == list ]]; then subcmds=(table json); else subcmds=(text json); fi
    else
      case "$action" in
        list)     subcmds+=(--all --q --sort --fields --output);;
        get|view) subcmds+=(--fields --output);;
        create)   subcmds+=(--target --output); [[ $group == tag ]] && subcmds+=(--message);;
        delete)   subcmds+=(--output);;
        *)        subcmds+=(list get view create delete);;
      esac
    fi
    compadd -- $subcmds
    return
  fi
  if [[ $group == pipeline && -z $action ]]; then
    compadd -- list get steps step log run runner stop cancel
    return
  fi
  if [[ "$group:$action" == pipeline:runner ]]; then
    subcmds=(--workspace --repo -R --repository --profile --help)
    case "$sub:${words[CURRENT-1]}" in
      list:--output) subcmds=(table json);;
      *:--output) subcmds=(text json);;
      list:*) subcmds+=(--all --output);;
      get:*|view:*) subcmds+=(--output);;
      create:--credentials-file) _files; return;;
      create:*) subcmds+=(--name --label --credentials-file --output);;
      update:*|edit:*) subcmds+=(--name --label --output);;
      delete:*) subcmds+=(--confirm --output);;
      *) subcmds+=(list get view create update edit delete);;
    esac
    compadd -- $subcmds
    return
  fi
  if [[ $group == pipeline && $action == log ]]; then
    if [[ $words[CURRENT-1] == --output ]]; then
      compadd -- text json
    else
      compadd -- --uuid --build --step --log-uuid --range --output --workspace --repo -R --repository --profile --help
    fi
    return
  fi
  local pipeline=${words[(i)pipeline]}
  if (( CURRENT > pipeline+1 )) && [[ $words[pipeline+1] == step ]]; then
    if (( CURRENT == pipeline+2 )); then
      subcmds=(get view test-report test-cases test-case-reasons start)
    elif [[ $words[CURRENT-1] == --output ]]; then
      if [[ $words[pipeline+2] == test-cases ]]; then subcmds=(table json); else subcmds=(text json); fi
    else
      subcmds=(--uuid --build --step --output --workspace --repo --repository --profile --help)
      case $words[pipeline+2] in
        test-cases)        subcmds+=(--all);;
        test-case-reasons) subcmds+=(--test-case);;
      esac
    fi
    compadd -- $subcmds
    return
  fi
  local search=${words[(i)search]}
  if (( CURRENT > search+1 )) && [[ $words[search+1] == code ]]; then
    if [[ $words[CURRENT-1] == --output ]]; then
      compadd -- table json
    else
      compadd -- --workspace --filters --all -L --limit --output --profile --help
    fi
    return
  fi
  local pr=${words[(i)pr]}
  if (( CURRENT > pr+1 )) && [[ $words[pr+1] == merge-queue ]]; then
    local -a common=(--output --workspace --repo --repository --profile --help)
    case "${words[pr+2]}:${words[pr+3]}" in
      list:*)                 subcmds=(--target-branch --all $common);;
      get:*)                  subcmds=(--queue-uuid $common);;
      entry:list)             subcmds=(--queue-uuid --all $common);;
      entry:get|entry:remove) subcmds=(--queue-uuid --id $common);;
      entry:*)                subcmds=(list get remove);;
      *)                      subcmds=(list get entry);;
    esac
    if [[ $words[CURRENT-1] == --output ]]; then
      if (( $subcmds[(I)--all] )); then subcmds=(table json); else subcmds=(text json); fi
    fi
    compadd -- $subcmds
    return
  fi
  case "${words[pr+1]}:${words[CURRENT-1]}:${PREFIX}" in
    merge-status:--output:*) compadd -- text json; return;;
    merge-status:*:--*) compadd -- --task-id --id --output --workspace --repo --repository --profile --help; return;;
    list:--state:*) compadd -- OPEN MERGED DECLINED SUPERSEDED; return;;
    merge:--strategy:*) compadd -- merge_commit squash fast_forward squash_fast_forward rebase_fast_forward rebase_merge; return;;
    create:*:--*) compadd -- --title --source --source-repo --destination --draft --reviewer --description --body --close-branch --output --workspace --repo --repository --profile --help; return;;
    comment:*:--*) compadd -- --id --content --body --parent --path --from --to --output --workspace --repo --repository --profile --help; return;;
    comment-delete:*:--*) compadd -- --id --comment-id --output --workspace --repo --repository --profile --help; return;;
    task:--state:*) compadd -- RESOLVED UNRESOLVED; return;;
    task:*:*)
      if (( CURRENT == pr + 2 )); then
        compadd -- list get view create update edit delete
      else
        local -a flags
        case "${words[pr+2]}" in
          list)        flags=(--all --q --sort --fields);;
          get|view)    flags=(--task-id --fields);;
          create)      flags=(--content --body --comment-id);;
          update|edit) flags=(--task-id --content --body --state);;
          delete)      flags=(--task-id);;
        esac
        compadd -- --id --output --workspace --repo --repository --profile --help "${flags[@]}"
      fi
      return;;
    list:*:--*) compadd -- --state; return;;
    merge:*:--*) compadd -- --strategy; return;;
  esac
  commands=(auth api repo project ssh-key webhook branch tag search snippet pr pipeline deployment commit completion version skill help)
  if [[ $words[2] == pipeline && $words[3] == list && CURRENT -gt 3 ]]; then
    shift 2 words
    (( CURRENT -= 2 ))
    _arguments \
      '--status:status:(PARSING PENDING PAUSED HALTED BUILDING ERROR PASSED FAILED STOPPED UNKNOWN)' \
      '--trigger-type:trigger type:(PUSH MANUAL SCHEDULED PARENT_STEP)' \
      '--commit:full 40-character commit hash:' '--selector-pattern:pattern:' \
      '(--ref-name)--branch:branch:' '(--branch)--ref-name:ref name:' \
      '(-L --limit)--all' '(--all -L --limit)'{-L,--limit}':limit:' \
      '--sort:sort:' '--fields:fields:' '--output:output:(table json)' '--json-fields:fields:' \
      '--workspace:workspace:' '--repo:repo:' '--repository:workspace/repo:' '--profile:profile:' '--help'
    return
  fi
  if [[ $group == pipeline && $action == run ]]; then
    shift $((i - 1)) words
    (( CURRENT -= i - 1 ))
    _arguments \
      '(--pr --tag)--branch:branch:' '(--pr --branch --yaml)--tag:tag:' '(--yaml)--commit:commit hash:' \
      '(--pr)--custom:custom pipeline:' '(--branch --tag --custom --variables --yaml)--pr:pull request ID:' \
      '(--yaml)--source:source branch:' '(--yaml)--destination:destination branch:' \
      '(--yaml)--destination-commit:destination commit hash:' '(--yaml)--selector-pattern:pull request pattern:' \
      '(--pr --yaml)--variables:JSON file:_files' '--output:output:(text json)' \
      '(--tag --commit --pr --source --destination --destination-commit --selector-pattern --variables)--yaml:YAML file:_files' \
      '--workspace:workspace:' '--repo:repo:' '(-R --repository)'{-R,--repository}':workspace/repo:' '--profile:profile:' '--help'
    return
  fi
  _arguments "1:command:($commands)" "*::arg:->args"
  case $words[1] in
    auth)       subcmds=(login status list switch logout);;
    search)     subcmds=(code);;
    snippet)    subcmds=(list get view file create update edit delete);;
    pr)         subcmds=(list create merge merge-status merge-queue get view update edit approve unapprove request-changes remove-request-changes decline close comment comment-update comment-delete comment-resolve comment-reopen comments task diff diffstat statuses checks mergeability activity);;
    completion) subcmds=(bash zsh fish powershell);;
  esac
  [[ -n "$subcmds" ]] && _describe 'subcommand' subcmds
}
compdef _bb bb"#
}

pub fn fish_completion_script() -> &'static str {
    r#"complete -c bb -f -n '__fish_use_subcommand' -a "auth api repo project ssh-key webhook branch tag search snippet pr pipeline deployment commit completion version skill help"
complete -c bb -f -n '__bb_repo_at auth group' -a "login status list switch logout"
complete -c bb -f -n '__bb_repo_at auth status' -l verify -l help
complete -c bb -n '__bb_repo_at auth status' -x -l profile
# A ref named "tag" or "create" must not select a different command's flags.
function __bb_repo_at
    set -l groups (string split , -- $argv[1])
    set -l wanted $argv[2..]
    set -l words (commandline -opc)
    set -l flags R/repository= profile= workspace= repo=
    argparse -s $flags -- $words[2..] 2>/dev/null; or return 1
    contains -- "$argv[1]" $groups; or return 1
    set -q wanted[1]; or return 0
    set -l kind $argv[1]
    argparse -s $flags -- $argv[2..] 2>/dev/null; or return 1
    if not set -q argv[1]
        contains -- group $wanted
    else if contains -- "$kind:$argv[1]" pipeline:runner commit:comment commit:report repo:fork repo:permission project:permission repo:deploy-key project:deploy-key deployment:environment
        set -l resource $argv[1]
        argparse -s $flags -- $argv[2..] 2>/dev/null; or return 1
        set -l operation $argv[1]
        if test "$resource" = report; and test "$operation" = annotation
            set resource annotation
            argparse -s $flags -- $argv[2..] 2>/dev/null; or return 1
            set operation $argv[1]
        end
        if set -q operation[1]
            contains -- "$resource:$operation" $wanted
        else
            contains -- "$resource" $wanted
        end
    else
        contains -- $argv[1] $wanted; or contains -- "$kind:$argv[1]" $wanted
    end
end
complete -c bb -f -n '__bb_repo_at deployment group' -a "list get view environment"
complete -c bb -f -n '__bb_repo_at deployment environment' -a "list get view create update edit delete"
complete -c bb -n '__bb_repo_at deployment' -x -s R -l workspace -l repo -l repository -l profile
complete -c bb -f -n '__bb_repo_at deployment' -l help
complete -c bb -f -n '__bb_repo_at deployment list environment:list' -l all
complete -c bb -n '__bb_repo_at deployment list environment:list' -x -l output -a "table json"
complete -c bb -n '__bb_repo_at deployment list get view environment:list environment:get environment:view' -x -l fields
complete -c bb -n '__bb_repo_at deployment get view environment:get environment:view environment:create environment:update environment:edit environment:delete' -x -l output -a "text json"
complete -c bb -n '__bb_repo_at deployment environment:create' -x -l name
complete -c bb -n '__bb_repo_at deployment environment:create' -x -l type -a "TEST STAGING PRODUCTION"
complete -c bb -n '__bb_repo_at deployment environment:update environment:edit' -r -F -l input
complete -c bb -n '__bb_repo_at deployment environment:delete' -x -l confirm
complete -c bb -f -n '__bb_repo_at project group' -a "list get view create update edit delete permission deploy-key"
complete -c bb -n '__bb_repo_at project' -x -l workspace -l profile
complete -c bb -f -n '__bb_repo_at project' -l help
complete -c bb -n '__bb_repo_at project list' -x -l output -a "table json"
complete -c bb -n '__bb_repo_at project get view create update edit delete' -x -l output -a "text json"
complete -c bb -f -n '__bb_repo_at project list' -l all
complete -c bb -n '__bb_repo_at project list get view' -x -l fields -l json-fields
complete -c bb -n '__bb_repo_at project create' -x -l key
complete -c bb -n '__bb_repo_at project create update edit' -x -l name -l description
complete -c bb -f -n '__bb_repo_at project create update edit' -l public -l private
complete -c bb -n '__bb_repo_at project delete' -x -l confirm
complete -c bb -f -n '__bb_repo_at webhook group' -a "list get view create update edit delete"
complete -c bb -n '__bb_repo_at webhook' -x -s R -l workspace -l repo -l repository -l profile
complete -c bb -f -n '__bb_repo_at webhook' -l help
complete -c bb -n '__bb_repo_at webhook list' -x -l output -a "table json"
complete -c bb -n '__bb_repo_at webhook get view create update edit delete' -x -l output -a "text json"
complete -c bb -f -n '__bb_repo_at webhook list' -l all
complete -c bb -n '__bb_repo_at webhook create update edit' -x -l url -l description -l event
complete -c bb -n '__bb_repo_at webhook create update edit' -x -l active -a "true false"
complete -c bb -n '__bb_repo_at webhook delete' -x -l confirm
complete -c bb -f -n '__bb_repo_at repo group' -a "list get view create update edit delete fork permission deploy-key"
complete -c bb -f -n '__bb_repo_at repo fork' -a "list create"
complete -c bb -f -n '__bb_repo_at repo' -l help
complete -c bb -n '__bb_repo_at repo' -x -l profile
complete -c bb -n '__bb_repo_at repo list' -x -l workspace
complete -c bb -n '__bb_repo_at repo get view create update edit delete fork:list fork:create' -x -s R -l workspace -l repo -l repository
complete -c bb -n '__bb_repo_at repo list fork:list' -x -l output -a "table json"
complete -c bb -n '__bb_repo_at repo get view create update edit delete fork:create' -x -l output -a "text json"
complete -c bb -f -n '__bb_repo_at repo list fork:list' -l all
complete -c bb -n '__bb_repo_at repo list fork:list' -x -l q -l sort
complete -c bb -n '__bb_repo_at repo list get view fork:list' -x -l fields -l json-fields
complete -c bb -n '__bb_repo_at repo create update edit fork:create' -x -l description -l project-key
complete -c bb -f -n '__bb_repo_at repo create update edit fork:create' -l public -l private
complete -c bb -n '__bb_repo_at repo update edit fork:create' -x -l name
complete -c bb -n '__bb_repo_at repo delete' -x -l confirm
complete -c bb -f -n '__bb_repo_at ssh-key group' -a "list get view add update edit delete"
complete -c bb -f -n '__bb_repo_at repo deploy-key' -a "list get view add update edit delete"
complete -c bb -f -n '__bb_repo_at project deploy-key' -a "list get view add delete"
complete -c bb -f -n '__bb_repo_at ssh-key' -l help
complete -c bb -n '__bb_repo_at ssh-key' -x -l profile
complete -c bb -n '__bb_repo_at ssh-key list get view add update edit delete' -x -l user
complete -c bb -n '__bb_repo_at repo deploy-key:list deploy-key:get deploy-key:view deploy-key:add deploy-key:update deploy-key:edit deploy-key:delete' -x -s R -l workspace -l repo -l repository
complete -c bb -n '__bb_repo_at project deploy-key:list deploy-key:get deploy-key:view deploy-key:add deploy-key:delete' -x -l key
complete -c bb -f -n '__bb_repo_at repo,project,ssh-key ssh-key:list deploy-key:list' -l all
complete -c bb -n '__bb_repo_at repo,project,ssh-key ssh-key:list deploy-key:list' -x -l output -a "table json"
complete -c bb -n '__bb_repo_at repo,project,ssh-key ssh-key:get ssh-key:view ssh-key:add ssh-key:update ssh-key:edit ssh-key:delete deploy-key:get deploy-key:view deploy-key:add deploy-key:update deploy-key:edit deploy-key:delete' -x -l output -a "text json"
complete -c bb -n '__bb_repo_at repo,project,ssh-key ssh-key:add deploy-key:add' -r -F -l input
complete -c bb -n '__bb_repo_at repo,project,ssh-key ssh-key:add ssh-key:update ssh-key:edit deploy-key:add deploy-key:update deploy-key:edit' -x -l label
complete -c bb -n '__bb_repo_at repo deploy-key:update deploy-key:edit' -x -l comment
complete -c bb -n '__bb_repo_at repo,project,ssh-key ssh-key:delete deploy-key:delete' -x -l confirm
complete -c bb -f -n '__bb_repo_at repo,project permission' -a "list get set remove"
complete -c bb -n '__bb_repo_at repo permission:list permission:get permission:set permission:remove' -x -s R -l workspace -l repo -l repository
complete -c bb -n '__bb_repo_at project permission:list permission:get permission:set permission:remove' -x -l key
complete -c bb -f -n '__bb_repo_at repo,project permission:list' -l users -l groups -l all
complete -c bb -n '__bb_repo_at repo,project permission:list' -x -l output -a "table json"
complete -c bb -n '__bb_repo_at repo,project permission:get permission:set permission:remove' -x -l user -l group
complete -c bb -n '__bb_repo_at repo,project permission:get permission:set permission:remove' -x -l output -a "text json"
complete -c bb -n '__bb_repo_at repo permission:set' -x -l permission -a "read write admin"
complete -c bb -n '__bb_repo_at project permission:set' -x -l permission -a "read write admin create-repo"
complete -c bb -n '__bb_repo_at repo,project permission:remove' -x -l confirm
complete -c bb -n '__bb_repo_at api' -x -l method -a "GET POST PUT PATCH DELETE HEAD OPTIONS"
complete -c bb -n '__bb_repo_at api' -r -F -l input -l file
complete -c bb -n '__bb_repo_at api' -x -l branch -l message -l q -l sort -l fields -l profile
complete -c bb -f -n '__bb_repo_at api' -l paginate -l help
complete -c bb -f -n '__bb_repo_at branch,tag group' -a "list get view create delete"
complete -c bb -n '__bb_repo_at branch,tag' -x -s R -l workspace -l repo -l repository -l profile
complete -c bb -f -n '__bb_repo_at branch,tag' -l help
complete -c bb -f -n '__bb_repo_at branch,tag list' -l all
complete -c bb -n '__bb_repo_at branch,tag list' -x -l q -l sort
complete -c bb -n '__bb_repo_at branch,tag list get view' -x -l fields
complete -c bb -n '__bb_repo_at branch,tag create' -x -l target
complete -c bb -n '__bb_repo_at branch,tag tag:create' -x -l message
complete -c bb -n '__bb_repo_at branch,tag list' -x -l output -a "table json"
complete -c bb -n '__bb_repo_at branch,tag get view create delete' -x -l output -a "text json"
complete -c bb -f -n '__fish_seen_subcommand_from search; and not __fish_seen_subcommand_from code' -a "code"
complete -c bb -n '__fish_seen_subcommand_from search; and __fish_seen_subcommand_from code' -x -l workspace -l filters -s L -l limit -l profile
complete -c bb -n '__fish_seen_subcommand_from search; and __fish_seen_subcommand_from code' -x -l output -a "table json"
complete -c bb -f -n '__fish_seen_subcommand_from search; and __fish_seen_subcommand_from code' -l all -l help
complete -c bb -f -n '__fish_seen_subcommand_from snippet' -a "list get view file create update edit delete"
complete -c bb -f -n '__fish_seen_subcommand_from pr; and not __fish_seen_subcommand_from task comment comment-delete merge-status merge-queue' -a "list create merge merge-status merge-queue get view update edit approve unapprove request-changes remove-request-changes decline close comment comment-update comment-delete comment-resolve comment-reopen comments task diff diffstat statuses checks mergeability activity"
complete -c bb -n '__fish_seen_subcommand_from pr; and not __fish_seen_subcommand_from task; and __fish_seen_subcommand_from create' -x -l title -l source -l source-repo -l destination -l reviewer -l description -l body -l output -l workspace -l repo -l repository -l profile
complete -c bb -f -n '__fish_seen_subcommand_from pr; and not __fish_seen_subcommand_from task; and __fish_seen_subcommand_from create' -l draft -l close-branch -l help
complete -c bb -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from merge-status' -x -l task-id -l id
complete -c bb -f -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from merge-queue; and not __fish_seen_subcommand_from list get entry' -a "list get entry"
complete -c bb -f -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from merge-queue; and __fish_seen_subcommand_from entry; and not __fish_seen_subcommand_from list get remove' -a "list get remove"
complete -c bb -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from merge-queue; and __fish_seen_subcommand_from list; and not __fish_seen_subcommand_from entry' -x -l target-branch
complete -c bb -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from merge-queue; and __fish_seen_subcommand_from get remove' -x -l queue-uuid
complete -c bb -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from merge-queue; and __fish_seen_subcommand_from entry; and __fish_seen_subcommand_from list' -x -l queue-uuid
complete -c bb -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from merge-queue; and __fish_seen_subcommand_from entry; and __fish_seen_subcommand_from get remove' -x -l id
complete -c bb -f -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from merge-queue; and __fish_seen_subcommand_from list' -l all
complete -c bb -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from merge-queue; and __fish_seen_subcommand_from list' -x -l output -a "table json"
complete -c bb -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from merge-status merge-queue; and __fish_seen_subcommand_from merge-status get remove' -x -l output -a "text json"
complete -c bb -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from merge-status merge-queue' -x -l workspace -l repo -l repository -l profile
complete -c bb -f -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from merge-status merge-queue' -l help
complete -c bb -n '__fish_seen_subcommand_from pr; and not __fish_seen_subcommand_from task merge-queue; and __fish_seen_subcommand_from list' -l state -x -a "OPEN MERGED DECLINED SUPERSEDED"
complete -c bb -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from comment' -x -l content -l body -l parent -l path -l from -l to
complete -c bb -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from comment-delete' -x -l comment-id
complete -c bb -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from comment comment-delete task' -x -l id -l output -l workspace -l repo -l repository -l profile
complete -c bb -f -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from task; and not __fish_seen_subcommand_from list get view create update edit delete' -a "list get view create update edit delete"
complete -c bb -f -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from task; and __fish_seen_subcommand_from list' -l all
complete -c bb -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from task; and __fish_seen_subcommand_from list' -x -l q -l sort
complete -c bb -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from task; and __fish_seen_subcommand_from list get view' -x -l fields
complete -c bb -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from task; and __fish_seen_subcommand_from get view update edit delete' -x -l task-id
complete -c bb -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from task; and __fish_seen_subcommand_from create' -x -l comment-id
complete -c bb -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from task; and __fish_seen_subcommand_from create update edit' -x -l content -l body
complete -c bb -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from task; and __fish_seen_subcommand_from update edit' -x -l state -a "RESOLVED UNRESOLVED"
complete -c bb -n '__fish_seen_subcommand_from pr; and __fish_seen_subcommand_from merge' -l strategy -x -a "merge_commit squash fast_forward squash_fast_forward rebase_fast_forward rebase_merge"
complete -c bb -f -n '__bb_repo_at pipeline group' -a "list get steps step log run runner stop cancel"
complete -c bb -f -n '__bb_repo_at pipeline runner' -a "list get view create update edit delete"
complete -c bb -n '__bb_repo_at pipeline runner runner:list runner:get runner:view runner:create runner:update runner:edit runner:delete' -x -s R -l workspace -l repo -l repository -l profile
complete -c bb -f -n '__bb_repo_at pipeline runner runner:list runner:get runner:view runner:create runner:update runner:edit runner:delete' -l help
complete -c bb -f -n '__bb_repo_at pipeline runner:list' -l all
complete -c bb -n '__bb_repo_at pipeline runner:list' -x -l output -a "table json"
complete -c bb -n '__bb_repo_at pipeline runner:get runner:view runner:create runner:update runner:edit runner:delete' -x -l output -a "text json"
complete -c bb -n '__bb_repo_at pipeline runner:create runner:update runner:edit' -x -l name -l label
complete -c bb -n '__bb_repo_at pipeline runner:create' -r -F -l credentials-file
complete -c bb -n '__bb_repo_at pipeline runner:delete' -x -l confirm
complete -c bb -n '__bb_repo_at pipeline log' -x -l uuid -l build -l step -l log-uuid -l range -l workspace -l repo -s R -l repository -l profile
complete -c bb -n '__bb_repo_at pipeline log' -x -l output -a "text json"
complete -c bb -f -n '__bb_repo_at pipeline log' -l help
complete -c bb -f -n '__bb_repo_at pipeline step; and not __fish_seen_subcommand_from get view test-report test-cases test-case-reasons start' -a "get view test-report test-cases test-case-reasons start"
complete -c bb -n '__bb_repo_at pipeline step; and __fish_seen_subcommand_from get view test-report test-cases test-case-reasons start' -x -l uuid -l build -l step -l workspace -l repo -l repository -l profile
complete -c bb -f -n '__bb_repo_at pipeline step' -l help
complete -c bb -n '__bb_repo_at pipeline step; and __fish_seen_subcommand_from get view test-report test-case-reasons start' -x -l output -a "text json"
complete -c bb -n '__bb_repo_at pipeline step; and __fish_seen_subcommand_from test-cases' -x -l output -a "table json"
complete -c bb -f -n '__bb_repo_at pipeline step; and __fish_seen_subcommand_from test-cases' -l all
complete -c bb -n '__bb_repo_at pipeline step; and __fish_seen_subcommand_from test-case-reasons' -x -l test-case
complete -c bb -n '__bb_repo_at pipeline list' -x -l status -a "PARSING PENDING PAUSED HALTED BUILDING ERROR PASSED FAILED STOPPED UNKNOWN"
complete -c bb -n '__bb_repo_at pipeline list' -x -l trigger-type -a "PUSH MANUAL SCHEDULED PARENT_STEP"
complete -c bb -n '__bb_repo_at pipeline list' -x -l commit -l ref-name -l selector-pattern -l branch -s L -l limit -l sort -l fields -l output -l json-fields -l workspace -l repo -l repository -l profile
complete -c bb -f -n '__bb_repo_at pipeline list' -l all -l help
complete -c bb -n '__bb_repo_at pipeline run' -x -l branch -l tag -l commit -l custom -l pr -l source -l destination -l destination-commit -l selector-pattern -l workspace -l repo -l repository -l profile
complete -c bb -n '__bb_repo_at pipeline run' -r -F -l variables -l yaml
complete -c bb -n '__bb_repo_at pipeline run' -x -l output -a "text json"
complete -c bb -f -n '__bb_repo_at pipeline run' -l help
complete -c bb -f -n '__bb_repo_at commit group' -a "list get view diff diffstat patch report status comment approve unapprove"
complete -c bb -f -n '__bb_repo_at commit report' -a "list get put delete annotation"
complete -c bb -n '__bb_repo_at commit report:list report:get report:put report:delete' -x -s R -l repository -l profile -l workspace -l repo -l commit
complete -c bb -f -n '__bb_repo_at commit report:list report:get report:put report:delete' -l help
complete -c bb -f -n '__bb_repo_at commit report:list' -l all
complete -c bb -n '__bb_repo_at commit report:list report:get' -x -l fields
complete -c bb -n '__bb_repo_at commit report:get report:put report:delete' -x -l id
complete -c bb -n '__bb_repo_at commit report:put' -r -F -l input
complete -c bb -n '__bb_repo_at commit report:list' -x -l output -a "table json"
complete -c bb -n '__bb_repo_at commit report:get report:put report:delete' -x -l output -a "text json"
complete -c bb -f -n '__bb_repo_at commit annotation' -a "list get put bulk delete"
complete -c bb -n '__bb_repo_at commit annotation:list annotation:get annotation:put annotation:bulk annotation:delete' -x -s R -l repository -l profile -l workspace -l repo -l commit -l id
complete -c bb -f -n '__bb_repo_at commit annotation:list annotation:get annotation:put annotation:bulk annotation:delete' -l help
complete -c bb -f -n '__bb_repo_at commit annotation:list' -l all
complete -c bb -n '__bb_repo_at commit annotation:list annotation:get' -x -l fields
complete -c bb -n '__bb_repo_at commit annotation:get annotation:put annotation:delete' -x -l annotation-id
complete -c bb -n '__bb_repo_at commit annotation:put annotation:bulk' -r -F -l input
complete -c bb -n '__bb_repo_at commit annotation:list' -x -l output -a "table json"
complete -c bb -n '__bb_repo_at commit annotation:get annotation:put annotation:bulk annotation:delete' -x -l output -a "text json"
complete -c bb -f -n '__bb_repo_at commit status' -a "list get view create update edit"
complete -c bb -n '__bb_repo_at commit list get view diff diffstat patch' -x -s R -l workspace -l repo -l repository -l profile
complete -c bb -f -n '__bb_repo_at commit list get view diff diffstat patch' -l help
complete -c bb -n '__bb_repo_at commit list' -x -l revision
complete -c bb -n '__bb_repo_at commit list diffstat' -x -s L -l limit
complete -c bb -f -n '__bb_repo_at commit list diffstat' -l all
complete -c bb -n '__bb_repo_at commit list get view diffstat' -x -l fields -l json-fields
complete -c bb -n '__bb_repo_at commit list diffstat' -x -l output -a "table json"
complete -c bb -n '__bb_repo_at commit get view' -x -l output -a "text json"
complete -c bb -n '__bb_repo_at commit diff diffstat' -x -l topic -a "true false"
complete -c bb -f -n '__bb_repo_at commit comment' -a "list get view create update edit delete"
complete -c bb -n '__bb_repo_at commit comment:list comment:get comment:view comment:create comment:update comment:edit comment:delete approve unapprove' -x -l commit -l workspace -l repo -s R -l repository -l profile
complete -c bb -f -n '__bb_repo_at commit comment:list comment:get comment:view comment:create comment:update comment:edit comment:delete approve unapprove' -l help
complete -c bb -n '__bb_repo_at commit comment:list' -x -l output -a "table json"
complete -c bb -n '__bb_repo_at commit comment:get comment:view comment:create comment:update comment:edit comment:delete approve unapprove' -x -l output -a "text json"
complete -c bb -f -n '__bb_repo_at commit comment:list' -l all
complete -c bb -n '__bb_repo_at commit comment:list' -x -l q -l sort
complete -c bb -n '__bb_repo_at commit comment:list comment:get comment:view' -x -l fields
complete -c bb -n '__bb_repo_at commit comment:get comment:view comment:update comment:edit comment:delete' -x -l comment-id
complete -c bb -n '__bb_repo_at commit comment:create comment:update comment:edit' -x -l content -l body
complete -c bb -n '__bb_repo_at commit comment:create comment:update comment:edit' -r -F -l input
complete -c bb -n '__bb_repo_at commit comment:create' -x -l parent
complete -c bb -f -n '__fish_seen_subcommand_from completion' -a "bash zsh fish powershell""#
}

pub fn powershell_completion_script() -> &'static str {
    r#"Register-ArgumentCompleter -CommandName bb -ScriptBlock {
  param($wordToComplete, $commandAst)
  $tokens = $commandAst.ToString() -split '\s+'
  $subcmds = @{
    'auth'       = @('login','status','list','switch','logout')
    'project'    = @('list','get','view','create','update','edit','delete','permission','deploy-key')
    'webhook'    = @('list','get','view','create','update','edit','delete')
    'repo'       = @('list','get','view','create','update','edit','delete','fork','permission','deploy-key')
    'search'     = @('code')
    'snippet'    = @('list','get','view','file','create','update','edit','delete')
    'pr'         = @('list','create','merge','merge-status','merge-queue','get','view','update','edit','approve','unapprove','request-changes','remove-request-changes','decline','close','comment','comment-update','comment-delete','comment-resolve','comment-reopen','comments','task','diff','diffstat','statuses','checks','mergeability','activity')
    'pipeline'   = @('list','get','steps','step','log','run','runner','stop','cancel')
    'deployment' = @('list','get','view','environment')
    'commit'     = @('list','get','view','diff','diffstat','patch','report','status','comment','approve','unapprove')
    'completion' = @('bash','zsh','fish','powershell')
  }
  $commitSubcmds = @{
    'report' = @('list','get','put','delete','annotation')
    'status' = @('list','get','view','create','update','edit')
  }
  $pipelineIndex = [array]::IndexOf($tokens, 'pipeline')
  $prIndex = [array]::IndexOf($tokens, 'pr')
  $prCommand = if ($prIndex -gt 0) { $tokens[$prIndex + 1] }
  $previous = if ($wordToComplete) { $commandAst.CommandElements[-2] } else { $commandAst.CommandElements[-1] }
  $group = $null
  $action = $null
  $sub = $null
  for ($i = 1; $i -lt $tokens.Count; $i++) {
    if ($tokens[$i] -in '-R','--repository','--profile','--workspace','--repo') { $i++; continue }
    if ($tokens[$i] -match '^--.+=' -or $tokens[$i] -like '-R?*') { continue }
    if (!$group) { $group = $tokens[$i]; continue }
    if ($action -eq 'report' -and $tokens[$i] -eq 'annotation') { $action = 'report:annotation'; continue }
    if ($action) { $sub = $tokens[$i]; break }
    $action = $tokens[$i]
    if ("${group}:$action" -notin 'pipeline:runner','commit:comment','commit:report','repo:fork','repo:permission','project:permission','repo:deploy-key','project:deploy-key','deployment:environment') { break }
  }
  if ($group -eq 'auth' -and $action -eq 'status') {
    $choices = '--verify','--profile','--help'
  } elseif ($group -eq 'ssh-key' -or ($group -in 'repo','project' -and $action -eq 'deploy-key')) {
    if ($group -eq 'ssh-key') { $sub = $action }
    if (!$sub -or $sub -eq $wordToComplete) {
      $choices = 'list','get','view','add','delete'
      if ($group -ne 'project') { $choices += 'update','edit' }
    } elseif ($previous.Extent.Text -eq '--output') {
      $choices = if ($sub -eq 'list') { 'table','json' } else { 'text','json' }
    } elseif ($previous.Extent.Text -eq '--input') {
      return
    } else {
      $choices = '--output','--profile','--help'
      $choices += switch ($group) {
        'ssh-key' { '--user' }
        'repo' { '--workspace','--repo','-R','--repository' }
        'project' { '--workspace','--key' }
      }
      if ($sub -eq 'list') { $choices += '--all' }
      if ($sub -eq 'add') { $choices += '--input','--label' }
      if ($sub -in 'update','edit') {
        $choices += '--label'
        if ($group -eq 'repo') { $choices += '--comment' }
      }
      if ($sub -eq 'delete') { $choices += '--confirm' }
    }
  } elseif ($group -in 'repo','project' -and $action -eq 'permission') {
    if (!$sub -or $sub -eq $wordToComplete) {
      $choices = 'list','get','set','remove'
    } elseif ($previous.Extent.Text -eq '--output') {
      $choices = if ($sub -eq 'list') { 'table','json' } else { 'text','json' }
    } elseif ($sub -eq 'set' -and $previous.Extent.Text -eq '--permission') {
      $choices = 'read','write','admin'
      if ($group -eq 'project') { $choices += 'create-repo' }
    } else {
      $choices = '--workspace','--output','--profile','--help'
      if ($group -eq 'repo') { $choices += '--repo','-R','--repository' } else { $choices += '--key' }
      $choices += switch ($sub) {
        'list'   { '--users','--groups','--all' }
        'get'    { '--user','--group' }
        'set'    { '--user','--group','--permission' }
        'remove' { '--user','--group','--confirm' }
      }
    }
  } elseif ($group -eq 'deployment') {
    if ($action -eq 'environment') { $action = "environment:$sub" }
    $choices = '--workspace','--repo','-R','--repository','--profile','--help'
    if ($previous.Extent.Text -eq '--output') {
      $choices = if ($action -in 'list','environment:list') { 'table','json' } else { 'text','json' }
    } elseif ($action -eq 'environment:create' -and $previous.Extent.Text -eq '--type') {
      $choices = 'TEST','STAGING','PRODUCTION'
    } elseif ($previous.Extent.Text -eq '--input') {
      return
    } elseif ($action -in 'list','environment:list') {
      $choices += '--all','--fields','--output'
    } elseif ($action -in 'get','view','environment:get','environment:view') {
      $choices += '--fields','--output'
    } elseif ($action -eq 'environment:create') {
      $choices += '--name','--type','--output'
    } elseif ($action -in 'environment:update','environment:edit') {
      $choices += '--input','--output'
    } elseif ($action -eq 'environment:delete') {
      $choices += '--confirm','--output'
    } elseif ($action -like 'environment:*') {
      $choices += 'list','get','view','create','update','edit','delete'
    } else {
      $choices += $subcmds['deployment']
    }
  } elseif ($group -eq 'project') {
    $choices = '--workspace','--profile','--help'
    if ($previous.Extent.Text -eq '--output') {
      $choices = if ($action -eq 'list') { 'table','json' } else { 'text','json' }
    } elseif ($action -in 'list','get','view') {
      $choices += '--output','--fields','--json-fields'
      if ($action -eq 'list') { $choices += '--all' }
    } elseif ($action -in 'create','update','edit') {
      $choices += '--output','--name','--description','--public','--private'
      if ($action -eq 'create') { $choices += '--key' }
    } elseif ($action -eq 'delete') {
      $choices += '--output','--confirm'
    } else {
      $choices += $subcmds['project']
    }
  } elseif ($group -eq 'webhook') {
    $choices = '--workspace','--repo','-R','--repository','--profile','--help'
    if ($previous.Extent.Text -eq '--output') {
      $choices = if ($action -eq 'list') { 'table','json' } else { 'text','json' }
    } elseif ($previous.Extent.Text -eq '--active') {
      $choices = 'true','false'
    } elseif ($action -in $subcmds['webhook']) {
      $choices += '--output'
      if ($action -eq 'list') { $choices += '--all' }
      if ($action -in 'create','update','edit') { $choices += '--url','--description','--active','--event' }
      if ($action -eq 'delete') { $choices += '--confirm' }
    } else {
      $choices += $subcmds['webhook']
    }
  } elseif ($group -eq 'repo') {
    if ($action -eq 'fork') { $action = "fork:$sub" }
    $choices = '--workspace --output --profile --help' -split ' '
    if ($action -ne 'list') { $choices += '--repo','-R','--repository' }
    if ($previous.Extent.Text -eq '--output') {
      $choices = if ($action -in 'list','fork:list') { 'table','json' } else { 'text','json' }
    } elseif ($action -in 'list','fork:list') {
      $choices += '--all','--q','--sort','--fields','--json-fields'
    } elseif ($action -in 'get','view') {
      $choices += '--fields','--json-fields'
    } elseif ($action -in 'create','update','edit','fork:create') {
      $choices += '--description','--project-key','--public','--private'
      if ($action -ne 'create') { $choices += '--name' }
    } elseif ($action -eq 'delete') {
      $choices += '--confirm'
    } elseif ($action -like 'fork:*') {
      $choices = 'list','create'
    } else {
      $choices = $subcmds['repo']
    }
  } elseif ($group -eq 'api') {
    $choices = switch ($previous.Extent.Text) {
      '--method' { 'GET','POST','PUT','PATCH','DELETE','HEAD','OPTIONS' }
      { $_ -in '--file','--input' } { return }
      default { '--method --input --file --branch --message --paginate --q --sort --fields --profile --help' -split ' ' }
    }
  } elseif ($group -eq 'commit') {
    if ($action -eq 'status' -or ($action -eq 'report' -and (!$sub -or $sub -eq $wordToComplete))) {
      $choices = $commitSubcmds[$action]
    } elseif ($previous.Extent.Text -eq '--topic') {
      $choices = 'true','false'
    } elseif ($previous.Extent.Text -eq '--output') {
      $choices = if ($action -in 'list','diffstat' -or $sub -eq 'list') { 'table','json' } else { 'text','json' }
    } elseif ($action -in 'comment','report','report:annotation' -and $previous.Extent.Text -eq '--input') {
      return
    } elseif ($action -eq 'report') {
      $choices = '--commit --output --workspace --repo -R --repository --profile --help' -split ' '
      $choices += switch ($sub) {
        'list'   { '--all','--fields' }
        'get'    { '--id','--fields' }
        'put'    { '--id','--input' }
        'delete' { '--id' }
      }
    } elseif ($action -eq 'report:annotation' -and (!$sub -or $sub -eq $wordToComplete)) {
      $choices = 'list','get','put','bulk','delete'
    } elseif ($action -eq 'report:annotation') {
      $choices = '--commit --id --output --workspace --repo -R --repository --profile --help' -split ' '
      $choices += switch ($sub) {
        'list'   { '--all','--fields' }
        'get'    { '--annotation-id','--fields' }
        'put'    { '--annotation-id','--input' }
        'bulk'   { '--input' }
        'delete' { '--annotation-id' }
      }
    } elseif ($action -eq 'comment' -and (!$sub -or $sub -eq $wordToComplete)) {
      $choices = 'list','get','view','create','update','edit','delete'
    } elseif ($action -in 'comment','approve','unapprove') {
      $choices = '--commit --output --workspace --repo -R --repository --profile --help' -split ' '
      $choices += switch ($sub) {
        'list' { '--all','--q','--sort','--fields' }
        { $_ -in 'get','view' } { '--comment-id','--fields' }
        'create' { '--content','--body','--input','--parent' }
        { $_ -in 'update','edit' } { '--comment-id','--content','--body','--input' }
        'delete' { '--comment-id' }
      }
    } elseif ($action -in 'list','get','view','diff','diffstat','patch') {
      $choices = '--workspace --repo -R --repository --profile --help' -split ' '
      if ($action -eq 'list') { $choices += '--revision' }
      if ($action -in 'diff','diffstat') { $choices += '--topic' }
      if ($action -in 'list','diffstat') { $choices += '--all','-L','--limit' }
      if ($action -in 'list','get','view','diffstat') { $choices += '--fields','--json-fields','--output' }
    } else {
      $choices = $subcmds['commit']
    }
  } elseif ($group -in 'branch','tag') {
    $choices = '--workspace --repo -R --repository --profile --help' -split ' '
    if ($previous.Extent.Text -eq '--output') {
      $choices = if ($action -eq 'list') { 'table','json' } else { 'text','json' }
    } else {
      $choices += switch ($action) {
        'list' { '--all','--q','--sort','--fields','--output' }
        { $_ -in 'get','view' } { '--fields','--output' }
        'create' { '--target','--output'; if ($group -eq 'tag') { '--message' } }
        'delete' { '--output' }
        default { 'list','get','view','create','delete' }
      }
    }
  } elseif ($tokens.Count -ge 3 -and $tokens[1] -eq 'search' -and $tokens[2] -eq 'code') {
    $choices = switch ($previous.Extent.Text) {
      '--output' { 'table','json' }
      default    { '--workspace --filters --all -L --limit --output --profile --help' -split ' ' }
    }
  } elseif ($tokens.Count -ge 3 -and $tokens[1] -eq 'pipeline' -and $tokens[2] -eq 'list') {
    $choices = switch ($previous.Extent.Text) {
      '--status'       { 'PARSING PENDING PAUSED HALTED BUILDING ERROR PASSED FAILED STOPPED UNKNOWN' -split ' ' }
      '--trigger-type' { 'PUSH MANUAL SCHEDULED PARENT_STEP' -split ' ' }
      default          { '--status --commit --ref-name --selector-pattern --trigger-type --branch --all --limit --sort --fields --output --json-fields --workspace --repo --repository --profile --help' -split ' ' }
    }
  } elseif ($group -eq 'pipeline' -and (!$action -or $action -eq $wordToComplete)) {
    $choices = $subcmds['pipeline']
  } elseif ($group -eq 'pipeline' -and $action -eq 'runner') {
    $choices = '--workspace','--repo','-R','--repository','--profile','--help'
    if ($previous.Extent.Text -eq '--credentials-file') { return }
    if ($previous.Extent.Text -eq '--output') {
      $choices = if ($sub -eq 'list') { 'table','json' } else { 'text','json' }
    } elseif ($sub -in 'list','get','view','create','update','edit','delete') {
      $choices += '--output'
      if ($sub -eq 'list') { $choices += '--all' }
      if ($sub -in 'create','update','edit') { $choices += '--name','--label' }
      if ($sub -eq 'create') { $choices += '--credentials-file' }
      if ($sub -eq 'delete') { $choices += '--confirm' }
    } else {
      $choices += 'list','get','view','create','update','edit','delete'
    }
  } elseif ($group -eq 'pipeline' -and $action -eq 'run') {
    $choices = switch ($previous.Extent.Text) {
      '--output'    { 'text','json' }
      { $_ -in '--variables','--yaml' } { return }
      default       { '--branch --tag --commit --custom --pr --source --destination --destination-commit --selector-pattern --variables --yaml --output --workspace --repo --repository --profile --help' -split ' ' }
    }
  } elseif ($group -eq 'pipeline' -and $action -eq 'log') {
    $choices = switch ($previous.Extent.Text) {
      '--output' { 'text','json' }
      default    { '--uuid --build --step --log-uuid --range --output --workspace --repo -R --repository --profile --help' -split ' ' }
    }
  } elseif ($pipelineIndex -gt 0 -and $tokens[$pipelineIndex + 1] -eq 'step') {
    $action = $tokens[$pipelineIndex + 2]
    if ($previous.Extent.Text -eq '--output') {
      $choices = if ($action -eq 'test-cases') { 'table','json' } else { 'text','json' }
    } elseif ($wordToComplete -like '--*') {
      $choices = '--uuid --build --step --output --workspace --repo --repository --profile --help' -split ' '
      if ($action -eq 'test-cases') { $choices += '--all' }
      if ($action -eq 'test-case-reasons') { $choices += '--test-case' }
    } else {
      $choices = 'get','view','test-report','test-cases','test-case-reasons','start'
    }
  } elseif ($prCommand -in 'merge-status','merge-queue') {
    $common = '--output --workspace --repo --repository --profile --help' -split ' '
    $sub = $tokens[$prIndex + 2]
    $action = $tokens[$prIndex + 3]
    if ($prCommand -eq 'merge-status') {
      $choices = @('--task-id','--id') + $common
    } elseif ($sub -eq 'list') {
      $choices = @('--target-branch','--all') + $common
    } elseif ($sub -eq 'get') {
      $choices = @('--queue-uuid') + $common
    } elseif ($sub -eq 'entry') {
      $choices = switch ($action) {
        'list' { @('--queue-uuid','--all') + $common }
        { $_ -in 'get','remove' } { @('--queue-uuid','--id') + $common }
        default { 'list','get','remove' }
      }
    } else {
      $choices = @('list','get','entry')
    }
    if ($previous.Extent.Text -eq '--output') {
      $choices = if ($choices -contains '--all') { 'table','json' } else { 'text','json' }
    }
  } elseif ($prCommand -eq 'list' -and $previous.Extent.Text -eq '--state') {
    $choices = @('OPEN','MERGED','DECLINED','SUPERSEDED')
  } elseif ($prCommand -eq 'merge' -and $previous.Extent.Text -eq '--strategy') {
    $choices = @('merge_commit','squash','fast_forward','squash_fast_forward','rebase_fast_forward','rebase_merge')
  } elseif ($prCommand -eq 'create' -and $wordToComplete -like '--*') {
    $choices = '--title --source --source-repo --destination --draft --reviewer --description --body --close-branch --output --workspace --repo --repository --profile --help' -split ' '
  } elseif ($prCommand -eq 'comment' -and $wordToComplete -like '--*') {
    $choices = '--id --content --body --parent --path --from --to --output --workspace --repo --repository --profile --help' -split ' '
  } elseif ($prCommand -eq 'comment-delete' -and $wordToComplete -like '--*') {
    $choices = '--id --comment-id --output --workspace --repo --repository --profile --help' -split ' '
  } elseif ($prCommand -eq 'task') {
    $taskCommand = $tokens[$prIndex + 2]
    if ($previous.Extent.Text -eq '--state') {
      $choices = @('RESOLVED','UNRESOLVED')
    } elseif ($wordToComplete -like '--*') {
      $choices = '--id --output --workspace --repo --repository --profile --help' -split ' '
      $choices += switch ($taskCommand) {
        'list'   { '--all','--q','--sort','--fields' }
        'get'    { '--task-id','--fields' }
        'view'   { '--task-id','--fields' }
        'create' { '--content','--body','--comment-id' }
        'update' { '--task-id','--content','--body','--state' }
        'edit'   { '--task-id','--content','--body','--state' }
        'delete' { '--task-id' }
      }
    } else {
      $choices = @('list','get','view','create','update','edit','delete')
    }
  } elseif ($prCommand -eq 'list' -and $wordToComplete -like '--*') {
    $choices = @('--state')
  } elseif ($prCommand -eq 'merge' -and $wordToComplete -like '--*') {
    $choices = @('--strategy')
  } elseif ($tokens.Count -ge 2 -and $subcmds.ContainsKey($tokens[1])) {
    $choices = $subcmds[$tokens[1]]
  } else {
    $choices = @('auth','api','repo','project','ssh-key','webhook','branch','tag','search','snippet','pr','pipeline','deployment','commit','completion','version','skill','help')
  }
  $choices |
    Where-Object { $_ -like "$wordToComplete*" } |
    ForEach-Object { [System.Management.Automation.CompletionResult]::new($_, $_, 'ParameterValue', $_) }
}"#
}

pub fn should_use_color(stdout_is_tty: bool) -> bool {
    let mode = env::var("BB_COLOR")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match mode.as_str() {
        "always" => return true,
        "never" => return false,
        _ => {}
    }
    if env::var_os("NO_COLOR").is_some() {
        return false;
    }
    if env::var("CLICOLOR").unwrap_or_default().trim() == "0" {
        return false;
    }
    let force = env::var("CLICOLOR_FORCE").unwrap_or_default();
    if !force.trim().is_empty() && force.trim() != "0" {
        return true;
    }
    let term = env::var("TERM").unwrap_or_default();
    stdout_is_tty && !term.trim().is_empty() && term.trim() != "dumb"
}

pub fn render_repo_table(values: &[Value]) -> String {
    let rows = values
        .iter()
        .map(|value| {
            vec![
                string_field(value, &["slug"]).unwrap_or("-").to_string(),
                string_field(value, &["full_name"])
                    .unwrap_or("-")
                    .to_string(),
            ]
        })
        .collect::<Vec<_>>();
    format!("{}\n", render_table(&["SLUG", "FULL_NAME"], &rows))
}

pub(crate) fn permission_table(kind: &str, values: &[Value]) -> String {
    let rows = values
        .iter()
        .map(|value| {
            let principal = &value[kind];
            let id = ["account_id", "uuid", "slug"]
                .iter()
                .find_map(|field| principal[field].as_str())
                .unwrap_or("-");
            vec![
                id.to_string(),
                value["permission"].as_str().unwrap_or("-").to_string(),
            ]
        })
        .collect::<Vec<_>>();
    render_table(&[&kind.to_ascii_uppercase(), "DIRECT_PERMISSION"], &rows)
}

pub(crate) fn project_table(values: &[Value]) -> String {
    let rows = values
        .iter()
        .map(|value| {
            vec![
                value["key"].as_str().unwrap_or("-").to_string(),
                compact_text(value["name"].as_str().unwrap_or("-"), 80),
                visibility(value).to_string(),
            ]
        })
        .collect::<Vec<_>>();
    format!("{}\n", render_table(&["KEY", "NAME", "VISIBILITY"], &rows))
}

pub fn ref_table(values: &[Value]) -> String {
    let rows = values
        .iter()
        .map(|value| {
            vec![
                value["name"].as_str().unwrap_or("-").to_string(),
                value["target"]["hash"].as_str().unwrap_or("-").to_string(),
            ]
        })
        .collect::<Vec<_>>();
    format!("{}\n", render_table(&["NAME", "TARGET"], &rows))
}

pub fn search_code_table(files: &[Value]) -> String {
    if files.is_empty() {
        return "No matching files.\n".into();
    }
    let rows = files
        .iter()
        .map(|file| {
            let mut lines = Vec::new();
            for chunk in file["matched_chunks"].as_array().into_iter().flatten() {
                let before = lines.len();
                lines.extend(
                    chunk["matched_line_numbers"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_u64)
                        .map(|line| line.to_string()),
                );
                // Bitbucket can return a matching chunk without any whole-word markers.
                if lines.len() == before
                    && let Some(start) = chunk["line_range"]["start"].as_u64()
                    && let Some(end) = chunk["line_range"]["end"].as_u64()
                {
                    lines.push(format!("{start}-{end}"));
                }
            }
            vec![
                file["path"]
                    .as_str()
                    .unwrap_or("-")
                    .replace(char::is_control, " "),
                if lines.is_empty() {
                    "-".into()
                } else {
                    lines.join(",")
                },
                first_string_field(file, &[&["branch_or_tag_name"], &["version"]])
                    .unwrap_or("-")
                    .replace(char::is_control, " "),
                file["url"]
                    .as_str()
                    .unwrap_or("-")
                    .replace(char::is_control, " "),
            ]
        })
        .collect::<Vec<_>>();
    format!(
        "{}\n",
        render_table(&["PATH", "LINES", "REF", "URL"], &rows)
    )
}

fn snippet_id(value: &Value) -> String {
    match &value["id"] {
        Value::Number(id) => id.to_string(),
        Value::String(id) => id.clone(),
        _ => "-".to_string(),
    }
}

fn visibility(value: &Value) -> &'static str {
    match value["is_private"].as_bool() {
        Some(true) => "private",
        Some(false) => "public",
        None => "-",
    }
}

pub fn render_snippet_table(values: &[Value]) -> String {
    let rows = values
        .iter()
        .map(|value| {
            vec![
                snippet_id(value),
                compact_text(value["title"].as_str().unwrap_or("-"), 80),
                visibility(value).to_string(),
            ]
        })
        .collect::<Vec<_>>();
    format!("{}\n", render_table(&["ID", "TITLE", "VISIBILITY"], &rows))
}

pub fn render_snippet(value: &Value) -> String {
    let mut text = format!(
        "ID: {}\nTitle: {}\nVisibility: {}\n",
        snippet_id(value),
        value["title"].as_str().unwrap_or("-"),
        visibility(value)
    );
    if let Some(url) = string_field(value, &["links", "html", "href"]) {
        text.push_str(&format!("URL: {url}\n"));
    }
    if let Some(files) = value["files"].as_object() {
        text.push_str("Files:\n");
        for name in files.keys() {
            text.push_str(&format!("  {name}\n"));
        }
    }
    text
}

pub fn render_pr_table(
    rows: &[PrTableRow],
    workspace: &str,
    repo: &str,
    state_label: &str,
    total_count: Option<usize>,
    use_color: bool,
) -> String {
    let mut width_id = UnicodeWidthStr::width("ID");
    let mut width_title = UnicodeWidthStr::width("TITLE");
    let mut width_branch = UnicodeWidthStr::width("BRANCH");
    let mut width_created = UnicodeWidthStr::width("CREATED AT");

    let view_rows = rows
        .iter()
        .map(|row| {
            let id = format!("#{}", row.id);
            let title = if row.title.trim().is_empty() {
                "-"
            } else {
                row.title.trim()
            }
            .to_string();
            let branch = if row.branch.trim().is_empty() {
                "-"
            } else {
                row.branch.trim()
            }
            .to_string();
            let created = relative_time_label(&row.created_on);
            width_id = width_id.max(UnicodeWidthStr::width(id.as_str()));
            width_title = width_title.max(UnicodeWidthStr::width(title.as_str()));
            width_branch = width_branch.max(UnicodeWidthStr::width(branch.as_str()));
            width_created = width_created.max(UnicodeWidthStr::width(created.as_str()));
            (id, title, branch, created)
        })
        .collect::<Vec<_>>();

    let mut output = match total_count {
        Some(total) if total > rows.len() => {
            format!(
                "Showing {} of {total} {state_label} in {workspace}/{repo}\n\n",
                rows.len()
            )
        }
        _ => format!(
            "Showing {} {state_label} in {workspace}/{repo}\n\n",
            rows.len()
        ),
    };
    output.push_str(&format!(
        "{}  {}  {}  {}\n",
        ansi(&pad_right("ID", width_id), "1", use_color),
        ansi(&pad_right("TITLE", width_title), "1", use_color),
        ansi(&pad_right("BRANCH", width_branch), "1", use_color),
        ansi(&pad_right("CREATED AT", width_created), "1", use_color),
    ));
    for (id, title, branch, created) in view_rows {
        output.push_str(&format!(
            "{}  {}  {}  {}\n",
            ansi(&pad_right(&id, width_id), "1;36", use_color),
            pad_right(&title, width_title),
            ansi(&pad_right(&branch, width_branch), "36", use_color),
            ansi(&pad_right(&created, width_created), "2", use_color),
        ));
    }
    output
}

pub fn render_pr_comments_table(values: &[Value]) -> String {
    let rows = values
        .iter()
        .map(|value| {
            vec![
                int_field(value, &["id"]).unwrap_or_default().to_string(),
                first_string_field(
                    value,
                    &[&["user", "display_name"], &["author", "display_name"]],
                )
                .unwrap_or("-")
                .to_string(),
                relative_time_label(string_field(value, &["created_on"]).unwrap_or_default()),
                compact_text(string_field(value, &["content", "raw"]).unwrap_or("-"), 60),
            ]
        })
        .collect::<Vec<_>>();
    format!(
        "{}\n",
        render_table(&["ID", "AUTHOR", "CREATED AT", "CONTENT"], &rows)
    )
}

pub fn render_pr_tasks_table(values: &[Value]) -> String {
    let rows = values
        .iter()
        .map(|value| {
            let id = |v: &Value| {
                v.as_u64()
                    .map(|id| id.to_string())
                    .unwrap_or_else(|| "-".into())
            };
            vec![
                id(&value["id"]),
                value["state"].as_str().unwrap_or("-").to_string(),
                id(&value["comment"]["id"]),
                compact_text(value["content"]["raw"].as_str().unwrap_or("-"), 60),
            ]
        })
        .collect::<Vec<_>>();
    format!(
        "{}\n",
        render_table(&["ID", "STATE", "COMMENT", "CONTENT"], &rows)
    )
}

pub fn pr_diffstat_path(value: &Value) -> Option<&str> {
    first_string_field(value, &[&["new", "path"], &["old", "path"]])
}

pub fn render_pr_diffstat_table(values: &[Value]) -> String {
    let rows = values
        .iter()
        .map(|value| {
            vec![
                string_field(value, &["status"]).unwrap_or("-").to_string(),
                pr_diffstat_path(value).unwrap_or("-").to_string(),
                int_field(value, &["lines_added"])
                    .map_or_else(|| "-".to_string(), |n| n.to_string()),
                int_field(value, &["lines_removed"])
                    .map_or_else(|| "-".to_string(), |n| n.to_string()),
            ]
        })
        .collect::<Vec<_>>();
    format!(
        "{}\n",
        render_table(&["STATUS", "PATH", "ADDED", "REMOVED"], &rows)
    )
}

pub fn render_pr_comment_detail(value: &Value) -> String {
    let mut output = format!(
        "Comment #{}\n",
        int_field(value, &["id"]).unwrap_or_default()
    );

    if let Some(author) = first_string_field(
        value,
        &[&["user", "display_name"], &["author", "display_name"]],
    ) {
        if !author.trim().is_empty() {
            output.push_str(&format!("Author: {author}\n"));
        }
    }

    if let Some(created_on) = string_field(value, &["created_on"]) {
        if !created_on.trim().is_empty() {
            output.push_str(&format!("Created: {}\n", relative_time_label(created_on)));
        }
    }

    if let Some(url) = string_field(value, &["links", "html", "href"]) {
        if !url.trim().is_empty() {
            output.push_str(&format!("URL: {url}\n"));
        }
    }

    output.push('\n');
    output.push_str(string_field(value, &["content", "raw"]).unwrap_or("-"));
    output.push('\n');
    output
}

pub fn render_pr_statuses_table(values: &[Value]) -> String {
    let rows = values
        .iter()
        .map(|value| {
            vec![
                string_field(value, &["key"]).unwrap_or("-").to_string(),
                string_field(value, &["state"]).unwrap_or("-").to_string(),
                first_string_field(value, &[&["name"], &["description"]])
                    .unwrap_or("-")
                    .to_string(),
                relative_time_label(
                    first_string_field(value, &[&["updated_on"], &["created_on"]])
                        .unwrap_or_default(),
                ),
            ]
        })
        .collect::<Vec<_>>();
    format!(
        "{}\n",
        render_table(&["KEY", "STATE", "NAME", "UPDATED AT"], &rows)
    )
}

pub fn merge_queues_table(values: &[Value]) -> String {
    if values.is_empty() {
        return "No merge queues found.\n".into();
    }
    let rows = values
        .iter()
        .map(|queue| {
            vec![
                queue["uuid"].as_str().unwrap_or("-").to_string(),
                compact_text(queue["state"].as_str().unwrap_or("-"), 40),
                compact_text(queue["name"].as_str().unwrap_or("-"), 80),
            ]
        })
        .collect::<Vec<_>>();
    format!("{}\n", render_table(&["UUID", "STATE", "NAME"], &rows))
}

pub fn merge_queue_entries_table(values: &[Value]) -> String {
    if values.is_empty() {
        return "No queued pull requests found.\n".into();
    }
    let rows = values
        .iter()
        .map(|entry| {
            vec![
                entry["rank"]
                    .as_u64()
                    .map_or_else(|| "-".into(), |n| n.to_string()),
                entry["pullrequest"]["id"]
                    .as_u64()
                    .map_or_else(|| "-".into(), |n| n.to_string()),
                compact_text(entry["status"].as_str().unwrap_or("-"), 40),
                compact_text(entry["pullrequest"]["title"].as_str().unwrap_or("-"), 80),
            ]
        })
        .collect::<Vec<_>>();
    format!(
        "{}\n",
        render_table(&["RANK", "PR", "STATUS", "TITLE"], &rows)
    )
}

pub fn merge_queue_position(entry: &Value) -> String {
    format!(
        "Queue: {}\nRank: {}\nStatus: {}\n",
        entry["merge_queue"]["uuid"].as_str().unwrap_or("-"),
        entry["rank"]
            .as_u64()
            .map_or_else(|| "-".into(), |n| n.to_string()),
        entry["status"].as_str().unwrap_or("-")
    )
}

pub fn render_pr_mergeability_table(values: &[Value]) -> String {
    if values.is_empty() {
        return "No mergeability checks returned.\n".to_string();
    }
    let rows = values
        .iter()
        .map(|value| {
            let mut check = string_field(value, &["type"]).unwrap_or("-").to_string();
            if let Some(name) = first_string_field(
                value,
                &[
                    &["check", "kind"],
                    &["check", "name"],
                    &["check", "id"],
                    &["merge_queue", "name"],
                ],
            ) {
                check.push_str(&format!(" ({name})"));
            }
            let flag = |key: &str| match value[key].as_bool() {
                Some(v) => v.to_string(),
                None => "-".to_string(),
            };
            vec![
                compact_text(&check, 80),
                compact_text(string_field(value, &["status"]).unwrap_or("-"), 40),
                flag("required"),
                flag("blocking"),
                mergeability_detail(value),
            ]
        })
        .collect::<Vec<_>>();
    format!(
        "{}\n",
        render_table(
            &["CHECK", "STATUS", "REQUIRED", "BLOCKING", "DETAIL"],
            &rows
        )
    )
}

fn mergeability_detail(value: &Value) -> String {
    let mut details = Vec::new();
    for path in [
        &["reason"][..],
        &["message"],
        &["state"],
        &["merge_queue", "state"],
    ] {
        if let Some(detail) = string_field(value, path) {
            details.push(detail.to_string());
        }
    }
    for key in ["requirement", "observed"] {
        if let Some(fields) = value[key].as_object() {
            for (name, count) in fields {
                details.push(format!("{name}={count}"));
            }
        }
    }
    if let Some(queued) = value["queued"].as_bool() {
        details.push(format!("queued={queued}"));
    }
    compact_text(&details.join(", "), 120)
}

pub fn render_pr_activity_table(values: &[Value]) -> String {
    let rows = values
        .iter()
        .map(|value| {
            vec![
                pr_activity_type(value),
                first_string_field(
                    value,
                    &[
                        &["user", "display_name"],
                        &["approval", "user", "display_name"],
                        &["comment", "user", "display_name"],
                        &["update", "author", "display_name"],
                    ],
                )
                .unwrap_or("-")
                .to_string(),
                relative_time_label(
                    first_string_field(
                        value,
                        &[
                            &["created_on"],
                            &["comment", "created_on"],
                            &["approval", "date"],
                            &["update", "date"],
                        ],
                    )
                    .unwrap_or_default(),
                ),
                compact_text(pr_activity_detail(value).as_str(), 60),
            ]
        })
        .collect::<Vec<_>>();
    format!(
        "{}\n",
        render_table(&["TYPE", "USER", "CREATED AT", "DETAIL"], &rows)
    )
}

fn deployment_fields(resource: DeploymentResource) -> &'static [(&'static str, &'static str)] {
    match resource {
        DeploymentResource::Deployment => &[
            ("State", "/state/name"),
            ("Status", "/state/status/name"),
            ("Environment", "/environment/name"),
            ("Release", "/release/name"),
        ],
        DeploymentResource::Environment => &[("Name", "/name"), ("Type", "/environment_type/name")],
    }
}

pub(crate) fn deployment_table(resource: DeploymentResource, values: &[Value]) -> String {
    let fields = deployment_fields(resource);
    let mut headers = vec!["UUID".to_string()];
    headers.extend(fields.iter().map(|(label, _)| label.to_ascii_uppercase()));
    let rows = values
        .iter()
        .map(|value| {
            let mut row = vec![value["uuid"].as_str().unwrap_or("-").to_owned()];
            row.extend(fields.iter().map(|(_, path)| {
                compact_text(
                    value.pointer(path).and_then(Value::as_str).unwrap_or("-"),
                    80,
                )
            }));
            row
        })
        .collect::<Vec<_>>();
    render_table(
        &headers.iter().map(String::as_str).collect::<Vec<_>>(),
        &rows,
    )
}

pub(crate) fn deployment_detail(
    stdout: &mut impl Write,
    resource: DeploymentResource,
    value: &Value,
    uuid: &str,
) -> Result<(), CliError> {
    let title = match resource {
        DeploymentResource::Deployment => "Deployment",
        DeploymentResource::Environment => "Environment",
    };
    writeln!(stdout, "{title} {}", value["uuid"].as_str().unwrap_or(uuid))?;
    for (label, path) in deployment_fields(resource) {
        if let Some(field) = value.pointer(path).and_then(Value::as_str) {
            writeln!(stdout, "{label}: {field}")?;
        }
    }
    Ok(())
}

pub fn render_pipeline_table(values: &[Value]) -> String {
    let rows = values
        .iter()
        .map(|value| {
            vec![
                int_field(value, &["build_number"])
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                string_field(value, &["uuid"]).unwrap_or("-").to_string(),
                pipeline_state_label(value),
                string_field(value, &["target", "ref_name"])
                    .unwrap_or("-")
                    .to_string(),
            ]
        })
        .collect::<Vec<_>>();
    format!(
        "{}\n",
        render_table(&["BUILD", "UUID", "STATE", "REF"], &rows)
    )
}

pub fn render_pipeline_steps_table(values: &[Value]) -> String {
    let rows = values
        .iter()
        .map(|value| {
            vec![
                string_field(value, &["uuid"]).unwrap_or("-").to_string(),
                pipeline_step_state_label(value),
                string_field(value, &["name"])
                    .or_else(|| string_field(value, &["step", "name"]))
                    .unwrap_or("-")
                    .to_string(),
            ]
        })
        .collect::<Vec<_>>();
    format!("{}\n", render_table(&["UUID", "STATE", "NAME"], &rows))
}

pub fn render_pipeline_test_cases_table(values: &[Value]) -> String {
    if values.is_empty() {
        return "No test cases returned.\n".to_string();
    }
    let rows = values
        .iter()
        .map(|case| {
            let result = first_string_field(case, &[&["result"], &["result", "name"], &["status"]]);
            let detail = case["name"].as_str().map_or_else(
                || compact_text(&case.to_string(), 120),
                |name| compact_text(name, 120),
            );
            vec![
                case["uuid"].as_str().unwrap_or("-").to_string(),
                result.unwrap_or("-").to_string(),
                detail,
            ]
        })
        .collect::<Vec<_>>();
    format!(
        "{}\n",
        render_table(&["UUID", "RESULT", "NAME OR DETAIL"], &rows)
    )
}

fn commit_author(value: &Value) -> Option<&str> {
    first_string_field(
        value,
        &[&["author", "user", "display_name"], &["author", "raw"]],
    )
}

pub(crate) fn render_commit_table(values: &[Value]) -> String {
    let rows = values
        .iter()
        .map(|value| {
            let message = value["message"]
                .as_str()
                .and_then(|s| s.lines().next())
                .unwrap_or("-");
            vec![
                value["hash"]
                    .as_str()
                    .unwrap_or("-")
                    .chars()
                    .take(12)
                    .collect(),
                commit_author(value).unwrap_or("-").to_string(),
                value["date"].as_str().unwrap_or("-").to_string(),
                compact_text(message, 72),
            ]
        })
        .collect::<Vec<_>>();
    format!(
        "{}\n",
        render_table(&["HASH", "AUTHOR", "DATE", "MESSAGE"], &rows)
    )
}

pub(crate) fn write_commit(
    stdout: &mut impl Write,
    value: &Value,
    sha: &str,
) -> Result<(), CliError> {
    writeln!(stdout, "Commit {}", value["hash"].as_str().unwrap_or(sha))?;
    if let Some(author) = commit_author(value) {
        writeln!(stdout, "Author: {author}")?;
    }
    if let Some(date) = value["date"].as_str() {
        writeln!(stdout, "Date: {date}")?;
    }
    if let Some(parents) = value["parents"].as_array() {
        let hashes = parents
            .iter()
            .filter_map(|parent| parent["hash"].as_str())
            .collect::<Vec<_>>();
        if !hashes.is_empty() {
            writeln!(stdout, "Parents: {}", hashes.join(" "))?;
        }
    }
    if let Some(url) = value["links"]["html"]["href"].as_str() {
        writeln!(stdout, "URL: {url}")?;
    }
    if let Some(message) = value["message"].as_str() {
        write!(stdout, "\n{message}")?;
        if !message.ends_with('\n') {
            writeln!(stdout)?;
        }
    }
    Ok(())
}

pub(crate) fn commit_comment_content(value: &Value) -> &str {
    if value["deleted"] == true {
        "[deleted]"
    } else {
        value["content"]["raw"].as_str().unwrap_or("-")
    }
}

pub(crate) fn commit_comments_table(values: &[Value]) -> String {
    let id = |v: &Value| {
        v.as_u64()
            .map(|n| n.to_string())
            .unwrap_or_else(|| "-".into())
    };
    let rows = values
        .iter()
        .map(|value| {
            vec![
                id(&value["id"]),
                id(&value["parent"]["id"]),
                value["user"]["display_name"]
                    .as_str()
                    .unwrap_or("-")
                    .to_string(),
                compact_text(commit_comment_content(value), 60),
            ]
        })
        .collect::<Vec<_>>();
    render_table(&["ID", "PARENT", "AUTHOR", "CONTENT"], &rows)
}

pub fn render_commit_report_table(values: &[Value]) -> String {
    let rows = values
        .iter()
        .map(|value| {
            vec![
                first_string_field(value, &[&["external_id"], &["uuid"]])
                    .unwrap_or("-")
                    .to_string(),
                string_field(value, &["result"]).unwrap_or("-").to_string(),
                string_field(value, &["report_type"])
                    .unwrap_or("-")
                    .to_string(),
                string_field(value, &["title"]).unwrap_or("-").to_string(),
                relative_time_label(
                    first_string_field(value, &[&["updated_on"], &["created_on"]])
                        .unwrap_or_default(),
                ),
            ]
        })
        .collect::<Vec<_>>();
    format!(
        "{}\n",
        render_table(&["ID", "RESULT", "TYPE", "TITLE", "UPDATED AT"], &rows)
    )
}

fn annotation_location(value: &Value) -> Option<String> {
    let path = value["path"].as_str().filter(|s| !s.is_empty())?;
    Some(match value["line"].as_u64().filter(|n| *n > 0) {
        Some(line) => format!("{path}:{line}"),
        None => path.to_owned(),
    })
}

pub(crate) fn annotation_table(values: &[Value]) -> String {
    let rows = values
        .iter()
        .map(|value| {
            vec![
                first_string_field(value, &[&["external_id"], &["uuid"]])
                    .unwrap_or("-")
                    .to_owned(),
                value["annotation_type"].as_str().unwrap_or("-").to_owned(),
                value["severity"].as_str().unwrap_or("-").to_owned(),
                value["result"].as_str().unwrap_or("-").to_owned(),
                annotation_location(value).unwrap_or_else(|| "-".into()),
                compact_text(value["summary"].as_str().unwrap_or_default(), 80),
            ]
        })
        .collect::<Vec<_>>();
    render_table(
        &["ID", "TYPE", "SEVERITY", "RESULT", "LOCATION", "SUMMARY"],
        &rows,
    )
}

pub(crate) fn write_annotation(
    stdout: &mut impl Write,
    value: &Value,
    id: &str,
    saved: bool,
) -> Result<(), CliError> {
    let title = if saved {
        "Saved annotation"
    } else {
        "Annotation"
    };
    writeln!(
        stdout,
        "{title} {id}: {}",
        value["summary"].as_str().unwrap_or("-")
    )?;
    if let Some(location) = annotation_location(value) {
        writeln!(stdout, "Location: {location}")?;
    }
    for (label, key) in [
        ("Type", "annotation_type"),
        ("Severity", "severity"),
        ("Result", "result"),
        ("Details", "details"),
        ("Link", "link"),
    ] {
        if let Some(s) = value[key].as_str().filter(|s| !s.is_empty()) {
            writeln!(stdout, "{label}: {s}")?;
        }
    }
    Ok(())
}

pub fn string_field<'a>(value: &'a Value, path: &[&str]) -> Option<&'a str> {
    let mut current = value;
    for key in path {
        current = current.get(*key)?;
    }
    current.as_str()
}

pub fn int_field(value: &Value, path: &[&str]) -> Option<i64> {
    let mut current = value;
    for key in path {
        current = current.get(*key)?;
    }
    current.as_i64()
}

pub fn pipeline_state_label(value: &Value) -> String {
    string_field(value, &["state", "result", "name"])
        .or_else(|| string_field(value, &["state", "name"]))
        .unwrap_or("-")
        .to_string()
}

pub fn pipeline_step_state_label(value: &Value) -> String {
    string_field(value, &["state", "result", "name"])
        .or_else(|| string_field(value, &["state", "name"]))
        .unwrap_or("-")
        .to_string()
}

fn first_string_field<'a>(value: &'a Value, paths: &[&[&str]]) -> Option<&'a str> {
    paths.iter().find_map(|path| string_field(value, path))
}

pub(crate) fn compact_text(value: &str, limit: usize) -> String {
    let compact = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.is_empty() {
        return "-".to_string();
    }
    let mut chars = compact.chars();
    let truncated = chars.by_ref().take(limit).collect::<String>();
    if chars.next().is_some() {
        format!("{truncated}...")
    } else {
        compact
    }
}

fn pr_activity_type(value: &Value) -> String {
    if value.get("approval").is_some() {
        return "approval".to_string();
    }
    if value.get("request_changes").is_some() || value.get("changes_request").is_some() {
        return "request_changes".to_string();
    }
    if value.get("comment").is_some() {
        return "comment".to_string();
    }
    if value.get("update").is_some() {
        return "update".to_string();
    }
    if value.get("merge").is_some() {
        return "merge".to_string();
    }
    if value.get("decline").is_some() {
        return "decline".to_string();
    }
    if value.get("task").is_some() {
        return "task".to_string();
    }
    string_field(value, &["type"]).unwrap_or("-").to_string()
}

fn pr_activity_detail(value: &Value) -> String {
    first_string_field(
        value,
        &[
            &["comment", "content", "raw"],
            &["task", "content", "raw"],
            &["update", "description"],
            &["update", "title"],
            &["decline", "reason"],
            &["merge", "commit", "message"],
            &["approval", "date"],
        ],
    )
    .unwrap_or("-")
    .to_string()
}

pub fn relative_time_label(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return "-".to_string();
    }
    let Ok(created_at) = OffsetDateTime::parse(trimmed, &Rfc3339) else {
        return trimmed.to_string();
    };
    humanize_since(created_at, OffsetDateTime::now_utc())
}

fn humanize_since(created_at: OffsetDateTime, now: OffsetDateTime) -> String {
    if now < created_at {
        return "just now".to_string();
    }
    let seconds = (now - created_at).whole_seconds();
    if seconds < 60 {
        return "just now".to_string();
    }
    if seconds < 3_600 {
        let minutes = seconds / 60;
        if minutes == 1 {
            return "about 1 minute ago".to_string();
        }
        return format!("about {minutes} minutes ago");
    }
    if seconds < 86_400 {
        let hours = seconds / 3_600;
        if hours == 1 {
            return "about 1 hour ago".to_string();
        }
        return format!("about {hours} hours ago");
    }
    if seconds < 2_592_000 {
        let days = seconds / 86_400;
        if days == 1 {
            return "about 1 day ago".to_string();
        }
        return format!("about {days} days ago");
    }
    if seconds < 31_536_000 {
        let months = seconds / 2_592_000;
        if months <= 1 {
            return "about 1 month ago".to_string();
        }
        return format!("about {months} months ago");
    }
    let years = seconds / 31_536_000;
    if years <= 1 {
        return "about 1 year ago".to_string();
    }
    format!("about {years} years ago")
}

fn ansi(text: &str, code: &str, enabled: bool) -> String {
    if enabled {
        format!("\u{1b}[{code}m{text}\u{1b}[0m")
    } else {
        text.to_string()
    }
}

fn pad_right(value: &str, width: usize) -> String {
    let current = UnicodeWidthStr::width(value);
    if current >= width {
        return value.to_string();
    }
    format!("{value}{}", " ".repeat(width - current))
}

pub(crate) fn render_table(headers: &[&str], rows: &[Vec<String>]) -> String {
    let mut widths = headers
        .iter()
        .map(|header| UnicodeWidthStr::width(*header))
        .collect::<Vec<_>>();
    for row in rows {
        for (index, value) in row.iter().enumerate() {
            if let Some(width) = widths.get_mut(index) {
                *width = (*width).max(UnicodeWidthStr::width(value.as_str()));
            }
        }
    }
    let mut lines = Vec::with_capacity(rows.len() + 1);
    lines.push(
        headers
            .iter()
            .enumerate()
            .map(|(index, value)| pad_right(value, widths[index]))
            .collect::<Vec<_>>()
            .join("  "),
    );
    for row in rows {
        lines.push(
            row.iter()
                .enumerate()
                .map(|(index, value)| pad_right(value, widths[index]))
                .collect::<Vec<_>>()
                .join("  "),
        );
    }
    lines.join("\n")
}
