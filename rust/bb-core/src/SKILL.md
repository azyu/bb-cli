---
name: bitbucket-cli
description: "Use the local bb CLI for Bitbucket Cloud repositories, projects, SSH keys, deploy keys, webhooks, branches, tags, code search, snippets, pull requests, pipelines, deployments, deployment environments, commits and raw REST endpoints."
metadata:
  openclaw:
    category: "developer-tools"
    requires:
      bins: ["bb"]
    cliHelp: "bb --help"
---

# bb CLI

```bash
bb <command> <subcommand> [flags]
bb api [flags] <endpoint>
bb completion <shell>
bb skill
bb version
```

## Agent Usage Rules

- Prefer `--output json` for automation.
- Use `--json-fields` only on commands that explicitly support it.
- For a single repository, pass either `-R <workspace>/<repo>` or both `--workspace` and `--repo`. This applies to `repo`, `branch`, `tag`, `pr`, `pipeline`, `deployment` and `commit`. Use `--workspace` alone for `repo list`, `project` and `snippet`.
- Before any write operation, inspect the exact subcommand help in the current session and use only documented flags.
- Existing-PR commands accept positional `ID` or `--id`; passing both is an error.
- For `bb pr comments`, `ID`/`--id` always mean the pull request ID. Use `--comment-id` to target a single comment; never pass a comment ID via `--id`.
- `bb pr comment` only creates a new comment. To edit an existing one use `bb pr comment-update <PR_ID> --comment-id <id> --content ...`.
- PR comment creation, updates, deletion and all PR task operations require the API token scope `read:pullrequest:bitbucket`.
- Resolve a comment thread with `bb pr comment-resolve <PR_ID> --comment-id <id>` and reopen it with `bb pr comment-reopen`. Only top-level comments can be resolved (a reply ID returns 403), and resolving an already-resolved thread returns 409.
- For write operations, do not guess IDs, branch names, or target repos. Resolve them first.
- `bb pr create` uses `--destination`; `--body` is an accepted alias for `--description`, but `--base` and `--dest` are not accepted.
- Use `bb api` when the wrapped command surface does not cover the operation you need.
- Use `bb api --input <file>` or `--input -` for JSON. Use `--file` for multipart uploads to repository source or Downloads. Responses follow the server's content type. JSON prints as pretty-printed JSON. Other responses preserve the original bytes. Redirect large or binary output to a file. Pagination requires JSON pages. Prefer `bb pipeline log` and `bb pr diff` when you need their selector flags.
- `bb api` has no `--output` flag. Passing one is a clap argument error on stderr; if you redirect stderr away you will see an empty result and misread it as empty data. Do not suppress stderr when probing flags.
- Use `bb api --paginate` only with GET and no input. Keep absolute endpoints on the configured API origin.
- For PR lists and PR activity, let `bb api --paginate` select `pagelen=50`. An explicit `pagelen` passes through unchanged. Values above 50 can cause HTTP 400 on these routes. Use `bb pr list --limit N` for a total across pages.
- For GET requests with `--all`, `--limit` or `--paginate`, omit `--fields` or include `next` without exclusions, e.g. `--fields values.id,next`.
- On HTTP 429, wait for the indicated delay if present. Check whether a write took effect before retrying.
- If an error says that a write may have completed, check the result before retrying. The CLI adds this after HTTP 504 or a lost response.
- An error can include the Bitbucket error code in parentheses, for example `(BRANCH_ALREADY_EXISTS)`. It also says when the CLI hid the server message.
- `bb pipeline get`, `steps`, `step` subcommands, `log` and `stop` (alias `cancel`) take one pipeline selector. Pass a build number or `{pipeline-uuid}` positionally, or use `--build <number>` or `--uuid <UUID>`. Braces are optional for UUID flags.
- `bb pipeline list` defaults to the first API page, newest first (`sort=-created_on`). Override the order with `--sort`. Use `--limit N` for up to N matches or `--all` for every page.
- `bb pipeline list --commit <SHA>` requires 40 hexadecimal characters. The CLI requests 100 pipelines on the first page and compares hashes locally, ignoring case. A stored short hash of at least 7 characters matches as a prefix. A commit with fewer than 10 pipelines makes the default search read every page. Use `--limit 1` for the latest pipeline only.
- With `--commit`, omit `--fields` or include `next` and one of `values`, `values.target`, `values.target.commit` or `values.target.commit.hash`. Selectors with `-`, `+` or `*` fail. The CLI adds the hash if a nested selector such as `values.build_number` leaves it out of a selected parent. To return only build numbers, use `--output json --json-fields build_number`.
- Combine `--status`, `--trigger-type`, `--commit` and `--selector-pattern` with either `--branch` or `--ref-name`. Quote selector patterns to preserve spaces and wildcards. The pipelines endpoint ignores `q`.
- Raw `bb api repositories/<workspace>/<repo>/pipelines` calls do not inherit that default. Pass `--sort=-created_on` there when inspecting recent pipelines, and `--paginate` when the full history is required.
- `bb pipeline run` takes `--branch` or `--tag` with an optional `--commit <hex>`. Bitbucket picks the pipeline unless you add `--custom <name>`. Without a ref, use `--commit <hex> --custom <name>`. Quote selector patterns to preserve spaces and wildcards.
- For PR runs use `--pr <id>` with `--source`, `--commit` (source hash), `--destination` and `--destination-commit`. The PR pattern defaults to `**`. Override it with `--selector-pattern`. Omit `--branch`, `--tag` and `--custom`.
- Only `--custom` accepts `--variables <file>` or `--variables -` (stdin). Supply a JSON array with unique string keys, string values and an optional boolean `secured`. Set `secured` to `true` for secrets. Keep values out of command arguments. With variables, output includes only the pipeline UUID, build number and state name when available. Check pipeline status before retrying an unconfirmed run.
- For an on-demand run on an existing branch, use `--branch NAME --yaml FILE` or `--yaml -` for stdin. The YAML applies only to this run. Use `--custom` to select a definition from that YAML. Omit `--tag`, `--commit`, PR flags and `--variables`. Both output modes show only the UUID, build number and state name when available. Exit 0 with state `PARSING` means accepted, not valid. A wrong structure or an unknown `--custom` name fails the run later. Check it with `bb pipeline get`.
- Use `bb pr comment --path <file>` for a file comment. Add `--from <line>` for the old side or `--to <line>` for the new side. Line numbers start at 1. Replies use `--parent <comment-id>` without any location flags.
- `bb pr comment-delete <PR_ID> --comment-id <id>` deletes a comment. `bb pr task delete <PR_ID> --task-id <id>` deletes a task. Neither command prompts. Verify both IDs before deletion.
- `pr comment`, `pr comment-delete` and task writes reject redirects. Check the PR before retrying an unconfirmed write.
- `bb pr comments <PR_ID>` without `--all` returns only the first API page (typically 10 comments), which on a long PR silently drops the newest review round. A full first page is the tell: pass `--all`, or use `bb pr activity <PR_ID>`, which lists the newest events first.
- `bb pr statuses <PR_ID>` returning no rows means no pipeline or build has registered a status yet, not that checks passed. States are `INPROGRESS`, `SUCCESSFUL`, `FAILED`, `STOPPED`.
- `bb commit report` and `bb commit status` require `--commit <sha>` (hex only; local `HEAD` is never assumed). Path-segment identifiers (`--id` on reports, `--key` on status `get`/`update`) accept only ASCII letters, digits, `-` `_` `.` `~` `{` `}`; for any other value use `bb api`.
- `bb commit status create` and `update` (alias `edit`) accept either structured flags (`create`: `--key`, `--state`, `--url`, optional `--name`/`--description`/`--refname`; `update`: `--key` plus at least one update field) or a JSON object via `--input <file|->` (mutually exclusive with field flags; `--key` is still required on `update` as the URL path key). `--state` accepts `INPROGRESS`, `SUCCESSFUL`, `FAILED`, or `STOPPED`.
- There is no `bb issue` or `bb wiki`: Bitbucket Cloud removed native Issues and Wikis on 2026-08-20, and `bb api .../issues` returns `410 Gone`.
- Check the exit code first. Exit 0 includes accepted merges. Exit 1 means a runtime failure. Read text errors on stderr or `error.code` and `error.message` on stdout for JSON mode and `bb api`. Exit 2 means an argument error on stderr, even with JSON selected.
- Only HTTP 204 confirms `repo delete`, `project delete`, `repo permission remove`, `project permission remove`, `ssh-key delete`, `repo deploy-key delete`, `project deploy-key delete`, `webhook delete`, `branch delete`, `tag delete`, `pr unapprove`, `pr remove-request-changes`, `pr comment-reopen`, `pr comment-delete`, `pr task delete`, `commit comment delete`, `commit unapprove`, `commit report delete`, `commit report annotation delete` or `snippet delete`. JSON success includes `ok: true`.

## Command Groups

### auth

- `login` - Save a profile and set it active. New profiles default to plaintext config storage. On macOS, use `--keychain --with-token` to opt in or migrate the named profile. Keychain remains selected until logout. Never retry a failed Keychain login without the flag to bypass the failure.
- Personal API tokens support Basic with the Atlassian account email or Bearer with the token alone. For Bearer, omit `--username` and unset `BITBUCKET_USERNAME` before login. Use Bearer for repository, project and workspace access tokens.
- `status` checks the selected profile offline. `Token: configured` only indicates local availability. Use `bb auth status --verify` to send one `GET /user` to that profile's API. Success confirms current-user access only. This command uses text output. Check the exit code and stderr.
- HTTP 401 means authentication was rejected. A valid repository, project or workspace access token also fails here, because `GET /user` does not support it. Test such a token on its own resource. For HTTP 403, check the token type and scope (`read:user:bitbucket` for API tokens, `account` for OAuth). Do not infer expiry from a denied user lookup.
- `list` - List saved profiles and mark the active one. Unsafe names, usernames and base URLs appear as `[redacted]`. Never pass `[redacted]` to `--profile`.
- `switch --profile <name>` - Set the active profile without re-entering credentials.
- `logout` - Remove the selected profile and its Keychain entry, if any.

### repo

- `list` takes only a workspace. `get` (alias `view`) reads one repository. `fork list` lists the selected repository’s forks. Both lists return the first page unless you pass `--all`.
- `create` requires an explicit target. New Git repositories and forks default to private. Use `--public` only if anyone should be able to read the repository. Set `--project-key` to choose a project.
- `update` (alias `edit`) checks the target before PUT. Supply only the changes you intend. Use `--name SLUG` to rename, `--description ""` to clear the description and `--private` to restrict access. A rename changes the URL. If PUT returns HTTP 201, Bitbucket created a repository unexpectedly. Inspect the result before taking further action.
- `delete` is irreversible. Get explicit approval first. Supply the full target and repeat it with `--confirm WORKSPACE/REPO`. The CLI never infers a deletion target or prompts for confirmation. It reads the target first and deletes it by UUID, so the token needs `read:repository:bitbucket` and `delete:repository:bitbucket`.
- `fork create --name SLUG` selects the parent with `-R`. Use a distinct slug in the same workspace. Since July 1, 2026, Cloud limits new forks to the parent workspace. Bitbucket detaches cross-workspace forks. Existing PRs remain viewable, but a detached fork cannot open a new PR against its former parent. A new fork can answer HTTP 403 or 404 for about 1 second after HTTP 201. An HTTP 404 in this period does not show that the fork is missing. Wait and read it again before you create another fork.
- HTTP 200 confirms repository creation or update. HTTP 201 confirms fork creation. A safe `Location` of a new fork appears as `location` in JSON. After a rename, use `full_name` for the new slug. HTTP 202 leaves completion unconfirmed. Verify the result before retrying any write.
- `permission list|get|set|remove` requires an explicit `-R WORKSPACE/REPO` or both `--workspace` and `--repo`. Use `read:repository:bitbucket` for reads and `admin:repository:bitbucket` plus the permission scope below for changes.
- `deploy-key list|get|add|delete` requires an explicit repository and `admin:repository:bitbucket`. Confirm deletion with `--confirm repo/WORKSPACE/REPO/ID`.

### project

- `list` returns the first page unless you pass `--all`. Use `get KEY` (alias `view`) for one project. Select a workspace with `--workspace` or the local Bitbucket origin. Use the project key from `list`. Never substitute a repository slug.
- `create --key KEY --name NAME` defaults to private. Only pass `--public` when you intend to make the project public.
- `update KEY` (alias `edit`) checks the key before PUT. Supply only the settings to change. Use `--name`, `--description`, `--public` or `--private`. A PUT 201 means Bitbucket created a project. Inspect the project before retrying.
- `delete KEY` requires `--workspace ID --confirm ID/KEY`. Only empty projects can be deleted. Deletion is irreversible and runs without prompting.
- Reads require `read:project:bitbucket`. Writes require `admin:project:bitbucket`. The update lookup also requires read access.
- `permission list|get|set|remove` requires explicit `--workspace WORKSPACE --key KEY`. Permission changes also require the corresponding permission scope below.
- `deploy-key list|get|add|delete` requires `--workspace WORKSPACE --key KEY` and `admin:project:bitbucket`. Confirm deletion with `--confirm project/WORKSPACE/KEY/ID`.

#### Direct grants on repositories and projects

- Use an administrator's personal API token. Resource access tokens cannot read or change permissions. For HTTP 403, check administrator access and scopes.
- `permission list` requires `--users` or `--groups`. Pass `--all` for every page. Use `permission get` with one `--user` (Atlassian account ID or brace-wrapped UUID) or `--group` (slug). In a workspace with user management at admin.atlassian.com, the slug is the group UUID without braces. A result of `none` means no direct grant. Inherited access can remain.
- Copy the exact `account_id` or brace-wrapped `uuid` from a user record. Never substitute a username, nickname or display name. For an account ID without a colon, `set` and `remove` first check the grant with `read:repository:bitbucket` or `read:project:bitbucket`. If Bitbucket omits the account ID or returns a different ID, stop and obtain the intended user's brace-wrapped UUID.
- Use the same selector for `permission set --permission read|write|admin`. Only projects accept `create-repo`. Add `write:permission:bitbucket` to the resource admin scope.
- Get approval before `permission remove`. Add `delete:permission:bitbucket` to the resource admin scope. Repeat the full target with `--confirm`, e.g. `repo/acme/widgets/group/devs` or `project/acme/APP/user/USER_ID`. Only HTTP 204 confirms removal of the direct grant.

### ssh-key

- Always pass `--user ACCOUNT` with an Atlassian account ID or a brace-wrapped account UUID. Use `list` and `get UUID` (alias `view`) with `read:ssh-key:bitbucket`. The SSH key UUID is separate from the account ID.
- Use `add --input FILE` with an optional `--label`, or `update UUID --label TEXT` (alias `edit`) for a label change. The update keeps the comment of the key. Both need read and write access to SSH keys.
- Get approval before `delete UUID --confirm user/ACCOUNT/UUID`. Repeat both IDs exactly, including any braces.

#### Public key handling for all three owners

- Use `list --all` for all pages. For deploy keys, use the ID from the matching repository or project. JSON output can include the public key.
- Read one OpenSSH public key line from a file or stdin (`--input -`). Never read private keys or modify local SSH configuration.
- Deploy keys have no update command, because Bitbucket cannot change a deploy key. To change the label or comment, save the public key, delete the deploy key and add it again. `add` accepts only Ed25519, ECDSA, RSA (at least 2048 bits) and DSA keys. For any other stored key, add and test a new key before the deletion.
- Add `write:ssh-key:bitbucket` for additions or updates. Deletion requires `delete:ssh-key:bitbucket` and the resource admin scope for deploy keys. Verify the full target and get approval before deleting. No prompt follows. Inspect the key before retrying any unconfirmed change.

### branch

- `list` returns the first page. Use `--all` for all pages. Both branch and tag lists support `--q`, `--sort` and `--fields`.
- `get <NAME>` (alias `view`) reads a remote branch. Use short names such as `feature/one`. Omit `refs/heads/` and pass `/`, `#` and `%` literally. The CLI encodes the name.
- `create <NAME> --target <REVISION>` requires an explicit revision. Prefer a full commit hash. Branch and tag names must not contain `;`, because Bitbucket cannot read or delete such a ref. Check the ref before retrying a failed write.
- `delete <NAME>` deletes one remote branch without prompting. Check the repository and exact name first.

### tag

- `list` and `get <NAME>` (alias `view`) read repository tags. A tag can share a name with a branch. Omit `refs/tags/` and use the same literal name rules as for branches.
- `create <NAME> --target <REVISION>` creates an annotated tag. Supply `--message <TEXT>` or let Bitbucket set the message.
- `delete <NAME>` deletes one remote tag without prompting. Check the repository and exact name first.
- Branch and tag reads need `read:repository:bitbucket`. Creation needs both `read:repository:bitbucket` and `write:repository:bitbucket`. Deletion needs `write:repository:bitbucket`.

### webhook

- Select a repository explicitly with `-R WORKSPACE/REPO` or both `--workspace` and `--repo`. A lone `--workspace` selects the entire workspace. Git inference is disabled. Only workspace owners can install workspace hooks.
- `list` returns the first page unless you pass `--all`. For `get UUID` (alias `view`), use a hyphenated webhook UUID with or without braces. Both output modes omit callback URLs, signing keys and links.
- The CLI displays `[redacted]` for descriptions that expose callback details or credentials, including percent-encoded values. Omit `--description` to keep the original description on update.
- `create` requires `--url`, `--description`, `--active true|false` and at least one `--event`. Use a public HTTP(S) URL without credentials or a fragment. The CLI creates a hook without a signing key. Keep secrets out of command arguments.
- `update UUID` (alias `edit`) takes one or more of the same settings. Repeat `--event` for every event you want to keep. Omit `--event` to preserve the whole list, including event keys that the CLI does not accept as input. Every update reads the current settings first. The signing key stays unchanged. The CLI sends the certificate verification setting back if the lookup returns it.
- `delete UUID` requires `--confirm WORKSPACE/UUID` or `--confirm WORKSPACE/REPO/UUID`, including any braces in your arguments. Verify the exact target first. No prompt follows.

### search

- `code <TERM>` searches accessible repositories across a workspace. Pass `--workspace` or use the workspace from the local Bitbucket origin. The current repository does not limit the search.
- Quote the search term and the optional `--filters` JSON object. Use `eq` for `repository`, `path`, `language`, `extension` or `project`. Only `repository` and `path` accept `wildcard`. Nest `and`, `or` and `not` up to 3 levels. Use `branches` (`"true"`) or `forks` (`"true"` or `"false"`) as the only filter with `eq`.
- The default is the first page (up to 50 files). Use `--limit N` for at most N files or `--all` for every page. The command handles POST cursors. `bb api --paginate` only supports GET.
- `--output json` returns an array of matched files with their original chunks. Empty `matched_line_numbers` can still indicate a match. Check `line_range` for context. API tokens need `read:repository:bitbucket` and `read:workspace:bitbucket`.

### snippet

- `list` returns the first server page. Use `--all` for every page or `--role owner|contributor|member` to filter. On the Free plan, which does not support snippets, it exits 1 with the notice from Bitbucket.
- `get <id>` (alias `view`) returns metadata and file names. `--fields` selects API fields. Both `list` and `get` support `--output json --json-fields id,title`.
- `file <id> <path>` streams the original bytes, including JSON. Redirect stdout to save a file. Errors go to stderr.
- Reads require `read:snippet:bitbucket`. Use `--workspace` or the workspace inferred from Git.
- `create --file <path>` uploads one or more files. Repeat `--file` for each basename. Creation defaults to private. Use `--public` only when anonymous access is intended.
- `update <id>` (alias `edit`) accepts `--title`, `--file`, `--remove-file <name>` and either `--public` or `--private`. Omit both visibility flags to keep the current setting. Verify the workspace and file names before writing. Both commands need `read:snippet:bitbucket` and `write:snippet:bitbucket`.
- `delete <id>` removes the entire snippet without prompting. Verify the ID and workspace first. Only deletion needs `delete:snippet:bitbucket`. Use `update --remove-file` to remove one file.

### pr

- `list`, `get`, `create`, `update`, `merge`, `merge-status`, `merge-queue`
- `approve`, `unapprove`, `request-changes`, `remove-request-changes`, `decline`
- `comment`, `comment-update`, `comment-delete`, `comment-resolve`, `comment-reopen`, `comments`, `diff`, `diffstat`, `statuses`, `mergeability`, `activity`
- `task list`, `task get`, `task create`, `task update`, `task delete`

`bb pr task list <PR_ID>` returns the first page. Add `--all` for every page. Use `--task-id` for `get`, `update` and `delete`. PR and review task IDs must be positive integers.

Create a task with `--content` and optional `--comment-id`. Update only the fields you intend to change. Use `--state RESOLVED` to complete a task or `--state UNRESOLVED` to reopen it. The comment thread has its own resolution status.

`bb pr list` returns open PRs by default. Repeat `--state` to include any of `OPEN`, `MERGED`, `DECLINED` and `SUPERSEDED`. Use `--all` to fetch every page of the selected states. `--q` alone also searches closed PRs. Add `--state OPEN` for open PRs only. In a `bb api` request, put the state into the filter, for example `--q 'state="OPEN" AND source.branch.name="main"'`, because Bitbucket ignores `state` when `q` is present.

`bb pr create` requires `--title`, `--source` and `--destination`. For a fork, set `-R` to the destination repository and `--source-repo WORKSPACE/REPO` to the fork. `--source-repo` fails without an explicit destination. Add `--draft` for a draft. Repeat `--reviewer UUID` once per Bitbucket user (braces optional). Without the flag, the CLI sends no reviewers. Do not rely on Bitbucket to add the default reviewers. List them with `bb api repositories/<workspace>/<repo>/effective-default-reviewers --paginate` and pass each `user.uuid`. Leave out the PR author, because Bitbucket rejects that reviewer. If an open PR already has the same source repository, source branch and destination branch, the command exits 1 and shows the PR ID and URL. Use `bb pr update <id>` to change its title, description or branches. Do not send the creation request through `bb api` instead, because Bitbucket then overwrites the title, description, draft state and `close_source_branch` of the open PR. The creation response can omit `reviewers`. Use `bb pr get <id> --output json` to check the list.

Use `bb pr mergeability <PR_ID> --output json` for merge checks. `bb pr checks` still lists commit statuses. Exit 0 means the query succeeded. Look for `blocking: true` in `values` to identify blockers. A failed advisory check can have `blocking: false`. Never infer merge readiness from missing, unknown or filtered results. Bitbucket can evaluate some conditions only during a merge.

`bb pr merge --strategy` accepts `merge_commit`, `squash`, `fast_forward`, `squash_fast_forward`, `rebase_fast_forward` and `rebase_merge`. Omit `--strategy` for Bitbucket's default. Merge queues accept only `merge_commit`, `squash` and `rebase_merge`.

For `pr merge`, HTTP 200 returns the completed PR with `state: "MERGED"`. HTTP 202 prints `Merge pending` or returns `state: "PENDING"` and the requested `id`. Check `status_url` if available or look up the PR before continuing. Do not resubmit the merge.

Pass the last path segment of `status_url` to `bb pr merge-status <PR_ID> --task-id <TASK_ID> --output json`. The merge task ID can contain letters. This command checks once. `task_status: "PENDING"` can include `queued_pullrequest` or mean an unknown or expired task. Only `SUCCESS` with the requested merged PR in `merge_result` confirms completion. A failed task exits 1. A failed lookup, such as HTTP 401, 429, 500 or 503, also exits 1. It does not mean that the merge failed. Check the PR before merging again.

Use `bb pr merge-queue list` with an optional `--target-branch`. Pass `--queue-uuid <UUID>` to `merge-queue get` and all `merge-queue entry` commands. Use `entry list` for ranks and statuses or `entry get <PR_ID>` for one PR. Both lists take `--all`. Exit 1 with `incomplete list` means that Bitbucket did not return every item. Merge queues need a Standard or Premium plan, Pipelines and a matching `merge-queues` definition in `bitbucket-pipelines.yml`. Only `entry remove <PR_ID>` requests removal. HTTP 202 means removal is pending. Inspect the queue before retrying.

### pipeline

- `list`, `get`, `run`, `stop` (alias: `cancel`), `steps`, `log`
- `step get` (alias `view`), `step test-report`, `step test-cases`, `step test-case-reasons`, `step start`
- `runner list`, `runner get` (alias `view`), `runner create`, `runner update` (alias `edit`), `runner delete`
- `list --status` accepts `PARSING`, `PENDING`, `PAUSED`, `HALTED`, `BUILDING`, `ERROR`, `PASSED`, `FAILED`, `STOPPED` or `UNKNOWN`. Use `PASSED` for successful pipelines.
- `list --trigger-type` accepts `PUSH`, `MANUAL`, `SCHEDULED` or `PARENT_STEP`.

Use the UUID from `bb pipeline steps` for `--step`. The `step` commands reject any other value before a request. JSON from `steps` and `step get` omits registry credentials. JSON from `list`, `get` and `run` omits `variables`. Get the test case UUID for `--test-case` from `step test-cases --all`. Without `--all`, only the first page is returned. An empty report can succeed. HTTP 404 remains an error.

`step test-cases` lists failed cases only. Bitbucket keeps at most 100 of them per step, even with `--all`. The list can be incomplete shortly after a step finishes. An empty list does not prove that no test failed. Always compare the list with the counts from `step test-report`.

Use `bb pipeline log` for the whole step log. For `--log-uuid`, supply the step UUID for the build container or a service container UUID for its log. The step details do not list service container UUIDs. Request one byte range with `--range 0-4095` (inclusive), `--range 4096-` (to the end) or `--range=-4096` (last 4096 bytes). Use text output for exact bytes. JSON fails if the range splits a UTF-8 character. A server that ignores the range or returns HTTP 416 causes an error.

Use `step start` only for a `PENDING` step with `state.stage.name` set to `PAUSED` or `HALTED`. A successful request returns `http_status: 202` and an optional `location` in JSON. Check progress with `step get`. The CLI does not poll or retry. HTTP 409 means the current step state prevents a start.

Choose a runner target explicitly, even inside a clone. Use `-R WORKSPACE/REPO` or both `--workspace` and `--repo` for a repository. Use `--workspace` alone for the workspace. Find the runner UUID with `runner list --all`. JSON includes only `uuid`, `name`, `labels` and `state.status` for reads and saves.

`runner create` requires `--name`. Bitbucket returns the runner credentials only once. Pass `--credentials-file PATH` to save them in a new JSON file with mode 0600. Without the flag, the CLI discards them and that runner can never be installed. Do not print or commit the file. The path must not exist. Repeat `--label` for each distinct label using lowercase letters, digits and dots. The limits are 10 custom labels, one platform label and a name of 50 characters. On update, supplying labels replaces custom labels. A new platform label replaces the current one. Omit `--label` to keep all labels. Omit `--name` to keep the name. For deletion, repeat the exact target and UUID in `--confirm WORKSPACE/REPO/UUID` or `--confirm WORKSPACE/UUID`. Check the runner before retrying any failed write.

### deployment

- Use `list` and `get UUID` (alias `view`) for deployment history. Use `environment list` and `environment get UUID` for environments. Use the UUID from the corresponding list, with or without braces. Both lists return one page unless you pass `--all`. Include `next` with `--fields` and `--all`.
- `environment create --name NAME --type TEST` creates an environment. The other types are `STAGING` and `PRODUCTION`. HTTP 201 returns the environment.
- `environment update UUID --input FILE` (alias `edit`) submits the complete JSON object to `/changes`. Use `--input -` for stdin. Cloud publishes no ordering fields. HTTP 202 with `state: "ACCEPTED"` confirms only submission. Use `environment get` to check the result.
- `environment delete UUID` requires an explicit repository plus `--confirm WORKSPACE/REPO/UUID`. Repeat the exact UUID, including any braces. The CLI reads the environment first and exits 1 without a DELETE if it does not exist. It never prompts. Deletion needs both the read scope and the admin scope.
- Use `read:pipeline:bitbucket` for API token reads or `pipeline` for access token reads. Writes require `admin:pipeline:bitbucket` for API tokens or `repository:admin` for access tokens. On HTTP 403 or 410 check permissions before another write. See [CHANGE-3517](https://developer.atlassian.com/cloud/bitbucket/changelog/#CHANGE-3517).

### commit

- `list` covers all branches and tags. Pass `--revision` with a hash or an unencoded short ref name such as `feature/widgets`. `get <SHA>` (alias `view`) requires a hexadecimal hash.
- `diff`, `diffstat` and `patch` take one revision against its first parent or `SOURCE..DESTINATION`. Put the source changes first, opposite to `git diff`. Use hashes for a reproducible comparison.
- `diff` and `diffstat` accept `--topic true` for the merge base or `--topic false` to compare directly with the destination. Atlassian documents a default of `true` only for `diff`. The live `diffstat` default is the same.
- `list` and `diffstat` fetch one page by default. Use `--all` or `--limit N`. Both commands and `get` support `--output json`, `--fields` and `--json-fields`.
- Redirect `diff` and `patch` to files. Both write the original bytes and reject `--output`. A patch series contains source-side commits.
- `comment list`, `comment get` (alias `view`), `comment create`, `comment update` (alias `edit`), `comment delete`. Use `--commit <hex>`. Get the positive `--comment-id` for lookup, update or deletion from `comment list --all`. The default list shows only the first page, oldest first. Deletion needs no confirmation. A deleted parent can remain visible with `deleted: true`.
- For creation and updates, use `--content` (alias `--body`) or `--input <file>` for plain UTF-8 text. Use `--input -` to preserve stdin, including trailing newlines. Add `--parent <id>` only when creating a reply. Both writes can return HTTP 201 with an empty body. JSON then includes `ok: true` and a nullable `location`. Do not repeat the write to get an ID.
- `approve` and `unapprove` affect only your approval of `--commit <hex>`. PR approvals are separate. A second `approve` returns HTTP 409, and a second `unapprove` returns HTTP 404. Both exit 1. Commit review writes, including comment writes, first look up a hash with fewer than 40 characters. They exit 1 without a write if a branch name matches instead. Prefer the full hash. Commit review writes reject redirects. Check the commit before retrying an unconfirmed write.
- API tokens need `read:repository:bitbucket` for commit comments, `read:repository:bitbucket` and `write:repository:bitbucket` for approval, and `write:repository:bitbucket` to withdraw approval. Withdrawal with a short hash also needs `read:repository:bitbucket`.
- `report list`, `report get`, `report put`, `report delete` - Code Insights reports on a commit.
- `report annotation list|get|put|bulk|delete` requires `--commit <hex>` and `--id <REPORT_ID>` for the existing report. Use `list --all` to find annotation IDs across pages. Pass `--annotation-id` for `get`, `put` and `delete`. Use the external ID, or a UUID in braces. Deletion needs no confirmation and also succeeds for an unknown ID.
- `put` reads one JSON object with `--input <file|->`. `bulk` reads a bare array of 1–100 objects with distinct `external_id` values. Each finding needs `annotation_type` and `summary`. Add a repository-relative `path` for a file and a positive `line` for a specific line. Check the report before retrying a failed write. New annotations can take a few seconds to appear in `list`.
- `status list`, `status get` (alias: `view`), `status create`, `status update` (alias: `edit`) - Build statuses on a commit.

### api

- `bb api` prints responses without redaction. A response can contain credentials, such as pipeline variables or registry passwords. Select safe fields with `--fields`, or do not copy the output into logs or messages.
- For a source commit, use `--method POST` on `repositories/<workspace>/<repo>/src`. Repeat `--file REMOTE=LOCAL` for each regular file. Remote paths start at the repository root. Omit the leading slash. The CLI rejects a path that starts with a Windows drive letter. Omitting `--branch` targets the main branch. A branch name that does not exist creates a new branch from the main branch, so check the spelling first. Supply a commit message with `--message`. Uploads create regular files without symlink or executable attributes.
- For repository Downloads, use `--method POST` on `repositories/<workspace>/<repo>/downloads`. Repeat `--file LOCAL`. Each basename replaces any existing download with that name. Pipeline artifacts are separate step outputs.
- Both uploads require `write:repository:bitbucket`. Use an endpoint without a query string. Omit `--input` and `--paginate`. An empty HTTP 201 prints nothing on stdout. A `/src` upload reports the new commit hash on stderr. Unchanged content creates an empty commit, so do not repeat an upload that succeeded. Check the exit code and verify the repository before retrying a failed write. If the connection closes during an upload, the server may have rejected the file size.

### completion

- `bb completion <bash|zsh|fish|powershell>` - Print a shell completion script.

### skill

- `bb skill` - Print this guide. It is compiled into the binary, so it always matches the installed `bb`.

### version

- `bb version`, `bb --version`, `bb -v` - Show build version metadata.

## Discovering Commands

Before calling a subcommand, inspect it:

```bash
# Root command surface
bb --help

# Group help
bb repo --help
bb project --help
bb ssh-key --help
bb repo deploy-key --help
bb project deploy-key --help
bb webhook --help
bb pr --help
bb pipeline --help

# Exact flags and positional arguments
bb api --help
bb repo create --help
bb repo update --help
bb repo delete --help
bb repo fork create --help
bb repo permission set --help
bb repo permission remove --help
bb project permission set --help
bb project permission remove --help
bb project create --help
bb project update --help
bb project delete --help
bb webhook create --help
bb webhook update --help
bb webhook delete --help
bb search code --help
bb snippet create --help
bb snippet update --help
bb snippet delete --help
bb pr create --help
bb pr comment --help
bb pr comment-delete --help
bb pr task create --help
bb pr task update --help
bb pr task delete --help
bb pr get --help
bb pr comments --help
bb pipeline log --help
bb pipeline step start --help
bb pipeline runner create --help
bb pipeline runner update --help
bb pipeline runner delete --help
bb pipeline run --help
bb pipeline stop --help
bb deployment environment create --help
bb deployment environment update --help
bb deployment environment delete --help
bb commit report put --help
bb commit report annotation put --help
bb commit report annotation bulk --help
bb commit report annotation delete --help
bb commit status create --help
bb commit comment create --help
bb commit comment update --help
bb commit comment delete --help
bb commit approve --help
bb commit unapprove --help
```

## Common Calls

```bash
# Auth
bb auth status
bb auth status --verify --profile work
printf '%s\n' "$BITBUCKET_TOKEN" | bb auth login --with-token --username you@example.com

# Read operations
bb repo list --workspace acme --output json
bb repo get -R acme/widgets --output json
bb repo fork list -R acme/widgets --all --output json
bb project list --workspace acme --all --output json
bb project get APP --workspace acme --output json
bb repo permission list -R acme/widgets --users --all --output json
bb project permission get --workspace acme --key APP --group devs --output json
bb ssh-key list --user 557058:abc123 --all --output json
bb repo deploy-key get 25 -R acme/widgets --output json
bb project deploy-key list --workspace acme --key APP --all --output json
bb webhook list -R acme/widgets --all --output json
bb webhook get d40eb921-2a54-46c9-a7b4-5678abcdef01 --workspace acme --output json
bb branch list -R acme/widgets --all --output json
bb branch get feature/one -R acme/widgets --output json
bb tag list -R acme/widgets --sort name --output json
bb tag get v1.0 -R acme/widgets --output json
bb search code logr --workspace acme --filters '{"attribute":"language","eq":"go"}' --limit 10 --output json
bb snippet list --workspace acme --role owner --output json
bb snippet get B4 --workspace acme --output json --json-fields id,files
bb snippet file B4 src/data.json --workspace acme > data.json
bb pr list --workspace acme --repo widgets --state OPEN --output json
bb pr list -R acme/widgets --state MERGED --state SUPERSEDED --all --output json
bb pr get 123 --workspace acme --repo widgets --output json
bb pr mergeability 123 -R acme/widgets --output json
bb pr merge-status 123 --task-id job-123 -R acme/widgets --output json
bb pr merge-queue list --target-branch main --all -R acme/widgets --output json
bb pr merge-queue entry list --queue-uuid d883ebdf-87eb-448d-98db-39119936e494 --all -R acme/widgets --output json
bb pr comments 123 --workspace acme --repo widgets --output json
bb pr comments 123 --comment-id 456 --workspace acme --repo widgets --output json
bb pr task list 123 -R acme/widgets --all --output json
bb pr task get 123 -R acme/widgets --task-id 789 --output json
bb pipeline list --workspace acme --repo widgets --output json
bb pipeline runner list --workspace acme --all --output json
bb pipeline runner get b0aa2ab8-41ee-44c9-b211-6449464f9e31 -R acme/widgets --output json
bb deployment list -R acme/widgets --all --output json
bb deployment environment list -R acme/widgets --output json
bb pipeline get "{pipeline-uuid}" --workspace acme --repo widgets --output json
bb pipeline log "{pipeline-uuid}" --workspace acme --repo widgets --step "{step-uuid}"
bb commit list -R acme/widgets --revision feature/widgets --limit 10 --output json --json-fields hash,message
bb commit get 110daa97 -R acme/widgets --output json
bb commit diffstat 3a8b42..9ff173 -R acme/widgets --all --output json
bb commit diff 3a8b42..9ff173 -R acme/widgets --topic false > changes.diff
bb commit patch 3a8b42..9ff173 -R acme/widgets > changes.patch
bb commit report list --workspace acme --repo widgets --commit 110daa97 --output json
bb commit report annotation list -R acme/widgets --commit 110daa97 --id lint --all --output json
bb commit report annotation get -R acme/widgets --commit 110daa97 --id lint --annotation-id lint-42 --output json
bb commit status list --workspace acme --repo widgets --commit 110daa97 --output json
bb commit status get --workspace acme --repo widgets --commit 110daa97 --key ci-build --output json
bb commit comment list -R acme/widgets --commit 110daa97 --all --output json
bb commit comment get -R acme/widgets --commit 110daa97 --comment-id 7 --output json

# Write operations
bb project create --workspace acme --key APP --name Apps --output json
bb project update APP --workspace acme --description "Mobile apps" --output json
bb ssh-key add --user 557058:abc123 --input laptop.pub --label Laptop --output json
bb repo deploy-key add -R acme/widgets --input build.pub --label CI --output json
bb project deploy-key delete 25 --workspace acme --key APP --confirm project/acme/APP/25 --output json
bb webhook create -R acme/widgets --url https://example.org/hooks --description Builds --active false --event repo:push --event pullrequest:created --output json
bb webhook update d40eb921-2a54-46c9-a7b4-5678abcdef01 -R acme/widgets --active false --output json
bb repo create -R acme/widgets --project-key APP --output json
bb repo update -R acme/widgets --description "Widget library" --output json
bb repo fork create -R acme/widgets --name widgets-fork --output json
bb repo permission set -R acme/widgets --group devs --permission write --output json
bb project permission remove --workspace acme --key APP --group devs --confirm project/acme/APP/group/devs --output json
bb branch create feature/one -R acme/widgets --target main
bb tag create v1.0 -R acme/widgets --target 1234abcd --message "Release 1.0"
bb snippet create --workspace acme --title "Notes" --file notes.txt --output json
bb snippet update B4 --workspace acme --file notes.txt --remove-file out.log --output json
bb pr create --workspace acme --repo widgets --title "Add widget support" --source feature/widgets --destination main
bb pr create -R acme/widgets --source-repo acme/widgets-fork --title "Add widgets" --source feature/widgets --destination main --draft --reviewer 504c3b62-8120-4f0c-a7bc-87800b9d6f70 --output json
bb pr comment 123 --workspace acme --repo widgets --content "Reply text" --parent 456
bb pr comment 123 -R acme/widgets --path src/lib.rs --to 17 --content "Check this condition" --output json
bb pr task create 123 -R acme/widgets --comment-id 456 --content "Test empty input" --output json
bb pr task update 123 -R acme/widgets --task-id 789 --state RESOLVED --output json
bb pr comment-resolve 123 --comment-id 456 --workspace acme --repo widgets --output json
bb pr create --workspace acme --repo widgets --title "Add widget support" --source feature/widgets --destination main --description "$(cat ./pr-body.md)"
bb pipeline run -R acme/widgets --tag v1.0 --commit ce5b743 --output json
bb pipeline run -R acme/widgets --branch main --custom build --variables ./variables.json --output json
bb pipeline run -R acme/widgets --branch main --yaml ./build.yml --output json
cat build.yml | bb pipeline run -R acme/widgets --branch main --custom test --yaml -
bb pipeline run -R acme/widgets --pr 3 --source topic --commit 1a372fc --destination main --destination-commit 9f848b7
bb pipeline stop 14588 --workspace acme --repo widgets --output json
bb pipeline step start 14588 --step "{step-uuid}" -R acme/widgets --output json
bb pipeline runner create -R acme/widgets --name Builder --label self.hosted --label linux --label ci.fast --credentials-file builder.json
bb pipeline runner update b0aa2ab8-41ee-44c9-b211-6449464f9e31 -R acme/widgets --name Builder2
bb commit report put --workspace acme --repo widgets --commit 110daa97 --id mysystem-001 --input ./report.json
bb commit report annotation put -R acme/widgets --commit 110daa97 --id lint --annotation-id lint-42 --input ./finding.json
bb commit report annotation bulk -R acme/widgets --commit 110daa97 --id lint --input ./findings.json
bb commit status create --workspace acme --repo widgets --commit 110daa97 --key ci-build --state SUCCESSFUL --url https://ci.example.com/builds/123
bb commit status update --workspace acme --repo widgets --commit 110daa97 --key ci-build --state FAILED --url https://ci.example.com/builds/123
bb commit comment create -R acme/widgets --commit 110daa97 --parent 7 --content "Added a test"
bb commit comment update -R acme/widgets --commit 110daa97 --comment-id 8 --input ./review.md
bb commit approve -R acme/widgets --commit 110daa97 --output json

# Escape hatch
bb api repositories/acme/widgets/pullrequests --paginate
bb api --method POST --input ./body.json repositories/acme/widgets/pullrequests/123/comments
bb api repositories/acme/widgets/src --method POST --file docs/guide.md=guide.md --branch docs --message "Update guide"
bb api repositories/acme/widgets/downloads --method POST --file app.zip --file checksums.txt
printf '{"content":{"raw":"Reply text"}}' | bb api --method POST --input - repositories/acme/widgets/pullrequests/123/comments
```

## Recipe: Pipeline Failure Triage

```bash
# 1. Recent pipelines for a branch
bb pipeline list --branch feature/x --output json

# 1b. The 5 most recent failures among manually triggered pipelines
bb pipeline list --status FAILED --trigger-type MANUAL --limit 5 --output json

# 2. Steps for a build — find the failed step's UUID
bb pipeline steps 14588 --output json

# 3. Inspect the failing step and select a test case by its own UUID.
bb pipeline step get 14588 --step "{step-uuid}" --output json
bb pipeline step test-report 14588 --step "{step-uuid}" --output json
bb pipeline step test-cases 14588 --step "{step-uuid}" --all --output json
bb pipeline step test-case-reasons 14588 --step "{step-uuid}" --test-case "{case-uuid}" --output json

# 4. Read the last 4096 bytes of a service log or save the whole step log.
bb pipeline log 14588 --step "{step-uuid}" --log-uuid "{service-uuid}" --range=-4096
bb pipeline log 14588 --step "{step-uuid}" > step.log
tail -100 step.log
```

## GitHub CLI Compatibility

Subcommand aliases accepted: `view`→`get`, `edit`→`update`, `close`→`decline`, `checks`→`statuses`, `cancel`→`stop`.

Flag names differ — `bb pr create` uses `--destination` (not `--base`/`--dest`); `--body` is accepted as an alias for `--description`. When unsure, run `<command> --help`.
