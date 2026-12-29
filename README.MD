# bb

[![CI](https://github.com/azyu/bb-cli/actions/workflows/ci.yml/badge.svg)](https://github.com/azyu/bb-cli/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/azyu/bb-cli)](https://github.com/azyu/bb-cli/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

[English](README.MD) | [한국어](README.ko-kr.MD)

> A fast, `gh`-style Bitbucket Cloud CLI written in Rust for humans and AI agents.

## Features

- `gh`-style command groups for repositories, projects, SSH keys, deploy keys, webhooks, branches, tags, workspace snippets, pull requests, pipelines, deployments, deployment environments, commit history, comparisons, reviews, reports, statuses, and raw API calls
- Automatic workspace and repository detection from your local Bitbucket `remote.origin.url`
- Text and table output for interactive use, plus stable JSON output for scripts and agents
- Shell completions for bash, zsh, fish, and PowerShell
- Prebuilt cross-platform binaries for Linux, macOS, and Windows

## Installation

### Homebrew

```bash
brew install azyu/tap/bb
```

### Prebuilt binaries

Download the archive for your platform from [GitHub Releases](https://github.com/azyu/bb-cli/releases/latest).

| Platform | Asset |
|----------|-------|
| Linux amd64 | `bb_0.x.y_linux_amd64.tar.gz` |
| Linux arm64 | `bb_0.x.y_linux_arm64.tar.gz` |
| macOS arm64 | `bb_0.x.y_macos_arm64.tar.gz` |
| Windows x64 | `bb_0.x.y_windows_x64.zip` |
| Windows arm64 | `bb_0.x.y_windows_arm64.zip` |

The Linux binaries of v0.7.0 require glibc 2.39 or later. Releases after v0.7.0 require glibc 2.34 or later. Ubuntu 22.04 and Debian 12 meet the requirement of the later releases. Run `ldd --version` to see your version.

### From source

Requires Rust 1.93 or later.

```bash
make install
```

## Quick Start

### 1. Authenticate

```bash
printf '%s\n' "$BITBUCKET_TOKEN" | bb auth login --username "<atlassian-email>" --with-token
```

This example reads a personal API token from stdin. Basic auth uses your Atlassian account email. For Bearer auth, omit `--username` and unset `BITBUCKET_USERNAME`.

You can also run `bb auth login` with `BITBUCKET_TOKEN` set. Set `BITBUCKET_USERNAME` only for Basic auth.

### 2. Check your active profile

```bash
bb auth status           # Inspect local settings offline
bb auth status --verify  # Ask Bitbucket for the current user
```

`--verify` sends one [`GET /user`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-users/#api-user-get) to the profile's API. Success confirms access to the current user only. Repository permissions are a separate check.

HTTP 401 means Bitbucket rejected authentication. Bitbucket gives the same answer to a repository, project or workspace access token, because [`GET /user` does not support them](https://jira.atlassian.com/browse/BCLOUD-23528). Such a token can still work on its own resource. For HTTP 403, check the token type and scope. API tokens need `read:user:bitbucket`. OAuth requires `account`.

> [!TIP]
> To use multiple accounts, save each under a profile name. You can switch the active profile or override it for a single command:
> ```bash
> printf '%s\n' "$WORK_TOKEN" | bb auth login --profile work --username "<work-email>" --with-token
> printf '%s\n' "$PERSONAL_TOKEN" | bb auth login --profile personal --username "<personal-email>" --with-token
>
> bb auth list                   # List saved profiles (* marks the active one)
> bb auth list --output json     # Machine-readable profile list
> bb auth switch --profile work  # Switch the active profile without re-entering a token
> bb pr list --profile personal  # Override the profile for one command only
> bb --profile personal pr list  # Same as above (--profile works before or after the subcommand)
> ```
>
> `bb auth list` shows `[redacted]` for a name, username or base URL that can expose a credential.

### 3. Run common commands

`bb` recognizes SSH remotes on `bitbucket.org`, `ssh.bitbucket.org` and `altssh.bitbucket.org`, and HTTPS remotes on `bitbucket.org`.

Inside a local Bitbucket repository, `bb` detects `--workspace` and `--repo` from `remote.origin.url`.
Use `-R <workspace>/<repo>` to select one repository for `repo`, `branch`, `tag`, `pr`, `pipeline`, `deployment` or `commit` commands. Do not combine it with `--workspace` or `--repo`. Use `--workspace` for `repo list` and `snippet`. For `bb api`, put the repository in the endpoint path.

```bash
bb pr list
bb pr comments 123
bb pr comments 123 --comment-id 456 --output json
bb pr comment 123 --path src/lib.rs --to 17 --content "Check this condition"
bb pr comment 123 --content "Reply text" --parent 456
bb pr comment-update 123 --comment-id 456 --content "Updated reply text"
bb pr comment-resolve 123 --comment-id 456
bb pr task create 123 --comment-id 456 --content "Test empty input"
bb pr task list 123 --all
bb pr task update 123 --task-id 789 --state RESOLVED
bb pr create --title "My PR" --source feature --destination main
bb pr create -R acme/widgets --source-repo acme/widgets-fork --title "Add widgets" --source feature/widgets --destination main --draft --reviewer 504c3b62-8120-4f0c-a7bc-87800b9d6f70
bb api --method POST --input ./body.json repositories/acme/widgets/pullrequests/123/comments
bb pipeline list
bb pipeline list --status FAILED --trigger-type MANUAL --limit 5
bb pipeline get --uuid "{pipeline-uuid}"
bb pipeline get --build 123
bb pipeline log --build 123 --step "{step-uuid}"
bb pipeline stop 123
bb commit report list --commit 110daa97
bb commit report delete --commit 110daa97 --id mysystem-001
bb commit status list --commit 110daa97
bb commit status create --commit 110daa97 --key ci-build --state SUCCESSFUL --url https://ci.example.com/builds/123
```

#### Repositories and forks

New repositories and forks are private by default. Use `--public` to let anyone read them. Specify the full target for `repo create`. `repo update` checks that the repository exists and changes only the settings you supply.

```bash
bb repo list --workspace acme
bb repo create -R acme/widgets --project-key APP
bb repo get -R acme/widgets --output json
bb repo update -R acme/widgets --description "Widget library"
bb repo fork create -R acme/widgets --name widgets-fork
bb repo fork list -R acme/widgets --all
```

Since July 1, 2026, [new forks must stay in the parent workspace](https://support.atlassian.com/bitbucket-cloud/docs/fork-a-repository/). Select the parent with `-R` and give the fork a distinct slug with `--name`.

**Deletion is irreversible.** `bb repo delete` never infers the target from Git. Specify the target explicitly, for example `-R acme/obsolete`. Repeating it with `--confirm acme/obsolete` deletes the repository without another prompt.

#### Workspace projects

Use the project key from `bb project list`. The CLI can infer the workspace from a local Bitbucket origin. It never uses the repository slug as the project key. Lists show the first page unless you pass `--all`.

```bash
bb project list --workspace acme --all
bb project create --workspace acme --key APP --name Apps
bb project get APP --workspace acme --output json
bb project update APP --workspace acme --description "Mobile apps"
```

New projects are private by default. Use `--public` to make a project public. Updates keep settings you omit. If an update reports HTTP 201, Bitbucket created a project. Inspect the project before retrying.

**Deletion is irreversible.** Only empty projects can be deleted. `bb project delete OLD --workspace acme --confirm acme/OLD` requires the exact workspace and key and runs without a prompt.

#### Direct permissions

Use an administrator's personal API token. Specify the repository or project explicitly, even in a clone. Choose `--users` or `--groups` for a list. For one grant, pass `--user` with an Atlassian account ID or brace-wrapped UUID, or `--group` with a group slug. If admin.atlassian.com manages the users of the workspace, the slug is the group UUID without braces.

Use the exact account ID. The CLI cannot resolve usernames. If an account ID has no colon, `set` and `remove` first read the grant to verify the ID. This check requires `read:repository:bitbucket` or `read:project:bitbucket`. Use the brace-wrapped user UUID if the check fails.

```bash
bb repo permission list -R acme/widgets --users --all --output json
bb repo permission get -R acme/widgets --group devs
bb project permission set --workspace acme --key APP --group devs --permission create-repo
bb project permission remove --workspace acme --key APP --group devs --confirm project/acme/APP/group/devs
```

Use `read`, `write` or `admin` with `set`. Projects also accept `create-repo`. A result of `none` means there is no direct grant. To revoke a direct grant, repeat the full target with `--confirm`. The command runs without another prompt. Inherited access can remain.

#### User SSH keys and deploy keys

Specify the user, repository or project on every command. For a user, pass the Atlassian account ID or a brace-wrapped account UUID to `--user`. Use the key UUID or deploy key ID from `list` for a single key.

Supply one OpenSSH public key line with `--input FILE` or read it from stdin with `--input -`. Never supply a private key. JSON output can include the public key.

```bash
bb ssh-key list --user 557058:abc123 --all
bb ssh-key add --user 557058:abc123 --input laptop.pub --label Laptop
cat build.pub | bb repo deploy-key add -R acme/widgets --input - --label CI
bb project deploy-key list --workspace acme --key APP --output json
bb repo deploy-key delete 25 -R acme/widgets --confirm repo/acme/widgets/25
```

You can change a user's key label with `--label`. Bitbucket cannot change a deploy key. To change its label or comment, delete the key and add it again. `bb` cannot add some stored keys again, such as RSA keys under 2048 bits. Add and test a new key before you delete such a key. Deletion runs without a prompt. Verify the owner and key ID before repeating them in `--confirm`.

#### Branches and tags

Use `bb branch` and `bb tag` to manage refs on Bitbucket Cloud. Select a repository with `-R <workspace>/<repo>` or use the local Bitbucket origin. Lists show the first page by default.

```bash
bb branch list -R acme/widgets --all
bb branch get feature/one --output json
bb branch create feature/one --target main
bb tag list --sort name
bb tag create v1.0 --target 1234abcd --message "Release 1.0"
bb tag get v1.0
```

Enter the name exactly as it appears in Bitbucket, including any `/`, `#` or `%`. `create` rejects a name with `;`, because Bitbucket cannot read or delete such a ref through its API. For creation, prefer a full commit hash to avoid an ambiguous prefix. `bb branch delete <NAME>` and `bb tag delete <NAME>` act without prompting. Check the repository and ref type first. A branch and a tag can share a name.

#### Repository and workspace webhooks

Choose the target explicitly. Use `-R acme/widgets` or `--workspace acme --repo widgets` for one repository. With `--workspace acme` alone, the hook covers the entire workspace. Only workspace owners can install workspace hooks. These commands never infer the target from Git.

```bash
bb webhook list -R acme/widgets --all
bb webhook list --workspace acme --output json
bb webhook create -R acme/widgets --url https://example.org/hooks --description Builds --active false --event repo:push --event pullrequest:created
bb webhook get d40eb921-2a54-46c9-a7b4-5678abcdef01 -R acme/widgets
bb webhook update d40eb921-2a54-46c9-a7b4-5678abcdef01 -R acme/widgets --active false
```

Use the UUID from `list`. Choose `--active true` or `--active false` when creating a hook. New hooks have no signing key. Keep secrets out of command arguments. Text and JSON output omit callback URLs and signing keys.

Updates preserve omitted settings and the signing key. To replace the event list, repeat `--event` for every event you want. To delete a hook, repeat the target and UUID with `--confirm WORKSPACE/REPO/UUID` or `--confirm WORKSPACE/UUID`. Deletion runs without another prompt.

#### Inspect commit history and compare revisions

`bb commit list` includes all branches and tags. Use `--revision` to start at a specific hash, branch or tag. Enter names such as `feature/widgets` without URL encoding. Both `list` and `diffstat` show one page by default. Use `--limit N` for at most N items or `--all` for every page.

```bash
bb commit list --revision feature/widgets --limit 10
bb commit get 110daa97 --output json
bb commit diffstat 3a8b42..9ff173 --all
bb commit diff 3a8b42..9ff173 --topic false > changes.diff
bb commit patch 3a8b42..9ff173 > changes.patch
```

Bitbucket Cloud takes `SOURCE..DESTINATION`, the reverse of `git diff` order. Here `3a8b42` contains the changes. For `diff` and `diffstat`, `--topic true` compares the source with the merge base. `--topic false` compares it directly with the destination. A single revision compares against its first parent. `patch` returns the source commits as a patch series for a pair. Redirect `diff` and `patch` to save the original bytes.

#### Review a commit

Use `--commit` with a hexadecimal hash to review a commit without opening a PR. The first page starts with the oldest comments. Use `--all` to find the ID of a comment you want to read, edit or reply to.

```bash
bb commit comment list --commit 110daa97 --all
bb commit comment get --commit 110daa97 --comment-id 7
bb commit comment create --commit 110daa97 --parent 7 --content "Added a test"
bb commit comment update --commit 110daa97 --comment-id 8 --input ./review.md
bb commit approve --commit 110daa97
```

For a new thread, omit `--parent`. Use `--input -` to read plain UTF-8 text from stdin, including trailing newlines. Both creation and updates can succeed with HTTP 201 and an empty body. In that case, `--output json` includes `ok: true` and a nullable `location`. Check the commit before retrying a write.

`bb commit comment delete` deletes the selected `--comment-id` without prompting. `bb commit unapprove` withdraws your approval of the commit. PR approvals are separate. For comment and approval writes, prefer the 40-character hash. The CLI looks up a shorter hash first and stops if a branch name matches instead.

#### Add findings to a Code Insights report

Select an existing report with `--commit` and `--id`. Give each finding an `--annotation-id`. This example marks line 42 of `src/lib.rs`.

```bash
printf '%s\n' '{"annotation_type":"BUG","summary":"Check the return value","path":"src/lib.rs","line":42}' | bb commit report annotation put --commit 110daa97 --id lint --annotation-id lint-42 --input -
bb commit report annotation list --commit 110daa97 --id lint --all
bb commit report annotation get --commit 110daa97 --id lint --annotation-id lint-42 --output json
bb commit report annotation bulk --commit 110daa97 --id lint --input ./findings.json
```

For `bulk`, put 1–100 objects in a JSON array. Each object needs a distinct `external_id`, an `annotation_type` and a `summary`. Omit `line` for a file-level finding. Omit both `path` and `line` for a report-wide finding. `annotation delete` removes only the selected finding.

#### Find pipelines for a commit

Pass the full 40-character hexadecimal hash to `bb pipeline list --commit`. The CLI requests 100 pipelines on the first page and compares hashes locally, ignoring case. A stored short hash matches as a prefix, because Bitbucket kept only 12 characters for some older pipelines. The CLI returns up to 10 matches by default. A commit with fewer than 10 pipelines makes the default search read every page. Use `--limit 1` for the latest pipeline only, `--limit N` for up to N matches or `--all` for all matches.

```bash
bb pipeline list --commit "$(git rev-parse HEAD)" --limit 5 --output json --json-fields build_number,state
```

If you use `--fields` with `--commit`, include `next` and one of `values`, `values.target`, `values.target.commit` or `values.target.commit.hash`. Selectors with `-`, `+` or `*` are not supported. The CLI adds the hash if a nested selector such as `values.build_number` leaves it out of a selected parent. Use `--json-fields` to select the JSON fields after filtering.

#### Inspect or resume a pipeline step

Find the step UUID with `steps`. Use `test-cases --all` to find the UUID of a failed test case.

```bash
bb pipeline steps 123
bb pipeline step get 123 --step "{step-uuid}"
bb pipeline step test-report 123 --step "{step-uuid}"
bb pipeline step test-cases 123 --step "{step-uuid}" --all
bb pipeline step test-case-reasons 123 --step "{step-uuid}" --test-case "{case-uuid}"
```

Read the first 4096 bytes of the step log or the last 4096 bytes of a service log. Omit `--range` for the whole log.

```bash
bb pipeline log 123 --step "{step-uuid}" --range 0-4095
bb pipeline log 123 --step "{step-uuid}" --log-uuid "{service-uuid}" --range=-4096
```

For a `PENDING` step at stage `PAUSED` or `HALTED`, use `bb pipeline step start 123 --step "{step-uuid}"`. HTTP 202 means Bitbucket accepted the request. Check progress with `step get`.

#### Manage pipeline runners

Choose the target explicitly. Use `-R acme/widgets` or `--workspace acme --repo widgets` for the repository. Use `--workspace acme` alone for runners shared across the workspace. Runner commands never infer the target from Git.

```bash
bb pipeline runner list --workspace acme --all --output json
bb pipeline runner list -R acme/widgets --all
bb pipeline runner get b0aa2ab8-41ee-44c9-b211-6449464f9e31 -R acme/widgets
bb pipeline runner create -R acme/widgets --name Builder --label self.hosted --label linux --credentials-file builder.json
bb pipeline runner update b0aa2ab8-41ee-44c9-b211-6449464f9e31 -R acme/widgets --name Builder2
```

`runner create --name NAME` creates a runner. Bitbucket returns its credentials only once. Pass `--credentials-file PATH` to save the runner UUID and OAuth client in a new JSON file that only you can read. On Windows, the file inherits the access rules of its directory. Without the flag, the CLI discards the credentials and the runner can never be installed. A runner also needs the UUID of its workspace, and a repository runner needs the UUID of its repository. `bb api repositories/acme/widgets --fields uuid,workspace.uuid` shows both.

Repeat `--label` for each label. You can add up to 10 custom labels using lowercase letters, digits and dots. A runner has one platform label. On update, supplying labels replaces the custom set and keeps the system labels. A new platform label replaces the current one. Omit `--label` to keep all labels.

To delete a runner, use its UUID from `list`. Repeat the exact target and UUID in `--confirm WORKSPACE/REPO/UUID` or `--confirm WORKSPACE/UUID`. Deletion runs without another prompt.

#### Run a pipeline

Choose a branch or tag. Add `--commit` to pin the run to a revision. A commit without a branch or tag needs a custom pipeline name. For a PR, supply both branches and their commit hashes.

```bash
bb pipeline run --tag v1.0
bb pipeline run --branch main --commit ce5b743
bb pipeline run --commit a3c4e02 --custom build
bb pipeline run --pr 3 --source topic --commit 1a372fc --destination main --destination-commit 9f848b7
bb pipeline run --branch main --custom build --variables variables.json
```

Use a JSON array such as `[{"key":"REGION","value":"west"}]` for custom pipeline variables. Use `--variables -` to read from stdin. Set `"secured":true` for secrets. With variables, the CLI limits output to the pipeline UUID, build number and state.

To try a pipeline definition without committing it, use `--yaml` with an existing branch you can write to. Bitbucket uses the supplied YAML for this run only. Pass `-` to read from stdin.

```bash
bb pipeline run --branch main --yaml build.yml
cat build.yml | bb pipeline run --branch main --custom test --yaml -
```

With `--yaml`, omit `--tag`, `--commit`, `--pr` and `--variables`. Output is limited to the pipeline UUID, build number and state. Bitbucket checks the structure of the YAML after it accepts the run. Use `bb pipeline get` to check the result.

#### Inspect deployments and manage environments

Use `bb deployment get UUID` for one deployment. Environment commands use the UUID from `bb deployment environment list`. Both lists return the first page by default. Add `--all` for the full list.

```bash
bb deployment list -R acme/widgets --all --output json
bb deployment environment list -R acme/widgets
bb deployment environment get e5244b8e-4f92-4cf4-a184-ff2a8189a021 -R acme/widgets
bb deployment environment create --name Preview --type TEST -R acme/widgets
bb deployment environment update e5244b8e-4f92-4cf4-a184-ff2a8189a021 --input change.json -R acme/widgets
```

Use `TEST`, `STAGING` or `PRODUCTION` for `--type`. For an update, supply the complete JSON change document in a file or use `--input -` for stdin. HTTP 202 means Bitbucket accepted the request. Check the result with `bb deployment environment get`.

To delete an environment, specify the repository and repeat the exact target with `--confirm WORKSPACE/REPO/UUID`. The CLI reads the environment first and exits 1 if it does not exist. It then sends DELETE without another prompt.

[CHANGE-3517](https://developer.atlassian.com/cloud/bitbucket/changelog/#CHANGE-3517) announces intermittent HTTP 410 responses for writes without admin scope on January 17–28, 2027 UTC. Bitbucket rejects those writes continuously from January 29. Check the token scope before trying again.

#### Search workspace code

`bb search code` searches the repositories you can read in a workspace. Omit `--workspace` inside a Bitbucket clone to use the workspace from its Git origin. The search can return files from other repositories in that workspace.

```bash
bb search code "http client" --workspace acme --limit 10
bb search code logr --workspace acme --filters '{"attribute":"language","eq":"go"}' --all --output json
```

The default is the first page (up to 50 files). Use `--limit N` for at most N files across pages or `--all` for every page. See `bb search code --help` for supported filters.

#### Commit files or publish downloads

Use `bb api` with `--method POST` and one `--file` per local file. Both operations require `write:repository:bitbucket`.

```bash
bb api repositories/acme/widgets/src --method POST --file docs/guide.md=guide.md --branch docs --message "Update guide"
bb api repositories/acme/widgets/downloads --method POST --file app.zip --file checksums.txt
```

- `/src` commits all `REMOTE=LOCAL` pairs together. Each remote path starts at the repository root. Write it without a leading slash. Omitting `--branch` targets the main branch. A branch name that does not exist creates a new branch from the main branch. Uploads create regular files and can replace existing files, including symlinks and executables.
- `/downloads` publishes each file under its local name in the repository’s Downloads section. A matching name replaces the existing download. Pipeline artifacts belong to a pipeline step and are managed separately.

Use regular files on disk. Omit `--input` and `--paginate` for uploads. An empty HTTP 201 response prints nothing on stdout. A `/src` upload reports the new commit on stderr. An upload of unchanged content creates an empty commit. Check the exit code. If a write fails, check the repository before retrying.

#### Workspace snippets

`list` shows the first page by default. Add `--all` to fetch every page. Use `get` (alias `view`) to find file names, then `file` to save the original bytes, even for JSON and binary files.

```bash
bb snippet list --workspace acme --role owner
bb snippet get B4 --workspace acme --output json --json-fields id,files
bb snippet file B4 src/data.json --workspace acme > data.json
```

New snippets are private by default. Use `--public` only if anyone should be able to read the files. Repeat `--file` to upload multiple files. Each keeps its local basename. `update` (alias `edit`) keeps the current visibility unless you pass `--public` or `--private`.

```bash
bb snippet create --workspace acme --title "Notes" --file notes.txt --file out.log
bb snippet update B4 --workspace acme --file notes.txt --remove-file out.log
```

For nested directories, create a snippet first, then use the Git URL in `bb snippet get B4 --workspace acme --output json --json-fields links` under `links.clone`. Clone the snippet, commit your files and push with Git.

Check the workspace and ID before running `bb snippet delete B4 --workspace acme`. It deletes the entire snippet without prompting. To remove just one file, use `bb snippet update B4 --workspace acme --remove-file out.log`.

### 4. Enable shell completion

Generate a completion script for your shell (`bash`, `zsh`, `fish`, or `powershell`):

```bash
bb completion zsh
```

## Command Overview

| Group | Subcommands |
|-------|-------------|
| `bb auth` | `login`, `status`, `list`, `switch`, `logout` |
| `bb repo` | `list`, `get` (`view`), `create`, `update` (`edit`), `delete` |
| `bb repo fork` | `list`, `create` |
| `bb project` | `list`, `get` (`view`), `create`, `update` (`edit`), `delete` |
| `bb repo permission`, `bb project permission` | `list`, `get`, `set`, `remove` |
| `bb ssh-key` | `list`, `get` (`view`), `add`, `update` (`edit`), `delete` |
| `bb repo deploy-key`, `bb project deploy-key` | `list`, `get` (`view`), `add`, `delete` |
| `bb webhook` | `list`, `get` (`view`), `create`, `update` (`edit`), `delete` |
| `bb branch`, `bb tag` | `list`, `get` (`view`), `create`, `delete` |
| `bb search` | `code` |
| `bb snippet` | `list`, `get` (`view`), `file`, `create`, `update` (`edit`), `delete` |
| `bb pr` | `list`, `get`, `create`, `update`, `merge`, `merge-status`, `approve`, `unapprove`, `request-changes`, `remove-request-changes`, `decline`, `comment`, `comment-update`, `comment-delete`, `comment-resolve`, `comment-reopen`, `comments`, `diff`, `diffstat`, `statuses` (`checks`), `mergeability`, `activity` |
| `bb pr task` | `list`, `get` (`view`), `create`, `update` (`edit`), `delete` |
| `bb pr merge-queue` | `list`, `get`, `entry list`, `entry get`, `entry remove` |
| `bb pipeline` | `list`, `get`, `steps`, `log`, `run`, `stop` (`cancel`) |
| `bb pipeline step` | `get` (`view`), `test-report`, `test-cases`, `test-case-reasons`, `start` |
| `bb pipeline runner` | `list`, `get` (`view`), `create`, `update` (`edit`), `delete` |
| `bb deployment` | `list`, `get` (`view`), `environment` |
| `bb deployment environment` | `list`, `get` (`view`), `create`, `update` (`edit`), `delete` |
| `bb commit` | `list`, `get` (`view`), `diff`, `diffstat`, `patch`, `approve`, `unapprove`, `report list\|get\|put\|delete`, `status list\|get\|create\|update` |
| `bb commit comment` | `list`, `get` (`view`), `create`, `update` (`edit`), `delete` |
| `bb commit report annotation` | `list`, `get`, `put`, `bulk`, `delete` |
| `bb api` | Direct Bitbucket Cloud API requests |
| `bb completion` | `bash`, `zsh`, `fish`, `powershell` |
| `bb version` | Build metadata |
| `bb skill` | Agent skill (Markdown) for coding agents, matching this `bb` version |

> [!NOTE]
> - `bb pr list` shows open PRs by default. Repeat `--state` to include multiple states, as in `bb pr list --state MERGED --state SUPERSEDED`. Add `--all` for every page. `--q` alone also searches closed PRs. Add `--state OPEN` for open PRs only.
> - For a PR from a fork, use `-R` for the destination repository and `--source-repo` for the fork. `--source-repo` requires an explicit destination. Add `--draft` for a draft. Repeat `--reviewer <UUID>` for each reviewer. Without `--reviewer`, the CLI sends no reviewers. Do not rely on Bitbucket to add the default reviewers. List them with `bb api repositories/<workspace>/<repo>/effective-default-reviewers --paginate`. Leave out the PR author, because Bitbucket rejects that reviewer.
> - If an open PR already has the same source repository, source branch and destination branch, `bb pr create` exits 1 and shows the PR ID and URL. Use `bb pr update <id>` to change its title, description or branches.
> - Run `bb pr merge --help` for the available `--strategy` values. Omit the flag to use Bitbucket's default.
> - Under `bb pr`, pass an existing PR ID positionally or with `--id` (`bb pr comments 123` and `bb pr comments --id 123` are equivalent). Use `--pr` for `bb pipeline run`.
> - Under `bb pr`, use `--id` for the pull request, `--task-id` for a task and `--comment-id` for a comment.
> - Add `--path` to `bb pr comment` for a file-level comment. Add `--from` for an old line or `--to` for a new line. For replies, use `--parent` without a location.
> - Pipeline commands targeting a run (`get`, `steps`, `step` subcommands, `log`, `stop`) accept a positional build number or `{uuid}`, or `--build`/`--uuid`.
> - Combine `--output json` with `--json-fields` when scripts or agents only need a subset of fields.

## Automation

Check the exit code before parsing stdout. Use `--output json` where supported. `bb api` uses the response content type and takes no `--output` flag.

| Exit | Meaning | What to check |
|---|---|---|
| 0 | Success or acceptance | For `pr merge`, HTTP 200 must confirm the requested PR with `state: "MERGED"`. HTTP 202 prints `Merge pending` or JSON with `state: "PENDING"`, the requested `id` and a nullable `status_url`. Check the link or run `bb pr get` before continuing. Do not resubmit. |
| 1 | Runtime failure | Read stderr in text mode. JSON mode and `bb api` return `error.code` and `error.message` on stdout. HTTP errors include the status and may include an error code and a short, filtered message. The error says when the CLI hides a server message. If a write may have completed, check the result before retrying. On 429, wait for the indicated delay and check write status before retrying. |
| 2 | Argument error | Read the text on stderr, even if you requested JSON. For example, `auth switch` requires `--profile <name>`. |

`bb pr checks` lists commit statuses. Use `bb pr mergeability` to inspect merge checks. Exit 0 means the query succeeded. A failed check blocks the merge only when `blocking` is `true`. An empty list or an unknown result cannot confirm that the PR can merge.

After a pending merge, pass the last path segment of `status_url` to `bb pr merge-status <id> --task-id <task_id>`. Each call checks once. Bitbucket can return `PENDING` even for an unknown or expired task. Look for `task_status: "SUCCESS"` and the merged PR in `merge_result`. Exit 1 can mean a failed merge or a failed lookup. Check the PR before merging again.

Merge queues need a Standard or Premium plan, Pipelines and a matching `merge-queues` definition in `bitbucket-pipelines.yml`. Use `bb pr merge-queue list` to find the queue UUID. Run `bb pr merge-queue entry list --queue-uuid <UUID> --all` to see queued PRs. `entry remove <id> --queue-uuid <UUID>` requests removal. HTTP 202 means removal is pending.

`repo delete`, `repo permission remove`, `project permission remove`, `ssh-key delete`, `repo deploy-key delete`, `project deploy-key delete`, `webhook delete`, `branch delete`, `tag delete`, `pr unapprove`, `pr remove-request-changes`, `pr comment-reopen`, `pr comment-delete`, `pr task delete`, `commit comment delete`, `commit unapprove`, `commit report delete`, `commit report annotation delete` and `snippet delete` confirm success only on HTTP 204. JSON then includes `ok: true`.

For GET requests with `--all`, `--limit` or `api --paginate`, omit `--fields` or include `next` without exclusions. Each GET page requires a `values` array. `bb search code` follows POST cursors automatically with `--limit` or `--all`. `bb api --paginate` accepts only GET without input. Absolute URLs, next links and redirects must stay on the configured API origin. Only `bb pipeline log` can follow a redirect to external log storage, and it sends no credentials there.

`bb pr list --all` and `bb pr activity <id> --all` request 50 items on the first page. `bb pr list --limit 51` can fetch the 51st PR from the next page. For PR lists and PR activity, `bb api --paginate` uses `pagelen=50` unless you specify a page size in the URL.

```bash
bb pr list -R acme/widgets --all --fields values.id,next --output json
bb api repositories/acme/widgets/pullrequests --paginate --fields values.id,next
bb pr get 42 -R acme/widgets --output json
bb pr mergeability 42 -R acme/widgets --output json
bb pr merge-status 42 --task-id job-123 -R acme/widgets --output json
bb pr merge-queue list --target-branch main --all -R acme/widgets --output json
```

## Configuration and Auth

`bb` resolves its configuration file in the following order:

1. `BB_CONFIG_PATH`
2. `$XDG_CONFIG_HOME/bb/config.json`
3. `~/.config/bb/config.json`

Only the third path requires a home directory.

[Personal API tokens](https://support.atlassian.com/bitbucket-cloud/docs/using-api-tokens/#Using-Bearer-authentication) support both authentication modes. The username you supply at login determines which mode the profile uses.

| Token | Authentication | Login settings |
|-------|----------------|----------------|
| Personal API token | Basic | Set `--username` or `BITBUCKET_USERNAME` to your Atlassian account email. |
| Personal API token or repository, project or workspace access token | Bearer | Omit `--username` and unset `BITBUCKET_USERNAME`. |

> [!CAUTION]
> New profiles store tokens in plain text in the config file by default. Restrict access to your user. For unattended CI, use a job-specific `BB_CONFIG_PATH` and supply `BITBUCKET_TOKEN` to `bb auth login`.

On macOS, use `--keychain` to store a token in Keychain. To migrate an existing profile, sign in again with its name and supply the token on stdin. Use the same login settings from the table above to keep the authentication mode.

```bash
printf '%s\n' "$BITBUCKET_TOKEN" | bb auth login --profile work --username "<email>" --keychain --with-token
bb auth status --profile work
```

Check for `Token storage: macOS Keychain`. A successful login replaces that profile's file token with a Keychain reference. Other profiles and old backups stay unchanged. There is no automatic migration.

Later logins keep using Keychain for that profile. If Keychain is unavailable, the command fails without saving the token to a file. To return to file storage or change the API base URL, first run `bb auth logout --profile work` to remove the profile and its Keychain entry. Then sign in again with the desired settings.

For details on creating tokens and configuring permissions, see the Atlassian documentation:

- [Create an API token](https://support.atlassian.com/bitbucket-cloud/docs/create-an-api-token/)
- [API token permissions](https://support.atlassian.com/bitbucket-cloud/docs/api-token-permissions/)

## Scope Guide

For read-only usage, start with this baseline set of scopes:

- `read:repository:bitbucket`
- `read:pullrequest:bitbucket`
- `read:pipeline:bitbucket`
- `read:user:bitbucket`
- `read:workspace:bitbucket`

Add `read:snippet:bitbucket` to list snippets, view metadata or download files. To create or update snippets, also grant `write:snippet:bitbucket`. Write access does not include read access.

Grant `delete:snippet:bitbucket` only if you need to delete entire snippets.

Grant write scopes only when the endpoint requires them. Atlassian lists `read:pullrequest:bitbucket` for both creating and updating PR comments with an API token.

<details>
<summary>Command scope matrix</summary>

| Command | Required scopes |
|---------|-----------------|
| `bb auth status --verify` | `read:user:bitbucket` for API tokens or `account` for OAuth |
| `bb repo list/get`, `bb repo fork list` | `read:repository:bitbucket` |
| `bb repo create` | `admin:repository:bitbucket` |
| `bb repo update` | `read:repository:bitbucket`, `admin:repository:bitbucket` |
| `bb repo delete` | `read:repository:bitbucket`, `delete:repository:bitbucket` |
| `bb repo fork create` | `read:repository:bitbucket`, `write:repository:bitbucket` |
| `bb project list/get` | `read:project:bitbucket` |
| `bb project create/delete` | `admin:project:bitbucket` |
| `bb project update` | `read:project:bitbucket`, `admin:project:bitbucket` |
| `bb repo permission list/get` | `read:repository:bitbucket` |
| `bb repo permission set` | `admin:repository:bitbucket`, `write:permission:bitbucket`, plus `read:repository:bitbucket` for account IDs without a colon |
| `bb repo permission remove` | `admin:repository:bitbucket`, `delete:permission:bitbucket`, plus `read:repository:bitbucket` for account IDs without a colon |
| `bb project permission list/get` | `read:project:bitbucket` |
| `bb project permission set` | `admin:project:bitbucket`, `write:permission:bitbucket`, plus `read:project:bitbucket` for account IDs without a colon |
| `bb project permission remove` | `admin:project:bitbucket`, `delete:permission:bitbucket`, plus `read:project:bitbucket` for account IDs without a colon |
| `bb ssh-key list/get` | `read:ssh-key:bitbucket` |
| `bb ssh-key add/update` | `read:ssh-key:bitbucket`, `write:ssh-key:bitbucket` |
| `bb ssh-key delete` | `delete:ssh-key:bitbucket` |
| `bb repo deploy-key list/get` | `admin:repository:bitbucket` |
| `bb repo deploy-key add` | `admin:repository:bitbucket`, `write:ssh-key:bitbucket` |
| `bb repo deploy-key delete` | `admin:repository:bitbucket`, `delete:ssh-key:bitbucket` |
| `bb project deploy-key list/get` | `admin:project:bitbucket` |
| `bb project deploy-key add` | `admin:project:bitbucket`, `write:ssh-key:bitbucket` |
| `bb project deploy-key delete` | `admin:project:bitbucket`, `delete:ssh-key:bitbucket` |
| `bb webhook list/get` | `read:webhook:bitbucket` |
| `bb webhook create/update` | `read:webhook:bitbucket`, `write:webhook:bitbucket`, plus the read scopes of the subscribed events |
| `bb webhook delete` | `delete:webhook:bitbucket` |
| `bb branch list/get`, `bb tag list/get` | `read:repository:bitbucket` |
| `bb branch create`, `bb tag create` | `read:repository:bitbucket`, `write:repository:bitbucket` |
| `bb branch delete`, `bb tag delete` | `write:repository:bitbucket` |
| `bb search code` | `read:workspace:bitbucket`, `read:repository:bitbucket` |
| `bb snippet list/get/file` | `read:snippet` |
| `bb snippet create/update` | `read:snippet`, `write:snippet` |
| `bb snippet delete` | `delete:snippet` |
| `bb pr list/get/comments/diff/diffstat/statuses/activity` | `read:repository`, `read:pullrequest` |
| [`bb pr mergeability`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-mergeability-checks-get) | `read:pullrequest:bitbucket` |
| `bb pr merge-status`, `bb pr merge-queue entry list/get` | `read:pullrequest:bitbucket` |
| [`bb pr merge-queue list/get`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-merge-queues/) | `read:repository:bitbucket` |
| `bb pr merge-queue entry remove` | `write:pullrequest:bitbucket` |
| `bb pr create/update/merge/approve/unapprove/request-changes/remove-request-changes/decline` | `read:repository`, `read:pullrequest`, `write:pullrequest` |
| [`bb pr comment`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-comments-post) | `read:pullrequest:bitbucket` |
| [`bb pr comment-update`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-comments-comment-id-put) | `read:pullrequest:bitbucket` |
| [`bb pr comment-delete`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-comments-comment-id-delete) | `read:pullrequest:bitbucket` |
| [`bb pr task list/get/create/update/delete`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-tasks-get) | `read:pullrequest:bitbucket` |
| `bb pr comment-resolve/comment-reopen` | `read:repository`, `read:pullrequest` |
| `bb pipeline list/get/steps/log` | `read:repository`, `read:pipeline` |
| `bb pipeline step get/test-report/test-cases/test-case-reasons` | `read:pipeline:bitbucket` |
| `bb pipeline step start` | `write:pipeline:bitbucket` plus `read:pipeline:bitbucket` for a build number |
| `bb pipeline run/stop` | `read:repository`, `read:pipeline`, `write:pipeline` |
| `bb pipeline runner list/get` | `read:runner:bitbucket` |
| `bb pipeline runner create/update` | `read:runner:bitbucket`, `write:runner:bitbucket` |
| `bb pipeline runner delete` | `write:runner:bitbucket` |
| `bb deployment list/get`, `bb deployment environment list/get` | `read:pipeline:bitbucket` for API tokens or `pipeline` for access tokens |
| `bb deployment environment create/update/delete` | `admin:pipeline:bitbucket` for API tokens or `repository:admin` for access tokens. `delete` also needs the read scope above |
| [`bb commit list/get/diff/diffstat/patch`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-commits/) | `read:repository:bitbucket` |
| `bb commit report list/get/put/delete` | `read:repository` |
| [`bb commit report annotation list/get/put/bulk/delete`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-reports/) | `read:repository:bitbucket` |
| `bb commit status list/get/create/update` | `read:repository` |
| [`bb commit comment list/get/create/update/delete`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-commits/) | `read:repository:bitbucket` |
| `bb commit approve` | `read:repository:bitbucket`, `write:repository:bitbucket` |
| `bb commit unapprove` | `write:repository:bitbucket` plus `read:repository:bitbucket` for a short hash |
| `bb api` | Varies by endpoint |
| `bb completion`, `bb version`, `bb skill` | None |

</details>

## Developer Docs

- [Technical specification](docs/spec.md)
- [Command contracts](docs/command-contracts.md)
