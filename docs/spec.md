# Technical Specification

## Purpose
- Build and maintain `bb` as a Rust-first Bitbucket Cloud CLI.
- Keep the public binary name `bb`.
- Keep the runtime predictable for both humans and automation.

## Documentation Boundaries
- `docs/spec.md` is the source of truth for implementation invariants and shared technical rules.
- `docs/command-contracts.md` is the single source of truth for command surface, flags, output modes, help text, and failure behavior.
- GitHub Issues on `azyu/bb-cli` is the single source of truth for planning, current focus, actionable backlog, ownership, status, blockers, and follow-ups. Do not record speculative or future command ideas in this file.

## Architecture
- Rust workspace layout:
  - `rust/bb-cli`: CLI parsing and process behavior
  - `rust/bb-core`: validation, execution, rendering, config, Bitbucket client, and command handlers
- `bb-cli` delegates request execution to `bb-core`.
- The current implementation is synchronous/blocking.

## Supported Scope
- Bitbucket Cloud only.
- Supported top-level command groups are `auth`, `api`, `repo`, `project`, `ssh-key`, `webhook`, `branch`, `tag`, `search`, `snippet`, `pr`, `pipeline`, `deployment`, `commit`, `completion`, `version`, and `skill`.
- Bitbucket Cloud removed native Issues and Wikis on 2026-08-20 (issue endpoints return `410 Gone`, wiki Git remotes return `Not Found`); `bb issue` and `bb wiki` were removed in #58.
- Local Git workflow helpers such as `bb pr checkout` remain out of scope.
- Detailed subcommand contracts live only in `docs/command-contracts.md`.

## Config and Auth
- Config file path resolution:
  - Use a nonempty `BB_CONFIG_PATH` first.
  - Otherwise use `XDG_CONFIG_HOME/bb/config.json` if `XDG_CONFIG_HOME` is nonempty.
  - Only the `~/.config/bb/config.json` fallback requires a home directory.
- Config model:
  - active profile name
  - map of named profiles
  - Each profile stores `base_url`, optional `username`, and either a plaintext `token` or a `keychain_id`.
  - File storage remains the default for new profiles and CI. Only an explicit `auth login --keychain` migrates a file profile. Later logins keep that choice until logout.
  - macOS Keychain entries use a random identifier, profile name and base URL. Resolve only the selected credential for status and API use. Listing and switching profiles require no credential access.
  - Fail closed when Keychain is unavailable. Never fall back to file storage. Remove the selected entry on logout and restore the prior credential if saving config fails.
- Default REST base URL: `https://api.bitbucket.org/2.0`
- REST auth mode:
  - Basic auth when profile `username` is non-empty
  - Bearer token otherwise
- `auth login` input precedence:
  - token: `--token <value>`, bare `--token`/`--with-token` from stdin, then `BITBUCKET_TOKEN`
  - username: `--username`, then `BITBUCKET_USERNAME`
  - base URL: `--base-url`, else default
- Profile selection precedence for command execution:
  - global `--profile <name>`, accepted before or after the subcommand
  - else the active profile name stored in config (`current`)
  - `auth login` sets the profile it wrote as active; `auth switch` changes the active profile without re-supplying credentials
  - `auth switch` requires `--profile <NAME>`. Show it in the usage line.
- Environment-variable precedence is limited to config-path resolution and `auth login` input resolution; general command execution does not have a global env-over-config override layer. In particular there is no environment variable that selects a stored profile.
- `auth status` stays offline unless the caller passes `--verify`. Resolve the selected credential once. A missing profile, blank token or Keychain failure must stop verification before HTTP.
- Verification sends one authenticated `GET /user` under the selected API base URL. Never follow redirects or retry. Require HTTP 200 with a JSON object whose `type` is `user`, `app_user`, `team` or `account` and which has no `error` field. Neither email nor UUID is required.
- Report only the result of this identity check. Keep response data, credentials and request URLs out of verification diagnostics. Distinguish HTTP 401, HTTP 403 and network failures. Denial of user access does not establish token expiry.
- Omit configuration values from decoding errors. Report the line and column instead. Redact status fields that contain the selected token and URLs with embedded credentials, queries or fragments.
- `auth list` applies the same redaction to the name, username and base URL of each profile in both output modes. It compares each value with the token in the config file. It never reads the Keychain, so it cannot detect a Keychain token in these values.

## Repo Inference
- Repo-scoped commands may infer missing `--workspace` and `--repo` from local Git `remote.origin.url`.
- `repo list` and `snippet` use `--workspace` alone and can infer it from the same remote.
- Match the exact Git host case-insensitively. Keep HTTPS and SSH support for `bitbucket.org`. Accept `ssh.bitbucket.org` and `altssh.bitbucket.org` only for scp-style SSH remotes and `ssh://` URLs with an optional port.
- Require exactly 2 nonempty path components, workspace and repository. Reject extra components even if URL normalization would remove them. Strip at most one `.git` suffix from the repository.
- Explicit CLI flags always win over inferred values.
- `-R`/`--repository <workspace>/<repo>` supplies both values for repo-scoped commands, takes precedence over local Git inference, and conflicts with explicit `--workspace` or `--repo`.
- Show the repository selector for `repo` operations on a single repository and for `branch`, `tag`, `pr`, `pipeline`, `deployment` and `commit`. Keep both flag positions valid. Hide and reject it for `repo list`.

## Output and Errors
- Success data goes to stdout. Exit 0 covers successful commands, including accepted merges and help. Runtime errors exit 1. CLI parse errors exit 2 before dispatch.
- Text-mode runtime errors go to stderr with non-zero exit status.
- Commands that support machine-readable output emit JSON to stdout.
- Runtime failures for JSON-capable commands emit JSON error envelopes when that command is running in JSON mode.
- CLI parse/help errors are emitted by `bb-cli` before runtime dispatch and therefore remain clap-rendered text output.
- `bb api --input` reads JSON. `bb api --file` selects multipart uploads to repository source or Downloads. The two inputs are mutually exclusive. `--paginate` requires GET without input and returns JSON.
- `bb api` success output follows the response `Content-Type`: pretty-printed JSON when the MIME subtype is `json` or ends with `+json`, otherwise the raw response body verbatim. Empty bodies print nothing.
- `bb api` runtime failures still emit JSON error envelopes.
- `bb snippet list` fails if an item of `values` is not an object. Bitbucket answers HTTP 200 with a text notice there for the Free plan. Show the notice in the error.
- `bb snippet file` preserves the response bytes for every content type. Encode each path segment separately and follow only same-origin redirects. Spool raw downloads before writing to stdout so a failed download leaves it empty.
- `--fields` is Bitbucket API query passthrough.
- `--json-fields` is local client-side JSON projection, requires `--output json`, and uses command-specific allowlists defined by the implementation and described in `docs/command-contracts.md`.
- Nested-resource selectors must use dedicated flags instead of overloading an existing primary `--id` meaning; document them in `docs/command-contracts.md`.
- `bb`, top-level `bb --help`, and bare `bb help` print the same root help with the quick-start block.

## Agent-Oriented CLI Rules
- Prefer predictable structured output over prose for automation-facing commands.
- Reject invalid or ambiguous inputs before network or Git write operations when possible.
- Reuse raw API objects for JSON output instead of re-parsing formatted text.
- Preserve `q`, `sort`, and `fields` passthrough where the Bitbucket API supports them.
- JSON output for pipeline step lists and step details omits `password`, `auth` and `aws` from each `image` object at any depth. These fields can hold registry credentials.
- JSON output of `bb pipeline list`, `get` and `run` omits the `variables` array, even if `--fields` selects it. Keep `has_variables` when Bitbucket returns it.
- `bb pipeline list` sends dedicated Cloud query parameters for branch, status, ref name, selector pattern and trigger type. Preserve selector patterns verbatim. The initial request defaults to `sort=-created_on` (newest first) unless `--sort` overrides it. Without `--commit`, return the first page by default. Use the shared pagination client for `--all` and `--limit`.
- Validate `bb pipeline list --commit` as exactly 40 hexadecimal characters before HTTP. Omit the case-sensitive Cloud query parameter `target.commit.hash`. Request `pagelen=100` on the first page regardless of the match limit. Compare the response hash locally, ignoring ASCII case. Match a stored hash of 7 to 39 characters as a prefix of the requested hash. Skip missing, null and shorter hashes. Preserve API order across opaque `next` links. Stop after 10 matches by default or N matches with `--limit N`. With `--all`, read to the end.
- With `bb pipeline list --commit`, an explicit `--fields` must include `next` and at least one exact selector from `values`, `values.target`, `values.target.commit` and `values.target.commit.hash`. Reject selectors with `-`, `+` or `*`, because they can remove the hash from the response. Preserve all selectors. Append `values.target.commit.hash` only if a nested selector replaces every selected parent. Appending it to an intact parent would remove the other fields of that parent. Apply `--json-fields` after filtering.
- Prefer Bitbucket API-aligned naming (`get`, `update`, `request-changes`, `remove-request-changes`, `comment-resolve`/`comment-reopen`, `stop`). GitHub CLI aliases accepted: `view`→`get`, `edit`→`update`, `close`→`decline`, `checks`→`statuses`, `cancel`→`stop`.
- GitHub CLI `--body` is accepted as a visible alias for PR `--description` and comment or task `--content`.

- The agent skill printed by `bb skill` is `rust/bb-core/src/SKILL.md`, embedded with `include_str!`. `bb-cli` tests parse every `bb ...` example in its code blocks with the clap definitions and require every top-level group to have a `### <group>` section naming each of its visible direct subcommands (nested ones such as `commit report list` are not checked), so command-surface changes must update the skill in the same change.

## Bitbucket Client Rules
- `bb pr list` sends one uppercase `state` parameter per `--state` in input order. Omit `state` by default. Bitbucket ignores `state` when `q` is present. With both flags, send no `state` parameter and combine them as `(state="MERGED" OR state="DECLINED") AND (<filter>)`. Send `--q` alone unchanged. `--all` controls pagination only.
- Interactive `bb pr list --all` writes page progress to stderr only when stderr is a TTY; piped and captured executions remain quiet.
- Each GET list page must be a JSON object with a `values` array. Follow opaque `next` links without reapplying the initial query, except for `fields`. If a link omits `fields`, restore it from the previous request. Do not compare the paths, because links can name the repository by UUID. Leave all other query parameters of the link unchanged.
- Remove spaces around each selector in `--fields` before the request. Cloud ignores a selector with a space and would return a partial result without an error.
- Multi-page requests with `fields` require an explicit `next` selector and no exclusions. Reject incompatible projections before sending the request.
- For paginated GET requests, choose the first page size from the resolved path under the configured API base. Use 50 for `/repositories/{workspace}/{repo_slug}/pullrequests`, `/repositories/{workspace}/{repo_slug}/pullrequests/activity`, `/repositories/{workspace}/{repo_slug}/pullrequests/{id}/activity` with a numeric PR ID and `/workspaces/{workspace}/pullrequests/{selected_user}`. Ignore a single trailing slash when matching these routes. Preserve the request path. Use 100 elsewhere, including PR comments.
- With `--limit N`, clamp the initial `pagelen` to the range from 10 to the route's maximum unless the command sets a page size for local filtering. Stop at N results across pages. Preserve an explicit `pagelen` in the endpoint and leave single-page requests unchanged.
- Support relative API paths and absolute URLs. Check scheme, host and effective port against the configured origin before authenticating each request, including pagination and redirects. Only `bb pipeline log` may leave the configured origin, and only without credentials. Never replay writes.
- Support `q`, `sort`, and `fields` query params where applicable.
- Use `multipart/form-data` for snippet creation and file changes. New snippets default to private. Updates preserve visibility unless the caller selects `--public` or `--private`. Send metadata-only updates as JSON. Open every upload before sending the request.
- For repository uploads, validate all destinations and open every local file before one multipart POST. Send original bytes with a `filename` on each file part. Limit each part to the file size at open, so that a growing file cannot damage the request. Allow 1 hour for each multipart request instead of the 30-second client default. Use literal repository paths as `name` on `/src` and repeat `name="files"` on `/downloads`. Only `/src` accepts optional `branch` and `message` text parts. Reject unsafe header parameters, duplicate destinations and endpoint queries that could change the write. Only a direct HTTP 201 confirms the upload. Never follow redirects or retry. After a `/src` upload, report the commit hash from `Location` on stderr before the CLI reads the response body. Use the header only if it is a commit URL on the API origin. Otherwise say that Bitbucket reported no commit. Reject repository paths that start with a drive letter, because Git Bash rewrites paths with a leading slash. Apply the normal `bb api` response rules even when the body is empty.
- Report HTTP failures with status and standard reason. Read at most 4,097 bytes. Keep only a short message from a complete body of up to 4 KiB. Omit sensitive, malformed, or oversized details. Print `error.code` only if it has at most 64 uppercase ASCII letters, digits or underscores and does not contain the selected token. State with a fixed hint that the CLI hid a server message. For 429, show a numeric `Retry-After` delay unless it contains the selected token. Advise checking write status before retrying.
- Use a 30-second timeout for each request except uploads. Name the timeout and its limit in the error if no response arrives, or if a list page or a raw download stops before its end. If a write reaches the server without a response, or returns HTTP 504, state that the write may have completed and advise a check before a retry. Never state this for a read, including the code search POST, or if the connection failed. For an upload, state that the connection may have failed or that the server may have rejected it because of its size. The HTTP client reports a failed connection as a body error if it has not sent the whole body.
- Require HTTP 204 before confirming PR approval removal, change request removal, comment reopening, comment or task deletion, commit report or annotation deletion or snippet deletion. Require it for a pipeline stop request too. Never follow redirects for these writes. On HTTP 403, `snippet delete` adds the required `delete:snippet:bitbucket` scope to the filtered error.
- PR comments use either a reply parent or a file location. A location needs a repository-relative path and at most one positive line number on the old or new side of the diff. Delete comments directly. The `/resolve` endpoint changes thread status.
- Keep PR, task and comment IDs separate. PR comment and task creation require HTTP 201 with a positive ID. Link tasks to comments only on creation. Task creation with a comment ID requires the same comment ID in the response. Task updates send only the requested content or state and require HTTP 200 with the matching ID. An update with a state also requires that state in the response.
- Require the original response to confirm PR comment creation or deletion and PR task creation, update or deletion. Reject redirects for these writes without sending another request. Task reads can follow same-origin redirects.
- Validate PR state filters and merge strategies before sending a request. Send the lowercase `merge_strategy` only for an explicit `--strategy` so Bitbucket can apply its default.
- `bb pr create` always posts to the destination repository with both branch names. Validate the source repository and reviewer UUIDs before sending the request. Include `source.repository.full_name`, `draft: true` and `reviewers` independently only when requested. Require an explicit workspace and repository with `--source-repo`. Never infer that destination from the origin. Send one brace-wrapped `uuid` per reviewer in input order. Drop a repeated UUID, ignoring case and braces. Omit the array without `--reviewer`. Never state that Bitbucket adds the default reviewers. Require HTTP 201 and a positive pull request ID. Do not follow redirects.
- Before the POST, `bb pr create` lists the open pull requests of the destination repository with the same branch names and follows `next`. Put `state="OPEN"` and both quoted branch names in `q`, because Bitbucket ignores a separate `state` parameter when `q` is present. Compare the source repository locally, ignoring case. Without `--source-repo`, compare it with the destination repository of the returned pull request. Send no POST if one matches or if the lookup fails. Report the ID, the URL and the `bb pr update` command.
- PR merge distinguishes HTTP 200 completion (matching PR number and `MERGED` state) from HTTP 202 acceptance. Preserve the requested PR number and a safe `Location` on acceptance without polling or resubmitting.
- Read a merge task with one GET to the configured repository. Validate the task ID as a single path segment. A `PENDING` result can also mean an unknown or expired ID. Require `SUCCESS` and a `merge_result` that confirms the requested PR is `MERGED`. Treat error objects and unconfirmed responses as failures.
- Merge queue operations use a hyphenated queue UUID. Entry lookup and removal also require a positive PR number. Follow `next` for both lists with `--all`. Without `--target-branch`, exit 1 if the last page reports a larger `size` than the number of returned items. Accept removal only on a direct HTTP 202 from the selected entry's DELETE. Report removal as pending without polling or retrying.
- PR mergeability returns one unpaginated object. Preserve the object in JSON mode. Report each check's `blocking` value independently of `status` and `required`. A successful query gives no overall merge verdict.
- Pipeline build-number selectors (`--build <n>`, numeric positional) resolve through the numeric `{pipeline}` path segment (`GET /repositories/{workspace}/{repo_slug}/pipelines/{build_number}`) — observed Bitbucket Cloud behavior, not an officially documented contract; the pipelines list endpoint ignores `q=build_number`.
- The build lookup verifies the returned `build_number` matches the request (mismatch is an internal error); a nonexistent build surfaces the API 404 as a plain API failure, same as UUID selectors.
- Validate step and test case UUIDs separately before a build lookup. Require the hyphenated UUID format for the `--step` value of `bb pipeline step` commands. Preserve the test summary and case reasons in JSON without assuming a fixed set of fields. Use the shared pagination client for test cases. HTTP 404 remains an error even when a report is missing.
- Validate the log UUID and single byte range before a build lookup. Send `Range` and `Accept-Encoding: identity` only on the log GET and its redirects. Whole logs require HTTP 200. Resolve a suffix range to an absolute range with a one-byte request, because Bitbucket answers HTTP 503 to a suffix range before it archives the log.
- Bitbucket redirects an archived log to a signed URL in external storage. Send one GET there without the `Authorization` header. Reject embedded credentials, a downgrade from HTTPS and any further redirect. The signature grants access, so never show the URL or the storage response in an error.
- For a range, require HTTP 206 with one unencoded range before reading the body. Check the single `Content-Range` against the requested offsets and the log size. An unknown size (`*`) requires an exact closed range. Read at most one byte beyond the declared range to detect excess data. Require the exact byte count before output. Preserve range bytes in text mode and reject invalid UTF-8 ranges in JSON mode.
- Start a step with one bodyless POST. Only a direct HTTP 202 confirms acceptance. Return the pipeline and step UUIDs, HTTP status and a safe `Location` without following redirects, polling or retrying. Bitbucket checks whether the step can start.
- `bb pipeline run` submits one POST after local validation. The default body is JSON. Branches and tags use `pipeline_ref_target` with an optional commit. A revision without a ref uses `pipeline_commit_target` with a custom selector. A PR uses `pipeline_pullrequest_target` with explicit source and destination branches and hashes. Convert hashes to lowercase. Preserve nonblank selector patterns verbatim.
- `bb pipeline run --yaml` reads a file or stdin for an existing branch. Reject blank input and conflicting options before HTTP. Use [YAML 1.2.2 §5.2](https://yaml.org/spec/1.2.2/#52-character-encodings) to recognize UTF-8, UTF-16 and UTF-32 when checking for blank input. Send the original bytes as `application/yaml`. Encode the branch and optional custom selector as query parameters. Never request branch creation or put variables in the URL. Require a direct HTTP 201 with a pipeline object and a valid UUID. HTTP 201 does not confirm a valid definition, because Bitbucket checks the structure after it accepts the run. Never follow redirects or retry. Omit response details and URLs from errors. Limit output to the UUID, build number and state name.
- Read custom pipeline variables only from a JSON file or stdin. Never put values in a URL or diagnostic. For variable-bearing requests, omit the server error message and `error.code`, because both can repeat a value. On HTTP 400 or 404, advise a check of the custom pipeline name, ref and commit. Limit success output to the pipeline UUID, build number and state name. Only HTTP 201 with a pipeline UUID confirms creation.

## Repository and Workspace Pipeline Runners
- Require an explicit target for every `bb pipeline runner` operation. Use `-R WORKSPACE/REPO` or both `--workspace` and `--repo` for a repository. A lone `--workspace` selects a workspace. Never infer a runner target from Git. Reject repeated selectors across command levels.
- Validate the runner UUID independently of any pipeline or build. Send a brace-wrapped, hyphenated UUID in one path segment. Require HTTP 200 for every GET. Follow the supplied `next` links with `--all`.
- POST and PUT send only `name` and `labels`. The published Cloud schema omits both request bodies. Read the selected runner before PUT to preserve omitted values and system labels. Never send state or OAuth data. Send at most one platform label. Require HTTP 200 with the expected name and label set. Creation may add system labels. If a valid PUT response for the selected runner shows other settings, read the runner once more and compare again. Never repeat the PUT. Check the selected UUID on reads and updates.
- Restrict runner output to `uuid`, `name`, `labels` and `state.status`. Reject malformed results and credential echoes before output. Private values are the token and every string in `oauth_client`. Ignore unrecognized fields, because a common value in one runner would hide the whole list. Apply the name rules to input only. Before PUT, check the final name and labels against private values from GET. Check each returned runner against private values from every response of the command. Omit server details from errors.
- Bitbucket returns the runner secret only in the answer to POST. With `runner create --credentials-file`, create the file before the request with mode 0600 and never overwrite a path. Save `uuid` and `oauth_client` before any other check of the response. Remove the file if no credentials were saved. Without the flag, discard the credentials and print one stderr notice that the runner cannot be installed. If the creation returns HTTP 200 but the response is unusable or does not match the request, state in the error whether the credentials were saved. Never print the credentials.
- Require exact target and UUID confirmation for a bodyless DELETE. Only HTTP 204 confirms deletion. Never follow runner redirects or retry writes. Installation and execution are outside the CLI.

## Deployments and Environments
- Use separate repository collections for deployments and environments. Require HTTP 200 for each page and detail. Follow opaque `next` links with `--all`. Validate the resource type and UUID when present. Only partial reads may omit the UUID.
- Accept a hyphenated UUID with optional braces. Use one brace-wrapped UUID as the encoded path segment. Reject duplicate repository or profile selectors across command levels.
- Create an environment with `name` and `environment_type.name`. Require a direct HTTP 201 with a valid environment UUID and the requested name. Check the environment type if returned. Report a safe `Location` without fetching it.
- Submit the caller’s JSON document once to `POST /environments/{environment_uuid}/changes`. Preserve array order. Never infer an ordering field or build a replacement resource. Only HTTP 202 confirms acceptance. Do not poll for completion. On an error, print a safe `error.code` but omit the server message.
- Require an explicit repository and an exact `--confirm WORKSPACE/REPO/UUID` for a bodyless environment DELETE. Send one GET for the environment first without following redirects. Require HTTP 200 with the selected UUID. On failure, stop before the DELETE. After that GET, only HTTP 204 confirms deletion.
- Never follow a write redirect or retry a write. On HTTP 403 or 410 from an environment write, explain the administration scopes in [CHANGE-3517](https://developer.atlassian.com/cloud/bitbucket/changelog/#CHANGE-3517). Keep read permission guidance separate.

## Commit Reviews
- Address a commit by an explicit hexadecimal SHA-1 or prefix. Validate repository segments and positive comment and reply IDs before HTTP. Commit reviews use the commit endpoints independently of PR reviews.
- Require HTTP 200 for each comment page and detail. Follow `next` only with `--all`. Preserve deleted parents and partial responses. Reject conflicting comment IDs and commit hashes. Match abbreviated hashes as case-insensitive prefixes.
- Before each commit review write with fewer than 40 hash characters, GET the commit once without following redirects. Require a 40-character hash that starts with the given value, ignoring case. Send the write to the full hash. On any other result, exit 1 without the write. A 40-character hash needs no lookup.
- Preserve nonblank UTF-8 comment text verbatim in `content.raw`. Only creation accepts `parent.id`. POST requires HTTP 201 and accepts an empty body. PUT accepts HTTP 200 with the comment or HTTP 201 with an optional body. Report `Location` when available without fetching it.
- Send no body for approval, approval removal or comment deletion. Require HTTP 200 with `approved: true` for approval and HTTP 204 for both deletes. Never follow a redirect or retry a commit review write.

## Code Insights Annotations
- Scope annotations to an existing report on an explicit commit SHA-1 or prefix. Validate the report and annotation IDs as separate URL segments. Follow `next` for `list --all`. Correct the `/commits/{sha}/reports` path in `next` links for reports and annotations to `/commit/{sha}/reports`. Restore `fields` on these links even if the previous path has an abbreviated hash. Require HTTP 200 for each page or detail. Allow identity fields to be omitted in partial responses.
- Read one JSON object for PUT or an array of 1–100 objects for POST. Validate every finding before sending a request. Require unique `external_id` values within a batch. Leave the report-wide limit to Bitbucket.
- Require a direct HTTP 200 with a saved annotation for PUT or one returned object per submitted finding for POST. Preserve response order and additional fields in JSON. Only a direct HTTP 204 confirms deletion. Never follow a write redirect or retry a write.

## Repositories and Forks
- Require a workspace ID and repository slug for a single repository. Require both values explicitly for `repo create`, `repo delete`, `repo permission` and `repo deploy-key`. Before deletion, require `--confirm` to match the full target exactly. Never infer either component from Git for those commands.
- Require HTTP 200 on repository lookup and each fork page. Follow `next` for `repo fork list --all`. Do not filter returned forks by workspace. Partial reads may omit identity fields.
- Create a Git repository with POST and require HTTP 200. Fork with POST on the parent’s `/forks` path and require HTTP 201. Send the parent workspace in `workspace.slug` and a different `name`. Both operations default to `is_private: true`.
- Cloud PUT can create a repository. Confirm the target with a direct GET before PUT. Send `If-Match: *` and only the requested fields. Require HTTP 200 for an update. Report HTTP 201 as unexpected creation. Never attempt rollback.
- Confirm the target with a direct GET before deletion. Send DELETE with the returned UUID, not with the name. Bitbucket resolves `NAME.git` to `NAME`.
- Verify the returned repository identity. A rename or fork can return a new `Location`. For a fork, report a safe link without fetching it. For a confirmed update, omit the link, because Bitbucket sends an address that returns HTTP 410 after a rename. Only HTTP 204 confirms deletion. HTTP 202 leaves completion unconfirmed. Never follow a write redirect or replay a request.

## Workspace Projects
- Infer the workspace from the Bitbucket origin when `--workspace` is omitted, except for `delete`, `permission` and `deploy-key`. Reject repository selectors.
- Select projects by key within a workspace. Never infer the key from a repository slug. Validate each key as a single path segment without trimming or rewriting it.
- Require HTTP 200 for each list page and lookup. Follow the supplied `next` links. Reject conflicting identities. Partial reads may omit the key.
- Create with POST and an explicit key and name. The CLI defaults to `is_private: true`. Require a direct HTTP 201 with the selected project.
- Cloud PUT can create a project. Confirm the exact key with a direct GET before PUT. Send `If-Match: *` and only the requested settings. Keep the key out of the body. Only HTTP 200 confirms an update. Report HTTP 201 as unexpected creation without rollback.
- Reject a successful write response if the key, project UUID or returned settings conflict with the requested changes or the original settings for omitted fields.
- Require an explicit workspace and key plus an exact `--confirm WORKSPACE/KEY` before deletion. Only a direct HTTP 204 confirms deletion. Never follow a write redirect or retry a write.

## Direct Repository and Project Permissions
- Require an explicit workspace and repository or project key on every permission command. Never infer a target from Git. Reject duplicate selectors across command levels. Select one principal kind and validate each identifier as a single URL segment.
- Use only `permissions-config/users` and `permissions-config/groups`. List the first page by default. Follow opaque `next` links with `--all`. Omit BBQL. Require HTTP 200 for each page and lookup. A direct permission of `none` says nothing about inherited access.
- Accept only an Atlassian account ID or brace-wrapped user UUID for `--user`. Match the selected field in the response. Compare `account_id` exactly and `uuid` case-insensitively. Ignore usernames, nicknames and display names. Only a normal `get` of `none` may omit the principal.
- Bitbucket resolves legacy usernames on the user path of repositories and projects. Before a user PUT or DELETE with an account ID without a colon, validate all input first. Send one GET to the exact grant path without following redirects. Require HTTP 200 with a valid grant and the exact `user.account_id`. Accept `none` with that identity. On failure, stop before mutation. Suggest the brace-wrapped user UUID unless the cause is a network error, HTTP 401, 429 or 5xx. Skip this GET for every other selector.
- Send one PUT with just `permission`. Accept `read`, `write` and `admin` for either scope. Only projects accept `create-repo`. Require HTTP 200 with the requested permission and principal. Reject conflicting resource or principal identities. Limit output to the permission, its type and selection identifiers.
- Require an exact confirmation of the scope, workspace, resource, principal kind and identifier before a bodyless DELETE. Only HTTP 204 confirms removal. Never follow a write redirect or retry a write.

## User SSH Keys and Deploy Keys
- Require an explicit user, repository or project. Keep the account ID or brace-wrapped account UUID separate from the SSH key UUID. Treat deploy key IDs as opaque URL segments. Never infer a key owner from Git.
- Accept one OpenSSH public key from a file or stdin. Check the Base64 payload, embedded algorithm, field lengths and key size before HTTP. Reject private keys and additional keys. Do not invoke SSH tools or inspect local SSH configuration.
- Require HTTP 200 on each read. Follow same-origin `next` links with `--all`. Check returned IDs, types and owner identifiers. Apply the size, comment and private key checks to input only, because Bitbucket can hold keys that the input rules reject. Replace control characters in text output. Exclude account details and links from output. Only JSON includes public key data. Omit server messages and input contents from errors.
- POST sends `key` and an optional `label`. Require HTTP 201 for user keys or HTTP 200 for deploy keys. Before a user PUT, read the key. If the key has a comment, send `label` and the public key line with this comment, because Bitbucket otherwise clears the comment. If the key has no comment, send only `label`. User PUT requires HTTP 200. Ignore surrounding whitespace when comparing the saved label and comment. Deploy keys have no update command, because Bitbucket rejects each change to a deploy key. Tell the user to delete the key and add it again.
- Require exact confirmation of the owner scope, target and key ID before a bodyless DELETE. Only HTTP 204 confirms deletion. Never follow redirects or retry writes.

## Repository Branches and Tags
- Keep `/refs/branches` and `/refs/tags` separate. Validate short Git names before the request. Never trim, normalize or decode a name. Append the whole name as one URL segment for lookup and deletion. Reject `;` in the name of a new ref, because Bitbucket then rejects each request with that name in the path.
- Require HTTP 200 on each read. Preserve API objects in JSON. Reject a conflicting ref type or name in the response. Partial reads can omit identity fields.
- Creation sends the exact name and an explicit `target.hash`. Only tag creation accepts `message`. Require a direct HTTP 201 with the requested name. Delete exactly one named ref and require a direct HTTP 204. Never follow a write redirect or retry the write.

## Repository and Workspace Webhooks
- Require an explicit target on every command. Use `-R WORKSPACE/REPO` or both `--workspace` and `--repo` for a repository. A lone `--workspace` selects the workspace. Never infer either component from Git.
- Address one hook by a hyphenated UUID. Accept optional braces and send the brace-wrapped UUID in one path segment. Reject a mismatched UUID or subject type.
- Accept a missing or null description in responses. Accept event keys outside the documented list if they have the form `subject:action` with lowercase letters and underscores. Such a hook must not hide the other hooks in a list. Limit only `--event` input to the documented keys. Accept a missing, null or non-boolean `skip_cert_verification` or `history_enabled` in the same way.
- Require HTTP 200 on every GET. Follow the supplied `next` links only with `--all`. Do not follow redirects, replay writes, visit callbacks or send test notifications.
- Create with an explicit URL, nonblank description, boolean active state and one or more distinct Cloud event keys. Require HTTP 201. An update replaces the selected events as a set and requires HTTP 200. Preserve the request order when sending events.
- GET the selected hook before every PUT, even if the request supplies all 4 settings. Never send a lookup before POST. Keep omitted values verbatim, including `active: false`. Leave out `description` if the lookup has none. Send only `url`, `description`, `active` and `events` on POST. Omit `secret` even if a read returns it. Cloud leaves a signing key unchanged when PUT omits the field.
- On PUT, also send `skip_cert_verification` and `history_enabled` with the booleans from the lookup. Bitbucket sets `skip_cert_verification` to false when PUT omits the field. Omit each field for which the lookup has no boolean.
- Ignore surrounding whitespace when comparing the returned description. Reject conflicting returned settings, including a change to `secret_set` when both the lookup and update return it. Also reject a returned boolean for `skip_cert_verification` or `history_enabled` that differs from the sent value. Accept a response without these 2 fields. Event order alone does not indicate a change.
- Restrict output to webhook metadata. Exclude URLs, links, secrets, `skip_cert_verification`, `history_enabled` and server error details. Require exact target and UUID confirmation plus a direct HTTP 204 for deletion.
- Redact descriptions in both output modes when the original or once-decoded text exposes a token, signing key or callback component. Check the submitted and returned settings and the lookup of an update. Never change the request body or fetch a hook solely for redaction.

## Commit History and Comparisons
- Fetch repository history across all refs unless the caller supplies one revision. For commit details, require a hexadecimal SHA-1 or prefix. Reject a returned hash that conflicts with the selector.
- Validate each short ref or hash before sending a comparison. Preserve Cloud's `SOURCE..DESTINATION` order. Append the entire revision or comparison as one encoded path segment. Pass `topic` only when explicitly set on diff or diffstat.
- Require HTTP 200 for each read. Use shared GET pagination for history and diffstat. Reject invalid result objects before writing output. Partial API responses can omit identity fields.
- Spool diff and patch responses as raw bytes regardless of content type. Preserve empty bodies, non-UTF-8 content and line endings. A failed download leaves stdout empty.

## Code Search
- `bb search code` uses `--workspace` or infers the workspace from the local Bitbucket origin. Search all accessible repositories in that workspace unless filters narrow the search.
- Send JSON to `POST /workspaces/{workspace}/codesearch`. Require a direct HTTP 200 with a `matched_files` array of objects. Keep the search term and the order of `and` and `or` arrays unchanged across pages.
- Return the first page by default. For a positive limit, set `config.max_results` to the remaining file count capped at 100. Stop at the limit or when `pagination.has_more` is false. Empty pages and `metadata.total_count` do not indicate completion.
- To continue, send the previous `id` as `request_id` and copy `pagination.next_cursor` verbatim. Reject missing or blank continuation values and repeated cursors before the next POST. A failed search emits no partial results. Keep `bb api --paginate` GET-only.
- Fail when `metadata.empty_result_cause.reason` is `REQUESTED_WORKSPACES_NOT_ACCESSIBLE`. Bitbucket sends this reason with HTTP 200 and no matches, but it did not search the workspace.

## Build and Release
- Cargo is the primary build surface.
- CI and release workflows build Rust artifacts named `bb`.
- CI checks the format, runs the tests and builds on Linux. It runs the tests and builds on macOS. It only builds on Windows, because the tests have not been checked there.
- The Linux CI job and each release build job set `BB_BUILD_DATE` to the current UTC time immediately before `cargo build`. The workflow checks that `bb version` reports that RFC 3339 timestamp in `built:`.
- Release workflow runs on version tag pushes matching `v*.*.*` and also supports manual `workflow_dispatch` with an explicit release tag.
- Release workflow publishes:
  - `linux_amd64` as `.tar.gz`
  - `linux_arm64` as `.tar.gz`
  - `macos_arm64` as `.tar.gz`
  - `windows_x64` as `.zip`
  - `windows_arm64` as `.zip`
- The release workflow builds the Linux binaries in the `rust:1-bookworm` container. It fails if a binary requires a glibc version later than 2.34. Both READMEs state this minimum version.
- Release workflow uploads `checksums.txt` for the published archives.
- Release workflow auto-publishes the GitHub Release after asset upload.
- Release builds derive the binary semantic version from the release tag via build-time version injection.
- After the release is published, the `sync-cargo-version` job writes the released version to `rust/Cargo.toml` and `rust/Cargo.lock`. It commits the change directly to `main`. It makes no commit if the version already matches.
- If `HOMEBREW_TAP_TOKEN` is configured, release workflow updates the `azyu/homebrew-tap` formula to the released version and checksums.
- Go build/test/release paths have been removed.
