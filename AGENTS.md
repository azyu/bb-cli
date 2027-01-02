# AGENTS.md

> **Note:** If you use multiple coding assistants, make `CLAUDE.md` and `GEMINI.md` symlinks to this file.

## Project Structure

Current repository state:
- `README.MD`: primary user-facing overview and quick start (English).
- `README.ko-kr.MD`: Korean user-facing overview and quick start.
- `rust/bb-cli`: CLI parsing, process behavior, and binary entrypoint.
- `rust/bb-core`: runtime, config, Bitbucket client, rendering, and command handlers.
- `docs/references.md`: baseline research for Bitbucket CLI scope, API references, and MVP direction.
- `docs/spec.md`: canonical technical specification for the active implementation target, including agent-oriented CLI rules.
- `docs/command-contracts.md`: command-by-command behavior contract for the Cloud CLI surface.

Project goal (source of truth: `docs/references.md`):
- Build a Bitbucket CLI similar to `gh` and `tea`.
- Keep first implementation focused on **Bitbucket Cloud**.

The toolchain and layout are already chosen:
- Rust workspace rooted at `rust/`
- CLI entrypoint in `rust/bb-cli`
- shared implementation in `rust/bb-core`
- integration-style CLI smoke tests in `rust/bb-cli/tests`

## Multi-Agent Coordination

GitHub Issues on `azyu/bb-cli` is the single source of truth for actionable work, status, ownership, blockers, and follow-ups. Use the `gh` CLI. Open issues labeled `backlog` are the actionable queue; issues labeled `archive` are historical records and are not actionable.

Planning also lives in GitHub Issues. The pinned issue states the current focus and the order of work. Do not keep status or release logs in repository files. Record the verification of a release on its release issue. Find the pinned issue with:
```bash
gh issue list -R azyu/bb-cli --state open --limit 100 --json number,title,isPinned --jq '.[] | select(.isPinned) | "#\(.number) \(.title)"'
```

Mandatory startup rule for every agent task:
1. Read the issue you are working on with `gh issue view <number> -R azyu/bb-cli --json title,body,comments`. In a noninteractive shell, `--comments` omits the issue body. If no issue number was given, take the next issue in the order of the pinned issue. If none of those is free, pick one from `gh issue list -R azyu/bb-cli --state open --label backlog`, or open a new issue for the work first.
2. Read `docs/spec.md` for the current technical spec and agent-facing behavior constraints.
3. Only then start implementation.

If there is any ambiguity about command behavior, output contracts, or agent-facing constraints, resolve it against `docs/spec.md` before changing code.

Document roles:
- `README.MD` and `README.ko-kr.MD` are for end users.
- `AGENTS.md` is for coding agents and contributors working in this repository.
- `docs/spec.md` is the implementation source of truth.
- `docs/command-contracts.md` is the command behavior reference.

Update rules during work:
- Before starting implementation, take ownership with `gh issue edit <number> -R azyu/bb-cli --add-assignee @me` and a `Claimed by <agent-name>: <one-line plan>` comment, then re-read the comments to confirm no competing claim landed after yours. The comment is what identifies the owner — assistants can share one authenticated `gh` account, so the assignee alone does not.
- If the plan changes, comment on the issue before coding continues. If the order of work changes, update the pinned issue.
- On completion, comment the verification results on the issue, then close it with `gh issue close <number> -R azyu/bb-cli --reason completed` once the work has landed — immediately for a direct commit, only after merge when the work went through a PR. An open PR can still fail review or CI, and open `backlog` issues are the queue, so closing at PR creation would drop unfinished work out of it.
- Open follow-up issues for remaining work. GitHub has no parent/child issues here, so cross-link the follow-ups and the closed issue by number in both directions.

## Build & Development

Primary toolchain: **Rust 1.93+**

Useful current commands:
- List tracked/untracked files quickly:
  ```bash
  rg --files -uu
  ```
- Read the task state and the spec before any implementation:
  ```bash
  gh issue view <number> -R azyu/bb-cli --json title,body,comments
  sed -n '1,260p' docs/spec.md
  ```
- Review project reference:
  ```bash
  sed -n '1,240p' docs/references.md
  ```
- Review command contracts:
  ```bash
  sed -n '1,260p' docs/command-contracts.md
  ```
- Run CLI locally:
  ```bash
  cargo run --manifest-path rust/Cargo.toml -p bb-cli --bin bb -- --help
  ```
- Run all tests:
  ```bash
  cargo test --manifest-path rust/Cargo.toml
  ```
- Format Rust files:
  ```bash
  cargo fmt --manifest-path rust/Cargo.toml --all
  ```

## Code Standards

### Do
- Read the applicable GitHub issue and `docs/spec.md` before any implementation task.
- Keep changes directly tied to the current task; avoid opportunistic refactors.
- Prefer the smallest implementation that satisfies requirements.
- When technical behavior changes, update `docs/spec.md` in the same change.
- When technical choices, API scopes, endpoint usage, or architecture assumptions change, update `docs/references.md` if the change affects project direction.
- Keep the first release Cloud-only unless explicitly asked otherwise.
- Mirror proven CLI shape from references (`auth`, `repo`, `pr`, `pipeline`, `commit`, `api`, `completion`).
- When a command maps directly to a Bitbucket Cloud REST operation, prefer the Bitbucket API operation/resource naming over wrapper synonyms (for example `get`/`update` instead of `view`/`edit`).
- Implement API pagination using Bitbucket `next` links.
- Support both human-readable output and JSON output for automation.
- Keep non-interactive behavior deterministic with explicit flags when needed.

### Don’t
- Don’t silently assume requirements when multiple interpretations exist; state assumptions.
- Don’t implement Bitbucket Data Center support in Cloud MVP work.
- Don’t use deprecated auth paths as the default design.
- Don’t add abstractions before a clear second use-case exists.
- Don’t change unrelated files or formatting.

### Write Operation Safety
- Use a dedicated test repository for write operations (`bb pr create`, `bb pipeline run`, `bb commit report put`, `bb commit report delete`) during development.
- Keep production repos on read-only tokens unless write access is explicitly needed.

## After Code Changes

Always verify at the smallest meaningful scope first.

Current minimum checklist:
1. Ensure files are where expected:
   ```bash
   rg --files -uu
   ```
2. Verify the issue is current:
   ```bash
   gh issue view <number> -R azyu/bb-cli --json title,body,comments
   ```
3. Re-open changed docs and check for coherence:
   ```bash
   sed -n '1,240p' docs/references.md
   ```
   If the task changed technical assumptions, ensure `docs/references.md` is updated in the same change.
4. If `AGENTS.md` changed, re-read it for internal consistency:
   ```bash
   sed -n '1,260p' AGENTS.md
   ```

Use file-scoped checks first when possible (e.g. `cargo test --manifest-path rust/Cargo.toml -p bb-core`).

## Testing

Testing uses Rust's standard testing support via Cargo.

Rules:
- Prefer fast, file-scoped tests first.
- For bug fixes, reproduce with a failing test before implementing the fix.
- Do not claim a fix is complete until the reproduction test passes.
- Prefer focused crate/package tests before running the full workspace.

### Local pagination diagnosis

- `rust/bb-cli/tests/fixtures/pagination.json` reproduces the projections in `docs/references.md` §4.3 with synthetic data. A slug-only mock misses the UUID path and trailing slash that pipelines return. Keep the first request and the supplied continuation distinct.
- For a sanitized GitHub Actions job, run `python3 scripts/repro.py classify < job.json` offline. Supply one job with `status`, `conclusion`, `runner_id`, `runner_name`, `started_at` and `steps`. For a failed step include its `status`, `name`, `conclusion` and one sanitized `diagnostic` such as `Cannot assign requested address` or `test pagination_fixture ... FAILED`. A cancellation alone does not establish runner assignment. A failed check identifies the symptom, not the root cause. Missing or ambiguous evidence returns `unknown` (exit 2).
- Repeated loopback connections can exhaust ephemeral ports. For this reproduction on POSIX, warm the normal Cargo build first, then run `python3 scripts/repro.py replay` once. It runs only `pagination_fixture` offline, serially, up to 3 times in 60 seconds with 24 loopback requests total. It stops on a second failure of the same hypothesis. Change the hypothesis before another batch. Exit 1 reports a failed test and exit 2 an incomplete check. Ordinary builds and tests have no such batch limits.
- Run `python3 -B scripts/test_repro.py` for simulated jobs, clocks and processes. Record new confirmed defects and duplicates separately per batch in the task report.

## Commit & PR Guidelines

- Keep each change set focused on one goal.
- Include verification commands actually run.
- If a command could not be run, state that explicitly.
- Document assumptions and unresolved questions in the PR description.
- When work is completed normally, create a commit for the finished scope.
- Before committing, ensure the GitHub issue reflects final status. "Final status" here means the verification results are posted on the issue; closing it comes after the commit or PR exists, since the closing comment references them.
- Include the issue reference (`#<number>`) in the commit message or PR description when applicable.

## Secrets & Environment

- Never commit access tokens, OAuth secrets, or credentials.
- Never hardcode Bitbucket credentials in source code or docs.
- Use local environment configuration that is excluded from version control.

## Known Gotchas

- Shell completions are hand-written string literals in `rust/bb-core/src/render.rs`, not generated from the clap definitions. Adding or renaming a subcommand needs four separate edits there (bash, zsh, fish, powershell) plus the matching `*_usage()` help text; clap alone will not pick it up, and no test currently fails if you forget.
- The agent skill (`bb skill`) is `rust/bb-core/src/SKILL.md`. It used to live outside the repo and drifted: it never listed `bb auth list`/`switch` after they shipped. Tests in `rust/bb-cli/src/cli/tests.rs` now fail when a top-level group or one of its visible direct subcommands is missing from the skill's `### <group>` sections or a fenced `bb ...` example stops parsing, but they cannot check prose rules (defaults, traps), so update those by hand when behavior changes.
- Bitbucket Cloud and Data Center APIs differ significantly; do not mix them accidentally.
- For list endpoints, rely on API-provided pagination (`next`) instead of hand-built page URLs.
- Keep auth design aligned with current Bitbucket Cloud recommendations; avoid deprecated defaults.
- Validate user input that becomes a URL path segment with an allowlist, not a blocklist. `Client::send_request` parses the path with `reqwest::Url`, which treats `\` as `/` for http(s) and resolves `.`/`..` segments, so a blocklist of `/ ? # %` still let `bb commit report delete --id '..\..\..\..\widgets'` send `DELETE /repositories/acme/widgets` (found in review of PR #61). Numeric ids and UUID parsers are already safe; free-form ids and keys are not.
- A bare `rust/target/debug/bb` run uses your real `~/.config/bb/config.json` profile and hits the live API, including write methods. When smoke-testing by hand, set `BB_CONFIG_PATH` to a config whose `base_url` points at a local mock, as the `cli_smoke` tests do. An empty, blank or missing `base_url` does not disable requests. The CLI then uses `https://api.bitbucket.org/2.0` with the credentials of the selected profile, including a token from the macOS Keychain. Put a dummy token and no `keychain_id` in a mock config.
- A passing mock test does not show what Bitbucket does. The mocks in PRs #109–#150 repeated wrong assumptions, and the tests passed. Examples are a limit of 100 items per page for PR lists (#148), one spelling and length for every pipeline commit hash (#135), and logs that never leave the API origin (#102). Check a new endpoint, status code or query parameter against the live API before you rely on it. Use read requests or a dedicated test repository. Record the date and the result in `docs/references.md`. If no check is possible, write that the behavior is unverified.
- Bitbucket accepts a wrong `fields` value without an error, and the output then looks complete. It ignores a selector with a space around it, so `values.id, next` returns no `next` link. A nested selector replaces its parent, so `values,values.build_number` returns only the build number. The `next` links of pipelines, deployments and environments omit `fields`. `repair_next_link` in `client.rs` restores it on every `next` link that omits it (#156). Do not compare paths there: these links name the workspace and repository by UUID, even if the first request used slugs. Check these cases when code adds, requires or reads `fields`.
- CI does not run again when GitHub changes the base of a stacked PR. After the parent PR merges, the green check still belongs to the old base. Merge the current `main` into the branch, or run the full tests on a local merge, before you merge the PR.
