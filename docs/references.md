# Bitbucket CLI Reference Research

## 1) Scope and Assumptions
- Target platform: **Bitbucket Cloud** (based on Atlassian Cloud REST docs)
- Goal: Build a CLI with a UX similar to `gh` and `tea`
- Initial phase focus: **MVP command set + API client foundation**

## 2) Benchmark CLIs

### GitHub CLI (`gh`)
- Official site: https://cli.github.com/
- Manual index: https://cli.github.com/manual/gh

Observed structural patterns to reuse:
- Command groups are clearly separated (`auth`, `repo`, `pr`, `api`, `completion`, ...)
- API escape hatch command exists (`gh api`) for unsupported or advanced flows
- Consistent auth UX (`auth login`, token env vars, profile-like behavior)
- Shell completion as a first-class feature
- Human-readable output plus machine-readable output pathways

Useful docs:
- `gh auth login`: https://cli.github.com/manual/gh_auth_login
- `gh api`: https://cli.github.com/manual/gh_api
- `gh completion`: https://cli.github.com/manual/gh_completion
- environment variables: https://cli.github.com/manual/gh_help_environment
- extension model: https://cli.github.com/manual/gh_extension

### Gitea CLI (`tea`)
- Project: https://gitea.com/gitea/tea/
- CLI docs mirror: https://git.nroo.de/mirrors/tea/src/branch/main/docs/CLI.md

Observed structural patterns to reuse:
- Multi-login/profile approach
- Local Git context integration for auto target repo inference
- Global flags reused across commands (`--login`, `--repo`, output-related flags)
- Practical command naming and predictable hierarchy

## 2.1) Agent-Oriented CLI Reference

Reference:
- Justin Poehnelt, "Improving Command-Line Programs for LLMs": https://justin.poehnelt.com/posts/llm-friendly-cli-programs/
- Justin Poehnelt, "You Need to Rewrite Your CLI for AI Agents": https://justin.poehnelt.com/posts/rewrite-your-cli-for-ai-agents/
- Korean summary/discussion: https://news.hada.io/topic?id=27246

Observed patterns to reuse:
- Harden input handling so conflicting or ambiguous flags fail before side effects.
- Keep a machine-readable surface explicit instead of forcing agents to scrape prose.
- Support flexible formatting per client (`text`/`table` for humans, `json` for automation).
- Treat introspection and dry-run support as valuable follow-up features for discovery and safe execution.

## 3) Bitbucket Cloud API Reference
- REST entry: https://developer.atlassian.com/cloud/bitbucket/rest/
- Intro: https://developer.atlassian.com/cloud/bitbucket/rest/intro/

Core API groups for CLI MVP:
- Workspaces: https://developer.atlassian.com/cloud/bitbucket/rest/api-group-workspaces/
- [Workspace projects](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-projects/)
- [User SSH keys](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-ssh/) and [repository and project deploy keys](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-deployments/)
- [Webhook event types](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-webhooks/)
- Repositories: https://developer.atlassian.com/cloud/bitbucket/rest/api-group-repositories/
- [Repository branches and tags](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-refs/)
- [Workspace snippets](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-snippets/)
- Pull Requests: https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/
- [Merge queues](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-merge-queues/)
- Pipelines: https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pipelines/
- [Deployments and environments](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-deployments/)
- [Commit history, comparisons and reviews](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-commits/)
- Reports (Code Insights): https://developer.atlassian.com/cloud/bitbucket/rest/api-group-reports/
- Issues and Wiki: no longer applicable. Bitbucket Cloud removed native Issues and Wikis on 2026-08-20 (issue endpoints return `410 Gone`, wiki Git remotes return `Not Found`); `bb issue` and `bb wiki` were removed in #58. Announcement: https://community.atlassian.com/forums/Bitbucket-articles/Announcing-sunset-of-Bitbucket-Issues-and-Wikis/ba-p/3193882

## 4) Technical Requirements for Bitbucket CLI (MVP)

### 4.1 Command Architecture
Recommended top-level commands:
- `bb auth`
- `bb repo`
- `bb project`
- `bb ssh-key`
- `bb webhook`
- `bb branch`
- `bb tag`
- `bb search`
- `bb snippet`
- `bb pr`
- `bb pipeline`
- `bb deployment`
- `bb commit`
- `bb api`
- `bb completion`

Rationale:
- Mirrors successful `gh` mental model
- Keeps direct API command (`bb api`) for rapid coverage
- Allows incremental feature growth without breaking CLI shape

### 4.2 Authentication Layer
Support in design:
- API token-based auth
- Workspace/Project/Repository access token compatibility
- OAuth 2.0 support path

Design note:
- Avoid designing around deprecated auth paths as default behavior.
- [Bitbucket API tokens](https://support.atlassian.com/bitbucket-cloud/docs/using-api-tokens/#Using-Bearer-authentication) support Basic with the Atlassian account email or Bearer with the token alone. To select Bearer during login, omit `--username` and unset `BITBUCKET_USERNAME`.
- [Resource access tokens](https://developer.atlassian.com/cloud/bitbucket/rest/intro/#access-tokens) belong to a repository, project or workspace. They have limited scopes. A user lookup cannot determine whether a resource token has expired.
- Keep file profiles compatible with CI. Use the macOS Security framework for opt-in Keychain storage. Keep secrets out of subprocess arguments and config files for Keychain profiles.

### 4.3 API Client Behavior
Required client capabilities:
- Pagination support (`values`, `next`, `pagelen` model)
  - The [Cloud pagination guide](https://developer.atlassian.com/cloud/bitbucket/rest/intro/#pagination) gives a global range of 10–100. [Read-only checks on 2026-12-27](https://github.com/azyu/bb-cli/issues/148) found a lower maximum for repository PR lists and [individual PR activity](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-activity-get). Both accepted `pagelen=50`. Both returned HTTP 400 for 51 and 100. Read-only checks on 2026-12-28 found the same maximum for `GET /repositories/{workspace}/{repo_slug}/pullrequests/activity` and `GET /workspaces/{workspace}/pullrequests/{selected_user}`. PR comments, tasks, statuses, commits and default reviewers accepted 100. Branches, commits, pipelines, deployments, environments and merge queues also accepted 100. Checks on 2026-12-29 found that webhooks, deploy keys, user SSH keys and projects accept 100 and return HTTP 400 for 101. Runners accepted 100 and 101. The `pagelen` in the runner response shows the number of returned items. The maximum for snippets is unverified, because the Free plan does not support them.
- Follow server-provided `next` link, not manual page URL construction
  - The live `next` links of pipelines, deployments and environments omit `fields`. The links of pull requests, commits, branches, pull request activity and commit statuses keep it (checked 2026-12-28). The `next` link of pipelines names the workspace and repository by UUID and adds a trailing slash, even if the request used slugs. The CLI restores `fields` on each link that omits it.
- Keep authenticated requests on the configured API origin, including redirects and pagination. Read archived pipeline logs from external storage without credentials.
- Check the original response for PR comment creation and deletion and for all PR task writes. A redirected GET cannot confirm a write.
- Use the same client for JSON requests and multipart uploads to snippets, repository source and Downloads
- Require `next` in partial responses for multi-page reads and validate each page's `values` array
- Common query parameters support (`q`, `sort`, `fields`)
- Structured error handling for API failures and rate/permission issues

### 4.4 Local Git Context Mapping
Required behavior:
- Infer `{workspace}/{repo_slug}` from local Git remote
- Allow explicit override with flags (e.g., `--workspace`, `--repo`)
- Keep non-interactive scripts deterministic via explicit flags

### 4.5 Output and UX
MVP output modes:
- Human mode (table/concise text)
- JSON mode for automation

Operational UX:
- Global `--verbose` / `--debug`
- Shell completion generation
- Stable exit codes for CI usage

## 5) Suggested MVP Endpoint Mapping
- [`GET /user`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-users/#api-user-get) returns the current account with HTTP 200. It takes no parameters. API tokens need `read:user:bitbucket`. OAuth requires `account`. Only `bb auth status --verify` performs this check. Success gives no assurance of repository permissions.
- `GET /user/workspaces`
- [List projects](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-workspaces/#api-workspaces-workspace-projects-get) with `GET /workspaces/{workspace}/projects`. HTTP 200 returns a page with `values` and optional `next`.
- [Project operations](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-projects/) use the same collection and `/{project_key}` for a single project. Cloud defines no key pattern in the REST schema. The CLI limits input to safe URL characters. Bitbucket keeps the letter case of a key. `ABc` and `ABC` are different projects (checked 2026-12-29).
  - POST accepts `key`, `name`, `description` and `is_private`. The CLI explicitly requests a private project by default to avoid accidental publication. The REST examples do not specify a default. HTTP 201 returns the project. A key or name in use returns HTTP 400 with the text "Bad request" (checked 2026-12-29).
  - GET returns HTTP 200. [PUT](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-projects/#api-workspaces-workspace-projects-project-key-put) can change the key if the body includes `key`. The CLI omits it. PUT returns HTTP 200 for an update or HTTP 201 for creation. Cloud does not document enforcement of `If-Match: *`. Concurrent deletion can still cause an unexpected creation after the lookup.
  - DELETE returns HTTP 204. HTTP 403 can indicate that the caller lacks permission or the project still contains repositories.
- `GET /repositories/{workspace}`
- Direct permissions use `/permissions-config/users` and `/permissions-config/groups` under [repositories](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-repositories/) (`/repositories/{workspace}/{repo_slug}`) or [projects](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-projects/) (`/workspaces/{workspace}/projects/{project_key}`). GET returns a page of explicit grants without BBQL. Follow `next`.
  - Append a group slug or user ID for a single grant. The [Bitbucket privacy guide](https://developer.atlassian.com/cloud/bitbucket/user-privacy-developer-guide/) describes Atlassian account IDs, including `:`. Both resources accept brace-wrapped Bitbucket user UUIDs. The project path parameter also lists usernames. [Bitbucket removed usernames from returned user objects](https://developer.atlassian.com/cloud/bitbucket/bitbucket-api-changes-gdpr/). The [user lookup](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-users/#api-users-selected-user-get) and workspace member paths in the [Cloud OpenAPI](https://dac-static.atlassian.com/cloud/bitbucket/swagger.v3.json) document only account IDs and UUIDs. The CLI uses these stable identifiers for both resources.
  - Observed in December 2026 (not an officially documented contract): GET on the repository path `/permissions-config/users/{username}` returns HTTP 200 with the account that has this legacy username. In a workspace with user management at admin.atlassian.com, `/permissions-config/groups/{group_slug}` requires the group UUID without braces. The UUID with braces returns HTTP 404. A group name returns HTTP 400. A [public client](https://github.com/alserda-nl/go-bitbucket-cloud/pull/14) reports that such a group has its UUID without braces as `slug`, and that DELETE returns HTTP 204 without a grant.
  - An account ID without a colon can match a legacy username. Before a user PUT or DELETE with such an ID, GET the same grant without redirects. Require an exact `user.account_id` match even when the permission is `none`. A brace-wrapped UUID avoids this lookup.
  - GET can return `none`. PUT sends only the `permission` field, for example `{"permission":"read"}`. Both scopes accept `read`, `write` and `admin`. Projects also accept `create-repo`. The selected user must belong to the workspace. The workspace owner can also receive a direct grant. Bitbucket accepted one on a repository and one on a project (checked 2026-12-29 in one workspace). GET and PUT return HTTP 200. DELETE returns HTTP 204. Removing a direct grant leaves inherited access unchanged.
- [User SSH keys](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-ssh/) use `/users/{selected_user}/ssh-keys`. Select an Atlassian account ID or a brace-wrapped account UUID. Append the SSH key UUID for one key. POST takes `key` and an optional `label` and returns HTTP 201.
  - The [user PUT description](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-ssh/#api-users-selected-user-ssh-keys-key-id-put) contradicts itself about editing comments. The request and response examples both show a label change. Live checks on 2026-12-29 used 2 temporary Ed25519 keys. Bitbucket cleared the stored comment for a PUT with only `label`. It ignored a separate `comment` field. It kept the comment when `key` contained the public key and the comment on one line. The key UUID, the key material and `created_on` did not change. The CLI therefore reads the key first. If the key has a comment, the CLI sends `label` and this key line. It then requires the new label, the same key and the same comment in the HTTP 200 response. If the key has no comment, the CLI sends only `label` and requires the new label. The answer for a stored key that `add` rejects is unverified.
- [Deploy keys](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-deployments/) use `/repositories/{workspace}/{repo_slug}/deploy-keys` or `/workspaces/{workspace}/projects/{project_key}/deploy-keys`. The path parameter `key_id` is a string. Response examples use numeric `id` values. Both POST operations take `key` and `label` in the examples and return HTTP 200.
  - [Repository PUT](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-deployments/#api-repositories-workspace-repo-slug-deploy-keys-key-id-put) is documented, but it cannot change a key. Live checks on 2026-12-29 used 4 keys. Bitbucket answered each PUT with HTTP 400 and the message `For security reasons, you can't modify the contents of an access key. To update, delete and re-add the key.` The answer was the same for an unchanged key with a new label. The stored keys did not change. The CLI therefore has no update command for deploy keys. Project deploy keys have no documented PUT.
  - All three resources return HTTP 200 for reads and HTTP 204 for DELETE. Lists use `next`. For a project key lookup, the operation schema specifies one `project_deploy_key` object despite a paginated example. The CLI expects the single object.
- [Bitbucket Cloud key formats](https://support.atlassian.com/bitbucket-cloud/docs/supported-ssh-key-formats/) include Ed25519 (256 bits), ECDSA (at least 256), RSA (at least 2048) and DSA (at least 1024). The CLI checks the OpenSSH wire structure and size. Bitbucket checks key validity and acceptance. See [RFC 4253 section 6.6](https://www.rfc-editor.org/rfc/rfc4253#section-6.6), [RFC 5656 section 3.1](https://www.rfc-editor.org/rfc/rfc5656#section-3.1) and [RFC 8709 section 4](https://www.rfc-editor.org/rfc/rfc8709#section-4).
- [Repository operations](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-repositories/) use `/repositories/{workspace}/{repo_slug}`.
  - GET returns HTTP 200 with the repository. [POST](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-repositories/#api-repositories-workspace-repo-slug-post) returns HTTP 200. Send `scm: "git"` and `is_private`. Set `project.key` to choose a project. Otherwise Cloud uses the oldest project in the workspace.
  - [PUT](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-repositories/#api-repositories-workspace-repo-slug-put) returns HTTP 200 for an update or HTTP 201 for creation. A rename can change the [repository slug](https://support.atlassian.com/bitbucket-cloud/kb/what-is-a-repository-slug/) and return `Location`. The live `Location` after a rename was `/api/1.0/repositories/<workspace>/<new slug>`. That address returned HTTP 410 (checked 2026-12-29). The CLI checks the target with GET and sends [`If-Match: *`](https://www.rfc-editor.org/rfc/rfc9110.html#section-13.1.1) on PUT. Cloud does not document enforcement of this precondition. Concurrent deletion can still race the update.
  - DELETE returns HTTP 204. Deletion leaves forks intact. A DELETE for `NAME.git` [removes `NAME`](https://jira.atlassian.com/browse/BCLOUD-23982). Atlassian recommends the repository UUID in the path. A lookup of `NAME.git` also returned `NAME` in a live check on 2026-12-27.
- [Repository forks](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-repositories/#api-repositories-workspace-repo-slug-forks-post) use `/repositories/{workspace}/{repo_slug}/forks` on the parent. GET returns HTTP 200 with a paginated list. POST accepts `workspace.slug`, a distinct `name` and optional settings. HTTP 201 returns the fork and can include `Location`. The live `Location` was a working address under `https://api.bitbucket.org/2.0/repositories/` (checked 2026-12-29).
  - After HTTP 201, a new fork answers HTTP 403 "Repository currently not available." or HTTP 404 for about 1 second (observed in a few runs on 2026-12-29). An HTTP 404 in this period does not show that the fork is missing. Wait and read the fork again before you create another one.
  - [Atlassian restricts new forks to the parent workspace](https://support.atlassian.com/bitbucket-cloud/docs/fork-a-repository/) from July 1, 2026. Cloud detaches cross-workspace forks. Existing PRs remain viewable and mergeable, but a detached fork cannot open a new PR against its former parent. The CLI explicitly requests a private fork by default because Cloud otherwise inherits the parent’s visibility.
- [`POST /repositories/{workspace}/{repo_slug}/src`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-source/#api-repositories-workspace-repo-slug-src-post) creates one commit. Each multipart file uses the repository path as its field name. A `filename` parameter distinguishes files from text metadata such as `branch` and `message`. A text `files` field can delete a path. The CLI sends regular files only and omits `x-attributes`.
  - Live check on 2026-12-28 in a dedicated test repository: an upload of unchanged content returned HTTP 201 with an empty body. `Location` was `https://api.bitbucket.org/2.0/repositories/<workspace>/<repo>/commit/<full hash>`. Bitbucket created an empty commit on top of the previous tip. The branch moved to that commit.
- [`POST /repositories/{workspace}/{repo_slug}/downloads`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-downloads/#api-repositories-workspace-repo-slug-downloads-post) takes one or more multipart file parts named `files`. Uploading the same name replaces the repository download. [Pipeline artifacts](https://support.atlassian.com/bitbucket-cloud/docs/use-bitbucket-artifacts-in-step/) are outputs of pipeline steps.
  - Both upload operations require `write:repository:bitbucket` for API tokens or `repository:write` for OAuth. Both document HTTP 201 without a response schema. The operation descriptions specify the multipart fields.
- [Branches and tags](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-refs/) use separate collections at `/repositories/{workspace}/{repo_slug}/refs/branches` and `/repositories/{workspace}/{repo_slug}/refs/tags`.
  - GET returns HTTP 200. Both lists accept `q` and `sort`. Append one encoded [Git ref name](https://git-scm.com/docs/git-check-ref-format) for a single GET or DELETE.
  - POST sends `name` and `target.hash` as JSON. The [branch example](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-refs/#api-repositories-workspace-repo-slug-refs-branches-post) uses a named revision. Prefer a full commit hash to avoid an ambiguous prefix. [Tag creation](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-refs/#api-repositories-workspace-repo-slug-refs-tags-post) accepts an optional `message`. HTTP 201 returns the created ref.
  - Bitbucket creates a branch with `;` in the name. It then returns HTTP 400 for every request with `;` or `%3B` in the path (checked 2026-12-27). `git push --delete` removes such a branch.
  - DELETE returns HTTP 204. Bitbucket refuses deletion of the main branch with HTTP 400. Preserve the actual status for duplicate names and permission failures.
- [`POST /workspaces/{workspace}/codesearch`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-workspaces/#api-workspaces-workspace-codesearch-post) replaces the [retired code search endpoints](https://developer.atlassian.com/cloud/bitbucket/changelog/#CHANGE-3539). API tokens require `read:workspace:bitbucket` and `read:repository:bitbucket`.
  - The operation description defines the request and response. Send `query.search_term` with optional `query.filters`. The server defaults to 50 files per page. `config.max_results` accepts 1–100.
  - The live API returns HTTP 200 with no matches when code search cannot access the workspace. The undocumented `metadata.empty_result_cause.reason` is then `REQUESTED_WORKSPACES_NOT_ACCESSIBLE` (checked 2026-12-27).
  - Read `matched_files`. Repeat the POST while `pagination.has_more` is true and more files are needed. Preserve the query, including filter array order. Send the last `id` as `request_id` and reuse `pagination.next_cursor`. `metadata.total_count` is approximate.
- [Repository webhooks](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-repositories/#api-repositories-workspace-repo-slug-hooks-post) use `/repositories/{workspace}/{repo_slug}/hooks`. The inline POST example shows the workspace path. Use the operation path for a repository. [Workspace webhooks](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-workspaces/#api-workspaces-workspace-hooks-post) use `/workspaces/{workspace}/hooks`. Only workspace owners can install them.
  - GET returns HTTP 200 with a page of subscriptions. POST returns HTTP 201. Append `/{uid}` for GET or PUT (HTTP 200) and DELETE (HTTP 204).
  - The operation examples and `webhook_subscription` schema describe `url`, `description`, `active` and a nonempty array of unique `events`. [Event discovery](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-webhooks/) uses `GET /hook_events/{subject_type}`. This lookup is public. Bitbucket answers HTTP 403 to an API token on it, with the message "This resource does not support authentication using the provided token" (observed in December 2026). Bitbucket requires a publicly reachable callback URL.
  - [PUT preserves the signing key](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-repositories/#api-repositories-workspace-repo-slug-hooks-uid-put) when the request omits `secret`. Null and empty strings clear the key. The CLI never sends `secret` or `secret_set`. A new webhook has no signing key.
  - Live checks of repository webhooks on 2026-12-29 found that Bitbucket applies the default of `skip_cert_verification` when PUT omits the field. A PUT with `url`, `description`, `active` and `events` changed the value from true to false. A PUT that also had `"skip_cert_verification": true` kept true. A PUT with null gave false. The CLI therefore reads the webhook before every PUT and sends the boolean from the lookup.
  - Bitbucket accepted `history_enabled` on PUT without an error (checked 2026-12-29). It is not verified whether PUT resets an omitted `history_enabled`, because the value could not be set to true through the API. The CLI sends the boolean from the lookup as well.
  - Responses of repository webhooks had `subject.type` and no `subject_type` field (checked 2026-12-29). A live check of 1 inactive workspace webhook on 2026-12-30 gave the same result. PUT without `skip_cert_verification` changed the value from true to false. PUT with true kept true. `history_enabled` stayed false after a PUT with true. The `subject.type` was `workspace`. Bitbucket can return the events in another order. After the deletion, GET and DELETE on the webhook path returned HTTP 404.
- `GET /snippets/{workspace}`
  - The Free plan does not support snippets. For such a workspace, Bitbucket answers HTTP 200 with a text notice as the only item in `values` (checked 2026-12-29).
- `GET /snippets/{workspace}/{encoded_id}`
- `GET /snippets/{workspace}/{encoded_id}/files/{path}`
- `POST /snippets/{workspace}`
- `PUT /snippets/{workspace}/{encoded_id}`
- `DELETE /snippets/{workspace}/{encoded_id}`
- [`GET /repositories/{workspace}/{repo_slug}/pullrequests`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-get)
  - Bitbucket returns open PRs by default. Repeat `state` to match any of `OPEN`, `MERGED`, `DECLINED` and `SUPERSEDED`, for example `?state=MERGED&state=SUPERSEDED`.
  - Live checks on 2026-12-28 found that `q` replaces both the `state` parameter and the open default. `?state=OPEN&q=id>0` also returned merged and declined pull requests. Put the state in the filter instead, for example `q=state="OPEN" AND source.branch.name="main"`. Parentheses combine several states with another filter, for example `q=(state="OPEN" OR state="MERGED") AND (id>0)`. A branch name comparison with `=` is case-sensitive. Escape `"` as `\"` and `\` as `\\` inside a quoted value.
- [`POST /repositories/{workspace}/{repo_slug}/pullrequests`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-post)
  - The URL selects the destination repository. A fork supplies `source.repository.full_name` (`workspace/repo_slug`) alongside `source.branch.name`. Use the [repository slug](https://support.atlassian.com/bitbucket-cloud/kb/what-is-a-repository-slug/) from the URL. The CLI requires `destination.branch.name` even though the API can infer the main branch.
  - A draft sets `draft` to `true`. Each `reviewers` entry identifies a user by `uuid`, for example `{"uuid":"{504c3b62-8120-4f0c-a7bc-87800b9d6f70}"}`. HTTP 201 returns the created PR. The schema documents the reviewer list only on the PR's `self` URL.
  - The sources disagree about default reviewers. The reference for [`GET /repositories/{workspace}/{repo_slug}/effective-default-reviewers`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-effective-default-reviewers-get) says that Bitbucket adds these users to every new pull request. The open ticket [BCLOUD-23871](https://jira.atlassian.com/browse/BCLOUD-23871) says that Bitbucket does not add them to a pull request created through the API. No live check has settled this. The CLI therefore promises nothing.
  - Live checks on 2026-12-28 found that a POST for branches that already have an open pull request returns HTTP 201 with the existing ID. Bitbucket replaces the title. An omitted `description` becomes empty, and omitted `draft` and `close_source_branch` become `false`. After the pull request is declined, the same POST creates a new one. Bitbucket rejects the author as a reviewer with HTTP 400. Branch names that differ only in case have separate pull requests. `source.repository.full_name` ignores case.
- `GET /repositories/{workspace}/{repo_slug}/pullrequests/{id}`
- `PUT /repositories/{workspace}/{repo_slug}/pullrequests/{id}`
- [`POST /repositories/{workspace}/{repo_slug}/pullrequests/{id}/merge`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-merge-post)
  - The OpenAPI schema for `merge_strategy` lists `merge_commit`, `squash`, `fast_forward`, `squash_fast_forward`, `rebase_fast_forward` and `rebase_merge`. An active merge queue accepts only `merge_commit`, `squash` and `rebase_merge`. The queue uses its own default when the request omits the field.
  - An active queue can return HTTP 202 with a task URL in `Location` even when `async` is false.
- [`GET /repositories/{workspace}/{repo_slug}/pullrequests/{pull_request_id}/merge/task-status/{task_id}`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-merge-task-status-task-id-get)
  - The operation examples define the response. `PENDING` can include `queued_pullrequest`. An expired or unknown task can also return `PENDING`. `SUCCESS` includes the merged PR in `merge_result`. Leaving the queue without merging can return HTTP 400. A ref change can return HTTP 409. API tokens need `read:pullrequest:bitbucket`.
- [`GET /repositories/{workspace}/{repo_slug}/merge-queues`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-merge-queues/) accepts an optional `target_branch`. Append `/{merge_queue_uuid}` to read one queue. The path needs the UUID in braces. The OpenAPI schema does not state this, and the live API returns HTTP 400 for a bare UUID (checked 2026-12-27). Both operations require `read:repository:bitbucket`.
- `GET /repositories/{workspace}/{repo_slug}/merge-queues/{merge_queue_uuid}/queue` lists entries. Append `/{pullrequest_id}` to read one entry. Both require `read:pullrequest:bitbucket`. The entry's one-based `rank` and `status` describe the queued PR independently of the queue's `state`.
  - The OpenAPI page schemas for both lists do not include `next`. It is unverified whether the live API sends `next` for a long list, and whether `size` counts only the queues that match `target_branch`.
  - The [merge queue guide](https://support.atlassian.com/bitbucket-cloud/docs/manage-pull-requests-with-merge-queues/) requires a Standard or Premium plan, enabled Pipelines and a definition under `merge-queues` in `bitbucket-pipelines.yml` (read 2026-12-28). The definition key must match the queue name exactly. A repository admin creates the queue. A new queue is inactive until an admin activates it. Without a matching definition, pull requests to the target branch can become non-mergeable.
- `DELETE /repositories/{workspace}/{repo_slug}/merge-queues/{merge_queue_uuid}/queue/{pullrequest_id}` requires `write:pullrequest:bitbucket`. HTTP 202 acknowledges the request. Removal runs asynchronously.
- `POST /repositories/{workspace}/{repo_slug}/pullrequests/{id}/approve`
- `DELETE /repositories/{workspace}/{repo_slug}/pullrequests/{id}/approve`
- `POST /repositories/{workspace}/{repo_slug}/pullrequests/{id}/request-changes`
- `DELETE /repositories/{workspace}/{repo_slug}/pullrequests/{id}/request-changes`
- `POST /repositories/{workspace}/{repo_slug}/pullrequests/{id}/decline`
- `POST /repositories/{workspace}/{repo_slug}/pullrequests/{id}/comments`
  - Send `content.raw` with optional `parent.id` for a reply. For file comments, send `inline.path`. The [comment schema](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-comments-post) defines `inline.from` on the old file and `inline.to` on the new file. HTTP 201 returns the created comment.
- `GET /repositories/{workspace}/{repo_slug}/pullrequests/{id}/comments/{comment_id}`
- `PUT /repositories/{workspace}/{repo_slug}/pullrequests/{id}/comments/{comment_id}`
- [`DELETE /repositories/{workspace}/{repo_slug}/pullrequests/{id}/comments/{comment_id}`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-comments-comment-id-delete) returns HTTP 204.
- `POST /repositories/{workspace}/{repo_slug}/pullrequests/{id}/comments/{comment_id}/resolve`
- `DELETE /repositories/{workspace}/{repo_slug}/pullrequests/{id}/comments/{comment_id}/resolve`
- `GET /repositories/{workspace}/{repo_slug}/pullrequests/{id}/comments`
- [`GET|POST /repositories/{workspace}/{repo_slug}/pullrequests/{id}/tasks`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-tasks-get)
  - GET supports `q`, `sort` and `pagelen`. Follow the returned `next` link. [POST](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-tasks-post) takes `content.raw` and an optional `comment.id`. HTTP 201 returns the task.
- [`GET|PUT|DELETE /repositories/{workspace}/{repo_slug}/pullrequests/{id}/tasks/{task_id}`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-tasks-task-id-put)
  - PUT accepts `content.raw` and `state` (`RESOLVED` or `UNRESOLVED`) independently. GET and PUT return HTTP 200 with the task. DELETE returns HTTP 204.
- `GET /repositories/{workspace}/{repo_slug}/pullrequests/{id}/diff`
- `GET /repositories/{workspace}/{repo_slug}/pullrequests/{id}/diffstat`
- `GET /repositories/{workspace}/{repo_slug}/pullrequests/{id}/statuses`
- [`GET /repositories/{workspace}/{repo_slug}/pullrequests/{id}/mergeability/checks`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-mergeability-checks-get)
  - The endpoint returns one object with a `values` array and optional `size`. API tokens need `read:pullrequest:bitbucket`. OAuth 2.0 uses `pullrequest`.
- `GET /repositories/{workspace}/{repo_slug}/pullrequests/{id}/activity`
- `GET /repositories/{workspace}/{repo_slug}/pipelines`
  - [List pipelines](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pipelines/#api-repositories-workspace-repo-slug-pipelines-get) uses dedicated query parameters. The CLI sends `status`, `target.ref_name`, `target.branch`, `target.selector.pattern` and `trigger_type`. The OpenAPI query enums differ from response fields such as `state.name` and `state.result.name`. Use `status=PASSED` for successful pipelines.
  - [Cloud checks on 2026-12-27](https://github.com/azyu/bb-cli/issues/135#issuecomment-8122732522) found that `target.commit.hash` returned disjoint sets of builds for lowercase and uppercase spellings of the same full hash. The CLI omits this query parameter and compares hashes case-insensitively across pages. It requests `pagelen=100` on the first page to reduce requests for sparse matches.
  - Read-only checks on 2026-12-28 found these rules for [partial responses](https://developer.atlassian.com/cloud/bitbucket/rest/intro/#partial-responses) of this endpoint. `values`, `values.target` and `values.target.commit` each include the commit hash. A nested selector replaces its parent: `values,values.target.commit.hash` returns only the hash. Cloud ignores a selector with a space before or after it. The space before `next` had the same effect on 7 list endpoints.
  - Public repositories contain pipelines with a 12-character `target.commit.hash`. Examples are pull request targets from 2022 and commit targets from 2018 to 2020. The CLI matches a stored hash of 7 to 39 characters as a prefix of the requested hash. A page from 2024 and two pages from 2026 contained only 40-character hashes.
- `GET /repositories/{workspace}/{repo_slug}/pipelines/{pipeline_uuid}`
  - The [Cloud OpenAPI](https://dac-static.atlassian.com/cloud/bitbucket/swagger.v3.json) defines a `variables` array in the pipeline object. A live check on 2026-12-28 used a custom pipeline with one plain and one secured variable. The get and list responses contained `has_variables` but no `variables`. `fields=+variables` on the get request did not add the array. The CLI removes the array as a precaution.
- `GET /repositories/{workspace}/{repo_slug}/pipelines/{pipeline_uuid}/steps`
- [`GET /repositories/{workspace}/{repo_slug}/pipelines/{pipeline_uuid}/steps/{step_uuid}`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pipelines/#api-repositories-workspace-repo-slug-pipelines-pipeline-uuid-steps-step-uuid-get) returns one step. The image schema includes a registry password. The live API also returns an undocumented `image.auth` object with the registry password or AWS keys (checked 2026-12-27). Omit both fields from step details and step lists.
  - The [image options](https://support.atlassian.com/bitbucket-cloud/docs/docker-image-options/) in YAML put ECR keys in `image.aws` (`access-key`, `secret-key` or `oidc-role`). Service containers accept the same image options. The step schema has no field for services. The CLI therefore removes `password`, `auth` and `aws` from every `image` object in a step. The live response for a private service container or an image with `aws` is unverified.
- Under the same step, GET [`/test_reports`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pipelines/#api-repositories-workspace-repo-slug-pipelines-pipeline-uuid-steps-step-uuid-test-reports-get), `/test_reports/test_cases` or `/test_reports/test_cases/{test_case_uuid}/test_case_reasons`. The Cloud reference does not specify response fields for these three operations. The CLI follows `next` for case pages and preserves the summary and reasons as JSON. All four GET operations require `read:pipeline:bitbucket`.
  - Live checks on 2026-12-27 used a build with 150 failed test cases. `/test_reports/test_cases` returned 100 of them. Page 2 was empty, and the response had no `next` link. `/test_reports` showed the full count. Passed cases did not appear in the list. Cases appeared gradually after the step finished. One read returned an empty list, and 7 later reads of the same step were correct. The cause of the empty list is unconfirmed.
- [`POST /repositories/{workspace}/{repo_slug}/pipelines/{pipeline_uuid}/steps/{step_uuid}/start`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pipelines/#api-repositories-workspace-repo-slug-pipelines-pipeline-uuid-steps-step-uuid-start-post) takes no body and requires `write:pipeline:bitbucket`. A build number also requires `read:pipeline:bitbucket` for the pipeline lookup. Bitbucket accepts a `PENDING` step at stage `PAUSED` or `HALTED`. HTTP 202 acknowledges the request. `Location` identifies the step when present. An incompatible state returns HTTP 409.
- [`GET /repositories/{workspace}/{repo_slug}/pipelines/{pipeline_uuid}/steps/{step_uuid}/log`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pipelines/#api-repositories-workspace-repo-slug-pipelines-pipeline-uuid-steps-step-uuid-log-get) reads the step log. [`GET .../steps/{step_uuid}/logs/{log_uuid}`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pipelines/#api-repositories-workspace-repo-slug-pipelines-pipeline-uuid-steps-step-uuid-logs-log-uuid-get) uses the step UUID for the build container or the service container UUID for a service. Both require `read:pipeline:bitbucket` for API tokens.
  - Both operations document `Range` and HTTP 307 for archived logs. Neither response table lists HTTP 206. The CLI checks partial content against [RFC 9110, sections 14 and 15.3.7](https://www.rfc-editor.org/rfc/rfc9110.html#section-15.3.7). It rejects HTTP 200 for a range and reports HTTP 416 for an unsatisfiable range.
  - Observed in December 2026 (not an officially documented contract): Bitbucket serves the log itself while the step runs and for some minutes after it finishes. In that state, a suffix range such as `bytes=-100` returns HTTP 503, and absolute ranges return HTTP 206. Every later request returns HTTP 307 to a signed Amazon S3 URL, which accepts all three range forms without an `Authorization` header.
  - Observed (not an officially documented contract): the `{pipeline_uuid}` path segment also accepts a build number, and the pipelines list endpoint ignores `q=build_number=<n>` (it returns the whole collection). Build selectors (`--build <n>`, numeric positional) therefore resolve through `GET .../pipelines/{build_number}`; the server's own 404 detail (`Pipeline with build number '<n>' not found in repository ...`) confirms it treats the segment as a build number.
- `POST /repositories/{workspace}/{repo_slug}/pipelines`
  - The [Run a pipeline examples](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pipelines/#api-repositories-workspace-repo-slug-pipelines-post) specify the JSON body. A ref or commit target uses `commit: {type: "commit", hash}` when pinned. The PR example uses hash-only `commit` and `destination_commit` objects, a string `pullrequest.id` and a `pull-requests` selector. The published schema omits that target and selector type. Follow the operation example for PRs.
  - [Live runs on 2026-12-27 and 2026-12-28](https://github.com/azyu/bb-cli/issues/139) accepted hashes of 7, 12 and 40 characters. Bitbucket expanded an abbreviated `commit` hash. It kept an abbreviated `destination_commit` hash. It also kept a full uppercase hash, so the CLI sends lowercase.
  - Custom pipelines accept a top-level `variables` array. The optional boolean `secured` defaults to false. See [variable names and value limits](https://support.atlassian.com/bitbucket-cloud/docs/variables-and-secrets/). A successful POST returns HTTP 201 with the created pipeline.
  - The [on-demand examples](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pipelines/#api-repositories-workspace-repo-slug-pipelines-post) document `application/yaml` even though OpenAPI lists only `application/json` for the request body. For a branch, send `target.type=pipeline_ref_target`, `target.ref_type=branch` and `target.ref_name` in the query. A custom pipeline adds `target.selector.type=custom` and `target.selector.pattern`. The caller needs write access to the branch.
  - The CLI omits `merge_defaults` and `target_branch_to_create`. On-demand variables would put values in the query, so the CLI accepts `--variables` only with a JSON request body. HTTP 201 returns the pipeline and may include `Location`.
- `POST /repositories/{workspace}/{repo_slug}/pipelines/{pipeline_uuid}/stopPipeline`
- The Cloud Pipelines API exposes runner collections for [repositories](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pipelines/#api-repositories-workspace-repo-slug-pipelines-config-runners-get) and [workspaces](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pipelines/#api-workspaces-workspace-pipelines-config-runners-get). Use `/repositories/{workspace}/{repo_slug}/pipelines-config/runners` or `/workspaces/{workspace}/pipelines-config/runners` for paginated GET and POST. Append `/{runner_uuid}` for GET, PUT or DELETE. DELETE returns HTTP 204. The other operations return HTTP 200.
  - The [Cloud OpenAPI](https://dac-static.atlassian.com/cloud/bitbucket/swagger.v3.json) describes the runner response and the one-time `oauth_client.secret`. It supplies no POST or PUT request schema. The CLI assumes both accept a JSON object with `name` and a `labels` string array. A [third-party integration](https://kinhin.dev/guide/forges/bitbucket.html) documents that POST shape. Live writes on 2026-12-29 in a test repository confirmed both bodies with HTTP 200. The recorded answers in a [public client](https://github.com/alserda-nl/go-bitbucket-cloud/pull/14) use the same two fields for both. That client reports 3 more facts. A PUT is usually answered with the runner as it was before the update. The live PUT did the same, and the next GET showed the change. More than one platform label returns HTTP 400. A name over 50 UTF-16 units returns HTTP 400.
  - [Atlassian's setup guide](https://support.atlassian.com/bitbucket-cloud/docs/adding-a-new-runner-in-bitbucket/) distinguishes up to 10 custom labels from `self.hosted` and platform defaults. The CLI preserves existing system labels on PUT and omits `state`, including `status` and `cordoned`. It saves the OAuth client only with `runner create --credentials-file`.
  - The live answer to POST on 2026-12-29 had the fields `uuid`, `name`, `labels`, `state`, `oauth_client`, `created_on` and `updated_on`, and no `type`. `oauth_client` had `id`, `secret`, `audience` and `token_endpoint`. GET, PUT and list answers contained the same object without `secret`. No answer contained the workspace or repository UUID that a runner also needs. On the same day, runner 8.0.0 authenticated with a saved file and reached the state endpoint of the new runner. A wrong secret got HTTP 401 from the token endpoint. The runner did not reach `ONLINE` in that test. Bitbucket answered its first state change, from `UNREGISTERED` to `OFFLINE`, with HTTP 400. The cause is unconfirmed.
- [Deployment and environment reads](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-deployments/) use `GET /repositories/{workspace}/{repo_slug}/deployments` and `GET /repositories/{workspace}/{repo_slug}/environments`. HTTP 200 returns a page with `values` and optional `next`. Append the corresponding UUID to read one object. A missing target returns HTTP 404. The environment list can be out of date for a short time after a creation or a deletion. GET on one environment was correct in that period (checked 2026-12-29).
- `POST /repositories/{workspace}/{repo_slug}/environments` creates an environment. The [Atlassian creation guide](https://support.atlassian.com/bitbucket-cloud/kb/api-to-create-bitbucket-cloud-pipeline-deployment-environment/) specifies `name` and `environment_type.name` (`TEST`, `STAGING` or `PRODUCTION`). The REST example omits `environment_type`. HTTP 201 returns the created environment and can include `Location`. A duplicate name can return HTTP 409. The recorded answers in a [public client](https://github.com/alserda-nl/go-bitbucket-cloud/pull/14) use HTTP 400 for a taken name and for the environment limit.
- [Update an environment](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-deployments/#api-repositories-workspace-repo-slug-environments-environment-uuid-changes-post) uses `POST /repositories/{workspace}/{repo_slug}/environments/{environment_uuid}/changes`. HTTP 202 acknowledges the request. Neither the operation nor the [OpenAPI schema](https://dac-static.atlassian.com/cloud/bitbucket/swagger.v3.json) defines the body. A [community report](https://community.atlassian.com/forums/discussion/1305657/post-method-docs-to-update-environment-seems-incomplete) shows `{"change":{"name":"Preview"}}`. The CLI accepts a caller-supplied document and makes no assumptions about reordering or replacement.
- `DELETE /repositories/{workspace}/{repo_slug}/environments/{environment_uuid}` takes no body. HTTP 204 confirms acceptance. The same [public client](https://github.com/alserda-nl/go-bitbucket-cloud/pull/14) reports HTTP 204 for an environment that does not exist. The CLI therefore reads the environment before the DELETE.
- [`GET /repositories/{workspace}/{repo_slug}/commits`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-commits/#api-repositories-workspace-repo-slug-commits-get) covers all branches and tags. Append `/{revision}` for history from a hash or ref. Follow the iterator's `next` link. Singular `GET /repositories/{workspace}/{repo_slug}/commit/{commit}` takes a SHA-1. The live endpoint also accepts a branch name. `/commit/main` returns the tip of `main` (checked 2026-12-27). These reads and the comparisons below require `read:repository:bitbucket`.
- [`GET /repositories/{workspace}/{repo_slug}/diff/{spec}`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-commits/#api-repositories-workspace-repo-slug-diff-spec-get) returns raw bytes. `GET /repositories/{workspace}/{repo_slug}/diffstat/{spec}` returns a paginated JSON list. One commit compares against its first parent. For `SOURCE..DESTINATION`, `topic=true` compares the source to the merge base and `topic=false` compares it to the destination. Only the diff parameter description specifies `true` as the default. The live `diffstat` default matches `topic=true` ([#146](https://github.com/azyu/bb-cli/issues/146), recorded 2026-12-27).
- [`GET /repositories/{workspace}/{repo_slug}/patch/{spec}`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-commits/#api-repositories-workspace-repo-slug-patch-spec-get) returns one patch or a source-side series with commit headers. All three comparison endpoints document HTTP 555 for timeouts.
- [`GET|POST /repositories/{workspace}/{repo_slug}/commit/{commit}/comments`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-commits/#api-repositories-workspace-repo-slug-commit-commit-comments-get)
  - GET returns HTTP 200 with a page of general and inline comments. The default order is oldest first. Bitbucket accepts `q` and `sort`.
  - [POST](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-commits/#api-repositories-workspace-repo-slug-commit-commit-comments-post) takes `content.raw` and an optional `parent.id` for a reply.
- [`GET|PUT|DELETE /repositories/{workspace}/{repo_slug}/commit/{commit}/comments/{comment_id}`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-commits/#api-repositories-workspace-repo-slug-commit-commit-comments-comment-id-put)
  - GET returns HTTP 200. PUT changes only `content.raw`. Both POST and PUT document HTTP 201 with a `Location` header and no response body schema. Live PUT requests return HTTP 200 with the comment (checked 2026-12-27). The CLI accepts both statuses for PUT. DELETE returns HTTP 204. Bitbucket retains a deleted parent with visible replies.
- [`POST|DELETE /repositories/{workspace}/{repo_slug}/commit/{commit}/approve`](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-commits/#api-repositories-workspace-repo-slug-commit-commit-approve-post) requires explicit repository access. Neither request takes a body. POST returns HTTP 200 with the participant. Its live `state` is `null` (checked 2026-12-27). DELETE returns HTTP 204. A second POST returns HTTP 409, and a second DELETE returns HTTP 404 ([#147](https://github.com/azyu/bb-cli/issues/147), recorded 2026-12-27).
- `GET /repositories/{workspace}/{repo_slug}/commit/{commit}/reports`
- `GET|PUT|DELETE /repositories/{workspace}/{repo_slug}/commit/{commit}/reports/{reportId}`
  - The published OpenAPI lists only `read:repository:bitbucket` for all four operations, including `PUT` and `DELETE`.
- [Report annotations](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-reports/) use `/repositories/{workspace}/{repo_slug}/commit/{commit}/reports/{reportId}/annotations`. All five endpoints list `read:repository:bitbucket` for API tokens.
  - GET returns HTTP 200 with a page of findings. POST accepts an array of 1–100 objects with distinct `external_id` values and returns an array with HTTP 200. Bitbucket allows up to 1,000 annotations per report.
  - The live `next` links for reports and annotations use `/commits/{sha}/reports`, which returns HTTP 404. These links also drop `fields`. The CLI requests the same page under `/commit/{sha}/reports` and restores `fields` (checked 2026-12-27).
  - New annotations can take a few seconds to appear in the list. DELETE returns HTTP 204 for an unknown annotation ID (checked 2026-12-27).
  - A UUID selector needs braces. PUT with a UUID also needs `external_id` in the body. PUT treats a UUID without braces as a new external ID (checked 2026-12-27).
  - Append `/{annotationId}` for one finding. GET and PUT return an object with HTTP 200. DELETE returns HTTP 204. Both the report and annotation accept external IDs or generated UUIDs.
  - The [Code Insights guide](https://support.atlassian.com/bitbucket-cloud/docs/code-insights/) requires `annotation_type` and `summary`. The schema allows an optional repository-relative `path` and sets a minimum of 1 for an explicit `line`. The operation examples include `title`. Pass additional fields through to Cloud.
- `GET /repositories/{workspace}/{repo_slug}/commit/{commit}/statuses`
- `POST /repositories/{workspace}/{repo_slug}/commit/{commit}/statuses/build`
- `GET|PUT /repositories/{workspace}/{repo_slug}/commit/{commit}/statuses/build/{key}`
  - The published OpenAPI lists `read:repository:bitbucket` for all four commit status operations, including `POST` and `PUT`.

Command naming rule: prefer Bitbucket API-aligned names (`get`, `update`, `request-changes`, `remove-request-changes`, `comment-resolve`/`comment-reopen`, `stop`). GitHub CLI aliases accepted: `view`→`get`, `edit`→`update`, `close`→`decline`, `checks`→`statuses`, `cancel`→`stop`.

## 6) Risks and Boundaries
- Bitbucket Cloud and Bitbucket Data Center APIs differ significantly.
- To avoid scope explosion, keep first release **Cloud-only**.
- If Data Center support is needed later, split transport/auth/config logic by backend type.

## 7) Token Scope Strategy (Bitbucket Cloud)

Principle:
- Use least-privilege scopes and separate read-only/write tokens when possible.

General developer preset (recommended):
- `read:repository:bitbucket`
- `read:pullrequest:bitbucket`
- `read:pipeline:bitbucket`
- `read:user:bitbucket`
- `read:workspace:bitbucket`

The [create comment](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-comments-post) and [update comment](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/#api-repositories-workspace-repo-slug-pullrequests-pull-request-id-comments-comment-id-put) endpoints each list `read:pullrequest:bitbucket` for API tokens. Comment deletion and all five PR task operations list the same scope.

Add only when needed:
- [Commit comments](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-commits/) use `read:repository:bitbucket` for all five operations. Approval requires both `read:repository:bitbucket` and `write:repository:bitbucket`. Withdrawal requires `write:repository:bitbucket`.
- Project lists and lookups require `read:project:bitbucket`. Project creation, updates and deletion require `admin:project:bitbucket`. The update lookup also requires `read:project:bitbucket`.
- User SSH key reads require `read:ssh-key:bitbucket`. POST and PUT also require `write:ssh-key:bitbucket`. DELETE requires `delete:ssh-key:bitbucket` alone.
- Deploy key operations require `admin:repository:bitbucket` or `admin:project:bitbucket` for the owner. Add `write:ssh-key:bitbucket` for POST and `delete:ssh-key:bitbucket` for DELETE.
- Direct grant reads require `read:repository:bitbucket` or `read:project:bitbucket`. The account ID check before a write requires the same read scope. For PUT and DELETE, use the matching `admin:repository:bitbucket` or `admin:project:bitbucket` plus `write:permission:bitbucket` for PUT or `delete:permission:bitbucket` for DELETE.
  - The repository operation descriptions still mention app passwords. The [Cloud OpenAPI](https://dac-static.atlassian.com/cloud/bitbucket/swagger.v3.json) lists only `api-token` in `x-atlassian-auth-types` for all 8 writes. Follow the [API token scope guidance](https://support.atlassian.com/bitbucket-cloud/docs/api-token-permissions/). Use an administrator's personal API token. [Resource access tokens](https://developer.atlassian.com/cloud/bitbucket/rest/intro/#access-tokens) cannot query or change permissions. HTTP 403 alone does not establish token expiry.
- Repository lookup and fork listing require `read:repository:bitbucket`. Fork creation also requires `write:repository:bitbucket`.
- Branch and tag reads require `read:repository:bitbucket`. Creation also requires `write:repository:bitbucket`. Deletion requires `write:repository:bitbucket`.
- Webhook reads require `read:webhook:bitbucket`. Creation and updates require both `read:webhook:bitbucket` and `write:webhook:bitbucket`. Deletion requires `delete:webhook:bitbucket`. OAuth uses `webhook`. Include scopes for the subscribed events.
- To list snippets, inspect metadata or download files, add `read:snippet:bitbucket`.
- To create or update snippets, include both `read:snippet:bitbucket` and `write:snippet:bitbucket`. The [API token permissions](https://support.atlassian.com/bitbucket-cloud/docs/api-token-permissions/) list these separately.
- PR creation requires both `read:pullrequest:bitbucket` for the lookup of open pull requests and `write:pullrequest:bitbucket`. PR updates require `write:pullrequest:bitbucket`.
- Pipeline runs require both `read:pipeline:bitbucket` and `write:pipeline:bitbucket`. Pipeline updates require `write:pipeline:bitbucket`.
- Runner reads require `read:runner:bitbucket`. Include `write:runner:bitbucket` as well for creation and updates. Deletion needs only `write:runner:bitbucket`. OAuth uses `runner` for reads and `runner:write` for writes.
- Deployment and environment reads use `read:pipeline:bitbucket` for API tokens and Forge or `pipeline` for access tokens, OAuth and Connect.
- For environment creation, change submission and deletion, follow [CHANGE-3517](https://developer.atlassian.com/cloud/bitbucket/changelog/#CHANGE-3517) over the older `pipeline` scope on the REST operation pages. API tokens and Forge need `admin:pipeline:bitbucket`. Repository, project and workspace access tokens, OAuth consumers and Connect apps need `repository:admin`. The lookup before a deletion also needs the read scope.
  - Insufficient scope can return HTTP 410 during windows starting at 00:00, 06:00, 12:00 and 18:00 UTC on January 17–28, 2027. Continuous rejection starts January 29, 2027 UTC. Check credentials before another write.
- During development, run write-scope flows against a dedicated test repository/workspace first.

Avoid by default:
- `admin:*`. Repository creation and updates require `admin:repository:bitbucket`. The update lookup also requires `read:repository:bitbucket`.
- `delete:*`. Grant `delete:repository:bitbucket` only for repository deletion, which also requires `read:repository:bitbucket` for the lookup, and `delete:snippet:bitbucket` only for snippet deletion.
- `write:permission:bitbucket` unless explicitly required

## 8) Implementation Status (2026-03-08)

Current repository state:
- The Rust rewrite is now the only implementation in this repository.
- The legacy Go source tree and Go build surface have been removed after Rust verification.

Rust migration decisions:
- Toolchain target: Rust
- Workspace shape: `bb-cli` + `bb-core`
- Public binary name remains `bb`
- Implemented command surface:
  - `bb auth login|status|list|switch|logout`
  - `bb api`
  - `bb repo list|get|create|update|delete` and `bb repo fork list|create`
  - `bb project list|get|create|update|delete`
  - `bb repo permission list|get|set|remove` and `bb project permission list|get|set|remove`
  - `bb ssh-key list|get|add|update|delete`, `bb repo deploy-key list|get|add|delete` and `bb project deploy-key list|get|add|delete`
  - `bb webhook list|get|create|update|delete`
  - `bb branch list|get|create|delete` and `bb tag list|get|create|delete`
  - `bb search code`
  - `bb snippet list|get|file|create|update|delete`
  - `bb pr list|create|merge|merge-status|get|update|approve|unapprove|request-changes|remove-request-changes|decline|comment|comment-update|comment-delete|comment-resolve|comment-reopen|comments|diff|diffstat|statuses|mergeability|activity`
  - `bb pr task list|get|create|update|delete`
  - `bb pr merge-queue list|get`, `bb pr merge-queue entry list|get|remove`
  - `bb pipeline list|get|steps|log|run|stop`
  - `bb pipeline step get|test-report|test-cases|test-case-reasons|start`
  - `bb pipeline runner list|get|create|update|delete`
  - `bb deployment list|get` and `bb deployment environment list|get|create|update|delete`
  - `bb commit list|get|diff|diffstat|patch`
  - `bb commit report list|get|put|delete`, `bb commit status list|get|create|update`
  - `bb commit report annotation list|get|put|bulk|delete`
  - `bb commit comment list|get|create|update|delete`, `bb commit approve|unapprove`
  - `bb completion`
  - `bb version`
  - `bb skill`
- PR command naming follows Bitbucket API titles. GitHub CLI aliases accepted (see §5 naming rule).
- `bb pr checkout` remains out of scope because it requires local Git workflow design beyond a direct REST wrapper.
- Go config/runtime compatibility is intentionally dropped for the Rust rewrite.

Behavior preserved by the Rust rewrite:
- Shared API client behavior with token auth and `next`-link pagination
- Optional Basic auth mode via profile username (`bb auth login --username` / `BITBUCKET_USERNAME`)
- Repo-scoped local Git `origin` inference for Bitbucket remotes
- `bb pr list` table output shape and color controls (`BB_COLOR` / `NO_COLOR`)
- `bb completion <bash|zsh|fish|powershell>`
- `bb version` / `bb --version` and root help version display

Current agent-oriented alignment:
- The Rust MVP keeps JSON success/error contracts for automation-facing commands.
- Command parsing rejects invalid combinations before network or git write operations.
- PR commands that target an existing pull request accept the ID as positional `<id>` or `--id`, with both forms rejected together.
- Structured passthrough parameters (`q`, `sort`, `fields`) are preserved for precise automation.
- Schema introspection and dry-run support remain explicit phase 2 candidates rather than implicit scope creep in MVP.

## 9) Implementation Direction (Next)
1. Harden release packaging across additional OS/arch targets if distribution expands beyond local/personal use.
2. Evaluate agent-first extensions such as schema introspection, dry-run support, or a separate automation surface.
3. Keep the Cloud MVP contract stable while adding any post-MVP commands.

## 10) Versioning Strategy

- Adopt SemVer as the canonical release version.
- Attach short git hash as build metadata for traceability.
  - Example format: `0.0.1+abc1234`
- Expose version information via:
  - `bb version`
  - `bb --version`
  - root help output when running `bb` with no args
- Build-time injection inputs:
  - Cargo package version
  - `BB_BUILD_VERSION` (the release workflow sets it from the tag, and it replaces the Cargo package version)
  - `BB_BUILD_COMMIT`
  - `BB_BUILD_DATE`
