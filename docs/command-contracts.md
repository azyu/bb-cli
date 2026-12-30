# Bitbucket CLI Command Contracts (Cloud MVP)

This document is the contract baseline for `bb` command behavior.

## Global

- Target: Bitbucket Cloud REST API
- Profile source: config file (`BB_CONFIG_PATH` override supported)
- Auth: per-profile token with optional Basic auth username (`--username` / `BITBUCKET_USERNAME`) and Bearer fallback
- Versioning: SemVer + short git hash build metadata (e.g. `0.0.1+abc1234`)
- In addition to the `bitbucket.org` examples below, `bb` infers the workspace and repository from these SSH origins. The `.git` suffix is optional for all supported origins. `bb` removes only one `.git` suffix, so `app.git.git` selects `app.git`. An `ssh://` URL can include a port, as in `ssh.bitbucket.org:22` or `altssh.bitbucket.org:443`.
  - `git@ssh.bitbucket.org:<workspace>/<repo>.git`
  - `ssh://git@ssh.bitbucket.org/<workspace>/<repo>.git`
  - `git@altssh.bitbucket.org:<workspace>/<repo>.git`
  - `ssh://git@altssh.bitbucket.org:443/<workspace>/<repo>.git`
  - `ssh://git@bitbucket.org/<workspace>/<repo>.git`
- Repo context inference: for repo-scoped commands, `--workspace`/`--repo` can be inferred from local Bitbucket `remote.origin.url` (`https://bitbucket.org/<workspace>/<repo>.git` or `git@bitbucket.org:<workspace>/<repo>.git`) when omitted
- Single-repository `repo` operations and `branch`, `tag`, `pr`, `pipeline`, `deployment` and `commit` accept `-R`/`--repository <workspace>/<repo>` before or after the command. It overrides Git inference and conflicts with `--workspace` and `--repo`. Use `repo list --workspace <workspace>` or specify the repository in the `api` endpoint.
- Profile selector: every command accepts global `--profile <name>`, before or after the subcommand (`bb --profile work pr list` and `bb pr list --profile work` are equivalent). It overrides the active profile for that invocation only. Two commands read it as their subject rather than as an override: `bb auth login` writes to it (falling back to `default`), and `bb auth switch` makes it active (required, missing value is a clap parse error)
- Root help behavior: `bb` and top-level `bb --help` print the same top-level help with a short quick-start block for auth and common PR flows (`pr create`, `pr comments`) plus a note about `--output json`
- `bb help` is a root-help alias and prints the same output as `bb`/`bb --help`
- Existing-PR commands under `bb pr` accept the pull request ID as positional `<id>` or `--id`; passing both in one invocation is an error
- Selected read commands support `--json-fields <comma-separated-fields>` as a client-side JSON projection helper; it only works with `--output json`
- For GET requests with `--all`, `--limit` or `api --paginate`, omit `--fields` or list positive selectors including `next` (for example, `--fields values.id,next`). A missing `next` selector or an exclusion fails before the request. This applies to `fields` in the endpoint query too. The CLI removes spaces around selectors in `--fields`. It sends an endpoint query unchanged, so ` next` with a space counts as missing there. Some `next` links omit `fields`. The CLI restores it, so that later pages contain the same fields.
- Absolute endpoints, pagination links and redirects must use the configured API scheme, host and effective port. The CLI only follows redirects that result in a read. `bb pipeline log` is the only exception to the origin rule. It can read an archived log from external storage without sending credentials.
- Output policy:
  - Human output for operator use (`table` or concise text)
  - JSON output for automation where supported
- Error policy:
  - HTTP failures preserve the status and reason. The CLI shows only short, safe messages from bounded responses. It adds a safe `error.code` in parentheses, for example `status 400: Bad Request (BRANCH_ALREADY_EXISTS)`. If it hides a server message, the error says so. For 429, it reports a numeric `Retry-After` delay in seconds or advises waiting if the delay is missing, invalid or contains the token. Check the result of a write before retrying.
  - A request without a response reports status 0. After the 30-second limit, the error names the timeout. If a write gets no response or HTTP 504, the error says that the write may have completed. Check the result before retrying.
  - Exit 0 means success or acceptance. For `pr merge`, check `state` before acting on completion. Exit 1 means runtime failure. Read stderr in text mode or `error.code` and `error.message` on stdout in JSON mode and `bb api`.
  - Parser errors exit 2 before any request. Errors go to stderr as text even when JSON is selected. Help exits 0.

## `bb auth`

### `bb auth login`
- Purpose: Save token/base URL into a named profile and set it active.
- Required inputs:
  - Prefer `--with-token` for stdin. Bare `--token` also reads stdin. The CLI accepts `--token <value>` and the `BITBUCKET_TOKEN` environment variable.
- Optional flags:
  - `--username` (Atlassian account email for Basic auth)
  - `--base-url` (default: `https://api.bitbucket.org/2.0`)
  - `--with-token` (read token from stdin)
  - `--keychain` (store the supplied token in macOS Keychain)
- Optional env:
  - `BITBUCKET_USERNAME` (same as `--username`)
- Auth behavior notes:
  - Personal API tokens support both Basic and Bearer. For Basic, supply the Atlassian account email with `--username` or `BITBUCKET_USERNAME`.
  - For Bearer, omit `--username` and unset `BITBUCKET_USERNAME`. Use Bearer for repository, project and workspace access tokens.
  - New profiles default to plaintext file storage. To migrate a file profile, repeat login with the same profile name, token, username if applicable, and `--keychain`. No other profile changes storage.
  - Keychain logins retain an existing base URL when omitted. Subsequent logins keep Keychain storage even without the flag. Log out before changing that base URL or returning to file storage.
- Output:
  - Human: profile name, token storage and auth mode
- Failure behavior:
  - Unsupported or unavailable Keychain -> exit 1 without falling back to plaintext
  - Missing token -> non-zero exit with actionable message
  - Config write failure -> non-zero exit

### `bb auth status [--verify]`
- Use the active profile unless `--profile <name>` selects another for this invocation. Both modes produce text only and leave the config unchanged.
- By default, show the local profile name, base URL, token storage, auth mode and token configuration state. Hide unsafe URLs. A blank file token reports `Token: not configured`. No HTTP request runs.
- `--verify` sends one bodyless `GET /user` to the selected profile's API base URL with its saved Basic or Bearer credentials. A direct HTTP 200 with a JSON account object (`user`, `app_user`, `team` or `account`) confirms only current-user access. Print the profile name and result without printing the account data.
- Runtime failures exit 1 with a diagnostic on stderr and no stdout.
  - A missing profile or inaccessible Keychain entry fails locally. Verification also fails locally for a blank token.
  - HTTP 401 means authentication was rejected or the token type is not supported here. Repository, project and workspace access tokens are not supported by `GET /user` but can still work on their own resources. HTTP 403 can indicate insufficient scope or an unsupported token type.
  - Report network failures separately. Reject redirects, other HTTP statuses, malformed responses and error objects. Omit server messages and request URLs.

### `bb auth list`
- Purpose: List saved profiles so the active one and the switch targets are visible without reading the config file.
- Optional flags:
  - `--output` (`table` default, or `json`)
- Output:
  - Table: one row per profile as `<marker> <name>  <auth mode>  <base URL>`, where the marker is `*` for the active profile and a space otherwise
  - JSON: an array of `{name, active, auth, username, base_url}` objects, where `auth` is `bearer` or `basic`
  - Rows are ordered by profile name in both modes
  - Both modes show `[redacted]` for a name, username or base URL that contains a control character or the file token of that profile
  - Both modes show `[redacted]` for an invalid base URL or one with embedded credentials, a query or a fragment
  - The command does not read the Keychain. It cannot detect a Keychain token in a name, username or base URL
  - Rows with a redacted name can look the same. Read the config file to find the original name
- Failure behavior:
  - No saved profiles -> non-zero exit with login guidance
  - Unsupported `--output` value -> non-zero exit

### `bb auth switch`
- Purpose: Change the active profile without re-supplying a token.
- Required inputs:
  - global `--profile <name>` (the profile to make active)
- Output:
  - Human: new active profile name
- Failure behavior:
  - Unknown profile -> non-zero exit with profile-not-found message, leaving the active profile unchanged
  - Missing `--profile` -> clap parse error
  - Config write failure -> non-zero exit

### `bb auth logout`
- Purpose: Remove a saved profile credential and clear/switch active profile.
- For a Keychain profile, remove only its entry. A missing entry permits local logout. If Keychain denies access, exit 1 and retain the profile.
- Optional flags: none
- Output:
  - Human: removed profile name; prints new active profile when one remains
- Failure behavior:
  - Not logged in and no profile selected -> non-zero exit with login guidance
  - Unknown profile -> non-zero exit with profile-not-found message
  - Config write failure -> non-zero exit

## `bb api`

### `bb api [flags] <endpoint>`
- Purpose: Direct REST call escape hatch for unsupported wrappers.
- Optional flags:
  - `--method` (default: `GET`)
  - `--input <path>` (`-` reads the request body JSON from stdin)
  - `--file <path>` (repeatable multipart upload with `--method POST`, see below)
  - `--branch <name>` and `--message <text>` (optional with `--file` on `/src` only)
  - `--paginate` (GET only, follow `next` links and merge `values`)
    - The first request uses `pagelen=50` for repository PR lists, workspace PR lists by user, repository PR activity and individual PR activity under the configured API base path. The CLI recognizes these routes with or without a single trailing slash in relative paths and absolute URLs. Other endpoints use `pagelen=100`.
    - If the endpoint includes `pagelen`, the CLI sends that value unchanged. Bitbucket can reject an oversized page with HTTP 400.
  - `--q`, `--sort`, `--fields`
- Output:
  - Pretty-printed JSON when the response `Content-Type` MIME subtype is `json` or ends with `+json`
  - Raw response body verbatim for any other content type (including a missing header); no trailing newline added
  - Empty response body -> no output
  - `--paginate` always merges `values` and prints JSON
  - The CLI prints responses without redaction. A response can contain credentials, such as pipeline variables or registry passwords. Check the output before you share or log it.
- Failure behavior:
  - API error -> non-zero exit with HTTP status
  - JSON content type with an undecodable body -> non-zero exit with `internal_error`
  - `--paginate` with `--input` or a non-GET method -> `invalid_input` before any request
  - Each page must be an object with a `values` array. Empty arrays are valid. Missing or invalid arrays produce `internal_error` and exit 1 without partial output.
  - Missing endpoint -> exit 1 with usage in the JSON `invalid_input` envelope

### `bb api --method POST --file`

Use a workspace ID and repository slug. Supply the endpoint relative to the API base URL or the full URL with the configured base prefix. Omit embedded query strings and fragments. The query flags still work. Use one `--file` per file.

```bash
bb api repositories/acme/widgets/src --method POST --file docs/guide.md=guide.md --branch docs --message "Update guide"
bb api repositories/acme/widgets/downloads --method POST --file app.zip --file checksums.txt
```

- `/src` creates one commit. Pass `REMOTE=LOCAL` with the repository path first. The first `=` separates the paths. The CLI sends the remote path literally, including an optional leading slash. Both `x` and `/x` refer to the same destination. Prefer `x`, because Git Bash on Windows rewrites arguments that start with `/`. A path that starts with a drive letter, such as `C:/docs/a.md`, is invalid. Use a short Git branch name or omit `--branch` for the main branch. A branch name that does not exist creates a new branch from the main branch. The CLI preserves nonblank commit messages, including newlines. Each upload writes a regular file. It does not preserve executable or symlink attributes.
- `/downloads` takes a local path alone. The CLI repeats the `files` part with each file’s basename. Bitbucket replaces an existing download of the same name. Repository Downloads are separate from pipeline step artifacts.
- Use readable regular files on disk. The CLI opens all files before sending any data. It sends each file up to the size it had when opened, so later appends are not included. A bare `-` cannot supply file contents. Remote paths and local basenames must exclude double quotes, backslashes and control characters. Empty, `.` and `..` path components and duplicate destinations are invalid.
- Missing files, invalid values, unsupported endpoints or methods, and combinations with `--input` or `--paginate` fail before HTTP. Runtime errors exit 1 with the usual JSON envelope.
- Only an HTTP 201 from the POST confirms success. Empty responses print nothing on stdout. Nonempty responses follow the content type rules above. The CLI never follows a redirect or retries an upload. It stops waiting after 1 hour. If the request ends without a response, the error says that the upload is not confirmed. The connection may have failed, or the server may have rejected it because of its size. The CLI cannot show the HTTP status if the connection closes during the upload. Check the repository before resubmitting an unconfirmed write.
- After a successful `/src` upload, the CLI writes one line to stderr. The line shows the commit hash from the `Location` header. If the header is missing or is not a commit URL on the API origin, the line says that Bitbucket reported no commit. The CLI writes the line even if it then fails to read the response body. An upload of unchanged content creates an empty commit. `/downloads` writes nothing to stderr.

## `bb repo`

### `bb repo list`
- Purpose: List repositories in a workspace.
- Required flags:
  - `--workspace` unless it can be inferred from local Bitbucket `remote.origin.url`
- Optional flags:
  - `--output` (`table` default, `json`)
  - `--all` (follow pagination)
  - `--q`, `--sort`, `--fields`
  - `--json-fields` (requires `--output json`)
- Output:
  - `table`: `SLUG`, `FULL_NAME`
  - `json`: array of repository objects
- Failure behavior:
  - Missing workspace -> non-zero exit
  - Unsupported output -> non-zero exit

### Single-repository commands

Select the repository with `-R WORKSPACE/REPO` or both `--workspace` and `--repo`. Supply the complete target explicitly for `repo create`, `repo delete`, `repo permission` and `repo deploy-key`. For `get`, `update` and both `fork` commands, missing components come from the local Bitbucket origin. `repo list` still takes only the workspace.

Use ASCII letters, digits, `-` or `_` in workspace IDs. Use a [Cloud slug](https://support.atlassian.com/bitbucket-cloud/kb/what-is-a-repository-slug/) for the repository and `--name`. A slug also allows `.` and has a 62-character limit. Exclude `.` and `..`. A leading, trailing or repeated hyphen is valid only in a slug made entirely of hyphens.

| Command after `bb repo` | Behavior |
|---|---|
| `get` (alias `view`) | Read the selected repository. Use `--fields` for a partial response. |
| `create` | Create a Git repository at the explicit target. If you omit `--project-key`, Bitbucket selects the oldest project in the workspace. |
| `update` (alias `edit`) | Supply at least one change. Use `--name SLUG` to rename the repository and change its URL. Pass `--description ""` to clear the description. Omitted settings stay unchanged. |
| `delete --confirm WORKSPACE/REPO` | Repeat the exact explicit target, for example `bb repo delete -R acme/obsolete --confirm acme/obsolete`. Deletion is irreversible and runs without a prompt. The token needs `read:repository:bitbucket` and `delete:repository:bitbucket`. Forks remain intact. |
| `fork create --name SLUG` | Select the parent with the repository flags. Choose a different name in the same workspace, for example `bb repo fork create -R acme/widgets --name widgets-fork`. [Cloud limits new forks to the parent workspace](https://support.atlassian.com/bitbucket-cloud/docs/fork-a-repository/) as of July 1, 2026. A new fork can answer HTTP 403 or 404 for about 1 second after its creation. An HTTP 404 in this period does not show that the fork is missing. Wait and read it again before you create another fork. |
| `fork list` | List every fork Bitbucket returns for the selected parent. The CLI does not filter results by workspace. The first page is the default. Use `--all` to follow `next`. The query flags and output formats match `repo list`. |

- `create`, `update` and `fork create` take `--description`, `--project-key` and either `--public` or `--private`. New repositories and forks default to private. The parent’s policy can prevent a public fork.
- `get`, `list` and `fork list` accept `--output json --json-fields` with `description`, `full_name`, `is_private`, `links`, `mainbranch`, `name`, `project`, `scm`, `slug`, `updated_on` or `uuid`.
- Single-object commands default to `--output text`. Details include the full name, visibility, description, project, main branch and web URL when available. JSON preserves the API object. For a fork, the CLI adds `location` when the response has a safe `Location` header. It never fetches that URL. The CLI omits links with credentials, the configured token, a query or a fragment. For a confirmed update, the CLI omits `Location`, because Bitbucket sends an address that returns HTTP 410 after a rename. The full name shows the new slug.
- Deletion first reads the target. The CLI then sends DELETE with the UUID from that response. It skips DELETE if the lookup fails, redirects, has no UUID or identifies a different repository. Bitbucket [resolves `NAME.git` to `NAME`](https://jira.atlassian.com/browse/BCLOUD-23982), so a DELETE by name can remove the wrong repository.
- Only HTTP 204 confirms deletion. Text names the deleted repository. JSON for the example above is `{"workspace":"acme","repo":"obsolete","action":"deleted","ok":true}`.
- A missing `--confirm` or fork `--name`, conflicting flags or `-R` with `repo list` exits 2. An invalid name, missing explicit target, mismatched confirmation, empty update or unsupported output exits 1 before HTTP.
- Lookup and fork pages require HTTP 200. Creation requires HTTP 200 for a repository or HTTP 201 for a fork. An update first checks the exact target with GET. The CLI skips PUT if the lookup fails, redirects or identifies a different repository. PUT sends `If-Match: *`. Only HTTP 200 confirms an update. If the visibility changes without a visibility flag, the CLI reports an unexpected response and exits 1. If PUT returns HTTP 201, the CLI reports that Bitbucket created a repository and exits 1.
- API failures, conflicting identities and unexpected statuses exit 1. HTTP 202 means the server accepted the request without confirming completion. Check the repository before retrying. The CLI never follows write redirects, polls or retries.

## `bb project`

Use `--workspace ID` or a brace-wrapped workspace UUID. Except for `delete`, `permission` and `deploy-key`, the CLI can infer the workspace from the local Bitbucket origin. Project commands reject `-R` and `--repo`. Use the exact project key from `list`. The CLI accepts ASCII letters, digits, `-`, `_`, `.` and `~` in keys. Empty keys, `.` and `..` are invalid.

| Command after `bb project` | Behavior |
|---|---|
| `list` | Show the first page with columns `KEY`, `NAME` and `VISIBILITY`. Use `--all` to follow `next` or `--output json` for an array of projects. |
| `get KEY` (alias `view`) | Show the selected project. |
| `create --key KEY --name NAME` | Create a private project unless `--public` is set. HTTP 201 confirms creation. |
| `update KEY` (alias `edit`) | Supply at least one change. `--name` changes the display name. The key stays the same. Omitted settings stay unchanged. |
| `delete KEY --workspace ID --confirm ID/KEY` | Delete an empty project without prompting. Repeat the exact target, as in `bb project delete OLD --workspace acme --confirm acme/OLD`. Deletion is irreversible. |

- `list` and `get` accept `--fields` for API partial responses. With `--all`, include `next` without exclusions. For local projection, use `--output json --json-fields` with `created_on`, `description`, `enforced_signed_commits`, `has_publicly_visible_repos`, `is_private`, `key`, `links`, `name`, `owner`, `type`, `updated_on` or `uuid`.
- `create` and `update` accept `--description` and either `--public` or `--private`. Use `--description ""` to clear the description. A private project cannot contain public repositories.
- Single-project commands default to `--output text`. Details include the workspace, key, name, visibility, description and web URL when available. JSON preserves the API object. On HTTP 204, deletion prints the target or JSON such as `{"workspace":"acme","key":"OLD","action":"deleted","ok":true}`.
- An update checks the key with GET first. A missing, redirected or conflicting result stops the update. PUT sends `If-Match: *`. HTTP 200 confirms an update. HTTP 201 means Bitbucket created a project. The CLI reports the creation and exits 1. Inspect the project before retrying.
- Missing required arguments, conflicting visibility flags and repository selectors exit 2. Invalid keys, blank names, empty updates, missing explicit deletion workspace and mismatched confirmation exit 1 before HTTP. Unexpected statuses, conflicting project identities and conflicting returned settings exit 1. The CLI never follows write redirects or retries a write.

## `bb repo permission` and `bb project permission`

These commands address direct grants only. A user can retain access through group membership or an inherited grant after `remove` or a result of `none`.

- For a repository, supply `-R WORKSPACE/REPO` or both `--workspace` and `--repo`. A brace-wrapped UUID can replace either slug.
- For a project, supply `--workspace WORKSPACE --key KEY`. Use the exact project key. Both scopes require an explicit target even inside a clone.
- For a single grant, pass exactly one of `--user ID` or `--group SLUG`. Use a case-sensitive Atlassian account ID (1–128 ASCII letters, digits, `-` or `:` with at least one letter or digit) or a brace-wrapped user UUID. UUID comparisons ignore case. The CLI does not resolve usernames, nicknames or display names.
- Use a group slug without the workspace prefix. Slugs allow ASCII letters, digits, `_`, `.` and `-`. Empty strings, `.` and `..` are invalid. In a workspace with user management at admin.atlassian.com, the slug is the group UUID without braces. Bitbucket rejects a group name there with HTTP 400.

| Action | Behavior |
|---|---|
| `list --users` or `list --groups` | Return the first page or use `--all` to follow `next`. The API has no BBQL support. |
| `get` | Read one direct permission. HTTP 200 with `none` means no direct grant. HTTP 404 remains an error. |
| `set --permission LEVEL` | Grant or replace `read`, `write` or `admin`. Projects also accept `create-repo`. Use `remove` to revoke a grant. |
| `remove --confirm SCOPE/WORKSPACE/RESOURCE/KIND/ID` | Repeat the exact target. Use `repo` or `project` for the scope and `user` or `group` for the kind. The CLI sends DELETE without another prompt. |

```bash
bb repo permission list -R acme/widgets --users --all --output json
bb repo permission get -R acme/widgets --user 557058:ba8948b2-49da-43a9-9e8b-e7249b8e324a
bb project permission set --workspace acme --key APP --group devs --permission create-repo
bb project permission remove --workspace acme --key APP --group devs --confirm project/acme/APP/group/devs
```

For `set` and `remove`, an account ID without a colon can look like a username, and Bitbucket resolves usernames on this path. The CLI first reads the exact grant with `read:repository:bitbucket` or `read:project:bitbucket`. Only a direct HTTP 200 with a matching `user.account_id` permits the write. This includes a grant of `none` with a matching ID. A missing identity, conflict, redirect or failed read stops the command before any change. Use the brace-wrapped user UUID if the CLI cannot verify the ID. All other selectors skip this lookup.

- Lists default to `--output table` with `USER` or `GROUP` and `DIRECT_PERMISSION`. Other actions default to `--output text` with the full target. Removal warns that inherited access can remain.
- `--output json` returns an array for lists or one object for `get` and `set`. The CLI keeps `permission`, the returned `type` and selection identifiers under `user` (`account_id` or `uuid`) or `group` (`slug`). Only `get` accepts a `none` response without a principal. The removal example returns `{"workspace":"acme","key":"APP","group":"devs","action":"removed","ok":true}`. Repository results use `repo` in place of `key`.
- Use an administrator's personal API token. Repository, project and workspace access tokens cannot query or change grants. HTTP 403 reports the relevant token scopes. Check the administrator's access as well.
- Missing principal flags, ambiguous selectors or missing `--confirm` exit 2. Missing explicit scope values, unsafe identifiers, invalid levels or mismatched confirmation fail before HTTP. Runtime failures exit 1. GET and PUT require HTTP 200. PUT must confirm the selected principal and level. Only HTTP 204 confirms removal. HTTP 204 does not prove that a direct grant existed. Check the direct grant before retrying a failed write.

## `bb ssh-key`, `bb repo deploy-key` and `bb project deploy-key`

Specify the owner on every command, even inside a clone. Use the key identifier from the matching `list`. Repeat each identifier exactly, including braces, in `--confirm`.

| Command | Owner | Key identifier | Delete confirmation |
|---|---|---|---|
| `bb ssh-key` | `--user ACCOUNT` with an Atlassian account ID or brace-wrapped account UUID | Hyphenated key UUID with optional braces | `user/ACCOUNT/UUID` |
| `bb repo deploy-key` | `-R WORKSPACE/REPO` or both `--workspace` and `--repo` | Deploy key ID | `repo/WORKSPACE/REPO/ID` |
| `bb project deploy-key` | `--workspace WORKSPACE --key KEY` | Deploy key ID | `project/WORKSPACE/KEY/ID` |

Account IDs allow 1–128 ASCII letters, digits, `-` or `:` with at least one letter or digit. A workspace or repository slug can also be a brace-wrapped UUID. Supply a project key literally. Deploy key IDs allow ASCII letters, digits, `-`, `_`, `.` and `~` except for `.` and `..`.

| Action | Behavior |
|---|---|
| `list [--all]` | Return the first page by default. Follow `next` with `--all`. The default table shows `UUID` or `ID`, `LABEL` and `COMMENT`. JSON returns an array. |
| `get KEY_ID` (alias `view`) | Read one public key. |
| `add --input FILE [--label TEXT]` | Use `-` for stdin. Send the public key line and optional label. Adding a user key requires HTTP 201. Adding a repository or project deploy key requires HTTP 200. |
| `update KEY_ID --label TEXT` (alias `edit`) | Change the label of a user key. The CLI reads the key first and sends its comment again, because Bitbucket otherwise clears the comment. Repositories and projects have no update command, because Bitbucket cannot change a deploy key. To change the label or comment of a deploy key, delete the key and add it again. `add` rejects some stored keys. Add and test a new key before you delete such a key. |
| `delete KEY_ID --confirm TARGET/KEY_ID` | Delete the confirmed key without a prompt. Only HTTP 204 confirms deletion. For example, `bb repo deploy-key delete 25 -R acme/widgets --confirm repo/acme/widgets/25 --output json` returns `{"target":"repo/acme/widgets/25","action":"deleted","ok":true}`. |

- Supply one UTF-8 OpenSSH public key line up to 64 KiB, including any final LF or CRLF. Use Ed25519, ECDSA, RSA or DSA. The optional comment follows the Base64 field. Labels are nonblank single-line strings. Never supply private key material. These rules apply to input. Lists and reads also show stored keys that they reject, such as a short RSA key.
- Single-key commands default to `--output text`. Text includes the target, key identifier and available metadata. For reads and saves, `--output json` keeps the identifier, `type`, `label`, `comment`, `key`, `fingerprint` and timestamps when available. JSON can contain the public key. Text output replaces control characters in stored labels and comments with spaces. Neither mode prints server errors verbatim.
- Missing required arguments, conflicting selectors and unsupported actions exit 2. Invalid targets, IDs, public input and confirmations exit 1 before HTTP. Reads and updates require HTTP 200. A redirect, access denial, conflicting response or unexpected status exits 1 without partial results. Inspect the key before retrying an unconfirmed write.

## `bb branch` and `bb tag`

These commands operate on Bitbucket Cloud. A branch and a tag can share a name. Select the repository with `-R <workspace>/<repo>`, `--workspace` and `--repo`, or the local Bitbucket origin.

Pass the exact short [Git ref name](https://git-scm.com/docs/git-check-ref-format) as one argument. For example, use `feature/one`. Omit `refs/heads/` and `refs/tags/`. The CLI encodes `/`, `#` and `%` for the URL. Pre-encoding `/` as `%2F` selects a name containing the literal characters `%2F`. Branch names cannot start with `-` or equal `HEAD`. `create` rejects a name that contains `;` before HTTP. Bitbucket can create such a ref, but it then answers HTTP 400 to each request with `;` in the path. `get`, `delete` and `bb commit list --revision` therefore fail for an existing ref with `;`. Use `git push --delete` to remove it.

| Command after `bb branch` or `bb tag` | Behavior |
|---|---|
| `list` | Show the first page. Use `--all` to follow every `next` link. Pass `--q`, `--sort` and `--fields` to Bitbucket. Include `next` in `--fields` with `--all`. |
| `get <NAME>` (alias `view`) | Read one branch or tag. Use `--fields` to request selected API fields. |
| `create <NAME> --target <REVISION>` | Send the revision as `target.hash`. Use a commit hash or a short ref name. Bitbucket resolves the revision. Only `bb tag create` accepts `--message <TEXT>`. Bitbucket supplies a default annotation for an omitted or empty message. |
| `delete <NAME>` | Delete one branch or tag without prompting. Verify the repository, command and name first. |

- Lists default to `--output table` with `NAME` and `TARGET` (the commit hash). Missing fields display as `-`. `--output json` returns an array of API objects, including `[]` for an empty page.
- Other actions default to `--output text`. Lookup and creation show the ref name and any returned target hash, tag message and URL. JSON preserves the API object. Creation requires HTTP 201 with the requested name.
- Deletion requires HTTP 204. Text identifies the deleted ref and repository. For `bb branch delete feature/one -R acme/widgets --output json` the result is `{"workspace":"acme","repo":"widgets","type":"branch","name":"feature/one","action":"deleted","ok":true}`. A tag has `"type":"tag"`.
- An omitted name or target, an extra name, conflicting selectors or a flag on the wrong command exits 2. Invalid names, invalid revisions and unsupported output formats exit 1 before HTTP. A missing ref, duplicate name in the same namespace, protected ref, malformed response or unexpected status exits 1. Writes never follow redirects. Check the ref before retrying an unconfirmed write.

## `bb webhook`

Choose a target for every command. Use `-R WORKSPACE/REPO` or both `--workspace ID` and `--repo SLUG` for one repository. Use `--workspace ID` alone for hooks installed on the workspace. Those hooks receive events from all its repositories. You can also use a brace-wrapped workspace UUID. Supply each selector and `--profile` at most once. The CLI never infers webhook targets from Git. Only workspace owners can install workspace webhooks.

| Command after `bb webhook` | Behavior |
|---|---|
| `list` | Show the first page. Add `--all` to follow `next`. The default table shows `UUID`, `ACTIVE`, `EVENTS` and `DESCRIPTION`. JSON returns an array. |
| `get UUID` (alias `view`) | Show one hook. Use the hyphenated UUID from `list`, with or without braces. |
| `create --url URL --description TEXT --active true\|false --event KEY` | Register a webhook without a signing key. Choose the active state explicitly. Repeat `--event` for each subscription. |
| `update UUID` (alias `edit`) | Change at least one setting. A single `--event` replaces the entire list with that event. Repeat the flag to select multiple events. Omitted settings and the signing key stay unchanged. |
| `delete UUID --confirm TARGET/UUID` | Repeat `WORKSPACE/UUID` or `WORKSPACE/REPO/UUID` exactly, including any braces. Deletion runs without a prompt. |

- Supply an absolute HTTP or HTTPS callback URL without user credentials, whitespace or a fragment. Bitbucket checks public reachability. The CLI never contacts the callback. Keep credentials out of arguments and descriptions.
- Use a nonblank description without control characters. Specify each Cloud event key once, for example `--event repo:push --event pullrequest:created`. Bitbucket publishes the available keys without authentication. Run `curl "https://api.bitbucket.org/2.0/hook_events/repository?pagelen=100"`, or use `workspace` in place of `repository`. `bb api` cannot read this list with an API token, because Bitbucket answers HTTP 403 to it. `--event` accepts the 29 keys of the workspace list from December 2026. The repository list had 24 of them. A hook can have a newer key. An update without `--event` keeps that key. Use `bb api` with `--method PUT` to select it. Bitbucket checks target permissions and event availability.
- Single-hook commands default to `--output text`. For `get`, `create` and `update`, `--output json` returns `uuid`, `description`, `active` and `events`, plus `subject_type` and `secret_set` when present. A missing description is `null` in JSON and empty in text. Neither output format includes the callback URL, signing key or links. Responses of repository and workspace webhooks had `subject.type` and no `subject_type` field (checked 2026-12-29 and 2026-12-30). The output then has no `subject_type`. Deletion returns the target and UUID, with `"action":"deleted"` and `"ok":true` in JSON.
- Treat descriptions as public labels. Both output modes show `[redacted]` when a description contains a URL, control character, profile token, returned signing key or sensitive callback detail. The CLI checks the original description and a copy after one round of percent decoding. Redaction affects only the displayed description.
- The CLI checks callback credentials, the host, individual path segments and query values in their original and decoded forms. Host matching ignores ASCII case. A `+` stays literal in credentials and paths. In query values, the CLI checks both a literal `+` and a space. It checks bare query tokens without `=` and skips parameter names and blank values. If the CLI cannot inspect a callback URL, it hides the description.
- Creation and updates check the submitted URL even if the response omits it. Updates also check the URL and signing key from the existing GET response. These checks add no requests.
- Bitbucket sets `skip_cert_verification` to false when PUT omits the field (checked 2026-12-29 for repository webhooks and 2026-12-30 for a workspace webhook). An update therefore sends `skip_cert_verification` and `history_enabled` with the booleans from the GET response. It omits a field that is not a boolean there. An update exits 1 if the response returns a different boolean than the CLI sent. The CLI has no flags for these 2 settings and does not print them. If you use `bb api` with `--method PUT`, supply them yourself.
- Every update reads the hook before PUT, even if you supply all 4 settings. A concurrent edit can change the settings between these requests. Check the hook before retrying a failed write. Reads and updates require HTTP 200, creation requires HTTP 201 and deletion requires HTTP 204. The CLI never follows webhook redirects or retries writes.
- Missing required options, invalid booleans and conflicting selectors exit 2. Invalid targets, UUIDs, settings, output formats and confirmations exit 1 before HTTP. Malformed responses, unexpected statuses and permission errors exit 1. Diagnostics omit server response bodies.

## `bb search`

### `bb search code <TERM>`

- Search accessible repositories in the workspace. Pass `--workspace <ID>` or use the workspace from the local Bitbucket origin. The command rejects `-R` and `--repo`. A repository filter can narrow the search.
- Supply a nonblank search term of at most 1024 characters. Quote terms with spaces. The CLI preserves whitespace. For a term that starts with a hyphen, use the option terminator, as in `bb search code --workspace acme -- --verbose`.
- `--filters <JSON>` accepts one [Bitbucket code search filter](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-workspaces/#api-workspaces-workspace-codesearch-post). Use a string `attribute` and one nonblank string value for `eq` or `wildcard`. For example, `--filters '{"attribute":"path","wildcard":"src/*.rs"}'` matches paths under `src/`.
  - `eq` accepts `repository`, `path`, `language`, `extension` (without a leading dot) and `project`. `wildcard` accepts only `repository` and `path`.
  - Use nonempty `and` or `or` arrays and single-filter `not` objects up to 3 levels deep. The CLI keeps the order of each array.
  - Bitbucket searches the default branch and includes forks. Use `{"attribute":"branches","eq":"true"}` for all indexed branches. Use `forks` with `eq` set to `"true"` for forks only or `"false"` to exclude forks. Each of these filters must stand alone.
- The default is the first page (up to 50 files). Pass `--all` to follow every cursor or `-L, --limit <N>` for at most N files across pages. The CLI stops as soon as it reaches the limit.
- `--output table` (default) shows `PATH`, `LINES`, `REF` and `URL`. Each chunk contributes its matched line numbers or its inclusive line range when the markers are empty. `REF` shows the branch or tag when available, then falls back to the commit hash. An empty result prints `No matching files.`
- `--output json` returns the original file objects in order, including `matched_chunks`. An empty search result is `[]`. A file can have `language: null` or no branch information.
- The command exits 1 when Bitbucket reports that code search cannot access the workspace. Repository commands can still work in that workspace.
- Blank or overlong terms, invalid filters, missing or unsafe workspace IDs and unsupported output formats exit 1 before HTTP. A missing term, a nonpositive limit or `--all` with `--limit` exits 2. HTTP failures and malformed pages exit 1 without partial results. If another page is needed, a missing request ID or a missing or repeated cursor also exits 1.

## `bb snippet`

All snippet commands accept `--workspace <workspace>` and fall back to the workspace in the Bitbucket Git origin. They reject `-R` and `--repo`. A snippet ID is one nonempty URL segment containing ASCII letters, digits or `- _ . ~ { }`. Reject `.` and `..` before sending a request.

### `bb snippet list`

- `GET /snippets/{workspace}` returns the first server page by default. `--all` follows the API's `next` links.
- `--role owner|contributor|member` filters by the caller's role. The endpoint has no `--q`, `--sort` or `--fields` flag.
- `--output table` (default) shows `ID`, `TITLE` and `VISIBILITY`. `--output json` prints an array.
- Bitbucket answers HTTP 200 with a text notice in `values` for a workspace on the Free plan, because that plan does not support snippets. If a value is not an object, the command exits 1 without partial output. The error shows the text of the notice.

### `bb snippet get <id>` (alias `view`)

- `GET /snippets/{workspace}/{encoded_id}` returns metadata. `--fields` passes through to the API.
- `--output text` (default) shows the ID, title, visibility, web link and file names when available. `--output json` prints the API object.
- Both `list` and `get` accept `--json-fields` with `--output json`. The local projection allows `created_on`, `creator`, `files`, `id`, `is_private`, `links`, `owner`, `scm`, `title`, `type` and `updated_on`.

### `bb snippet file <id> <path>`

- `GET /snippets/{workspace}/{encoded_id}/files/{path}` follows a same-origin redirect to the pinned revision. Use a relative path with `/` between components. Empty components, `.`, `..`, backslashes and control characters are invalid.
- Stdout receives the original bytes, including for JSON files, with no extra newline. Download errors go to stderr. There is no `--output` flag.
- All three read commands require `read:snippet:bitbucket`.

### `bb snippet create --file <path> [--file <path> ...]`

- `POST /snippets/{workspace}` sends multipart form data. Each `--file` adds a `file` part named after the local file's basename. At least one file is required.
- `--title` supplies the optional `title` field. The form always sends `is_private=true` unless `--public` sets it to `false`. Anyone can read a public snippet.

### `bb snippet update <id>` (alias `edit`)

- `PUT /snippets/{workspace}/{encoded_id}` requires at least one change. Use `--title`, `--public` or `--private` for metadata. Omitting both visibility flags leaves visibility unchanged. The flags conflict with each other.
- `--file <path>` adds or replaces a file. `--remove-file <name>` sends a `files` field with no corresponding `file` part. Both flags are repeatable. File changes use multipart form data with optional `title` and `is_private` fields. Metadata-only changes use JSON.
- Both `create` and `update` reject missing or unreadable uploads and duplicate target names before sending a request. Each file needs a UTF-8 name. Removal paths follow the same rules as `snippet file`.
- Both commands print the workspace and snippet details by default (`--output text`). `--output json` returns the API object. Grant both `read:snippet:bitbucket` and `write:snippet:bitbucket`.

### `bb snippet delete <id>`

- `DELETE /snippets/{workspace}/{encoded_id}` deletes the entire snippet without a confirmation prompt. Check the workspace and ID first.
- Only HTTP 204 confirms deletion. The CLI never follows a redirect for this request. `--output text` (default) prints the deleted ID and workspace. `--output json` prints `{"workspace":"acme","id":"B4","action":"deleted","ok":true}` for snippet `B4` in `acme`.
- HTTP 403 preserves the status and safe error summary and adds the required `delete:snippet:bitbucket` scope. Other errors follow the global error policy.

## `bb version`

### `bb version` / `bb --version` / `bb -v`
- Purpose: Show build metadata for traceability.
- Output:
  - `bb version <semver+short-hash>`
  - `commit: <short-hash|unknown>`
  - `built: <RFC3339 timestamp|unknown>`
- Behavior note:
  - Running `bb` with no args also prints the current version in help output.

## `bb skill`

### `bb skill`
- Purpose: Print the agent skill for coding agents (Claude Code, Codex, and similar) to stdout.
- Output:
  - Markdown with YAML frontmatter (`name: bitbucket-cli`, `description`), compiled into the binary from `rust/bb-core/src/SKILL.md`, so it matches the installed `bb` version.
- Behavior note:
  - Print only. `bb` does not install the skill into any agent directory.

## `bb pr`

Naming rule: prefer Bitbucket API-aligned names (`get`, `update`, `request-changes`, `remove-request-changes`). GitHub CLI aliases accepted: `view`→`get`, `edit`→`update`, `close`→`decline`, `checks`→`statuses`.

### `bb pr list`
- Purpose: List pull requests for a repository.
- Required flags:
  - `--workspace`, `--repo` unless inferred from a [supported Git origin](#global)
- Optional flags:
  - `--output` (`table` default, `json`)
  - `--all` requests 50 PRs on the first page and follows every `next` link.
    - When stderr is a TTY, page progress is rewritten on stderr; non-TTY execution remains quiet
  - `-L`, `--limit <N>` returns up to N PRs across pages. The first request uses N as the page size within the range 10–50. For example, `--limit 51` can return 50 PRs from the first page and 1 from the next. N must be positive. This option conflicts with `--all`.
  - `--state <STATE>` accepts `OPEN`, `MERGED`, `DECLINED` or `SUPERSEDED` (case-insensitive). Repeat the flag to match any listed state, for example `--state MERGED --state SUPERSEDED`. The CLI sends each value in input order. Without `--state` and `--q`, Bitbucket returns open PRs, even with `--all`.
  - `--q <FILTER>` accepts a Bitbucket filter expression. With `--state`, a PR must match one of the states and the filter. Without `--state`, the filter searches every state. Add `--state OPEN` for open PRs only.
  - `--sort`, `--fields`
  - `--json-fields` (requires `--output json`)
- Output:
  - `table`: summary line (`Showing <n> [of <total>] [<state>] pull requests in <workspace>/<repo>`) and columns `ID`, `TITLE`, `BRANCH`, `CREATED AT` (relative time). The summary names the state only for a single filter.
    - ANSI color is enabled for terminal output; control with `BB_COLOR=always|never` or `NO_COLOR=1`
  - `json`: array of pull request objects
- Failure behavior:
  - Missing required flags -> non-zero exit
  - A blank or unknown `--state` value exits 1 before any request. Use a separate flag for each state.
  - Zero `--limit` or combining `--limit` with `--all` -> non-zero exit before any API request
  - Unsupported output -> non-zero exit

### `bb pr create`

- Supply `--title`, `--source <branch>` and `--destination <branch>`. Both branch names are required, including for forks.
- Select the destination repository with `-R <workspace>/<repo>` or `--workspace` and `--repo`. Without `--source-repo`, missing values come from the local Bitbucket origin. With `--source-repo`, supply both values, because the origin of a fork checkout is the fork.
- For a fork, pass `--source-repo <workspace>/<repo>` to identify the repository that contains the source branch. Otherwise both branches belong to the destination repository. Bitbucket checks the relationship between repositories. A detached fork cannot open a new PR against its former parent. Use ASCII letters, digits, `-` or `_` in the workspace ID. The repository slug also allows `.` and has a 62-character limit. Neither `.` nor `..` is a valid slug.
- Add `--draft` to create a draft. Repeat `--reviewer <UUID>` once per Bitbucket user. Use hyphenated UUIDs with or without braces. The CLI sends a repeated UUID once, ignoring case and braces. Without `--reviewer`, the CLI sends no reviewers. Do not rely on Bitbucket to add the default reviewers. List them with `bb api repositories/<workspace>/<repo>/effective-default-reviewers --paginate`. Bitbucket rejects the PR author as a reviewer. You can combine all three options.
- `--description` (alias `--body`) sets the PR description. `--close-branch` requests deletion of the source branch after merge.
- `--output text` (default) prints the created PR summary and URL when available. `--output json` prints the API response as received. Bitbucket can omit the reviewer list from this response.
- Before the POST, the CLI looks for an open PR in the destination repository with the same source repository, source branch and destination branch. If one exists, the command creates nothing and exits 1. The `invalid_input` error shows the PR ID, its URL and the matching `bb pr update` command. Branch names are case-sensitive. A failed lookup exits 1 without the POST. The lookup needs `read:pullrequest:bitbucket`.
- Warning: Bitbucket overwrites an open PR when a POST repeats its branches. If a PR opens between the lookup and the POST, its title, description, draft state and `close_source_branch` take the new values or their defaults.
- Success requires HTTP 201 and a positive pull request ID. Any other response exits 1. Redirects are not followed. Check the open pull requests before a retry.
- A missing or blank required value, a missing destination with `--source-repo`, malformed source repository, invalid reviewer UUID or unsupported output exits 1 before any request. Repeating `--source-repo` or combining `-R` with `--workspace` or `--repo` exits 2. Server rejection exits 1 with an API error.

### `bb pr merge`
- Purpose: Merge a pull request.
- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
  - pull request ID via positional `<id>` or `--id`
- Optional flags:
  - `--message` (merge commit message)
  - `--strategy` accepts `merge_commit`, `squash`, `fast_forward`, `squash_fast_forward`, `rebase_fast_forward` or `rebase_merge` (case-insensitive). Omit the flag to use Bitbucket's default. Merge queues support only `merge_commit`, `squash` and `rebase_merge`.
  - `--close-branch` (delete source branch after merge)
  - `--output` (`text` default, `json`)
- Output:
  - HTTP 200 exits 0 only for the requested PR with `state: "MERGED"`. Text shows the merged PR summary and URL when available. JSON returns the merged pull request object.
  - HTTP 202 exits 0 for acceptance only. Text shows `Merge pending for PR #<id>` and `Status: <url>` when available. JSON returns `{"id":42,"state":"PENDING","status_url":"/tasks/123"}` with the requested PR number and the `Location` header, or `null` for a missing or unsafe link. The response body may be empty.
  - The CLI neither polls nor resubmits the merge. Check the status before acting on completion.
- Failure behavior:
  - An unconfirmed 200 or a status other than 200 or 202 (including 409) exits 1. Text errors go to stderr. JSON errors use the `api_error` envelope on stdout.
  - Missing required flags -> non-zero exit
  - Non-numeric pull request ID value -> non-zero exit
  - Passing both `<id>` and `--id` -> non-zero exit
  - A blank or unknown `--strategy` value exits 1 before any request.
  - Unsupported output -> non-zero exit

### `bb pr merge-status <id> --task-id <TASK_ID>`

- Check a merge once. Use the last path segment of the status URL from `bb pr merge`. The command sends one GET without following redirects, polling or resubmitting the merge.
- Supply a positive PR number as `<id>` or `--id`. Use ASCII letters, digits, `-`, `_`, `.`, `~`, `{` or `}` in the task ID. A single dot, two dots and full URLs are invalid.
- HTTP 200 with `task_status: "PENDING"` exits 0. Bitbucket also returns this status for unknown or expired IDs. The default text output shows the queue UUID, rank and status when `queued_pullrequest` is present.
- HTTP 200 with `task_status: "SUCCESS"` exits 0 only if `merge_result` identifies the requested PR with `state: "MERGED"`. Text shows the merged PR summary. `--output json` preserves the full task object for both outcomes.
- Errors, including HTTP 400, 403, 409, an error object or an unconfirmed result, exit 1. Exit 1 can also mean that the lookup failed, for example with HTTP 401, 429, 500 or 503. A failed lookup does not show the result of the merge. Check the pull request before merging again. A missing `--task-id` or conflicting PR selectors exit 2.

### `bb pr merge-queue`

The CLI can infer the repository from the local Bitbucket origin. To override it, pass either `-R <workspace>/<repo>` or the pair `--workspace` and `--repo`. Use the queue's hyphenated UUID with or without braces for `--queue-uuid`. The CLI sends the UUID with braces, because Bitbucket rejects a bare queue UUID with HTTP 400. Pass a positive PR number as `<id>` or `--id`.

Merge queues need a Standard or Premium plan and enabled Pipelines. The `bitbucket-pipelines.yml` file also needs a definition under `merge-queues`. The key of that definition must match the queue name exactly. See the [Atlassian guide](https://support.atlassian.com/bitbucket-cloud/docs/manage-pull-requests-with-merge-queues/).

| Command after `bb pr merge-queue` | Default output |
|---|---|
| `list [--target-branch <branch>] [--all]` | A table with `UUID`, `STATE` and `NAME`. The optional `target_branch` filter applies to the initial request. |
| `get --queue-uuid <UUID>` | The queue UUID, state and name as text. |
| `entry list --queue-uuid <UUID> [--all]` | A table with `RANK`, `PR`, `STATUS` and `TITLE`. Rank starts at 1. |
| `entry get <id> --queue-uuid <UUID>` | The PR number and title, queue UUID, rank and status as text. |
| `entry remove <id> --queue-uuid <UUID>` | A pending removal message with the PR number and queue UUID. |

- Both lists default to the first page. Add `--all` to follow the server's `next` links. Empty lists show a message in table mode. `--output json` returns an array, including `[]` for an empty list. Both `get` commands return the API object in JSON mode.
- With `--all`, a list exits 1 without partial output if Bitbucket reports a larger `size` than the number of returned items and sends no further `next` link. The CLI skips this check with `--target-branch`, because it is unverified whether `size` counts only matching queues.
- Queue lookup checks the returned UUID. Entry lookup rejects a different queue UUID or PR number when the response includes those fields.
- `entry remove` sends one DELETE without a body. Only HTTP 202 exits 0. JSON returns `{"id":42,"queue_uuid":"d883ebdf-87eb-448d-98db-39119936e494","state":"PENDING"}`. Check the queue to confirm removal. The CLI never follows a redirect or retries the DELETE.
- Invalid UUIDs, blank filters, missing or invalid PR numbers, unsupported output formats and API failures exit 1. A missing required `--queue-uuid` or conflicting selectors exit 2. Invalid arguments cause no request.

### `bb pr get`
- Alias: `bb pr view`
- Purpose: Get a pull request by ID.
- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
  - pull request ID via positional `<id>` or `--id`
- Optional flags:
  - `--fields`
  - `--output` (`text` default, `json`)
  - `--json-fields` (requires `--output json`)
- Output:
  - `text`: PR summary (`ID`, `STATE`, `TITLE`, source/destination branch, optional author/description/URL)
  - `json`: raw pull request object
- Failure behavior:
  - Missing required flags -> non-zero exit
  - Non-numeric pull request ID value -> non-zero exit
  - Passing both `<id>` and `--id` -> non-zero exit
  - Unsupported output -> non-zero exit

### `bb pr update`
- Alias: `bb pr edit`
- Purpose: Update selected pull request fields.
- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
  - pull request ID via positional `<id>` or `--id`
- Optional flags (at least one required):
  - `--title`
  - `--description` (alias: `--body`)
  - `--source`
  - `--destination`
  - `--output` (`text` default, `json`)
- Output:
  - `text`: updated PR summary and URL when provided by API
  - `json`: updated pull request object
- Failure behavior:
  - Missing required flags -> non-zero exit
  - No update field provided -> non-zero exit
  - Non-numeric pull request ID value -> non-zero exit
  - Passing both `<id>` and `--id` -> non-zero exit
  - Unsupported output -> non-zero exit

### `bb pr approve`
- Purpose: Approve a pull request.
- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
  - pull request ID via positional `<id>` or `--id`
- Optional flags:
  - `--output` (`text` default, `json`)
- Output:
  - `text`: approval confirmation
  - `json`: participant object returned by Bitbucket
- Failure behavior:
  - Missing required flags -> non-zero exit
  - Non-numeric pull request ID value -> non-zero exit
  - Passing both `<id>` and `--id` -> non-zero exit
  - Unsupported output -> non-zero exit

### `bb pr unapprove`
- Purpose: Remove an approval from a pull request.
- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
  - pull request ID via positional `<id>` or `--id`
- Optional flags:
  - `--output` (`text` default, `json`)
- Output (HTTP 204 only, exit 0):
  - `text`: approval removal confirmation
  - `json`: synthetic success envelope (`id`, `action`, `ok`)
- Failure behavior:
  - Any other final HTTP status, including a redirect, exits 1. The CLI never follows a redirect for this request. Text errors go to stderr. JSON errors use the `api_error` envelope on stdout.
  - Missing required flags -> non-zero exit
  - Non-numeric pull request ID value -> non-zero exit
  - Passing both `<id>` and `--id` -> non-zero exit
  - Unsupported output -> non-zero exit

### `bb pr request-changes`
- Purpose: Request changes on a pull request.
- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
  - pull request ID via positional `<id>` or `--id`
- Optional flags:
  - `--output` (`text` default, `json`)
- Output:
  - `text`: change-request confirmation
  - `json`: participant object returned by Bitbucket
- Failure behavior:
  - Missing required flags -> non-zero exit
  - Non-numeric pull request ID value -> non-zero exit
  - Passing both `<id>` and `--id` -> non-zero exit
  - Unsupported output -> non-zero exit

### `bb pr remove-request-changes`
- Purpose: Remove a change request from a pull request.
- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
  - pull request ID via positional `<id>` or `--id`
- Optional flags:
  - `--output` (`text` default, `json`)
- Output (HTTP 204 only, exit 0):
  - `text`: change-request removal confirmation
  - `json`: synthetic success envelope (`id`, `action`, `ok`)
- Failure behavior:
  - Any other final HTTP status, including a redirect, exits 1. The CLI never follows a redirect for this request. Text errors go to stderr. JSON errors use the `api_error` envelope on stdout.
  - Missing required flags -> non-zero exit
  - Non-numeric pull request ID value -> non-zero exit
  - Passing both `<id>` and `--id` -> non-zero exit
  - Unsupported output -> non-zero exit

### `bb pr decline`
- Alias: `bb pr close`
- Purpose: Decline a pull request.
- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
  - pull request ID via positional `<id>` or `--id`
- Optional flags:
  - `--output` (`text` default, `json`)
- Output:
  - `text`: declined PR summary and URL when provided by API
  - `json`: declined pull request object
- Failure behavior:
  - Missing required flags -> non-zero exit
  - Non-numeric pull request ID value -> non-zero exit
  - Passing both `<id>` and `--id` -> non-zero exit
  - Unsupported output -> non-zero exit

### `bb pr comment`
- The API token scope for [creating a comment](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-comments-post) is `read:pullrequest:bitbucket`.
- Purpose: Create a new comment on a pull request. This command does not edit existing comments; use `bb pr comment-update` for that.
- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
  - pull request ID via positional `<id>` or `--id`
  - `--content` (alias: `--body`)
- Optional flags:
  - `--parent <COMMENT_ID>` replies to an existing comment. Omit all location flags for replies.
  - `--path <PATH>` targets a file. Use a nonblank repository-relative path with no empty components, `.`, `..`, backslashes or control characters.
  - With `--path`, add `--from <LINE>` for the old file or `--to <LINE>` for the new file. Both count from 1. Omit both for a file-level comment.
  - `--output` (`text` default, `json`)
- Output (HTTP 201 with a comment ID):
  - `text`: created comment summary and URL when provided by API
  - `json`: created comment object
- Failure behavior:
  - Missing required flags -> non-zero exit
  - Missing `--content` -> non-zero exit
  - The PR and parent IDs must be positive integers. Blank or unsafe paths fail before the request.
  - A line without a path, a nonpositive line, both line flags or a reply with a location exits 2 before the request.
  - If the comment POST returns a redirect, the CLI exits 1 without following it.
  - Passing both `<id>` and `--id` -> non-zero exit
  - Unsupported output -> non-zero exit

### `bb pr comment-update`
- The API token scope for [updating a comment](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-comments-comment-id-put) is `read:pullrequest:bitbucket`.
- Purpose: Update an existing pull request comment.
- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
  - pull request ID via positional `<id>` or `--id`
  - `--comment-id` (existing pull request comment ID)
  - `--content` (alias: `--body`)
- Optional flags:
  - `--output` (`text` default, `json`)
- Output:
  - `text`: updated comment summary and URL when provided by API
  - `json`: updated comment object
- Failure behavior:
  - Missing required flags -> non-zero exit
  - Missing `--comment-id` -> non-zero exit
  - Missing `--content` -> non-zero exit
  - Non-numeric pull request ID value -> non-zero exit
  - Non-numeric `--comment-id` value -> non-zero exit
  - Passing both `<id>` and `--id` -> non-zero exit
  - Unsupported output -> non-zero exit

### `bb pr comment-delete <PR_ID> --comment-id <COMMENT_ID>`

Delete one comment without prompting. Pass positive integers for both IDs. The positional ID or `--id` always identifies the PR. Use `comment-resolve` or `comment-reopen` to change the thread status.

- `DELETE .../pullrequests/{id}/comments/{comment_id}` must return HTTP 204. Any other status exits 1. The CLI does not follow redirects for this request.
- `--output text` (default) prints `Deleted comment #7 on PR #42`. JSON returns `{"id":42,"comment_id":7,"action":"Deleted comment","ok":true}` for that example.

### `bb pr comment-resolve`
- Purpose: Resolve a pull request comment thread (`POST .../pullrequests/{id}/comments/{comment_id}/resolve`).
- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
  - pull request ID via positional `<id>` or `--id`
  - `--comment-id` (top-level pull request comment ID)
- Optional flags:
  - `--output` (`text` default, `json`)
- Output:
  - `text`: `Resolved comment #<comment_id> on PR #<id>`
  - `json`: comment resolution object returned by the API (`type`, `user`, `created_on`)
- Failure behavior:
  - Missing `--comment-id` -> non-zero exit
  - Non-numeric pull request ID or `--comment-id` value -> non-zero exit
  - Passing both `<id>` and `--id` -> non-zero exit
  - Unsupported output -> non-zero exit
  - API 403 (reply comment, not top-level), 404 (unknown comment), 409 (already resolved) -> non-zero exit with the API error

### `bb pr comment-reopen`
- Purpose: Reopen a resolved pull request comment thread (`DELETE .../pullrequests/{id}/comments/{comment_id}/resolve`).
- Required flags: same as `bb pr comment-resolve`.
- Optional flags:
  - `--output` (`text` default, `json`)
- Output (HTTP 204 only, exit 0):
  - `text`: `Reopened comment #<comment_id> on PR #<id>`
  - `json`: synthetic envelope `{"id": <pr_id>, "comment_id": <comment_id>, "action": "Reopened comment", "ok": true}` because the API returns 204 with no body
- Failure behavior:
  - Any other final HTTP status, including a redirect, exits 1. The CLI never follows a redirect for this request. Text errors go to stderr. JSON errors use the `api_error` envelope on stdout.
  - Same input validation as `bb pr comment-resolve`
  - API 403 (reply comment), 404 (unknown or not resolved comment) -> non-zero exit with the API error

### `bb pr comments`
- Purpose: List pull request comments, or get a single pull request comment when `--comment-id` is provided.
- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
  - pull request ID via positional `<id>` or `--id`
- Optional flags:
  - `--comment-id` (single comment lookup within the selected pull request)
  - `--output` (`table` default, `json`)
  - `--all` (follow pagination and fetch all comment pages; default is the first page only)
  - `--q`, `--sort`, `--fields`
  - `--json-fields` (requires `--output json`)
- Output:
  - Without `--comment-id`:
    - `table`: `ID`, `AUTHOR`, `CREATED AT`, `CONTENT`
    - `json`: array of pull request comment objects
  - With `--comment-id`:
    - `table`: human-readable detail block with full comment content
    - `json`: single pull request comment object
- Failure behavior:
  - Missing required flags -> non-zero exit
  - Non-numeric pull request ID value -> non-zero exit
  - Non-numeric `--comment-id` value -> non-zero exit
  - Passing both `<id>` and `--id` -> non-zero exit
  - Passing `--comment-id` with `--all`, `--q`, or `--sort` -> non-zero exit
  - Unsupported output -> non-zero exit

### `bb pr task`

Each subcommand takes a positive PR ID as `<PR_ID>` or `--id <PR_ID>`. Use `--task-id` for an existing task and `--comment-id` to link a new task to a comment. Both IDs must be positive integers. Select the repository with `-R <workspace>/<repo>` or with both `--workspace` and `--repo`. Missing values come from the local Bitbucket origin.

| Command | Arguments and behavior |
|---|---|
| `list` | Return the first page by default. Use `--all` for every page. Pass `--q`, `--sort` and `--fields` to Bitbucket. Include `next` in `--fields` with `--all`. |
| `get` (`view`) | Require `--task-id`. HTTP 200 must return the requested task ID unless `--fields` omits it. |
| `create` | Require nonblank `--content`. Optionally set `--comment-id` at creation. HTTP 201 must include the new task ID. With `--comment-id`, it must also include that comment ID. |
| `update` (`edit`) | Require `--task-id` and at least one of `--content` or `--state RESOLVED\|UNRESOLVED`. Send only the supplied fields. HTTP 200 must return the requested task ID. With `--state`, it must also return that state. |
| `delete` | Require `--task-id`. Delete without prompting. Only HTTP 204 confirms deletion. |

- `create`, `update` and `delete` exit 1 on a redirect without following it. `list` and `get` can follow same-origin redirects.
- A write that Bitbucket accepted can still exit 1 if the response does not confirm the state or the comment link. The error shows the task ID. Check the task before retrying.
- `--body` is an alias for `--content`. Task content retains whitespace. A blank value fails even if the update includes a state. State names are case-insensitive.
- `list` defaults to `--output table` with `ID`, `STATE`, `COMMENT` and `CONTENT`. JSON returns an array. Missing fields display as `-` in the table.
- Other commands default to `--output text`. The summary identifies the task and PR. The CLI also shows state, linked comment ID, URL and full content when available.
- `--output json` returns the task object for `get`, `create` and `update`. For `delete`, text reads `Deleted task #91 on PR #42` and JSON returns `{"id":42,"task_id":91,"action":"Deleted task","ok":true}` for that example.
- Invalid IDs, missing content, empty updates, unsupported states and API failures exit 1. Passing both PR ID forms or using an option on the wrong subcommand exits 2.

### `bb pr diff`
- Purpose: Get the diff for a pull request.
- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
  - pull request ID via positional `<id>` or `--id`
- Optional flags:
  - `--output` (`text` default, `json`)
  - `--name-only` (use the diffstat endpoint and print changed paths only)
- Output:
  - `text`: raw diff payload, or one changed path per line with `--name-only`
  - `json`: object with a single `diff` string field, or an array of changed path strings with `--name-only`
- Failure behavior:
  - Missing required flags -> non-zero exit
  - Non-numeric pull request ID value -> non-zero exit
  - Passing both `<id>` and `--id` -> non-zero exit
  - Unsupported output -> non-zero exit

### `bb pr diffstat`
- Purpose: List files changed by a pull request with status and line counts.
- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
  - pull request ID via positional `<id>` or `--id`
- Optional flags:
  - `--output` (`table` default, `json`)
  - `--all`
  - `--q`, `--sort`, `--fields`
  - `--json-fields` (requires `--output json`)
- Output:
  - `table`: `STATUS`, `PATH`, `ADDED`, `REMOVED`. A missing line count displays as `-`.
  - `json`: array of Bitbucket diffstat objects
- Failure behavior:
  - Missing required flags -> non-zero exit
  - Non-numeric pull request ID value -> non-zero exit
  - Passing both `<id>` and `--id` -> non-zero exit
  - Unsupported output -> non-zero exit

### `bb pr statuses`
- Alias: `bb pr checks`
- Purpose: List commit statuses for a pull request.
- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
  - pull request ID via positional `<id>` or `--id`
- Optional flags:
  - `--output` (`table` default, `json`)
  - `--all`
  - `--q`, `--sort`, `--fields`
  - `--json-fields` (requires `--output json`)
- Output:
  - `table`: `KEY`, `STATE`, `NAME`, `UPDATED AT`
  - `json`: array of status objects
- Failure behavior:
  - Missing required flags -> non-zero exit
  - Non-numeric pull request ID value -> non-zero exit
  - Passing both `<id>` and `--id` -> non-zero exit
  - Unsupported output -> non-zero exit

### `bb pr mergeability`
- Show Bitbucket's merge checks for the current user. Use `bb pr statuses` or `bb pr checks` for commit statuses.
- Pass a numeric PR ID as `<id>` or `--id`. Use `-R` or the pair `--workspace` and `--repo` to override the local Bitbucket remote.
- `--q` passes a filter to Bitbucket. The API accepts `type!="git_mergeability_check"`, `check.kind!="maximum_commits_behind"` or both joined by `AND`.
- `--output table` (default) shows `CHECK`, `STATUS`, `REQUIRED`, `BLOCKING` and `DETAIL`. Details include Git reasons, PR state, configured thresholds and observed values, custom messages or queue state when available. Missing fields display as `-`. An empty array prints `No mergeability checks returned.`
- `--output json` returns the API object with its `values` array, optional `size` and all check fields. The endpoint has no pagination.
- Exit 0 means the query succeeded, even when a check blocks the merge. Only `blocking: true` identifies a current blocker. A failed advisory check can have `blocking: false`. Missing, unknown or filtered results cannot establish merge readiness. Some conditions require an actual merge attempt.
- HTTP errors, malformed collections, invalid IDs and unsupported output formats exit 1. Passing both ID forms exits 2 before the request.

### `bb pr activity`
- Purpose: List pull request activity.
- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
  - pull request ID via positional `<id>` or `--id`
- Optional flags:
  - `--output` (`table` default, `json`)
  - `--all` requests 50 activity entries on the first page and follows every `next` link. The default is the first server page only.
  - `--q`, `--sort`, `--fields`
  - `--json-fields` (requires `--output json`)
- Output:
  - `table`: `TYPE`, `USER`, `CREATED AT`, `DETAIL`
  - `json`: array of activity objects
- Failure behavior:
  - Missing required flags -> non-zero exit
  - Non-numeric pull request ID value -> non-zero exit
  - Passing both `<id>` and `--id` -> non-zero exit
  - Unsupported output -> non-zero exit

## `bb pipeline`

### `bb pipeline list`
List matching pipelines for a repository. Bitbucket applies all filters except `--commit` before pagination.

With `--commit`, the CLI requests 100 pipelines on the first page, even for a small limit. It compares each pipeline's `target.commit.hash` locally, ignoring case. A stored hash of 7 to 39 characters matches if the requested hash starts with it. Pipelines with missing, null or shorter hashes do not match. The CLI preserves the API order and follows `next` until it finds enough matches or reaches the end. A commit with fewer than 10 pipelines makes the default search read every page. `--limit 1` stops at the latest pipeline.

- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
- Optional flags:
  - `--output` (`table` default, `json`)
  - `--all` fetches every page. By default the CLI returns the first API page, or up to 10 matches with `--commit`.
  - `-L`, `--limit <N>` returns at most N matching pipelines across pages. N must be a positive integer.
  - `--branch <name>` filters by `target.branch`. Use `--ref-name <name>` for `target.ref_name` instead.
  - `--commit <SHA>` requires a full commit hash of exactly 40 hexadecimal characters.
  - `--selector-pattern <pattern>` sends `target.selector.pattern` exactly as supplied, including surrounding spaces.
  - `--status` accepts `PARSING`, `PENDING`, `PAUSED`, `HALTED`, `BUILDING`, `ERROR`, `PASSED`, `FAILED`, `STOPPED` or `UNKNOWN`.
  - `--trigger-type` accepts `PUSH`, `MANUAL`, `SCHEDULED` or `PARENT_STEP`. The CLI sends both `status` and `trigger_type` in uppercase regardless of input case.
  - `--sort` defaults to `-created_on` (newest first). An explicit value overrides the default.
  - `--fields` selects API response fields. With `--commit`, include `next` and at least one of `values`, `values.target`, `values.target.commit` or `values.target.commit.hash`. Selectors with `-`, `+` or `*` fail before the request. The CLI keeps your selectors. It appends `values.target.commit.hash` if a nested selector such as `values.build_number` leaves the hash out of a selected parent.
  - `--json-fields` requires `--output json` and selects output fields after matching. For build numbers alone, use `--json-fields build_number`.
- Output:
  - `table`: `BUILD`, `UUID`, `STATE`, `REF`
  - `json`: array of pipeline objects without `variables`, even if `--fields` selects it
- Failure behavior:
  - Missing required flags -> non-zero exit
  - Invalid status or trigger type, a nonpositive limit, `--limit` with `--all`, or `--branch` with `--ref-name` -> exit 2 before any request
  - A blank branch, ref name or selector pattern, an invalid full hash or incompatible `--fields` -> exit 1 before any request
  - Unsupported output -> non-zero exit

### `bb pipeline get`
- Purpose: Get a pipeline by UUID or build number.
- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
  - exactly one of positional `<selector>` (build number or brace-wrapped UUID), `--uuid`, or `--build`
- Optional flags:
  - `--fields`
  - `--output` (`text` default, `json`)
  - `--json-fields` (requires `--output json`)
- Output:
  - `text`: pipeline summary (`UUID`, state, ref, optional build number and URL)
  - `json`: pipeline object without `variables`, even if `--fields` selects it
- Failure behavior:
  - Missing required flags -> non-zero exit
  - Passing positional `<selector>` together with `--uuid` or `--build` -> non-zero exit
  - Invalid positional `<selector>`, `--uuid`, or `--build` value -> non-zero exit
  - Unsupported output -> non-zero exit

### `bb pipeline steps`
- Purpose: List steps for a pipeline selected by UUID or build number.
- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
  - exactly one of positional `<selector>` (build number or brace-wrapped UUID), `--uuid`, or `--build`
- Optional flags:
  - `--output` (`table` default, `json`)
  - `--all`
  - `--sort`, `--fields`
  - `--json-fields` (requires `--output json`)
- Output:
  - `table`: `UUID`, `STATE`, `NAME`
  - `json`: array of pipeline step objects. The CLI removes registry credentials. It omits `password`, `auth` and `aws` from each `image` object at any depth. The live response for private service containers is unverified.
- Failure behavior:
  - Missing required flags -> non-zero exit
  - Passing positional `<selector>` together with `--uuid` or `--build` -> non-zero exit
  - Invalid positional `<selector>`, `--uuid`, or `--build` value -> non-zero exit
  - Unsupported output -> non-zero exit

### `bb pipeline step`

Use `bb pipeline steps <selector>` to find the step UUID. Each command below requires `--step <UUID>` and one pipeline selector. Pass a positive build number or `{pipeline-uuid}` positionally, or use `--build <number>` or `--uuid <UUID>`. Braces are optional for UUID flags. Use `-R <workspace>/<repo>` or `--workspace` and `--repo` to override the Bitbucket Git origin.

| Command after `bb pipeline step` | Default output | `--output json` |
|---|---|---|
| `get` (alias `view`) | Step UUID and state, plus name, stage, result, timestamps and URL when available | Step object without registry credentials, as in `bb pipeline steps` |
| `test-report` | Summary fields returned by Bitbucket | Original summary |
| `test-cases [--all]` | Table with `UUID`, `RESULT` and `NAME OR DETAIL` | Array of test cases |
| `test-case-reasons --test-case <UUID>` | Output for the case selected from `test-cases` | Original test case reasons |
| `start` | Acceptance message with HTTP 202 and a safe `Location` when available | `pipeline_uuid`, `step_uuid`, `http_status` (202) and `location` (string or `null`) |

- `test-cases` defaults to `--output table` and the first page. Use `--all` to follow opaque `next` links. A malformed page fails without partial output. An empty page returns `[]` in JSON mode.
- `test-cases` lists failed cases only. Bitbucket keeps at most 100 failed cases per step, and `--all` cannot return more. The list can be incomplete shortly after a step finishes. An empty list does not prove that no test failed. Compare the list with the counts from `test-report`.
- Other commands default to `--output text`. Empty JSON objects and arrays are valid report summaries or reasons. A missing report (HTTP 404) exits 1.
- `start` sends a single POST without a body. Bitbucket requires `state.name` to be `PENDING` and `state.stage.name` to be `PAUSED` or `HALTED`. HTTP 202 exits 0 for acceptance only. Use `step get` to check progress. The CLI never follows a redirect, polls or retries the POST.
- Any other start response exits 1, including permission denial (403), a missing step (404), an invalid state (409) or another 2xx status. Invalid identifiers and unsupported output formats exit 1 before any request. The `--step` value must be a hyphenated UUID. Conflicting pipeline selectors or flags on the wrong command exit 2.

### `bb pipeline log`

Read the whole step log by default. Supply `--step <UUID>` and one pipeline selector. Pass a positive build number or `{pipeline-uuid}` positionally, or use `--build <number>` or `--uuid <UUID>`. Use `-R <workspace>/<repo>` or `--workspace` and `--repo` to override the Bitbucket Git origin.

- `--log-uuid <UUID>` selects a container log. Use the step UUID for the build container or the service container UUID for a service. The step details from the API do not list service container UUIDs.
- `--range` accepts one byte range. Offsets start at zero and include both ends. `--range 0-4095` reads up to 4096 bytes. `--range 4096-` reads from byte 4096 to the end. `--range=-4096` reads the last 4096 bytes or the entire log if shorter. For this form, the CLI first requests one byte to learn the log size.
- `--output text` (default) preserves range bytes even if a boundary splits a UTF-8 character. `--output json` returns `pipeline_uuid`, `step_uuid` and `log`. An explicit container adds `log_uuid`. JSON requires a valid UTF-8 range. In a whole log, JSON replaces invalid UTF-8 with U+FFFD.
- Conflicting selectors and repeated options exit 2. Invalid identifiers, ranges and output formats exit 1 before any request.
- Bitbucket serves a recent log itself. It archives the log a few minutes after the step finishes and then redirects to a signed URL in external storage. For each such redirect, the CLI sends one GET to the signed URL without the `Authorization` header. It requires HTTPS unless the configured API URL uses HTTP. It follows no further redirect.
- A missing log (404), unsatisfiable range (416), ignored range (200), inconsistent partial response or storage failure exits 1 without printing log data. Storage errors never show the URL or the response body. The CLI never retries a range as a whole-log request.

### `bb pipeline run`

Send one `POST /repositories/{workspace}/{repo_slug}/pipelines`. Use `-R WORKSPACE/REPO`, `--workspace` and `--repo`, or a Bitbucket Git origin. By default the CLI sends JSON for one of these targets.

| Target | Flags | Selector |
|---|---|---|
| Branch or tag | `--branch NAME` or `--tag NAME`, optionally with `--commit SHA` | Bitbucket selects the pipeline unless `--custom PATTERN` names a custom pipeline. |
| Commit without a ref | `--commit SHA --custom PATTERN` | `custom` |
| Pull request | `--pr ID --source BRANCH --commit SHA --destination BRANCH --destination-commit SHA` | `pull-requests` with pattern `**`. Use `--selector-pattern PATTERN` to override it. |

- Use full or abbreviated hexadecimal hashes. The CLI converts them to lowercase before the request. A PR needs a positive numeric ID. With `--pr`, `--commit` is the source hash. Supply both hashes directly. The CLI does no PR lookup.
- `--pr` conflicts with `--branch`, `--tag` and `--custom`. The PR branch flags, `--destination-commit` and `--selector-pattern` require `--pr`. Quote patterns to preserve spaces and wildcards. Blank names and patterns are invalid.
- `--variables FILE` requires `--custom`. Use `--variables -` for stdin. Supply a JSON array such as `[{"key":"REGION","value":"west"},{"key":"PIN","value":"example","secured":true}]`. Each entry needs string `key` and `value` fields. Optional `secured` must be a boolean and defaults to false. Values retain whitespace and may be empty.
- Keys are case-sensitive and unique. Use ASCII letters, digits and underscores. The first character cannot be a digit. The value limit is 120,000 characters. Reject unknown or duplicate fields, invalid types, unreadable input and incompatible flags before any request.

For an on-demand run, use `--branch NAME --yaml FILE` or `--branch NAME --yaml -` (stdin). Bitbucket uses the supplied configuration for this run only.

- Supply the short name of an existing branch. Add `--custom PATTERN` to select a definition from the supplied YAML. The CLI sends the original bytes as `application/yaml`, including CRLF and any final newline.
- A missing `--branch`, repeated `--yaml`, or a conflict with `--tag`, `--commit`, PR flags or `--variables` exits 2. An invalid branch name, blank selector, unreadable file, or empty or whitespace-only input exits 1. These failures send no request.
- Only a direct HTTP 201 with a pipeline object and a valid UUID confirms an on-demand run. The CLI ignores `Location` and never follows redirects or retries the POST.
- Exit 0 means that Bitbucket accepted the run. It does not mean that the definition is valid. Bitbucket rejects a YAML syntax error with HTTP 400. It accepts other mistakes, such as an unknown step key or a `--custom` name that the YAML does not define. The state is then `PARSING` at first, and the pipeline fails later. Check the result with `bb pipeline get`.

Output and errors

- HTTP 201 with a pipeline UUID confirms creation. `--output text` (default) prints the UUID and state plus ref, build number and URL when available. `--output json` returns the pipeline object without `variables`.
- With `--variables` or `--yaml`, both output modes expose only `uuid`, `build_number` and `state.name` when available. HTTP failures omit server messages, error codes and request URLs. The error says when the CLI hid a message. With `--variables`, HTTP 400 and 404 also suggest a check of the custom pipeline name, ref and commit. Check the run status before retrying an unconfirmed submission.

### `bb pipeline stop`
- Alias: `bb pipeline cancel`
- Purpose: Request stopping a pipeline selected by UUID or build number (`POST .../pipelines/{pipeline_uuid}/stopPipeline`, `204 No Content`).
- Required flags:
  - `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url`
  - exactly one of positional `<selector>` (build number or brace-wrapped UUID), `--uuid`, or `--build`
- Optional flags:
  - `--output` (`text` default, `json`)
- Output:
  - `text`: `Requested stop for pipeline {uuid}`
  - `json`: synthetic object `{"uuid": "{...}", "action": "stop_requested", "ok": true}`
- Failure behavior:
  - Missing required flags -> non-zero exit
  - Passing positional `<selector>` together with `--uuid` or `--build` -> non-zero exit
  - Invalid positional `<selector>`, `--uuid`, or `--build` value -> non-zero exit before any API request
  - Any stop response other than HTTP 204, including a redirect -> non-zero exit. The CLI never follows a redirect for this request.
  - Unsupported output -> non-zero exit

### `bb pipeline runner`

Select a target for every command, even inside a clone. Use `-R WORKSPACE/REPO` or both `--workspace ID` and `--repo SLUG` for one repository. Use only `--workspace ID` for a workspace runner shared across repositories. A workspace ID can also be a brace-wrapped UUID. Supply each selector and `--profile` at most once.

| Command after `bb pipeline runner` | Behavior |
|---|---|
| `list [--all]` | Show the first page or follow `next` with `--all`. The default table shows `UUID`, `NAME`, `STATUS` and `LABELS`. JSON returns an array. |
| `get UUID` (alias `view`) | Read a runner by its hyphenated UUID from `list`, with or without braces. |
| `create --name NAME [--label LABEL ...] [--credentials-file PATH]` | Create a runner. Bitbucket returns its credentials only once. `--credentials-file` saves them in a new file. Without the flag, the CLI discards the credentials, so this runner can never be installed. A notice on stderr then says so. |
| `update UUID` (alias `edit`) | Pass `--name`, one or more `--label` values or both. A name-only update keeps all labels. Passing labels replaces the custom label set and keeps existing system labels. A new platform label replaces the current one. A label-only update keeps the name. |
| `delete UUID --confirm TARGET/UUID` | Repeat `WORKSPACE/UUID` or `WORKSPACE/REPO/UUID` exactly, including braces. The CLI deletes the runner without another prompt. Only HTTP 204 confirms deletion. |

- Use a nonblank name of at most 50 UTF-16 units without control characters or URLs. Most emoji count as two units. Repeat `--label` once per distinct label. Use lowercase ASCII letters, digits and dots with at least one letter or digit. Up to 10 custom labels are allowed in addition to `self.hosted` and one platform label. The platform labels are `linux`, `linux.arm64`, `linux.shell`, `windows` and `macos`.
- Single-runner commands default to `--output text`. For reads and saves, `--output json` returns only `uuid`, `name`, `labels` and `state.status`. A status is `UNREGISTERED`, `ONLINE`, `OFFLINE`, `DISABLED`, `ENABLED` or `UNHEALTHY`. Deletion returns the confirmed `target` with `"action":"deleted"` and `"ok":true`.
- The CLI expects HTTP 200 for reads, creation and updates. It reads the runner before PUT. Bitbucket can answer a successful PUT with the previous name and labels. The CLI then reads the runner once more and reports success only if that read shows the change. A concurrent edit between GET and PUT can be overwritten. Check the runner before retrying an unconfirmed write.
- `--credentials-file` contains one JSON object with `uuid` and `oauth_client`. The client has the fields `id`, `secret`, `audience` and `token_endpoint`. The CLI creates the file before the request. It refuses an existing path, including a symbolic link, and `-`. The mode is 0600 on Unix. On Windows, the file inherits the access rules of its directory. The CLI never prints the credentials. Text output adds a `Credentials` line with the path. JSON output does not change.
- If the request fails or Bitbucket returns no credentials, the CLI removes the file. If the CLI cannot save the credentials, it exits 1 and names the runner to delete. On Unix, if another process replaces the file during the request, the CLI saves nothing and keeps the replacement. If the credentials were saved but the response does not match the request, the CLI exits 1 and keeps the file.
- If Bitbucket answers a creation with HTTP 200 but the response is unusable or does not match the request, the runner can exist. If the CLI did not keep the credentials, the error says that this runner cannot be installed. Delete it and create another one with `--credentials-file`.
- The CLI compares visible fields with the token and with every value in `oauth_client`. It fails if a field contains one of them. It never prints other fields. Name rules apply only to input. Tables and text output replace control characters in stored names with spaces.
- Missing required arguments and conflicting selectors exit 2. Invalid targets, UUIDs, names, labels, credentials paths, empty updates, output formats and confirmations exit 1 before HTTP. Access denials, redirects, unexpected statuses and invalid or conflicting responses exit 1 without partial output or server messages.

## `bb deployment` and `bb deployment environment`

Select the repository with `-R WORKSPACE/REPO` or both `--workspace` and `--repo`. Except for deletion, missing values come from the local Bitbucket origin. Use a workspace ID and repository slug or brace-wrapped UUIDs. Pass the deployment or environment UUID from the corresponding list, with or without braces.

| Command after `bb deployment` | Behavior |
|---|---|
| `list` | Show `UUID`, `STATE`, `STATUS`, `ENVIRONMENT` and `RELEASE`. |
| `get UUID` (alias `view`) | Show one deployment. The status gives the outcome of a completed deployment. |
| `environment list` | Show `UUID`, `NAME` and `TYPE`. The list can be out of date for a short time after a creation or a deletion. |
| `environment get UUID` (alias `view`) | Show one environment. |
| `environment create --name NAME --type TYPE` | Create an environment. Use `TEST`, `STAGING` or `PRODUCTION`, case-insensitive. |
| `environment update UUID --input FILE` (alias `edit`) | Submit a change to `POST /environments/{environment_uuid}/changes`. Use `-` for stdin. |
| `environment delete UUID --confirm WORKSPACE/REPO/UUID` | Repeat the full explicit target exactly, including any braces. The CLI reads the environment first and deletes it without another prompt. |

- Both lists default to the first page and `--output table`. Use `--all` to follow every `next` link. Other commands default to `--output text`. All commands accept `--output json`.
- All reads accept `--fields`. Include `next` without exclusions with `--all`. Each page or detail requires HTTP 200. JSON preserves the API objects and returns an array for lists. Invalid pages and conflicting identities fail without partial output.
- Creation sends the nonblank name and the uppercase type in `environment_type.name`. Only HTTP 201 with the requested environment confirms creation. JSON includes the environment and adds `location` for a safe `Location` header. HTTP 400 or 409 can mean the name is taken. HTTP 400 can also mean the repository has reached its environment limit.
- For `update`, provide the entire request as a nonempty JSON object. If present, `change` must be a nonempty object and `change.name` must be a nonblank string. Bitbucket determines which fields it accepts. The CLI preserves array order and adds no fields. The [API reference](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-deployments/) defines no change body or ordering fields. A [community example](https://community.atlassian.com/forums/discussion/1305657/post-method-docs-to-update-environment-seems-incomplete) uses `{"change":{"name":"Preview"}}`.
- HTTP 202 exits 0 for acceptance only. JSON returns `workspace`, `repo`, `environment_uuid`, `state: "ACCEPTED"` and `http_status: 202`. Check the result with `environment get`. The CLI does not poll. If Bitbucket rejects a change, the error shows a safe `error.code` but hides the server message.
- Before deletion, one GET must return HTTP 200 with the selected environment. Otherwise the command exits 1 without a DELETE. Bitbucket can answer HTTP 204 for a UUID that matches no environment. After the GET, only HTTP 204 confirms deletion. JSON returns `workspace`, `repo`, `environment_uuid`, `action: "deleted"` and `ok: true`. Both update and deletion omit braces from `environment_uuid`.
- Missing arguments, duplicate selectors, incompatible flags and unsupported environment types exit 2. Invalid UUIDs, blank names, unusable input, unsupported output modes and mismatched confirmations fail before HTTP. Runtime errors exit 1. Writes never follow redirects or retry.
- Reads need `read:pipeline:bitbucket` for API tokens and Forge or `pipeline` for access tokens, OAuth and Connect. Writes need `admin:pipeline:bitbucket` or `repository:admin` respectively. Deletion needs the read scope as well. Check those scopes on HTTP 403 or 410. [CHANGE-3517](https://developer.atlassian.com/cloud/bitbucket/changelog/#CHANGE-3517) schedules intermittent HTTP 410 responses for insufficient write permissions on January 17–28, 2027 UTC and continuous rejection from January 29.

## `bb commit`

Use `-R WORKSPACE/REPO`, `--workspace` and `--repo`, or the local Bitbucket origin. `bb commit`, `bb commit comment`, `bb commit report`, `bb commit report annotation` and `bb commit status` without a subcommand print their usage.

`list` and `diffstat` return the first page by default. Use `--all` for every page or `-L, --limit <N>` for up to N items. Empty JSON lists return `[]`. A nonpositive limit or combining the two flags exits 2.

### `bb commit list` and `bb commit get <SHA>`

- `list` reads history across all branches and tags in API order. `--revision <REVISION>` selects one commit hash, branch or tag. Pass a short name such as `feature/widgets` without URL encoding. The default table shows `HASH` (first 12 characters), `AUTHOR`, `DATE` and `MESSAGE` (subject only). `--output json` returns an array.
- `get` (alias `view`) requires a hexadecimal SHA-1 or prefix. The default `--output text` shows the hash, author, date, parent hashes, URL and full message when available. `--output json` returns the commit object.
- `--fields` selects API fields. With `--output json`, `--json-fields` projects `author`, `committer`, `date`, `hash`, `links`, `message`, `parents`, `participants`, `repository`, `summary` or `type` locally.

### `bb commit diff <SPEC>`, `bb commit diffstat <SPEC>` and `bb commit patch <SPEC>`

Use a single revision for changes against its first parent. A pair uses `SOURCE..DESTINATION`. Cloud puts the revision containing the changes first, the reverse of `git diff` order. The CLI accepts hashes and short ref names. Cloud documents SHA selectors for comparisons. Use hashes to pin both sides.

| Command | Output and options |
|---|---|
| `diff` | Raw diff bytes, without commit headers. |
| `diffstat` | A table of `STATUS`, `PATH`, `ADDED` and `REMOVED`. The path comes from `new.path` or, for a deletion, `old.path`. A missing line count displays as `-`. `--output json` returns an array of change objects. Use `--fields` for API fields. With JSON, `--json-fields` accepts `lines_added`, `lines_removed`, `new`, `old`, `status` and `type`. |
| `patch` | Raw patch bytes with commit headers. A pair returns a series for commits on the source side. |

- `diff` and `diffstat` accept `--topic true` for a merge-base comparison or `--topic false` for a direct comparison. Omitting the flag leaves the choice to Cloud. Atlassian documents a default of `true` only for `diff`. In a live check, the `diffstat` default matched `--topic true`.
- `diff` and `patch` take no `--output` flag. An empty comparison writes zero bytes. The CLI never adds a newline.
- Invalid ref names, missing sides of a pair, extra separators and non-hexadecimal detail selectors exit 1 before any request. HTTP failures, including comparison timeout 555, exit 1 without partial results. Raw commands write errors to stderr.

### `bb commit report`

Shared flags for every `bb commit report` subcommand:
- `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url` (or `-R WORKSPACE/REPO`)
- `--commit <SHA>` (required): hexadecimal commit hash. Local `HEAD` is never used as a default, so a report cannot land on an unpushed commit.
- `--id <REPORT_ID>` (required except for `bb commit report list`): the report's external id or UUID. Only ASCII letters, digits, `-`, `_`, `.`, `~`, `{`, `}` are accepted, and `.`/`..` are rejected, because the id is a URL path segment and the HTTP client treats `\` as `/` and resolves dot segments (a blocklist let `..\..\widgets` retarget a DELETE at the repository). Ids outside this set need `bb api`.
- `--commit` and `--id` are validated before config is read or any request is sent.

### `bb commit report list`
- Purpose: List reports on a commit.
- Optional flags:
  - `--output` (`table` default, `json`)
  - `--all` (follow pagination)
  - `--fields`
- Output:
  - `table`: `ID` (`external_id`, else `uuid`), `RESULT`, `TYPE`, `TITLE`, `UPDATED AT`
  - `json`: array of report objects
- Failure behavior:
  - Missing or non-hex `--commit` -> non-zero exit
  - Unsupported output -> non-zero exit

### `bb commit report get`
- Purpose: Get one report.
- Optional flags:
  - `--output` (`text` default, `json`)
  - `--fields`
- Output:
  - `text`: `Report <id>: <title>` then `Result`, `Type`, `Reporter`, and `Link` when present
  - `json`: report object
- Failure behavior:
  - Missing `--commit` or `--id`, or an invalid value -> non-zero exit
  - Report not found -> non-zero exit with the API 404 summary

### `bb commit report put`
- Purpose: Create or update a report (`PUT`, the API's create-or-update operation).
- Required flags:
  - `--input <path>` (`-` reads the report JSON body from stdin)
- Optional flags:
  - `--output` (`text` default, `json`)
- Output:
  - `text`: `Saved report <id>: <title>` then the same fields as `get`
  - `json`: saved report object
- Failure behavior:
  - Missing `--input` or invalid JSON body -> non-zero exit before any request
  - Malformed report object -> non-zero exit with the API 400 summary

### `bb commit report delete`
- Purpose: Delete a report.
- Optional flags:
  - `--output` (`text` default, `json`)
- Output (HTTP 204 only, exit 0):
  - `text`: `Deleted report <id> on commit <sha>`
  - `json`: synthetic object `{"commit", "id", "action": "deleted", "ok": true}`
- Failure behavior:
  - Any other final HTTP status, including a redirect, exits 1. The CLI never follows a redirect for this request. Text errors go to stderr. JSON errors use the `api_error` envelope on stdout.
  - Missing `--commit` or `--id`, or an invalid value -> non-zero exit
  - API error -> non-zero exit with HTTP status

### `bb commit report annotation`

Every command requires `--commit <SHA>` (1–40 hexadecimal characters) and `--id <REPORT_ID>` for the existing report. Use `--annotation-id <ANNOTATION_ID>` for one finding. Each ID can be an external ID or a UUID in braces. Bitbucket treats a UUID without braces as an external ID. The report ID character rules also apply to annotation IDs and input `external_id` values.

| Command | Request and output |
|---|---|
| `list` | Fetch the first page or use `--all` to follow `next`. The default table shows `ID`, `TYPE`, `SEVERITY`, `RESULT`, `LOCATION` and `SUMMARY`. JSON returns an array. |
| `get --annotation-id <ID>` | Show the finding and its location, when present. JSON returns the annotation object. |
| `put --annotation-id <ID> --input <FILE>` | Create or update one annotation from a JSON object. A supplied external ID must agree with an external ID selector. A UUID selector requires `external_id` in the JSON. JSON returns the saved object. |
| `bulk --input <FILE>` | Send one POST with a bare JSON array of 1–100 annotations. Each needs a distinct `external_id`. Text reports the count. JSON returns the saved array in server order. |
| `delete --annotation-id <ID>` | Delete one annotation without prompting. Only HTTP 204 confirms deletion. Bitbucket also returns HTTP 204 for an unknown annotation ID. JSON returns `{"commit":"110daa97","id":"lint","annotation_id":"lint-42","action":"deleted","ok":true}` for those IDs. |

- `list` accepts `--output table|json`. The other commands accept `--output text|json`. The first format is the default. Use `--fields` on `list` or `get` for a partial API response. Include `next` with `--all`.
- `--input -` reads JSON from stdin. Require a nonblank `summary` and an `annotation_type` of `VULNERABILITY`, `CODE_SMELL` or `BUG`. Optional `severity` accepts `CRITICAL`, `HIGH`, `MEDIUM` or `LOW`. Optional `result` accepts `PASSED`, `FAILED`, `IGNORED` or `SKIPPED`.
- Omit `path` for a report-wide finding. Supply a repository-relative `path` for a file. An explicit `line` must be a positive integer. The table shows `path:line` for a line finding and `path` for a file finding. The ID column prefers `external_id` over `uuid`.
- Missing required flags or an option on the wrong command exit 2. Invalid values and malformed input exit 1 before any request. Failed reads emit no partial results. Writes reject redirects. Check the report before retrying an unconfirmed write. New annotations can take a few seconds to appear in `list`.

### `bb commit status`

Shared flags for every `bb commit status` subcommand:
- `--workspace`, `--repo` unless both can be inferred from local Bitbucket `remote.origin.url` (or `-R WORKSPACE/REPO`)
- `--commit <SHA>` (required): hexadecimal commit hash. Local `HEAD` is never used as a default.
- `--key <KEY>` (required on `get`/`update`, and required on `create` unless `--input` is given): on `get` and `update`, `--key` becomes a URL path segment, so the same safe-character allowlist as `bb commit report --id` applies (ASCII letters, digits, `-`, `_`, `.`, `~`, `{`, `}`, rejecting `.` and `..`). Keys outside this set need `bb api`.
- All local inputs are validated before config is read or any request is sent.

### `bb commit status list`
- Purpose: List commit statuses for a commit (`GET .../commit/{commit}/statuses`).
- Optional flags:
  - `--output` (`table` default, `json`)
  - `--all` (follow pagination)
  - `--q`, `--sort`, `--fields`
  - `--json-fields` (requires `--output json`)
- Output:
  - `table`: `KEY`, `STATE`, `NAME`, `UPDATED AT`
  - `json`: array of status objects
- Failure behavior:
  - Missing or non-hex `--commit` -> non-zero exit
  - Unsupported output -> non-zero exit

### `bb commit status get`
- Alias: `bb commit status view`
- Purpose: Get a single build status by key (`GET .../commit/{commit}/statuses/build/{key}`).
- Required flags:
  - `--commit <SHA>`
  - `--key <KEY>`
- Optional flags:
  - `--fields`
  - `--output` (`text` default, `json`)
  - `--json-fields` (requires `--output json`)
- Output:
  - `text`: `Status <key> (<state>)[: <name>]` then `URL`, `Description`, and `Ref` when present
  - `json`: build status object
- Failure behavior:
  - Missing or invalid `--commit` or `--key` -> non-zero exit before any request
  - Status not found -> non-zero exit with the API 404 summary

### `bb commit status create`
- Purpose: Create (or overwrite) a build status on a commit (`POST .../commit/{commit}/statuses/build`).
- Required inputs (either structured flags or `--input`, mutually exclusive):
  - Flag mode: `--key <KEY>`, `--state <INPROGRESS|SUCCESSFUL|FAILED|STOPPED>`, `--url <URL>` (optional: `--name`, `--description`, `--refname`)
  - JSON mode: `--input <path>` (`-` reads a JSON object body from stdin)
- Optional flags:
  - `--output` (`text` default, `json`)
- Output:
  - `text`: `Created status <key> (<state>)[: <name>]` then `URL`, `Description`, and `Ref` when present
  - `json`: created build status object
- Failure behavior:
  - Combining `--input` with any field flag (`--key`, `--state`, `--url`, `--name`, `--description`, `--refname`) -> non-zero exit before any request
  - Missing required flags, invalid `--state`, or invalid/non-object JSON body -> non-zero exit before any request

### `bb commit status update`
- Alias: `bb commit status edit`
- Purpose: Update an existing build status by key (`PUT .../commit/{commit}/statuses/build/{key}`).
- Required flags:
  - `--commit <SHA>`
  - `--key <KEY>` (URL path segment; always required)
  - Flag mode: at least one of `--state <INPROGRESS|SUCCESSFUL|FAILED|STOPPED>`, `--url <URL>`, `--name`, `--description`, `--refname`
  - JSON mode: `--input <path>` (`-` reads a JSON object body from stdin; conflicts with field flags other than `--key`)
- Optional flags:
  - `--output` (`text` default, `json`)
- Output:
  - `text`: `Updated status <key> (<state>)[: <name>]` then `URL`, `Description`, and `Ref` when present
  - `json`: updated build status object
- Failure behavior:
  - Combining `--input` with any body field flag (`--state`, `--url`, `--name`, `--description`, `--refname`) -> non-zero exit before any request
  - Missing or invalid `--commit`, `--key`, `--state`, no update field provided, or invalid/non-object JSON body -> non-zero exit before any request

### `bb commit comment`

Specify a hexadecimal SHA-1 or prefix with `--commit <SHA>`. A comment ID is a positive integer from the selected commit. These commands do not use a PR ID.

Bitbucket also accepts branch names in the commit path. A short hash such as `feed` can therefore select a branch with that name. Before `create`, `update`, `delete`, `approve` or `unapprove` with fewer than 40 characters, the CLI reads the commit. It sends the write to the full hash only if that hash starts with the given value, ignoring case. Otherwise the command exits 1 without a write. A 40-character hash needs no extra request. Reads send the given value unchanged. Output names the commit as given.

| Command after `bb commit comment` | Behavior |
|---|---|
| `list` | List general and inline comments, oldest first by default. Pass `--q`, `--sort` and `--fields` to Bitbucket. Use `--all` to follow every `next` link. Include `next` when combining `--fields` with `--all`. |
| `get` (alias `view`) | Read one comment by `--comment-id <ID>`. Use `--fields` for a partial response. |
| `create` | Post a new comment. Add `--parent <ID>` to reply to a comment on the same commit. |
| `update` (alias `edit`) | Replace only the text of `--comment-id <ID>`. |
| `delete` | Delete `--comment-id <ID>` without prompting. A deleted parent can remain visible with `deleted: true` and blank content. |

- For `create` and `update`, pass either `--content <TEXT>` (alias `--body`) or `--input <FILE>`. Use `--input -` for stdin. The input is plain UTF-8 text. The CLI rejects blank text and preserves all other whitespace, including trailing newlines.
- `list` defaults to `--output table` with `ID`, `PARENT`, `AUTHOR` and `CONTENT`. `--output json` returns an array, including `[]` for an empty page. Other commands default to `--output text`. `get` shows the full text or `[deleted]`. Its JSON output preserves the API object.
- Each read requires HTTP 200. A partial response can omit the ID. A conflicting ID, a different resource type or a malformed page fails without partial output. If a comment includes `commit.hash`, the hash must start with the requested SHA, ignoring case.
- `create` requires HTTP 201. `update` requires HTTP 200 with the saved comment or HTTP 201, which can have an empty body. Text identifies the commit and shows the comment ID and `Location` when available. JSON preserves a returned comment object with a positive ID. An update must match the requested ID. If a creation returns an empty body, JSON returns `{"commit":"110daa97","action":"created","ok":true,"location":"/comments/7"}`. An update with an empty body returns `"action":"updated"` and adds `comment_id`. The CLI never fetches `Location`. A missing or invalid link, embedded credentials or a link containing the configured token produces `null`.
- `delete` requires HTTP 204. Text identifies the deleted comment and commit. JSON returns `{"commit":"110daa97","comment_id":7,"action":"deleted","ok":true}`.

### `bb commit approve` and `bb commit unapprove`

Use the same repository selectors and `--commit <SHA>` as for comments. These commands affect only the authenticated user's approval of the selected commit. Bitbucket requires explicit repository access. A short hash follows the lookup rule for comment writes.

- `approve` sends a bodyless POST. HTTP 200 must return a participant with `approved: true`. Its `state` is usually `null`. The default text confirms the commit hash. `--output json` returns the participant.
- `unapprove` sends a bodyless DELETE. Only HTTP 204 confirms removal. Text names the commit. JSON returns `{"commit":"110daa97","action":"unapproved","ok":true}`.
- Neither command can be repeated. A second `approve` returns HTTP 409. A second `unapprove` returns HTTP 404. Both exit 1.
- For all commit reviews, missing or invalid identifiers, blank messages, unreadable input and unsupported output modes exit 1 before HTTP. Incompatible flags exit 2. API errors and unexpected responses exit 1. Writes never follow redirects or retry. Check the commit before resubmitting an unconfirmed write.

## `bb completion`

### `bb completion [bash|zsh|fish|powershell]`
- Purpose: Print shell completion script to stdout.
- Output:
  - No shell arg: completion usage text
  - Shell arg present: raw completion script for the selected shell
- Failure behavior:
  - Unsupported shell -> non-zero exit
