# Bitbucket Cloud Endpoint Map (MVP)

- Workspaces: `GET /user/workspaces`
- Repositories list: `GET /repositories/{workspace}`
- Search code with `POST /workspaces/{workspace}/codesearch`. Preserve `query` and its filter order across pages. Send `request_id` and `pagination.next_cursor` for the next page.
- List or create workspace snippets with `GET|POST /snippets/{workspace}`
- Get, update or delete a snippet with `GET|PUT|DELETE /snippets/{workspace}/{encoded_id}`
- Read a snippet file with `GET /snippets/{workspace}/{encoded_id}/files/{path}`
- Pull requests list: `GET /repositories/{workspace}/{repo_slug}/pullrequests`
- Pull request create: `POST /repositories/{workspace}/{repo_slug}/pullrequests`
- Pull request get: `GET /repositories/{workspace}/{repo_slug}/pullrequests/{id}`
- Pull request update: `PUT /repositories/{workspace}/{repo_slug}/pullrequests/{id}`
- Pull request merge: `POST /repositories/{workspace}/{repo_slug}/pullrequests/{id}/merge`
- Check a merge task once with `GET /repositories/{workspace}/{repo_slug}/pullrequests/{pull_request_id}/merge/task-status/{task_id}`
- List merge queues with `GET /repositories/{workspace}/{repo_slug}/merge-queues` and optional `target_branch`
- Get a merge queue with `GET /repositories/{workspace}/{repo_slug}/merge-queues/{merge_queue_uuid}`
- List queued PRs with `GET /repositories/{workspace}/{repo_slug}/merge-queues/{merge_queue_uuid}/queue`
- Read or request asynchronous removal of an entry with `GET|DELETE /repositories/{workspace}/{repo_slug}/merge-queues/{merge_queue_uuid}/queue/{pullrequest_id}`. DELETE returns HTTP 202 on acceptance.
- Pull request approve: `POST /repositories/{workspace}/{repo_slug}/pullrequests/{id}/approve`
- Pull request unapprove: `DELETE /repositories/{workspace}/{repo_slug}/pullrequests/{id}/approve`
- Pull request request changes: `POST /repositories/{workspace}/{repo_slug}/pullrequests/{id}/request-changes`
- Pull request remove request changes: `DELETE /repositories/{workspace}/{repo_slug}/pullrequests/{id}/request-changes`
- Pull request decline: `POST /repositories/{workspace}/{repo_slug}/pullrequests/{id}/decline`
- Pull request comment create: `POST /repositories/{workspace}/{repo_slug}/pullrequests/{id}/comments`
- Pull request comment get: `GET /repositories/{workspace}/{repo_slug}/pullrequests/{id}/comments/{comment_id}`
- Pull request comment update: `PUT /repositories/{workspace}/{repo_slug}/pullrequests/{id}/comments/{comment_id}`
- Pull request comment deletion: `DELETE /repositories/{workspace}/{repo_slug}/pullrequests/{id}/comments/{comment_id}` (204)
- Pull request comment resolve: `POST /repositories/{workspace}/{repo_slug}/pullrequests/{id}/comments/{comment_id}/resolve`
- Pull request comment reopen: `DELETE /repositories/{workspace}/{repo_slug}/pullrequests/{id}/comments/{comment_id}/resolve`
- Pull request comments list: `GET /repositories/{workspace}/{repo_slug}/pullrequests/{id}/comments`
- Pull request task list and creation: `GET|POST /repositories/{workspace}/{repo_slug}/pullrequests/{id}/tasks`
- Pull request task lookup, update and deletion: `GET|PUT|DELETE /repositories/{workspace}/{repo_slug}/pullrequests/{id}/tasks/{task_id}`
- Pull request diff: `GET /repositories/{workspace}/{repo_slug}/pullrequests/{id}/diff`
- Pull request diffstat: `GET /repositories/{workspace}/{repo_slug}/pullrequests/{id}/diffstat`
- Pull request statuses: `GET /repositories/{workspace}/{repo_slug}/pullrequests/{id}/statuses`
- List pull request mergeability checks with `GET /repositories/{workspace}/{repo_slug}/pullrequests/{id}/mergeability/checks`
- Pull request activity: `GET /repositories/{workspace}/{repo_slug}/pullrequests/{id}/activity`
- Pipelines list: `GET /repositories/{workspace}/{repo_slug}/pipelines`
- Pipeline get: `GET /repositories/{workspace}/{repo_slug}/pipelines/{uuid}`
- Pipeline steps: `GET /repositories/{workspace}/{repo_slug}/pipelines/{uuid}/steps`
- Read one step with `GET /repositories/{workspace}/{repo_slug}/pipelines/{uuid}/steps/{step_uuid}`.
- Read its test summary with `GET .../steps/{step_uuid}/test_reports`.
- List test cases with `GET .../steps/{step_uuid}/test_reports/test_cases`. Follow `next` for all pages.
- Read case output with `GET .../steps/{step_uuid}/test_reports/test_cases/{test_case_uuid}/test_case_reasons`.
- Request a start with `POST .../steps/{step_uuid}/start` without a body. Only HTTP 202 confirms acceptance. Preserve `Location` when present.
- Pipeline log: `GET /repositories/{workspace}/{repo_slug}/pipelines/{uuid}/steps/{step_uuid}/log`
- Pipeline run: `POST /repositories/{workspace}/{repo_slug}/pipelines`
- Pipeline stop: `POST /repositories/{workspace}/{repo_slug}/pipelines/{uuid}/stopPipeline`
- Commit reports list: `GET /repositories/{workspace}/{repo_slug}/commit/{commit}/reports`
- Commit report get/put/delete: `GET|PUT|DELETE /repositories/{workspace}/{repo_slug}/commit/{commit}/reports/{reportId}`
- Commit statuses list: `GET /repositories/{workspace}/{repo_slug}/commit/{commit}/statuses`
- Commit status create: `POST /repositories/{workspace}/{repo_slug}/commit/{commit}/statuses/build`
- Commit status get/update: `GET|PUT /repositories/{workspace}/{repo_slug}/commit/{commit}/statuses/build/{key}`

Notes:
- Observed behavior (not an officially documented contract): `Pipeline get` also accepts a build number in place of `{uuid}`, and `Pipelines list` ignores `q=build_number=<n>` (it returns the whole collection). Resolve build selectors with `GET /repositories/{workspace}/{repo_slug}/pipelines/{build_number}`; a missing build returns 404 with detail `Pipeline with build number '<n>' not found in repository ...`, which is what confirms the segment is read as a build number.
- Bitbucket Cloud removed native Issues and Wikis on 2026-08-20 (`.../issues` returns `410 Gone`, wiki Git remotes return `Not Found`); `bb issue` and `bb wiki` were removed in #58.

Use `bb api` for coverage gaps before adding a dedicated wrapper command.
