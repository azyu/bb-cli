use std::fs;
use std::process::Command;
use std::time::Duration;

use assert_cmd::Command as AssertCommand;

use httpmock::Method::{DELETE, GET, POST, PUT};
use httpmock::MockServer;
use httpmock::prelude::HttpMockRequest;
use serde_json::json;
use tempfile::tempdir;

fn bb_command() -> Command {
    Command::new(env!("CARGO_BIN_EXE_bb"))
}

/// Nothing listens on port 1. A parallel test can take a port that was bound and then released.
const REFUSED: &str = "http://127.0.0.1:1";

fn write_config(config_path: &std::path::Path, base_url: &str) {
    fs::write(
        config_path,
        format!(
            "{{\n  \"current\": \"default\",\n  \"profiles\": {{\n    \"default\": {{\n      \"base_url\": \"{base_url}\",\n      \"token\": \"token-123\",\n      \"username\": \"\"\n    }}\n  }}\n}}\n"
        ),
    )
    .unwrap();
}

#[test]
fn root_help_prints_commands() {
    let output = bb_command().output().expect("command should run");
    assert!(output.status.success());

    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(stdout.contains("bb - Bitbucket CLI"));
    assert!(stdout.contains("Commands:"));
    assert!(stdout.contains("auth"));
    assert!(stdout.contains("completion"));
    assert!(stdout.contains("Quick start:"));
    assert!(stdout.contains("bb pr create --workspace acme --repo widgets"));
    assert!(stdout.contains("bb pr comments 123 --workspace acme --repo widgets"));
    assert!(stdout.contains("Add --output json"));
}

#[test]
fn root_help_flag_matches_no_arg_help() {
    let no_arg = bb_command().output().expect("command should run");
    assert!(no_arg.status.success());

    let help_flag = bb_command()
        .arg("--help")
        .output()
        .expect("command should run");
    assert!(help_flag.status.success());

    let no_arg_stdout = String::from_utf8(no_arg.stdout).expect("stdout should be utf-8");
    let help_flag_stdout = String::from_utf8(help_flag.stdout).expect("stdout should be utf-8");
    assert_eq!(help_flag_stdout, no_arg_stdout);
}

#[test]
fn version_prints_metadata() {
    let output = bb_command()
        .arg("version")
        .output()
        .expect("command should run");
    assert!(output.status.success());

    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(stdout.contains(&format!("bb version {}", env!("CARGO_PKG_VERSION"))));
    assert!(stdout.contains("commit:"));
    assert!(stdout.contains("built:"));
}

#[test]
fn skill_prints_embedded_skill() {
    let output = bb_command()
        .arg("skill")
        .output()
        .expect("command should run");
    assert!(output.status.success());

    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert_eq!(stdout, bb_core::render::skill());
    assert!(stdout.starts_with("---\nname: bitbucket-cli\n"));
}

#[test]
fn auth_config_precedence_without_home() {
    let root = tempdir().unwrap();
    let explicit = root.path().join("explicit.json");
    let xdg = root.path().join("xdg");
    let home = root.path().join("home");
    for (name, path) in [
        ("explicit", explicit.clone()),
        ("xdg", xdg.join("bb/config.json")),
        ("home", home.join(".config/bb/config.json")),
    ] {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_config(&path, &format!("https://{name}.invalid"));
    }
    for (use_explicit, use_xdg, use_home, expected) in [
        (true, true, false, "explicit"),
        (false, true, true, "xdg"),
        (false, true, false, "xdg"),
        (false, false, true, "home"),
    ] {
        let mut cmd = bb_command();
        cmd.env_clear().args(["auth", "status"]);
        if use_explicit {
            cmd.env("BB_CONFIG_PATH", &explicit);
        }
        if use_xdg {
            cmd.env("XDG_CONFIG_HOME", &xdg);
        }
        if use_home {
            cmd.env("HOME", &home);
        }
        let output = cmd.output().unwrap();
        assert!(output.status.success(), "failed to select {expected}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains(&format!("https://{expected}.invalid")));
        assert!(!text.contains("token-123"));
    }
    let output = bb_command()
        .env_clear()
        .args(["auth", "status"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("home directory"));
}

#[test]
fn auth_storage_file_login_works_in_ci_without_home() {
    let temp = tempdir().unwrap();
    let config = temp.path().join("config.json");
    let output = bb_command()
        .env_clear()
        .env("BB_CONFIG_PATH", &config)
        .env("BITBUCKET_TOKEN", "ci-marker")
        .args(["auth", "login"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(!text.contains("ci-marker"));
    assert!(text.contains("plaintext"));
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(config).unwrap()).unwrap();
    assert_eq!(saved["profiles"]["default"]["token"], "ci-marker");
}

#[cfg(not(target_os = "macos"))]
#[test]
fn auth_storage_unsupported_keychain_leaves_file_profile_alone() {
    let temp = tempdir().unwrap();
    let config = temp.path().join("config.json");
    write_config(&config, "https://mock.invalid");
    let original = fs::read(&config).unwrap();
    let output = bb_command()
        .env_clear()
        .env("BB_CONFIG_PATH", &config)
        .env("BITBUCKET_TOKEN", "replacement-marker")
        .args(["auth", "login", "--keychain"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("Keychain unavailable"));
    assert!(!error.contains("replacement-marker"));
    assert_eq!(fs::read(config).unwrap(), original);
}

#[path = "cli_smoke/auth_status.rs"]
mod auth_status;

#[path = "cli_smoke/auth_list.rs"]
mod auth_list;

#[test]
fn auth_status_without_login_writes_error_to_stderr() {
    let temp = tempdir().unwrap();
    let output = bb_command()
        .args(["auth", "status"])
        .env("BB_CONFIG_PATH", temp.path().join("config.json"))
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    assert!(output.stdout.is_empty());

    let stderr = String::from_utf8(output.stderr).expect("stderr should be utf-8");
    assert!(stderr.contains("not logged in"));
}

#[test]
fn auth_switch_changes_active_profile_without_reentering_token() {
    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");

    for profile in ["work", "personal"] {
        let output = bb_command()
            .args([
                "auth",
                "login",
                "--profile",
                profile,
                "--username",
                profile,
                "--token",
                "token-123",
            ])
            .env("BB_CONFIG_PATH", &config_path)
            .output()
            .expect("command should run");
        assert!(output.status.success(), "login {profile} should succeed");
    }

    // Last login wins, so "personal" is active before the switch.
    let listed = bb_command()
        .args(["auth", "list"])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");
    assert!(listed.status.success());
    let listed = String::from_utf8(listed.stdout).expect("stdout should be utf-8");
    assert!(listed.contains("* personal"), "got: {listed}");
    assert!(listed.contains("  work"), "got: {listed}");
    assert!(!listed.contains("token-123"), "list must not leak tokens");

    let switched = bb_command()
        .args(["auth", "switch", "--profile", "work"])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");
    assert!(switched.status.success());

    let status = bb_command()
        .args(["auth", "status"])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");
    assert!(status.status.success());
    let status = String::from_utf8(status.stdout).expect("stdout should be utf-8");
    assert!(status.contains("Profile: work"), "got: {status}");

    let missing = bb_command()
        .args(["auth", "switch", "--profile", "ghost"])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");
    assert!(!missing.status.success());
    let stderr = String::from_utf8(missing.stderr).expect("stderr should be utf-8");
    assert!(stderr.contains("not found"), "got: {stderr}");
}

#[test]
fn auth_list_json_exposes_active_flag_and_hides_tokens() {
    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");

    for (profile, username) in [("work", "dev@example.com"), ("bot", "")] {
        let mut command = bb_command();
        command.args([
            "auth",
            "login",
            "--profile",
            profile,
            "--token",
            "token-123",
        ]);
        if !username.is_empty() {
            command.args(["--username", username]);
        }
        let output = command
            .env("BB_CONFIG_PATH", &config_path)
            .output()
            .expect("command should run");
        assert!(output.status.success(), "login {profile} should succeed");
    }

    // Make the active profile explicit so this test does not depend on login ordering.
    let switched = bb_command()
        .args(["auth", "switch", "--profile", "work"])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");
    assert!(switched.status.success());

    let output = bb_command()
        .args(["auth", "list", "--output", "json"])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");
    assert!(output.status.success());

    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(!stdout.contains("token-123"), "json must not leak tokens");

    let parsed: serde_json::Value = serde_json::from_str(&stdout).expect("valid json");
    let rows = parsed.as_array().expect("json array");
    assert_eq!(rows.len(), 2);

    // Profiles are ordered by name, so "bot" comes first.
    assert_eq!(rows[0]["name"], "bot");
    assert_eq!(rows[0]["active"], false);
    assert_eq!(rows[0]["auth"], "bearer");
    assert_eq!(rows[0]["username"], "");

    assert_eq!(rows[1]["name"], "work");
    assert_eq!(rows[1]["active"], true);
    assert_eq!(rows[1]["auth"], "basic");
    assert_eq!(rows[1]["username"], "dev@example.com");
    assert_eq!(rows[1]["base_url"], "https://api.bitbucket.org/2.0");
    assert!(rows[1].get("token").is_none(), "token field must not exist");
}

#[test]
fn auth_list_json_emits_error_envelope_when_no_profiles_exist() {
    let temp = tempdir().unwrap();
    let output = bb_command()
        .args(["auth", "list", "--output", "json"])
        .env("BB_CONFIG_PATH", temp.path().join("config.json"))
        .output()
        .expect("command should run");

    assert!(!output.status.success());

    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let parsed: serde_json::Value =
        serde_json::from_str(&stdout).expect("json mode must emit a JSON error envelope on stdout");
    assert_eq!(parsed["error"]["code"], "not_logged_in");

    // Table mode keeps the plain-text error on stderr.
    let output = bb_command()
        .args(["auth", "list"])
        .env("BB_CONFIG_PATH", temp.path().join("config.json"))
        .output()
        .expect("command should run");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).expect("stderr should be utf-8");
    assert!(stderr.contains("not logged in"));
}

fn run_with_origin(server: &MockServer, origin: &str, args: &[&str]) -> std::process::Output {
    let (temp, config) = report_config(server);
    bb_command()
        .current_dir(temp.path())
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "remote.origin.url")
        .env("GIT_CONFIG_VALUE_0", origin)
        .env("BB_CONFIG_PATH", config)
        .args(args)
        .output()
        .unwrap()
}

#[path = "cli_smoke/git_origin.rs"]
mod git_origin;

#[test]
fn ssh_origin_infers_repository_for_pr_list() {
    let server = MockServer::start();
    let prs = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pullrequests");
        then.json_body(json!({"values":[]}));
    });
    let output = run_with_origin(
        &server,
        "git@ssh.bitbucket.org:acme/widgets.git",
        &["pr", "list"],
    );
    assert!(output.status.success(), "{output:?}");
    prs.assert();
}

#[test]
fn ssh_origin_infers_workspace_for_repo_list() {
    let server = MockServer::start();
    let repos = server.mock(|when, then| {
        when.method(GET).path("/2.0/repositories/acme");
        then.json_body(json!({"values":[]}));
    });
    let output = run_with_origin(
        &server,
        "ssh://git@ssh.bitbucket.org/acme/widgets.git",
        &["repo", "list"],
    );
    assert!(output.status.success(), "{output:?}");
    repos.assert();
}

#[test]
fn ssh_origin_rejects_invalid_remotes_before_any_request() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    for origin in [
        "https://ssh.bitbucket.org/acme/widgets.git",
        "git@ssh.bitbucket.org.example.com:acme/widgets.git",
        "ssh://git@ssh.bitbucket.org/acme/extra/../widgets.git",
        "git@ssh.bitbucket.org :acme/widgets.git",
    ] {
        let output = run_with_origin(&server, origin, &["pr", "list"]);
        assert_eq!(output.status.code(), Some(1), "{origin}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("--workspace is required"),
            "{origin}: {output:?}"
        );
    }
    any.assert_hits(0);
}

#[test]
fn ssh_origin_respects_explicit_targets() {
    let server = MockServer::start();
    let origin = "ssh://git@ssh.bitbucket.org:22/acme/widgets.git";
    for (args, path) in [
        (
            ["pr", "list", "-R", "other/project"],
            "/2.0/repositories/other/project/pullrequests",
        ),
        (
            ["pr", "list", "--workspace", "other"],
            "/2.0/repositories/other/widgets/pullrequests",
        ),
        (
            ["pr", "list", "--repo", "project"],
            "/2.0/repositories/acme/project/pullrequests",
        ),
        (
            ["repo", "list", "--workspace", "other"],
            "/2.0/repositories/other",
        ),
    ] {
        let expected = server.mock(|when, then| {
            when.method(GET).path(path);
            then.json_body(json!({"values":[]}));
        });
        let output = run_with_origin(&server, origin, &args);
        assert!(output.status.success(), "{args:?}: {output:?}");
        expected.assert();
    }
}

#[test]
fn repo_list_json_reads_config_and_calls_server() {
    let server = MockServer::start();
    let repos = server.mock(|when, then| {
        when.method(GET).path("/2.0/repositories/acme");
        then.json_body(json!({
            "values": [
                {"slug": "one", "full_name": "acme/one"}
            ]
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args(["repo", "list", "--workspace", "acme", "--output", "json"])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body[0]["full_name"], "acme/one");
    repos.assert();
}

#[test]
fn repo_list_json_fields_projects_requested_keys() {
    let server = MockServer::start();
    let repos = server.mock(|when, then| {
        when.method(GET).path("/2.0/repositories/acme");
        then.json_body(json!({
            "values": [
                {
                    "slug": "one",
                    "full_name": "acme/one",
                    "name": "one",
                    "uuid": "{repo-1}"
                }
            ]
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "repo",
            "list",
            "--workspace",
            "acme",
            "--output",
            "json",
            "--json-fields",
            "slug,full_name",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body[0]["slug"], "one");
    assert_eq!(body[0]["full_name"], "acme/one");
    assert!(body[0].get("name").is_none());
    repos.assert();
}

#[path = "cli_smoke/repositories.rs"]
mod repositories;

#[path = "cli_smoke/projects.rs"]
mod projects;

#[path = "cli_smoke/permissions.rs"]
mod permissions;

#[path = "cli_smoke/keys.rs"]
mod keys;

#[path = "cli_smoke/webhooks.rs"]
mod webhooks;

#[path = "cli_smoke/refs.rs"]
mod refs;

#[path = "cli_smoke/search.rs"]
mod search;

fn run_snippet(server: &MockServer, args: &[&str]) -> std::process::Output {
    let (_temp, config) = report_config(server);
    bb_command()
        .arg("snippet")
        .args(args)
        .args(["--workspace", "acme"])
        .env("BB_CONFIG_PATH", config)
        .output()
        .unwrap()
}

#[test]
fn snippet_list_preserves_role_page_boundaries_and_projection() {
    let server = MockServer::start();
    let first = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/snippets/acme")
            .query_param("role", "member");
        then.json_body(json!({
            "values":[{"id":"B4","title":"Notes","is_private":true}],
            "next":format!("{}/more?cursor=x%2By",server.base_url())
        }));
    });
    let second = server.mock(|when, then| {
        when.method(GET).path("/more").query_param("cursor", "x+y");
        then.json_body(json!({"values":[{"id":17,"title":"Next"}]}));
    });

    let output = run_snippet(&server, &["list", "--role", "member"]);
    assert!(output.status.success(), "{output:?}");
    let table = String::from_utf8(output.stdout).unwrap();
    assert!(table.contains("B4") && table.contains("Notes") && table.contains("private"));
    second.assert_hits(0);

    let output = run_snippet(
        &server,
        &[
            "list",
            "--role",
            "member",
            "--all",
            "--output",
            "json",
            "--json-fields",
            "id",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let values: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(values, json!([{"id":"B4"},{"id":17}]));
    first.assert_hits(2);
    second.assert();
}

#[test]
fn snippet_list_fails_when_a_value_is_not_a_snippet() {
    // On the Free plan, Bitbucket answers HTTP 200 with a notice in values (checked 2026-12-29).
    let notice = "A workspace on a Free plan does not support snippets. Upgrade to a Standard or Premium plan: https://support.atlassian.com/plans";
    for (value, expected) in [
        (json!(notice), notice),
        (json!("Upgrade\u{1b}[31m\nnow"), "Upgrade [31m now"),
        (json!("\n"), "expected a values array of snippets"),
        (json!(null), "expected a values array of snippets"),
    ] {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(GET).path("/2.0/snippets/acme");
            then.json_body(json!({"values":[{"id":"B4","title":"Notes"}],"next":"/more"}));
        });
        server.mock(|when, then| {
            when.method(GET).path("/2.0/snippets/free");
            then.json_body(json!({"page":1,"pagelen":30,"values":[value]}));
        });
        server.mock(|when, then| {
            when.method(GET).path("/more");
            then.json_body(json!({"values":[value]}));
        });
        let (_temp, config) = report_config(&server);
        for target in [&["free"][..], &["free", "--all"], &["acme", "--all"]] {
            for mode in [
                &[][..],
                &["--output", "json"],
                &["--output", "json", "--json-fields", "id"],
            ] {
                let output = bb_command()
                    .args(["snippet", "list", "--workspace"])
                    .args(target)
                    .args(mode)
                    .env("BB_CONFIG_PATH", &config)
                    .output()
                    .unwrap();
                assert_eq!(output.status.code(), Some(1), "{output:?}");
                let message = if mode.is_empty() {
                    assert!(output.stdout.is_empty(), "{output:?}");
                    String::from_utf8(output.stderr).unwrap()
                } else {
                    assert!(output.stderr.is_empty(), "{output:?}");
                    let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
                    assert_eq!(body["error"]["code"], "internal_error");
                    body["error"]["message"].as_str().unwrap().to_owned()
                };
                assert!(message.trim_end().ends_with(expected), "{message:?}");
            }
        }
    }
}

#[test]
fn snippet_list_accepts_an_empty_list() {
    let server = MockServer::start();
    let list = server.mock(|when, then| {
        when.method(GET).path("/2.0/snippets/acme");
        then.json_body(json!({"values":[]}));
    });
    let table = run_snippet(&server, &["list"]);
    assert!(table.status.success(), "{table:?}");
    let json = run_snippet(&server, &["list", "--output", "json"]);
    assert!(json.status.success(), "{json:?}");
    assert_eq!(String::from_utf8(json.stdout).unwrap().trim(), "[]");
    list.assert_hits(2);
}

#[test]
fn snippet_get_infers_workspace_and_keeps_api_fields_separate_from_json_fields() {
    let server = MockServer::start();
    let get = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/snippets/acme/B4")
            .query_param("fields", "id,title,files");
        then.json_body(json!({"id":"B4","title":"Example","files":{"one.txt":{}}}));
    });
    let output = run_with_origin(
        &server,
        "git@bitbucket.org:acme/widgets.git",
        &[
            "snippet",
            "view",
            "B4",
            "--fields",
            "id,title,files",
            "--output",
            "json",
            "--json-fields",
            "title",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
        json!({"title":"Example"})
    );
    let output = run_snippet(&server, &["get", "B4", "--fields", "id,title,files"]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("B4") && text.contains("Example") && text.contains("one.txt"));
    get.assert_hits(2);
}

#[test]
fn snippet_file_encodes_each_segment_and_preserves_bytes_after_redirect() {
    let server = MockServer::start();
    let bytes = b"{\"data\":\x00\xfe\xff}\r\n";
    let head = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/snippets/acme/B4/files/lib/a%20%23%3F%25%ED%95%9C.json");
        then.status(302)
            .header("location", "/2.0/snippets/acme/B4/abc123/files/data.json");
    });
    let pinned = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/snippets/acme/B4/abc123/files/data.json")
            .header("authorization", "Bearer token-123");
        then.header("content-type", "application/json").body(bytes);
    });
    let output = run_snippet(&server, &["file", "B4", "lib/a #?%한.json"]);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(output.stdout, bytes);
    head.assert();
    pinned.assert();
}

#[test]
fn snippet_file_avoids_reformatting_json_or_following_foreign_redirects() {
    let server = MockServer::start();
    let other = MockServer::start();
    let raw = b"{    \"answer\" : 42   }";
    let file = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/snippets/acme/B4/files/data.json");
        then.header("content-type", "application/json").body(raw);
    });
    let redirect = server.mock(|when, then| {
        when.method(GET).path("/2.0/snippets/acme/B4/files/other");
        then.status(302).header("location", other.base_url());
    });
    let foreign = other.mock(|_, then| {
        then.body("outside");
    });
    let output = run_snippet(&server, &["file", "B4", "data.json"]);
    assert!(output.status.success());
    assert_eq!(output.stdout, raw);
    let rejected = run_snippet(&server, &["file", "B4", "other"]);
    assert_eq!(rejected.status.code(), Some(1));
    assert!(rejected.stdout.is_empty());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("origin"));
    file.assert();
    redirect.assert();
    foreign.assert_hits(0);
}

#[test]
fn snippet_read_rejects_invalid_paths_and_projection_before_http() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    for id in ["", ".", "..", "a/b", r"a\b", "%2e%2e", "a?b", "a#b"] {
        let output = run_snippet(&server, &["get", id, "--output", "json"]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let error: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(error["error"]["code"], "invalid_input");
    }
    for path in ["", ".", "../a", "dir/../a", "a//b", "/a", "a/", r"..\a"] {
        let output = run_snippet(&server, &["file", "B4", path]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty());
    }
    for args in [
        &["file", "..", "data"][..],
        &["list", "--json-fields", "title"],
        &["get", "B4", "--output", "json", "--json-fields", "unknown"],
    ] {
        assert_eq!(run_snippet(&server, args).status.code(), Some(1));
    }
    any.assert_hits(0);
}

#[test]
fn snippet_read_routes_api_errors_to_the_correct_stream() {
    let server = MockServer::start();
    let denied = server.mock(|when, then| {
        when.method(GET);
        then.status(403)
            .json_body(json!({"error":{"message":"Missing permission"}}));
    });
    for args in [
        &["list", "--output", "json"][..],
        &["get", "B4", "--output", "json"],
    ] {
        let output = run_snippet(&server, args);
        assert_write_error(&output, "json", 403);
    }
    let output = run_snippet(&server, &["file", "B4", "file.txt"]);
    assert_write_error(&output, "text", 403);
    denied.assert_hits(3);
}

fn has_form_part(request: &HttpMockRequest, disposition: &str, data: &[u8]) -> bool {
    let Some(boundary) = request
        .headers
        .iter()
        .flatten()
        .find(|(key, _)| key.eq_ignore_ascii_case("content-type"))
        .and_then(|(_, value)| value.strip_prefix("multipart/form-data; boundary="))
    else {
        return false;
    };
    let body = request.body.as_deref().unwrap_or_default();
    let header = format!("--{boundary}\r\nContent-Disposition: form-data; {disposition}\r\n");
    let Some(start) = body
        .windows(header.len())
        .position(|part| part == header.as_bytes())
    else {
        return false;
    };
    let part = &body[start..];
    let Some(offset) = part.windows(4).position(|segment| segment == b"\r\n\r\n") else {
        return false;
    };
    part[offset + 4..]
        .strip_prefix(data)
        .is_some_and(|rest| rest.starts_with(format!("\r\n--{boundary}").as_bytes()))
}

#[test]
fn snippet_create_sends_private_multipart_with_binary_and_text_files() {
    const BYTES: &[u8] = b"\x00\xff\xfe\r\n\x00data\n";
    let server = MockServer::start();
    let create = server.mock(|when, then| {
        when.method(POST)
            .path("/2.0/snippets/acme")
            .header("authorization", "Bearer token-123")
            .matches(|request| {
                has_form_part(request, r#"name="title""#, b"My notes")
                    && has_form_part(request, r#"name="is_private""#, b"true")
                    && has_form_part(request, r#"name="file"; filename="data.bin""#, BYTES)
                    && has_form_part(
                        request,
                        r#"name="file"; filename="my notes.txt""#,
                        b"one\ntwo",
                    )
            });
        then.status(201)
            .json_body(json!({"id":"B4","title":"My notes","is_private":true}));
    });
    let temp = tempdir().unwrap();
    let binary = temp.path().join("data.bin");
    let text = temp.path().join("my notes.txt");
    fs::write(&binary, BYTES).unwrap();
    fs::write(&text, "one\ntwo").unwrap();
    let output = run_snippet(
        &server,
        &[
            "create",
            "--file",
            binary.to_str().unwrap(),
            "--title",
            "My notes",
            "--file",
            text.to_str().unwrap(),
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("acme") && stdout.contains("B4") && stdout.contains("My notes"));
    create.assert();
}

#[test]
fn snippet_create_public_is_explicit_and_returns_api_json() {
    let server = MockServer::start();
    let value = json!({"id":23, "is_private":false, "files":{"empty":{}}});
    let create = server.mock(|when, then| {
        when.method(POST)
            .path("/2.0/snippets/acme")
            .matches(|request| {
                has_form_part(request, r#"name="is_private""#, b"false")
                    && has_form_part(request, r#"name="file"; filename="empty""#, b"")
            });
        then.status(201).json_body(value.clone());
    });
    let temp = tempdir().unwrap();
    let path = temp.path().join("empty");
    fs::write(&path, []).unwrap();
    let output = run_snippet(
        &server,
        &[
            "create",
            "--public",
            "--file",
            path.to_str().unwrap(),
            "--output",
            "json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
        value
    );
    create.assert();
}

#[test]
fn snippet_update_removes_files_without_uploading_a_file_or_changing_visibility() {
    let server = MockServer::start();
    let update = server.mock(|when, then| {
        when.method(PUT)
            .path("/2.0/snippets/acme/B4")
            .matches(|request| {
                let body = String::from_utf8_lossy(request.body.as_deref().unwrap_or_default());
                has_form_part(request, r#"name="files""#, b"out.log")
                    && body.contains("name=\"files\"\r\n\r\ndir/old.txt\r\n")
                    && !body.contains("name=\"file\"")
                    && !body.contains("name=\"is_private\"")
                    && !body.contains("name=\"title\"")
            });
        then.json_body(json!({"id":"B4", "files":{}}));
    });
    let output = run_snippet(
        &server,
        &[
            "update",
            "B4",
            "--remove-file",
            "out.log",
            "--remove-file",
            "dir/old.txt",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("acme") && stdout.contains("B4"));
    update.assert();
}

#[test]
fn snippet_edit_combines_file_replacement_removal_and_metadata() {
    let server = MockServer::start();
    let update = server.mock(|when, then| {
        when.method(PUT)
            .path("/2.0/snippets/acme/B4")
            .matches(|request| {
                has_form_part(
                    request,
                    r#"name="file"; filename="notes.txt""#,
                    b"new contents",
                ) && has_form_part(request, r#"name="files""#, b"out.log")
                    && has_form_part(request, r#"name="is_private""#, b"true")
                    && has_form_part(request, r#"name="title""#, b"Updated")
            });
        then.json_body(json!({"id":"B4","title":"Updated"}));
    });
    let temp = tempdir().unwrap();
    let path = temp.path().join("notes.txt");
    fs::write(&path, "new contents").unwrap();
    let output = run_snippet(
        &server,
        &[
            "edit",
            "B4",
            "--file",
            path.to_str().unwrap(),
            "--remove-file",
            "out.log",
            "--private",
            "--title",
            "Updated",
            "--output",
            "json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
        json!({"id":"B4","title":"Updated"})
    );
    update.assert();
}

#[test]
fn snippet_update_sends_only_explicit_metadata_in_json() {
    let server = MockServer::start();
    for (args, expected) in [
        (&["--title", "New title"][..], json!({"title":"New title"})),
        (&["--public"], json!({"is_private":false})),
        (
            &["--private", "--title", "New title"],
            json!({"is_private":true, "title":"New title"}),
        ),
    ] {
        let update = server.mock(|when, then| {
            when.method(PUT)
                .path("/2.0/snippets/acme/B4")
                .header("content-type", "application/json")
                .json_body(expected);
            then.json_body(json!({"id":"B4"}));
        });
        let output = run_snippet(&server, &[&["update", "B4"][..], args].concat());
        assert!(output.status.success(), "{output:?}");
        update.assert();
    }
}

#[test]
fn snippet_writes_reject_missing_files_ambiguous_names_and_invalid_updates_before_http() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let temp = tempdir().unwrap();
    let valid = temp.path().join("notes.txt");
    fs::write(&valid, "ok").unwrap();
    let valid = valid.to_str().unwrap();
    let missing = temp.path().join("missing");
    let missing = missing.to_str().unwrap();
    for args in [
        &["create"][..],
        &["create", "--file", valid, "--public", "--private"],
        &["update", "B4", "--public", "--private"],
    ] {
        let output = run_snippet(&server, args);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
    }
    for args in [
        &["create", "--file", missing][..],
        &["create", "--file", valid, "--file", missing],
        &["create", "--file", temp.path().to_str().unwrap()],
        &["create", "--file", valid, "--file", valid],
        &["update", "B4"],
        &["update", "B4", "--file", missing],
        &["update", "..", "--title", "Title"],
        &["update", "B4", "--remove-file", "../a"],
        &[
            "update",
            "B4",
            "--file",
            valid,
            "--remove-file",
            "notes.txt",
        ],
    ] {
        let output = run_snippet(&server, &[args, &["--output", "json"]].concat());
        assert_eq!(output.status.code(), Some(1), "{args:?} {output:?}");
        assert!(output.stderr.is_empty());
        let error: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(matches!(
            error["error"]["code"].as_str(),
            Some("invalid_input" | "io_error")
        ));
    }
    any.assert_hits(0);
}

#[test]
fn snippet_writes_return_json_errors_on_permission_denied() {
    let server = MockServer::start();
    let denied = server.mock(|_, then| {
        then.status(403)
            .json_body(json!({"error":{"message":"No access"}}));
    });
    let temp = tempdir().unwrap();
    let path = temp.path().join("file.txt");
    fs::write(&path, "test").unwrap();
    let path = path.to_str().unwrap();
    for args in [
        &["create", "--file", path][..],
        &["update", "B4", "--title", "New"],
        &["update", "B4", "--file", path],
    ] {
        let output = run_snippet(&server, &[args, &["--output", "json"]].concat());
        assert_write_error(&output, "json", 403);
    }
    denied.assert_hits(3);
}

#[test]
fn snippet_delete_reports_workspace_and_id_only_after_204() {
    let server = MockServer::start();
    let delete = server.mock(|when, then| {
        when.method(DELETE)
            .path("/2.0/snippets/acme/B4")
            .header("authorization", "Bearer token-123");
        then.status(204);
    });
    let text = run_snippet(&server, &["delete", "B4"]);
    assert!(text.status.success(), "{text:?}");
    assert!(text.stderr.is_empty());
    let message = String::from_utf8(text.stdout).unwrap();
    assert!(message.contains("Deleted") && message.contains("B4") && message.contains("acme"));
    let json = run_snippet(&server, &["delete", "B4", "--output", "json"]);
    assert!(json.status.success(), "{json:?}");
    assert!(json.stderr.is_empty());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&json.stdout).unwrap(),
        json!({"workspace":"acme","id":"B4","ok":true,"action":"deleted"})
    );
    delete.assert_hits(2);
}

#[test]
fn snippet_delete_keeps_the_403_summary_and_names_the_required_scope() {
    let server = MockServer::start();
    let denied = server.mock(|when, then| {
        when.method(DELETE).path("/2.0/snippets/acme/B4");
        then.status(403)
            .json_body(json!({"error":{"message":"Insufficient permissions"}}));
    });
    for mode in ["text", "json"] {
        let output = run_snippet(&server, &["delete", "B4", "--output", mode]);
        assert_write_error(&output, mode, 403);
        let message = if mode == "json" {
            let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            value["error"]["message"].as_str().unwrap().to_owned()
        } else {
            String::from_utf8(output.stderr).unwrap()
        };
        assert!(message.contains("Insufficient permissions"), "{message}");
        assert!(message.contains("delete:snippet:bitbucket"), "{message}");
    }
    denied.assert_hits(2);
}

#[test]
fn snippet_delete_rejects_unexpected_status_without_false_scope_advice() {
    let server = MockServer::start();
    for status in [200, 202, 404, 429] {
        let id = format!("B{status}");
        let delete = server.mock(|when, then| {
            when.method(DELETE).path(format!("/2.0/snippets/acme/{id}"));
            then.status(status).body("<html>login</html>");
        });
        for mode in ["text", "json"] {
            let output = run_snippet(&server, &["delete", &id, "--output", mode]);
            assert_write_error(&output, mode, status);
            let message = [output.stdout, output.stderr].concat();
            let message = String::from_utf8(message).unwrap();
            assert!(!message.contains("delete:snippet:bitbucket"));
            assert!(!message.contains("deleted") && !message.contains("Deleted"));
            assert!(!message.contains("<html>"));
        }
        delete.assert_hits(2);
    }
}

#[test]
fn snippet_delete_rejects_unsafe_targets_before_http() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(204);
    });
    for id in [
        "",
        ".",
        "..",
        "../other",
        r"..\other",
        "%2e%2e",
        "x/y",
        "x?y",
        "x#y",
    ] {
        let output = run_snippet(&server, &["delete", id, "--output", "json"]);
        assert_eq!(output.status.code(), Some(1), "{id} {output:?}");
        let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(body["error"]["code"], "invalid_input");
    }
    let invalid_format = run_snippet(&server, &["delete", "B4", "--output", "table"]);
    assert_eq!(invalid_format.status.code(), Some(1));
    any.assert_hits(0);
}

#[test]
fn snippet_commands_appear_in_help_and_every_completion() {
    for args in [&[][..], &["snippet"], &["snippet", "--help"]] {
        let output = bb_command().args(args).output().unwrap();
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains("snippet"));
        if !args.is_empty() {
            for command in [
                "list", "get", "view", "file", "create", "update", "edit", "delete",
            ] {
                assert!(text.contains(command), "{text}");
            }
            assert!(!text.contains("--repository"));
        }
    }
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let output = bb_command().args(["completion", shell]).output().unwrap();
        assert!(output.status.success());
        let script = String::from_utf8(output.stdout)
            .unwrap()
            .replace(['"', '\''], "")
            .replace(',', " ");
        assert!(
            script.lines().any(|line| line.contains("snippet")
                && line.contains("list get view file create update edit delete")),
            "{shell}"
        );
        assert!(
            script.lines().any(|line| line.contains("snippet")
                && line.contains("repo")
                && line.contains("pipeline")),
            "{shell}"
        );
    }
}

const PR_STATES: &[&str] = &["OPEN", "MERGED", "DECLINED", "SUPERSEDED"];
const PR_MERGE_STRATEGIES: &[&str] = &[
    "merge_commit",
    "squash",
    "fast_forward",
    "squash_fast_forward",
    "rebase_fast_forward",
    "rebase_merge",
];

fn query_is(request: &HttpMockRequest, expected: &[(&str, &str)]) -> bool {
    request
        .query_params
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .eq(expected.iter().copied())
}

#[test]
fn pr_list_repeats_states_in_order_only_on_the_first_page() {
    let server = MockServer::start();
    let first = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pullrequests")
            .matches(|request| {
                query_is(
                    request,
                    &[
                        ("state", "MERGED"),
                        ("state", "SUPERSEDED"),
                        ("state", "OPEN"),
                        ("state", "MERGED"),
                        ("sort", "-updated_on"),
                        ("fields", "values.id,next"),
                        ("pagelen", "50"),
                    ],
                )
            });
        then.json_body(json!({"values":[{"id":9}], "next":"/next?cursor=abc"}));
    });
    let next = server.mock(|when, then| {
        when.method(GET).path("/next").matches(|request| {
            query_is(request, &[("cursor", "abc"), ("fields", "values.id,next")])
        });
        then.json_body(json!({"values":[{"id":3}]}));
    });
    let (_temp, config) = report_config(&server);
    let output = bb_command()
        .args(["pr", "list", "-R", "acme/widgets"])
        .args(["--all", "--output", "json"])
        .args(["--state", " merged ", "--state", "SUPERSEDED"])
        .args(["--state=open", "--state", "MERGED", "--q", "  "])
        .args(["--sort=-updated_on", "--fields", "values.id,next"])
        .env("BB_CONFIG_PATH", config)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
        json!([{"id":9},{"id":3}])
    );
    first.assert();
    next.assert();
}

#[test]
fn pr_list_sends_states_inside_the_filter_when_both_are_present() {
    // Bitbucket ignores a separate state parameter when q is present.
    for (args, q) in [
        (
            &["--state", "merged", "--q", "id=1 OR id=2"][..],
            r#"(state="MERGED") AND (id=1 OR id=2)"#,
        ),
        (
            &[
                "--state",
                "OPEN",
                "--q",
                r#" title~"x" "#,
                "--state",
                "DECLINED",
            ],
            r#"(state="OPEN" OR state="DECLINED") AND (title~"x")"#,
        ),
        (&["--q", "id=1 OR id=2"], "id=1 OR id=2"),
    ] {
        for paging in [&["--limit", "50"][..], &["--all"]] {
            let server = MockServer::start();
            let list = server.mock(|when, then| {
                when.method(GET)
                    .path("/2.0/repositories/acme/widgets/pullrequests")
                    .query_param("q", q)
                    .query_param("sort", "-id")
                    .query_param("pagelen", "50")
                    .matches(|request| request.query_params.as_ref().unwrap().len() == 3);
                then.json_body(json!({"values": [{"id": 1}]}));
            });
            let output = run_write(
                &server,
                &[&["pr", "list", "--sort=-id"][..], args, paging].concat(),
                "json",
            );
            assert!(output.status.success(), "{args:?} {output:?}");
            list.assert();
        }
    }
}

#[test]
fn pr_list_labels_only_single_state_filters() {
    let server = MockServer::start();
    let list = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pullrequests");
        then.json_body(json!({"values":[]}));
    });
    let (_temp, config) = report_config(&server);
    for (args, label) in [
        (&[][..], "pull requests"),
        (&["--state", " declined "], "declined pull requests"),
        (&["--state", "superseded"], "superseded pull requests"),
        (
            &["--state", "MERGED", "--q", "draft=false"],
            "merged pull requests",
        ),
        (&["--state", "OPEN", "--state", "MERGED"], "pull requests"),
    ] {
        let output = bb_command()
            .args(["pr", "list", "-R", "acme/widgets"])
            .args(args)
            .env("BB_CONFIG_PATH", &config)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(
            stdout.lines().next().unwrap(),
            format!("Showing 0 {label} in acme/widgets")
        );
    }
    list.assert_hits(5);
}

#[test]
fn pr_list_limit_uses_bitbucket_page_bounds_and_stops_at_requested_count() {
    let server = MockServer::start();
    let next_page = server.mock(|when, then| {
        when.method(GET).path("/next");
        then.json_body(json!({"values":[{"id":3,"title":"three"}]}));
    });
    let pull_requests = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pullrequests")
            .matches(|request| query_is(request, &[("state", "DECLINED"), ("pagelen", "10")]));
        then.json_body(json!({
            "values": [
                {"id":1,"title":"one"},
                {"id":2,"title":"two"}
            ],
            "next": format!("{}/next", server.base_url())
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pr",
            "list",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--state",
            " declined ",
            "--limit",
            "1",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body.as_array().map(Vec::len), Some(1));
    assert_eq!(body[0]["id"], 1);
    pull_requests.assert();
    assert_eq!(next_page.hits(), 0);
}

#[test]
fn pr_list_all_is_quiet_when_stderr_is_not_a_terminal() {
    let server = MockServer::start();
    let pull_requests = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pullrequests")
            .matches(|request| query_is(request, &[("pagelen", "50")]));
        then.json_body(json!({
            "values": [{"id":1,"title":"one"}],
            "size":1
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pr",
            "list",
            "-R",
            "acme/widgets",
            "--all",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    pull_requests.assert();
}

#[test]
fn pr_list_and_merge_reject_unsupported_values_before_http() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let (_temp, config) = report_config(&server);
    for args in [
        &["list", "--state", "OPEN", "--state", "ALL"][..],
        &["list", "--state", "OPEN,MERGED"],
        &["list", "--state", "  "],
        &["merge", "42", "--strategy", "rebase"],
        &["merge", "42", "--strategy", "  "],
    ] {
        let output = bb_command()
            .args(["pr", "-R", "acme/widgets"])
            .args(args)
            .args(["--output", "json"])
            .env("BB_CONFIG_PATH", &config)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{args:?} {output:?}");
        assert!(output.stderr.is_empty());
        let error: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(error["error"]["code"], "invalid_input");
    }
    any.assert_hits(0);
}

#[test]
fn help_contract_limits_repository_to_supported_groups() {
    for (args, supported) in [
        (&["api"][..], false),
        (&["auth", "switch"], false),
        (&["repo", "list"], false),
        (&["repo", "get"], true),
        (&["repo", "create"], true),
        (&["repo", "update"], true),
        (&["repo", "delete"], true),
        (&["repo", "fork", "create"], true),
        (&["repo", "fork", "list"], true),
        (&["branch", "get"], true),
        (&["tag", "delete"], true),
        (&["completion"], false),
        (&["version"], false),
        (&["skill"], false),
        (&["pr", "list"], true),
        (&["pipeline", "get"], true),
        (&["deployment", "get"], true),
        (&["deployment", "environment", "delete"], true),
        (&["commit", "report", "list"], true),
    ] {
        let output = bb_command().args(args).arg("--help").output().unwrap();
        assert_eq!(output.status.code(), Some(0));
        assert!(output.stderr.is_empty());
        let help = String::from_utf8(output.stdout).unwrap();
        assert_eq!(help.contains("--repository"), supported, "{args:?}");
        assert_eq!(help.contains("-R,"), supported, "{args:?}");
    }
}

#[test]
fn help_contract_switch_requires_profile() {
    let output = bb_command()
        .args(["auth", "switch", "--help"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("Usage: bb auth switch --profile <NAME>"));
}

#[test]
fn help_contract_invalid_commands_never_send_requests() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let (_temp, config) = report_config(&server);
    for args in [
        &["api", "user", "-R", "acme/widgets"][..],
        &["-R", "acme/widgets", "api", "user"],
        &["auth", "switch"],
        &["auth", "switch", "--profile", "  "],
        &["repo", "list", "-R", "acme/widgets"],
        &[
            "pr",
            "list",
            "-R",
            "acme/widgets",
            "--repo",
            "widgets",
            "--output",
            "json",
        ],
        &["api", "user", "--output", "json"],
    ] {
        let output = bb_command()
            .args(args)
            .env("BB_CONFIG_PATH", &config)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.is_empty());
    }
    for mode in ["text", "json"] {
        let output = run_write(
            &server,
            &["pr", "merge", "42", "--strategy", "invalid"],
            mode,
        );
        assert_eq!(output.status.code(), Some(1));
        if mode == "json" {
            assert!(output.stderr.is_empty());
            let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(body["error"]["code"], "invalid_input");
        } else {
            assert!(output.stdout.is_empty());
            assert!(String::from_utf8_lossy(&output.stderr).contains("--strategy"));
        }
    }
    any.assert_hits(0);
}

#[test]
fn api_help_includes_input_flag() {
    let output = bb_command()
        .args(["api", "--help"])
        .output()
        .expect("command should run");
    assert!(output.status.success());

    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(stdout.contains("--input <INPUT>"));
    assert!(stdout.contains("Usage: bb api [OPTIONS] <ENDPOINT>"));
    assert!(!stdout.contains("[ENDPOINT]"));
}

#[test]
fn help_contract_missing_api_endpoint_keeps_json_usage_error() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let output = run_api(&server, &[]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(body["error"]["code"], "invalid_input");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("<endpoint>")
    );
    any.assert_hits(0);
}

#[test]
fn api_post_with_input_file_sends_json_body() {
    let server = MockServer::start();
    let api = server.mock(|when, then| {
        when.method(POST)
            .path("/2.0/repositories/acme/widgets/pullrequests/42/comments")
            .json_body(json!({
                "content": {
                    "raw": "reply body"
                }
            }));
        then.header("content-type", "application/json")
            .json_body(json!({
                "id": 91
            }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    let body_path = temp.path().join("body.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));
    fs::write(&body_path, r#"{"content":{"raw":"reply body"}}"#).unwrap();

    let output = bb_command()
        .args([
            "api",
            "--method",
            "POST",
            "--input",
            body_path.to_str().expect("path should be utf-8"),
            "repositories/acme/widgets/pullrequests/42/comments",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["id"], 91);
    api.assert();
}

#[test]
fn api_post_with_stdin_input_sends_json_body() {
    let server = MockServer::start();
    let api = server.mock(|when, then| {
        when.method(POST)
            .path("/2.0/repositories/acme/widgets/pullrequests/42/comments")
            .json_body(json!({
                "content": {
                    "raw": "stdin body"
                }
            }));
        then.header("content-type", "application/json")
            .json_body(json!({
                "id": 92
            }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    // A stdin regression deadlocks the binary, so cap the wait: fail fast instead of hanging CI.
    let output = AssertCommand::from_std(bb_command())
        .args([
            "api",
            "--method",
            "POST",
            "--input",
            "-",
            "repositories/acme/widgets/pullrequests/42/comments",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .write_stdin(r#"{"content":{"raw":"stdin body"}}"#)
        .timeout(Duration::from_secs(30))
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["id"], 92);
    api.assert();
}

#[test]
fn api_rejects_paginate_with_input() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let (temp, config_path) = report_config(&server);
    let body_path = temp.path().join("body.json");
    fs::write(&body_path, r#"{"content":{"raw":"reply body"}}"#).unwrap();

    let output = bb_command()
        .args([
            "api",
            "--method",
            "POST",
            "--input",
            body_path.to_str().expect("path should be utf-8"),
            "--paginate",
            "repositories/acme/widgets/pullrequests/42/comments",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["error"]["code"], "invalid_input");
    assert_eq!(
        body["error"]["message"],
        "--paginate cannot be combined with --input"
    );
    any.assert_hits(0);
}

fn run_api(server: &MockServer, args: &[&str]) -> std::process::Output {
    let (_temp, config) = report_config(server);
    bb_command()
        .arg("api")
        .args(args)
        .env("BB_CONFIG_PATH", config)
        .output()
        .unwrap()
}

#[path = "cli_smoke/api_upload.rs"]
mod api_upload;

#[path = "cli_smoke/client_errors.rs"]
mod client_errors;

#[test]
fn pagination_rejects_non_get_before_network() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.json_body(json!({"values":[]}));
    });
    for method in ["POST", "put", "DELETE", "PATCH", "HEAD"] {
        let output = run_api(&server, &["items", "--paginate", "--method", method]);
        assert_eq!(output.status.code(), Some(1));
        let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(body["error"]["code"], "invalid_input");
        assert!(body["error"]["message"].as_str().unwrap().contains("GET"));
    }
    any.assert_hits(0);
}

#[test]
fn pagination_requires_values_array() {
    for page in [
        json!({"id":42}),
        json!({"values":null}),
        json!({"values":{}}),
        json!([[], null, null]),
        json!({"values":[]}),
    ] {
        let server = MockServer::start();
        let first = server.mock(|when, then| {
            when.method(GET).path("/2.0/items");
            then.json_body(page.clone());
        });
        let output = run_api(&server, &["items", "--paginate", "--method", "get"]);
        let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        if page["values"].is_array() {
            assert!(output.status.success());
            assert_eq!(body, json!([]));
        } else {
            assert_eq!(output.status.code(), Some(1));
            assert!(
                body["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("values")
            );
        }
        first.assert();
    }
}

#[test]
fn api_pagination_matches_pr_routes_under_the_configured_base_path() {
    let server = MockServer::start();
    let temp = tempdir().unwrap();
    let config = temp.path().join("config.json");
    let base = server.url("/proxy/2.0");
    write_config(&config, &base);

    for route in [
        "repositories/acme/widgets/pullrequests",
        "repositories/acme/widgets/pullrequests/",
        "repositories/acme/widgets/pullrequests/42/activity",
        "repositories/acme/widgets/pullrequests/42/activity/",
        "repositories/acme/widgets/pullrequests/activity",
        "workspaces/acme/pullrequests/%7Buser-1%7D",
    ] {
        let first = server.mock(|when, then| {
            when.method(GET)
                .path(format!("/proxy/2.0/{route}"))
                .matches(|r| query_is(r, &[("fields", "values.id,next"), ("pagelen", "50")]));
            then.json_body(json!({"values":[{"id":1}]}));
        });
        for path in [
            format!("/{route}"),
            format!("{base}/{route}"),
            route.to_string(),
        ] {
            let endpoint = format!("{path}?fields=values.id,next");
            let output = bb_command()
                .args(["api", &endpoint, "--paginate"])
                .env("BB_CONFIG_PATH", &config)
                .output()
                .unwrap();
            assert!(output.status.success(), "{endpoint}: {output:?}");
        }
        first.assert_hits(3);
    }
}

#[test]
fn api_pagination_preserves_an_explicit_pr_page_size_and_reports_rejection() {
    let server = MockServer::start();
    let route = "repositories/acme/widgets/pullrequests";
    let explicit = server.mock(|when, then| {
        when.method(GET)
            .path(format!("/2.0/{route}"))
            .matches(|r| query_is(r, &[("pagelen", "100")]));
        then.status(400)
            .json_body(json!({"error":{"message":"Invalid pagelen"}}));
    });
    let output = run_api(&server, &[&format!("{route}?pagelen=100"), "--paginate"]);
    assert_eq!(output.status.code(), Some(1));
    let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(body["error"]["code"], "api_error");
    assert_eq!(
        body["error"]["message"],
        "api request failed: status 400: Bad Request: Invalid pagelen"
    );
    explicit.assert();
}

#[test]
fn api_pagination_uses_the_standard_page_size_for_similar_paths() {
    let server = MockServer::start();
    for path in [
        "/outside/repositories/acme/widgets/pullrequests",
        "/2.0/repositories/acme/widgets/commit/abcdef/pullrequests",
        "/2.0/repositories/acme//pullrequests",
        "/2.0/repositories/acme/widgets/pullrequests//",
        "/2.0/repositories/acme/widgets/pullrequests/42/activity//",
        "/2.0/repositories/acme/widgets/pullrequests/42//activity/",
        "/2.0/repositories/acme/widgets/pullrequests/42/comments/",
        "/2.0/repositories/acme/widgets/pullrequests/other/activity",
        "/2.0/workspaces/acme/pullrequests",
        "/2.0/workspaces/acme/pullrequests/user-1/extra",
        "/2.0/repositories/acme/widgets/pullrequests/42/activity/extra",
    ] {
        let page = server.mock(|when, then| {
            when.method(GET)
                .path(path)
                .matches(|r| query_is(r, &[("pagelen", "100")]));
            then.json_body(json!({"values":[]}));
        });
        let output = run_api(&server, &[&server.url(path), "--paginate"]);
        assert!(output.status.success(), "{path}: {output:?}");
        page.assert();
    }
}

#[test]
fn fields_are_sent_without_spaces_around_selectors() {
    let server = MockServer::start();
    let first = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pullrequests")
            .query_param("fields", "values.id,next");
        then.json_body(json!({"values": [{"id": 1}], "next": "/more"}));
    });
    let second = server.mock(|when, then| {
        when.method(GET).path("/more");
        then.json_body(json!({"values": [{"id": 2}]}));
    });
    let (_temp, config) = report_config(&server);
    let route = "repositories/acme/widgets/pullrequests";
    for args in [
        &[
            "pr",
            "list",
            "-R",
            "acme/widgets",
            "--all",
            "--output",
            "json",
        ][..],
        &["api", route, "--paginate"],
    ] {
        let output = bb_command()
            .args(args)
            .args(["--fields", " values.id , next"])
            .env("BB_CONFIG_PATH", &config)
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
            json!([{"id": 1}, {"id": 2}])
        );
    }
    first.assert_hits(2);
    second.assert_hits(2);

    // The CLI sends an endpoint query unchanged, so Cloud would leave out `next`.
    let endpoint = format!("{route}?fields=values.id,%20next");
    let output = run_api(&server, &[&endpoint, "--paginate"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("spaces around selectors"));
    first.assert_hits(2);
}

#[test]
fn pagination_fixture() {
    use std::io::{BufRead, BufReader, ErrorKind, Write};
    use std::net::TcpListener;
    use std::thread;

    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/pagination.json")).unwrap();
    let pipeline = &["pipeline", "list"][..];
    for (resource, args, end) in [
        ("pipelines", pipeline, "last"),
        ("deployments", &["deployment", "list"], "last"),
        (
            "environments",
            &["deployment", "environment", "list"],
            "last",
        ),
        ("pipelines", pipeline, "malformed"),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let temp = tempdir().unwrap();
        let config = temp.path().join("config.json");
        write_config(&config, &format!("{origin}/2.0"));
        let mut first = fixture[resource].clone();
        let next = first["next"].as_str().unwrap().to_owned();
        first["next"] = json!(format!("{origin}{next}"));
        let sort = if resource == "pipelines" {
            "sort=-created_on&"
        } else {
            ""
        };
        let fields = "fields=values.uuid%2Cnext";
        let start = format!("/2.0/repositories/acme/widgets/{resource}?{sort}{fields}&pagelen=100");
        let follow = format!("{next}&{fields}");
        let output = thread::scope(|scope| {
            let child = scope.spawn(|| {
                AssertCommand::from_std(bb_command())
                    .args(args)
                    .args([
                        "-R",
                        "acme/widgets",
                        "--all",
                        "--fields",
                        "values.uuid, next",
                    ])
                    .args(["--output", "json"])
                    .env("BB_CONFIG_PATH", &config)
                    .timeout(Duration::from_secs(10))
                    .output()
                    .unwrap()
            });
            // Each page consumes one connection. Closing the listener bounds even a looping client.
            for (target, page) in [(start, &first), (follow, &fixture[end])] {
                let mut stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(e) if e.kind() == ErrorKind::WouldBlock && !child.is_finished() => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(e) => panic!("missing GET {target}: {e}"),
                    }
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut lines = BufReader::new(&stream).lines();
                let request = lines.next().unwrap().unwrap();
                eprintln!("pagination-fixture: request");
                assert_eq!(request, format!("GET {target} HTTP/1.1"));
                while !lines.next().unwrap().unwrap().is_empty() {}
                let body = page.to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
            drop(listener);
            child.join().unwrap()
        });
        assert!(output.stderr.is_empty(), "{output:?}");
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        if end == "malformed" {
            assert_eq!(output.status.code(), Some(1));
            assert_eq!(result["error"]["code"], "internal_error");
            assert!(
                result["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("values")
            );
            let uuid = first["values"][0]["uuid"].as_str().unwrap();
            assert!(!result.to_string().contains(uuid));
        } else {
            assert!(output.status.success(), "{output:?}");
            assert_eq!(
                result,
                json!([first["values"][0], fixture[end]["values"][0]])
            );
        }
    }
}

#[test]
fn pagination_partial_fields_preserve_opaque_next() {
    let server = MockServer::start();
    let first = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pullrequests")
            .matches(|req| query_is(req, &[("fields", "values.id,next"), ("pagelen", "50")]));
        then.json_body(json!({
            "values": (1..=50).map(|id| json!({"id":id})).collect::<Vec<_>>(),
            "next": format!("{}/opaque?cursor=a%2Bb%3D", server.base_url())
        }));
    });
    let second = server.mock(|when, then| {
        when.method(GET)
            .path("/opaque")
            .matches(|req| query_is(req, &[("cursor", "a+b="), ("fields", "values.id,next")]));
        then.json_body(json!({
            "values": (51..=100).map(|id| json!({"id":id})).collect::<Vec<_>>(),
            "next": "?cursor=last&pagelen=10"
        }));
    });
    let third = server.mock(|when, then| {
        when.method(GET).path("/opaque").matches(|req| {
            query_is(
                req,
                &[
                    ("cursor", "last"),
                    ("pagelen", "10"),
                    ("fields", "values.id,next"),
                ],
            )
        });
        then.json_body(json!({"values":[{"id":101},{"id":102}]}));
    });
    let (_temp, config) = report_config(&server);
    for (flags, count) in [
        (&["--limit", "51"][..], 51),
        (&["--all"], 102),
        (&["--limit", "50"], 50),
        (&["--limit", "100"], 100),
        (&["--limit", "101"], 101),
    ] {
        let output = bb_command()
            .args([
                "pr",
                "list",
                "-R",
                "acme/widgets",
                "--output",
                "json",
                "--fields",
                "values.id,next",
            ])
            .args(flags)
            .env("BB_CONFIG_PATH", &config)
            .output()
            .unwrap();
        assert!(output.status.success(), "{flags:?}: {output:?}");
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            rows,
            (1..=count).map(|id| json!({"id":id})).collect::<Vec<_>>()
        );
    }
    first.assert_hits(5);
    second.assert_hits(4);
    third.assert_hits(2);
}

#[test]
fn pagination_resolves_query_only_next_against_the_page() {
    let server = MockServer::start();
    let first = server.mock(|when, then| {
        when.path("/2.0/items").query_param("pagelen", "100");
        then.json_body(json!({"values":[1], "next":"?cursor=a%2Bb"}));
    });
    let second = server.mock(|when, then| {
        when.path("/2.0/items").query_param("cursor", "a+b");
        then.json_body(json!({"values":[2]}));
    });
    let output = run_api(&server, &["items", "--paginate"]);
    assert!(output.status.success());
    assert_eq!(
        serde_json::from_slice::<Vec<u64>>(&output.stdout).unwrap(),
        [1, 2]
    );
    first.assert();
    second.assert();
}

#[test]
fn pagination_rejects_fields_that_hide_next() {
    let server = MockServer::start();
    let first = server.mock(|_, then| {
        then.json_body(json!({"values": (1..=100).collect::<Vec<_>>()}));
    });
    let (_temp, config) = report_config(&server);
    for flags in [&["--all"][..], &["--limit", "101"]] {
        let output = bb_command()
            .args([
                "pr",
                "list",
                "-R",
                "acme/widgets",
                "--output",
                "json",
                "--fields",
                "values.id",
            ])
            .args(flags)
            .env("BB_CONFIG_PATH", &config)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(body["error"]["code"], "invalid_input");
        assert!(body["error"]["message"].as_str().unwrap().contains("next"));
    }
    for args in [
        &["items", "--paginate", "--fields=values.id,-next"][..],
        &["items?fields=values.id", "--paginate"],
    ] {
        assert_eq!(run_api(&server, args).status.code(), Some(1));
    }
    first.assert_hits(0);
}

#[test]
fn http_safety_blocks_foreign_endpoints_pages_and_redirects() {
    let server = MockServer::start();
    let other = MockServer::start();
    let foreign = other.mock(|_, then| {
        then.json_body(json!({"values":[]}));
    });
    let url = format!("{}/other?key=private-marker", other.base_url());
    let first = server.mock(|when, then| {
        when.path("/2.0/items").header_exists("authorization");
        then.json_body(json!({"values":[1],"next":url}));
    });
    let redirect = server.mock(|when, then| {
        when.path("/2.0/redirect").header_exists("authorization");
        then.status(302).header("location", &url);
    });
    for args in [&[url.as_str()][..], &["items", "--paginate"], &["redirect"]] {
        let output = run_api(&server, args);
        assert_eq!(output.status.code(), Some(1));
        assert!(!String::from_utf8_lossy(&output.stdout).contains("private-marker"));
        assert!(output.stderr.is_empty());
    }
    foreign.assert_hits(0);
    first.assert();
    redirect.assert();
}

#[test]
fn http_safety_rejects_userinfo_and_keeps_safe_absolute_urls() {
    let server = MockServer::start();
    let endpoint = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/items")
            .header("authorization", "Bearer token-123");
        then.json_body(json!({"ok":true}));
    });
    let safe = format!("{}/2.0/items", server.base_url());
    let unsafe_url = safe.replace("://", "://user:private-marker@");
    let rejected = run_api(&server, &[&unsafe_url]);
    assert_eq!(rejected.status.code(), Some(1));
    assert!(!String::from_utf8_lossy(&rejected.stdout).contains("private-marker"));
    endpoint.assert_hits(0);
    let accepted = run_api(&server, &[&safe]);
    assert!(accepted.status.success());
    endpoint.assert();
}

#[test]
fn http_safety_does_not_replay_writes() {
    let server = MockServer::start();
    let post = server.mock(|when, then| {
        when.method(POST).path("/2.0/items");
        then.status(307).header("location", "/retry");
    });
    let retry = server.mock(|when, then| {
        when.path("/retry");
        then.status(204);
    });
    let output = run_api(&server, &["items", "--method", "POST"]);
    assert_eq!(output.status.code(), Some(1));
    post.assert();
    retry.assert_hits(0);
}

#[test]
fn http_safety_omits_untrusted_retry_header_and_unexpected_success_body() {
    for status in [429, 200] {
        let server = MockServer::start();
        let delete = server.mock(|when, then| {
            when.method(DELETE)
                .path("/2.0/repositories/acme/widgets/pullrequests/42/approve");
            then.status(status)
                .header("retry-after", "private-marker")
                .body("private-marker");
        });
        for mode in ["text", "json"] {
            let output = run_write(&server, &["pr", "unapprove", "42"], mode);
            assert_write_error(&output, mode, status);
            let message = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
            assert!(!message.contains("private-marker"));
            if status == 429 {
                assert!(message.contains("Try again later"));
            }
        }
        delete.assert_hits(2);
    }
}

#[test]
fn http_safety_bounds_errors_and_limits_retry_guidance() {
    for (status, mime, body) in [
        (
            429,
            "application/json",
            json!({"error":{"message":"private-marker","detail":"界".repeat(5000)}}).to_string(),
        ),
        (403, "text/html", "<html>private-marker</html>".repeat(500)),
        (403, "text/html", "private-marker".to_string()),
        (
            403,
            "application/octet-stream",
            "private-marker".to_string(),
        ),
        (403, "application/json", "private-marker".to_string()),
        (
            500,
            "text/plain",
            format!("{}private-marker", "界".repeat(5000)),
        ),
        (
            400,
            "application/json",
            r#"{"error":{"message":"Bearer private-marker"}}"#.to_string(),
        ),
    ] {
        let server = MockServer::start();
        let merge = server.mock(|when, then| {
            when.method(POST).path(MERGE_PATH);
            then.status(status)
                .header("content-type", mime)
                .header(
                    "retry-after",
                    if status == 429 {
                        "17"
                    } else {
                        "private-marker"
                    },
                )
                .body(&body);
        });
        for mode in ["text", "json"] {
            let output = run_write(&server, &["pr", "merge", "42"], mode);
            assert_write_error(&output, mode, status);
            let message = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
            assert!(message.len() < 512);
            assert!(!message.contains("private-marker"));
            if status == 429 {
                assert!(message.contains("17 seconds"));
            }
        }
        merge.assert_hits(2);
    }
}

#[test]
fn http_safety_keeps_short_api_messages_without_echoing_secrets() {
    for (body, expected) in [
        (
            json!({"error":{"message":"Missing permission","detail":"private-marker"}}),
            Some("Missing permission"),
        ),
        (
            json!({"error":{"message":"권한이 없습니다"}}),
            Some("권한이 없습니다"),
        ),
        (json!({"error":{"message":"token-123"}}), None),
        (
            json!({"error":{"message":"Authorization: Basic private-marker"}}),
            None,
        ),
        (
            json!({"error":{"message":"https://example.invalid/?code=private-marker"}}),
            None,
        ),
        (json!({"error":{"message":"password=private-marker"}}), None),
    ] {
        let server = MockServer::start();
        let denied = server.mock(|when, then| {
            when.method(POST).path(MERGE_PATH);
            then.status(403).json_body(body.clone());
        });
        for mode in ["text", "json"] {
            let output = run_write(&server, &["pr", "merge", "42"], mode);
            assert_write_error(&output, mode, 403);
            let message = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
            assert!(!message.contains("private-marker"));
            assert!(!message.contains("token-123"));
            if let Some(expected) = expected {
                assert!(message.contains(expected), "{message}");
            }
        }
        denied.assert_hits(2);
    }
}

#[test]
fn api_invalid_input_json_emits_error() {
    let server = MockServer::start();
    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    let body_path = temp.path().join("body.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));
    fs::write(&body_path, "{not-json").unwrap();

    let output = bb_command()
        .args([
            "api",
            "--method",
            "POST",
            "--input",
            body_path.to_str().expect("path should be utf-8"),
            "repositories/acme/widgets/pullrequests/42/comments",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["error"]["code"], "invalid_input");
    assert!(
        body["error"]["message"]
            .as_str()
            .expect("message should be a string")
            .contains("invalid JSON body")
    );
}

#[test]
fn api_prints_plain_text_response_verbatim() {
    let server = MockServer::start();
    let log_body = "+ npm test\nfailed with exit code 1\n";
    let log = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/14588/steps/step-uuid/log");
        then.header("content-type", "text/plain").body(log_body);
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "api",
            "repositories/acme/widgets/pipelines/14588/steps/step-uuid/log",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert_eq!(output.stdout, log_body.as_bytes());
    log.assert();
}

#[test]
fn api_malformed_json_response_emits_internal_error() {
    let server = MockServer::start();
    let broken = server.mock(|when, then| {
        when.method(GET).path("/2.0/repositories/acme/widgets");
        then.header("content-type", "application/json")
            .body("{not-json");
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args(["api", "repositories/acme/widgets"])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["error"]["code"], "internal_error");
    assert!(
        body["error"]["message"]
            .as_str()
            .expect("message should be a string")
            .starts_with("decode response")
    );
    broken.assert();
}

#[path = "cli_smoke/deployments.rs"]
mod deployments;

#[path = "cli_smoke/pipeline_step.rs"]
mod pipeline_step;

#[path = "cli_smoke/pipeline_log.rs"]
mod pipeline_log;

#[path = "cli_smoke/pipeline_runner.rs"]
mod pipeline_runner;

#[test]
fn pipeline_help_lists_debugging_commands() {
    let output = bb_command()
        .args(["pipeline", "--help"])
        .output()
        .expect("command should run");
    assert!(output.status.success());

    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(stdout.contains("get"));
    assert!(stdout.contains("steps"));
    assert!(stdout.contains("log"));
}

#[test]
fn pipeline_list_help_documents_newest_first_sort_default() {
    let output = bb_command()
        .args(["pipeline", "list", "--help"])
        .output()
        .expect("command should run");
    assert!(output.status.success());

    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(stdout.contains("newest-first"));
    assert!(stdout.contains("-created_on"));
    assert!(stdout.contains("Fetch all pages"));
    assert!(stdout.contains("first API page"));
    assert!(stdout.contains("typically 10 pipelines"));
    assert!(stdout.contains("40 hexadecimal characters"));
    assert!(stdout.contains("10 matches"));
    assert!(stdout.contains("values.target.commit.hash"));
}

#[test]
fn pipeline_list_help_and_completions_include_filters() {
    for args in [
        &["pipeline", "list", "--help"][..],
        &["completion", "bash"],
        &["completion", "zsh"],
        &["completion", "fish"],
        &["completion", "powershell"],
    ] {
        let output = bb_command().args(args).output().unwrap();
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout)
            .unwrap()
            .replace("-l ", "--");
        for flag in [
            "--branch",
            "--status",
            "--commit",
            "--ref-name",
            "--selector-pattern",
            "--trigger-type",
            "--limit",
        ] {
            assert!(text.contains(flag), "{args:?} missing {flag}");
        }
    }
}

#[test]
fn pipeline_list_table_shows_build_number_first() {
    let server = MockServer::start();
    let pipelines = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines")
            .query_param("sort", "-created_on");
        then.json_body(json!({
            "values": [
                {
                    "uuid": "{pipe-123}",
                    "build_number": 17,
                    "state": { "name": "COMPLETED", "result": { "name": "FAILED" } },
                    "target": { "ref_name": "feature/widgets" }
                }
            ]
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pipeline",
            "list",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(stdout.contains("BUILD"));
    assert!(stdout.contains("17"));
    assert!(!stdout.contains("UUID   STATE"));
    pipelines.assert();
}

#[test]
fn pipeline_list_branch_sends_target_branch_query_param() {
    let server = MockServer::start();
    let pipelines = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines")
            .query_param("target.branch", "feature/x+y&z#50%")
            .query_param("sort", "created_on")
            .query_param("fields", "values.build_number");
        then.json_body(json!({"values": [{"build_number": 7}], "next": "/unused"}));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pipeline",
            "list",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--branch",
            "feature/x+y&z#50%",
            "--sort=created_on",
            "--fields",
            "values.build_number",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
        json!([{"build_number": 7}])
    );
    pipelines.assert();
}

#[test]
fn pipeline_list_without_filters_sends_only_default_sort() {
    let server = MockServer::start();
    let pipelines = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines")
            .query_param("sort", "-created_on")
            .matches(|req: &HttpMockRequest| req.query_params.as_ref().map(Vec::len) == Some(1));
        then.json_body(json!({ "values": [] }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pipeline",
            "list",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    pipelines.assert();
}

#[test]
fn pipeline_list_small_limit_without_commit_uses_the_standard_page_size() {
    let server = MockServer::start();
    let first = server.mock(|when, then| {
        when.method(GET)
            .path(PIPELINES_PATH)
            .matches(|r| query_is(r, &[("sort", "-created_on"), ("pagelen", "10")]));
        then.json_body(json!({"values": []}));
    });
    let output = run_pipeline_list(&server, &["--limit", "1"]);
    assert!(output.status.success(), "{output:?}");
    first.assert();
}

#[test]
fn pipeline_list_rejects_empty_branch_without_calling_server() {
    let server = MockServer::start();
    let pipelines = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines");
        then.json_body(json!({ "values": [] }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    for branch in ["", "   "] {
        let output = bb_command()
            .args([
                "pipeline",
                "list",
                "--workspace",
                "acme",
                "--repo",
                "widgets",
                "--branch",
                branch,
                "--output",
                "json",
            ])
            .env("BB_CONFIG_PATH", &config_path)
            .output()
            .expect("command should run");

        assert!(!output.status.success());
        assert!(output.stderr.is_empty());
        let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
        let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
        assert_eq!(body["error"]["code"], "invalid_input");
        assert_eq!(body["error"]["message"], "--branch must not be empty");
    }

    pipelines.assert_hits(0);
}

fn run_pipeline_list(server: &MockServer, args: &[&str]) -> std::process::Output {
    let (_temp, config) = report_config(server);
    bb_command()
        .args(["pipeline", "list", "-R", "acme/widgets", "--output", "json"])
        .args(args)
        .env("BB_CONFIG_PATH", config)
        .output()
        .unwrap()
}

const PIPELINE_HASH: &str = "a1b2c3d4e5f6789012345678901234567890abcd";

fn pipeline_for_commit(build: u64, hash: &str) -> serde_json::Value {
    json!({"build_number": build, "target": {"commit": {"hash": hash}}})
}

#[test]
fn pipeline_list_commit_requires_a_full_hash_before_http() {
    let server = MockServer::start();
    let unexpected = server.mock(|_, then| {
        then.json_body(json!({"values": []}));
    });
    for hash in [
        "a1b2c3d",
        &PIPELINE_HASH[..39],
        &format!("{PIPELINE_HASH}0"),
        &format!("{}g", &PIPELINE_HASH[..39]),
        &format!(" {PIPELINE_HASH}"),
    ] {
        let output = run_pipeline_list(&server, &["--commit", hash]);
        assert_eq!(output.status.code(), Some(1), "{hash}: {output:?}");
        assert!(output.stderr.is_empty());
        let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(body["error"]["code"], "invalid_input");
        let message = body["error"]["message"].as_str().unwrap();
        assert!(message.contains("--commit") && message.contains("40"));
    }
    unexpected.assert_hits(0);
}

#[test]
fn pipeline_list_commit_finds_mixed_case_matches_after_a_sparse_page() {
    let server = MockServer::start();
    let fields = "values.target.commit,values.build_number,values.target.commit.hash,next";
    let first = server.mock(|when, then| {
        when.method(GET)
            .path(PIPELINES_PATH)
            .query_param("fields", fields)
            .query_param("sort", "-created_on")
            .query_param("pagelen", "100")
            .matches(|req| req.query_params.as_ref().map(Vec::len) == Some(3));
        then.json_body(json!({
            "values": [
                {}, {"target": null}, {"target": {"commit": {"hash": null}}},
                {"target": {"commit": {"hash": ""}}},
                {"target": {"commit": {"hash": &PIPELINE_HASH[..6]}}},
                {"target": {"commit": {"hash": "a1b2c3d4e5f7"}}},
                {"target": {"commit": {"hash": format!("{PIPELINE_HASH}0")}}},
                {"target": {"commit": {"hash": "f".repeat(40)}}}
            ],
            "next": "/sparse"
        }));
    });
    let upper = PIPELINE_HASH.to_ascii_uppercase();
    let mixed = "A1b2C3d4e5F6789012345678901234567890AbCd";
    let matches = json!([
        pipeline_for_commit(8, &upper),
        pipeline_for_commit(7, PIPELINE_HASH),
        pipeline_for_commit(6, mixed),
        pipeline_for_commit(5, &upper[..12]),
        pipeline_for_commit(4, &PIPELINE_HASH[..7]),
    ]);
    let second = server.mock(|when, then| {
        when.method(GET).path("/sparse");
        then.json_body(json!({"values": matches}));
    });
    for hash in [PIPELINE_HASH, &upper, mixed] {
        let output = run_pipeline_list(&server, &["--commit", hash, "--fields", fields]);
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
            matches
        );
    }
    first.assert_hits(3);
    second.assert_hits(3);
}

#[test]
fn pipeline_list_commit_counts_matches_and_stops_at_the_requested_limit() {
    let rows: Vec<_> = (1..=13)
        .map(|n| pipeline_for_commit(n, PIPELINE_HASH))
        .collect();
    for (flags, expected) in [(&[][..], 10), (&["--limit", "11"], 11), (&["--all"], 13)] {
        let server = MockServer::start();
        let first = server.mock(|when, then| {
            when.method(GET)
                .path(PIPELINES_PATH)
                .query_param("target.branch", "main")
                .query_param("sort", "created_on")
                .query_param("pagelen", "100");
            then.json_body(json!({
                "values": [rows[0], {"build_number": 0}, rows[1]], "next": "/more"
            }));
        });
        let second = server.mock(|when, then| {
            when.method(GET).path("/more");
            let mut values = rows[2..12].to_vec();
            values.insert(1, json!({"build_number": 0}));
            then.json_body(json!({"values": values, "next": "/last"}));
        });
        let last = server.mock(|when, then| {
            when.method(GET).path("/last");
            then.json_body(json!({"values": rows[12..]}));
        });
        let mut args = vec![
            "--commit",
            PIPELINE_HASH,
            "--branch",
            "main",
            "--sort=created_on",
        ];
        args.extend_from_slice(flags);
        let output = run_pipeline_list(&server, &args);
        assert!(output.status.success(), "{output:?}");
        let values: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(values, &rows[..expected]);
        first.assert();
        second.assert();
        last.assert_hits(usize::from(expected == 13));
    }
}

#[test]
fn pipeline_list_commit_requests_the_hash_only_when_fields_leave_it_out() {
    let hash = "values.target.commit.hash";
    for (fields, sent) in [
        // Cloud includes the hash in each of these objects.
        ("values,next", "values,next"),
        ("values.target,next", "values.target,next"),
        ("values.target.commit,next", "values.target.commit,next"),
        (
            "values.target,values.build_number,next",
            "values.target,values.build_number,next",
        ),
        ("values,values.target,next", "values,values.target,next"),
        // A nested selector replaces the whole parent.
        (
            "values,values.build_number,next",
            &format!("values,values.build_number,next,{hash}"),
        ),
        (
            "values.target,values.target.ref_name,next",
            &format!("values.target,values.target.ref_name,next,{hash}"),
        ),
        // Cloud ignores a selector with a leading space.
        (
            " values.build_number, values.target.commit.hash , next",
            &format!("values.build_number,{hash},next"),
        ),
    ] {
        let server = MockServer::start();
        let first = server.mock(|when, then| {
            when.method(GET)
                .path(PIPELINES_PATH)
                .query_param("fields", sent)
                .query_param("pagelen", "100");
            then.json_body(json!({
                "values": [pipeline_for_commit(8, &"f".repeat(40))],
                "next": "?cursor=a%2Bb"
            }));
        });
        let second = server.mock(|when, then| {
            when.method(GET)
                .path(PIPELINES_PATH)
                .query_param("cursor", "a+b")
                .query_param("fields", sent);
            then.json_body(json!({"values": [pipeline_for_commit(7, PIPELINE_HASH)]}));
        });
        let output = run_pipeline_list(
            &server,
            &[
                "--commit",
                "A1b2C3d4e5F6789012345678901234567890AbCd",
                "--fields",
                fields,
                "--json-fields",
                "build_number",
            ],
        );
        assert!(output.status.success(), "{fields}: {output:?}");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
            json!([{"build_number": 7}])
        );
        first.assert();
        second.assert();
    }
}

#[test]
fn pipeline_list_commit_requires_fields_for_filtering_and_pagination() {
    let server = MockServer::start();
    let unexpected = server.mock(|_, then| {
        then.json_body(json!({"values": []}));
    });
    for fields in [
        "values.build_number,next",
        "values.target.commit.hash",
        "values.target.commit",
        "values.target.commit.hash_extra,next",
        "values.target.commits,next",
        "values.targets,next",
        "values2,next",
        "values.target.commit.*,next",
        "values,values.*,next",
        "values,*.build_number,next",
        "values,+values.build_number,next",
        "values.target.commit.hash,next,-values.target",
        "values,next,-values.target.commit.hash",
    ] {
        let output = run_pipeline_list(&server, &["--commit", PIPELINE_HASH, "--fields", fields]);
        assert_eq!(output.status.code(), Some(1), "{fields}: {output:?}");
        let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(body["error"]["code"], "invalid_input");
        let message = body["error"]["message"].as_str().unwrap();
        for required in ["--fields", "values.target.commit.hash", "next"] {
            assert!(message.contains(required), "{fields}: {message}");
        }
    }
    unexpected.assert_hits(0);
}

#[test]
fn pipeline_list_sends_every_supported_status_and_trigger_in_uppercase() {
    for (flag, key, choices) in [
        (
            "--status",
            "status",
            &[
                "PARSING", "PENDING", "PAUSED", "HALTED", "BUILDING", "ERROR", "PASSED", "FAILED",
                "STOPPED", "UNKNOWN",
            ][..],
        ),
        (
            "--trigger-type",
            "trigger_type",
            &["PUSH", "MANUAL", "SCHEDULED", "PARENT_STEP"],
        ),
    ] {
        let server = MockServer::start();
        for &choice in choices {
            let request = server.mock(|when, then| {
                when.method(GET)
                    .path(PIPELINES_PATH)
                    .query_param(key, choice);
                then.json_body(json!({"values": []}));
            });
            let output = run_pipeline_list(&server, &[flag, &choice.to_ascii_lowercase()]);
            assert!(output.status.success(), "{flag} {choice}: {output:?}");
            request.assert();
        }
    }
}

#[test]
fn pipeline_list_combines_filters_and_follows_only_the_opaque_next_link() {
    let fields = "values.build_number,values.target.commit.hash,next";
    for (flags, count) in [
        (&["--limit", "1"][..], 1),
        (&["-L", "2"], 2),
        (&["--all"], 3),
    ] {
        let server = MockServer::start();
        let first = server.mock(|when, then| {
            when.method(GET)
                .path("/2.0/repositories/acme/widgets/pipelines")
                .query_param("status", "FAILED")
                .query_param("target.ref_name", "v1.0+rc&1")
                .query_param("target.selector.pattern", " deploy/한글 +*&x=1#% ")
                .query_param("trigger_type", "MANUAL")
                .query_param("sort", "-created_on")
                .query_param("fields", fields)
                .query_param("pagelen", "100")
                .matches(|req| req.query_params.as_ref().map(Vec::len) == Some(7));
            then.json_body(json!({
                "values": [
                    pipeline_for_commit(10, "a1b2c3d4e5f6789012345678901234567890abce"),
                    pipeline_for_commit(9, PIPELINE_HASH)
                ],
                "next": format!("{}/opaque?cursor=a%2Bb%3D", server.base_url())
            }));
        });
        let second = server.mock(|when, then| {
            when.method(GET)
                .path("/opaque")
                .query_param("cursor", "a+b=")
                .query_param("fields", fields)
                .matches(|req| req.query_params.as_ref().map(Vec::len) == Some(2));
            then.json_body(json!({"values": [
                pipeline_for_commit(8, &PIPELINE_HASH.to_ascii_uppercase()),
                pipeline_for_commit(7, PIPELINE_HASH)
            ]}));
        });
        let mut args = vec![
            "--status",
            "failed",
            "--commit",
            PIPELINE_HASH,
            "--ref-name",
            "v1.0+rc&1",
            "--selector-pattern",
            " deploy/한글 +*&x=1#% ",
            "--trigger-type",
            "manual",
            "--fields",
            fields,
            "--json-fields",
            "build_number",
        ];
        args.extend_from_slice(flags);
        let output = run_pipeline_list(&server, &args);
        assert!(output.status.success(), "{output:?}");
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
        let expected = [9, 8, 7].map(|n| json!({"build_number": n}));
        assert_eq!(rows, &expected[..count]);
        first.assert();
        second.assert_hits(usize::from(count > 1));
    }
}

#[test]
fn pipeline_list_rejects_invalid_filters_and_limits_before_any_request() {
    let server = MockServer::start();
    let unexpected = server.mock(|_, then| {
        then.status(500);
    });
    for args in [
        &["--status", "SUCCESSFUL"][..],
        &["--trigger-type", "SCHEDULE"],
        &["--branch", "main", "--ref-name", "main"],
        &["--all", "--limit", "3"],
        &["--limit", "0"],
    ] {
        let output = run_pipeline_list(&server, args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains(args[0]));
    }
    for args in [
        &["--commit", "HEAD"][..],
        &["--commit", ""],
        &["--ref-name", "  "],
        &["--selector-pattern", "  "],
        &["--fields", "values.uuid", "--limit", "1"],
    ] {
        let output = run_pipeline_list(&server, args);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(output.stderr.is_empty());
        let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(body["error"]["code"], "invalid_input");
        assert!(body["error"]["message"].as_str().unwrap().contains(args[0]));
    }
    unexpected.assert_hits(0);
}

#[test]
fn pipeline_list_reports_filtered_api_failures_without_partial_results() {
    let server = MockServer::start();
    let first = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines")
            .query_param("status", "BUILDING")
            .query_param("trigger_type", "PARENT_STEP");
        then.json_body(json!({"values": [pipeline_for_commit(5, PIPELINE_HASH)], "next": "/more"}));
    });
    let second = server.mock(|when, then| {
        when.method(GET).path("/more");
        then.status(403)
            .json_body(json!({"error": {"message": "token-123"}}));
    });
    for flags in [&["--all"][..], &["--commit", PIPELINE_HASH]] {
        let mut args = vec!["--status", "BUILDING", "--trigger-type", "PARENT_STEP"];
        args.extend_from_slice(flags);
        let output = run_pipeline_list(&server, &args);
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stderr.is_empty());
        let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(body["error"]["code"], "api_error");
        assert!(body["error"]["message"].as_str().unwrap().contains("403"));
        assert!(!body.to_string().contains("token-123"));
        assert!(!body.to_string().contains(PIPELINE_HASH));
    }
    first.assert_hits(2);
    second.assert_hits(2);
}

#[test]
fn pipeline_get_json_reads_config_and_calls_server() {
    let server = MockServer::start();
    let pipeline = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/%7Bpipe-123%7D");
        then.json_body(json!({
            "uuid": "{pipe-123}",
            "build_number": 17,
            "state": { "name": "COMPLETED", "result": { "name": "FAILED" } },
            "target": { "ref_name": "feature/widgets" }
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pipeline",
            "get",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--uuid",
            "{pipe-123}",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["uuid"], "{pipe-123}");
    assert_eq!(body["build_number"], 17);
    pipeline.assert();
}

#[test]
fn pipeline_get_and_list_json_omit_variables() {
    let server = MockServer::start();
    let expected = json!({"uuid":"{pipe-1}", "build_number":17, "has_variables":true});
    let mut pipeline = expected.clone();
    pipeline["variables"] = json!([{"key":"TOKEN","value":"quiet-canary"}]);
    let get = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{PIPELINES_PATH}/%7Bpipe-1%7D"));
        then.json_body(pipeline.clone());
    });
    let list = server.mock(|when, then| {
        when.method(GET).path(PIPELINES_PATH);
        then.json_body(json!({"values":[pipeline]}));
    });
    for (args, expected) in [
        (&["pipeline", "get", "{pipe-1}"][..], expected.clone()),
        (&["pipeline", "list"], json!([expected])),
    ] {
        let output = run_write(&server, args, "json");
        assert!(output.status.success(), "{args:?}: {output:?}");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
            expected
        );
    }
    get.assert();
    list.assert();
}

#[test]
fn pipeline_get_build_json_resolves_uuid_from_server() {
    let server = MockServer::start();
    let lookup = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/17");
        then.json_body(json!({
            "uuid": "{pipe-123}",
            "build_number": 17
        }));
    });
    let pipeline = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/%7Bpipe-123%7D");
        then.json_body(json!({
            "uuid": "{pipe-123}",
            "build_number": 17,
            "state": { "name": "COMPLETED", "result": { "name": "FAILED" } },
            "target": { "ref_name": "feature/widgets" }
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pipeline",
            "get",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--build",
            "17",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["uuid"], "{pipe-123}");
    assert_eq!(body["build_number"], 17);
    lookup.assert();
    pipeline.assert();
}

#[test]
fn pipeline_get_build_rejects_mismatched_lookup_result() {
    let server = MockServer::start();
    let lookup = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/17");
        then.json_body(json!({
            "uuid": "{aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa}",
            "build_number": 1
        }));
    });
    let pipeline = server.mock(|when, then| {
        when.method(GET).path(
            "/2.0/repositories/acme/widgets/pipelines/%7Baaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa%7D",
        );
        then.json_body(json!({
            "uuid": "{aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa}",
            "build_number": 1,
            "state": { "name": "COMPLETED", "result": { "name": "SUCCESSFUL" } }
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pipeline",
            "get",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--build",
            "17",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["error"]["code"], "internal_error");
    lookup.assert();
    assert_eq!(pipeline.hits(), 0);
}

#[test]
fn pipeline_get_build_not_found_emits_api_error() {
    let server = MockServer::start();
    let lookup = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/17");
        then.status(404).json_body(json!({
            "error": {
                "message": "Not found",
                "detail": "Pipeline with build number '17' not found in repository acme/widgets."
            }
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pipeline",
            "get",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--build",
            "17",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["error"]["code"], "api_error");
    lookup.assert();
}

#[test]
fn pipeline_get_json_fields_projects_requested_keys() {
    let server = MockServer::start();
    let pipeline = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/%7Bpipe-123%7D");
        then.json_body(json!({
            "uuid": "{pipe-123}",
            "build_number": 17,
            "state": { "name": "COMPLETED" },
            "target": { "ref_name": "feature/widgets" }
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pipeline",
            "get",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--uuid",
            "{pipe-123}",
            "--output",
            "json",
            "--json-fields",
            "uuid,state",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["uuid"], "{pipe-123}");
    assert_eq!(body["state"]["name"], "COMPLETED");
    assert!(body.get("build_number").is_none());
    pipeline.assert();
}

#[test]
fn pipeline_steps_json_reads_config_and_calls_server() {
    let server = MockServer::start();
    let canary = "registry-canary";
    let steps = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/%7Bpipe-123%7D/steps");
        then.json_body(json!({
            "values": [
                {
                    "uuid": "{step-1}",
                    "name": "build",
                    "state": { "name": "COMPLETED", "result": { "name": "FAILED" } },
                    "image": {
                        "name": "example/build",
                        "password": canary,
                        "auth": { "type": "IAM_USER", "accessKey": canary, "secretKey": canary }
                    }
                }
            ]
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pipeline",
            "steps",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--uuid",
            "{pipe-123}",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body[0]["uuid"], "{step-1}");
    assert_eq!(body[0]["name"], "build");
    assert_eq!(
        body[0]["image"],
        serde_json::json!({ "name": "example/build" })
    );
    steps.assert();
}

#[test]
fn pipeline_steps_build_json_resolves_uuid_from_server() {
    let server = MockServer::start();
    let lookup = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/17");
        then.json_body(json!({
            "uuid": "{pipe-123}",
            "build_number": 17
        }));
    });
    let steps = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/%7Bpipe-123%7D/steps");
        then.json_body(json!({
            "values": [
                {
                    "uuid": "{step-1}",
                    "name": "build",
                    "state": { "name": "COMPLETED", "result": { "name": "FAILED" } }
                }
            ]
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pipeline",
            "steps",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--build",
            "17",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body[0]["uuid"], "{step-1}");
    assert_eq!(body[0]["name"], "build");
    lookup.assert();
    steps.assert();
}

#[test]
fn pipeline_log_text_reads_config_and_calls_server() {
    let server = MockServer::start();
    let log = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/%7Bpipe-123%7D/steps/%7Bstep-1%7D/log");
        then.body("build failed\n");
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pipeline",
            "log",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--uuid",
            "{pipe-123}",
            "--step",
            "{step-1}",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert_eq!(stdout, "build failed\n");
    log.assert();
}

#[test]
fn pipeline_log_build_text_resolves_uuid_from_server() {
    let server = MockServer::start();
    let lookup = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/17");
        then.json_body(json!({
            "uuid": "{pipe-123}",
            "build_number": 17
        }));
    });
    let log = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/%7Bpipe-123%7D/steps/%7Bstep-1%7D/log");
        then.body("build failed\n");
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pipeline",
            "log",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--build",
            "17",
            "--step",
            "{step-1}",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert_eq!(stdout, "build failed\n");
    lookup.assert();
    log.assert();
}

#[test]
fn pipeline_get_positional_build_resolves_uuid_from_server() {
    let server = MockServer::start();
    let lookup = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/14588");
        then.json_body(json!({
            "uuid": "{pipe-123}",
            "build_number": 14588
        }));
    });
    let pipeline = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/%7Bpipe-123%7D");
        then.json_body(json!({
            "uuid": "{pipe-123}",
            "build_number": 14588,
            "state": { "name": "COMPLETED", "result": { "name": "FAILED" } },
            "target": { "ref_name": "feature/widgets" }
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pipeline",
            "get",
            "14588",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["uuid"], "{pipe-123}");
    assert_eq!(body["build_number"], 14588);
    lookup.assert();
    pipeline.assert();
}

#[test]
fn pipeline_get_positional_uuid_calls_server_directly() {
    let server = MockServer::start();
    let pipeline = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/%7Bpipe-123%7D");
        then.json_body(json!({
            "uuid": "{pipe-123}",
            "build_number": 17,
            "state": { "name": "COMPLETED", "result": { "name": "FAILED" } },
            "target": { "ref_name": "feature/widgets" }
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pipeline",
            "get",
            "{pipe-123}",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["uuid"], "{pipe-123}");
    pipeline.assert();
}

#[test]
fn pipeline_steps_positional_build_resolves_uuid_from_server() {
    let server = MockServer::start();
    let lookup = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/14588");
        then.json_body(json!({
            "uuid": "{pipe-123}",
            "build_number": 14588
        }));
    });
    let steps = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/%7Bpipe-123%7D/steps");
        then.json_body(json!({
            "values": [
                {
                    "uuid": "{step-1}",
                    "name": "build",
                    "state": { "name": "COMPLETED", "result": { "name": "FAILED" } }
                }
            ]
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pipeline",
            "steps",
            "14588",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body[0]["uuid"], "{step-1}");
    lookup.assert();
    steps.assert();
}

#[test]
fn pipeline_log_positional_build_resolves_uuid_from_server() {
    let server = MockServer::start();
    let lookup = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/14588");
        then.json_body(json!({
            "uuid": "{pipe-123}",
            "build_number": 14588
        }));
    });
    let log = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/%7Bpipe-123%7D/steps/%7Bstep-1%7D/log");
        then.body("build failed\n");
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pipeline",
            "log",
            "14588",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--step",
            "{step-1}",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert_eq!(stdout, "build failed\n");
    lookup.assert();
    log.assert();
}

#[test]
fn pipeline_get_rejects_positional_selector_with_build() {
    let temp = tempdir().unwrap();
    let output = bb_command()
        .args(["pipeline", "get", "14588", "--build", "14588"])
        .env("BB_CONFIG_PATH", temp.path().join("missing.json"))
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).expect("stderr should be utf-8");
    assert!(stderr.contains("cannot be used with"));
}

#[test]
fn pipeline_steps_rejects_positional_selector_with_uuid() {
    let temp = tempdir().unwrap();
    let output = bb_command()
        .args(["pipeline", "steps", "14588", "--uuid", "{pipe-123}"])
        .env("BB_CONFIG_PATH", temp.path().join("missing.json"))
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).expect("stderr should be utf-8");
    assert!(stderr.contains("cannot be used with"));
}

#[test]
fn pipeline_get_rejects_unbalanced_uuid_braces() {
    let temp = tempdir().unwrap();
    let output = bb_command()
        .args([
            "pipeline",
            "get",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--uuid",
            "{pipe-123",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", temp.path().join("missing.json"))
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["error"]["code"], "invalid_input");
    assert_eq!(body["error"]["message"], "--uuid must be a Bitbucket UUID");
}

#[test]
fn pipeline_get_invalid_build_emits_json_error() {
    let temp = tempdir().unwrap();
    let output = bb_command()
        .args([
            "pipeline",
            "get",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--build",
            "nope",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", temp.path().join("missing.json"))
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["error"]["code"], "invalid_input");
    assert_eq!(
        body["error"]["message"],
        "--build must be a positive integer"
    );
}

#[test]
fn pipeline_log_rejects_unbalanced_step_braces() {
    let temp = tempdir().unwrap();
    let output = bb_command()
        .args([
            "pipeline",
            "log",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--uuid",
            "{pipe-123}",
            "--step",
            "step-1}",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", temp.path().join("missing.json"))
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["error"]["code"], "invalid_input");
    assert_eq!(body["error"]["message"], "--step must be a Bitbucket UUID");
}

#[test]
fn pr_diffstat_missing_config_emits_json_error() {
    let temp = tempdir().unwrap();
    let output = bb_command()
        .args([
            "pr",
            "diffstat",
            "42",
            "-R",
            "acme/widgets",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", temp.path().join("missing.json"))
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["error"]["code"], "not_logged_in");
}

#[test]
fn completion_bash_prints_script() {
    let output = bb_command()
        .args(["completion", "bash"])
        .output()
        .expect("command should run");
    assert!(output.status.success());

    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(stdout.contains("complete -F _bb_complete bb"));
    assert!(stdout.contains("request-changes"));
    assert!(stdout.contains("remove-request-changes"));
    assert!(stdout.contains("steps"));
    assert!(stdout.contains("log"));
}

#[test]
fn completion_scripts_include_pr_commands_states_and_merge_strategies() {
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let output = bb_command()
            .args(["completion", shell])
            .output()
            .expect("command should run");
        assert!(output.status.success(), "{shell} completion should succeed");

        let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
        assert!(
            stdout.contains("diffstat"),
            "{shell} completion should include pr diffstat"
        );
        assert!(
            stdout.contains("mergeability"),
            "{shell} completion should include pr mergeability"
        );
        let words: Vec<_> = stdout
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .collect();
        for value in PR_STATES.iter().chain(PR_MERGE_STRATEGIES) {
            assert!(words.contains(value), "{shell} completion omits {value}");
        }
    }
}

#[test]
fn pr_help_lists_api_aligned_commands() {
    let output = bb_command()
        .args(["pr", "--help"])
        .output()
        .expect("command should run");
    assert!(output.status.success());

    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(stdout.contains("get"));
    assert!(stdout.contains("update"));
    assert!(stdout.contains("request-changes"));
    assert!(stdout.contains("remove-request-changes"));
    assert!(stdout.contains("statuses"));
    assert!(stdout.contains("mergeability"));
    assert!(stdout.contains("activity"));
    assert!(stdout.contains("comment-update"));
    assert!(stdout.contains("aliases: view"));
    assert!(stdout.contains("aliases: edit"));
    assert!(stdout.contains("aliases: close"));
    assert!(stdout.contains("aliases: checks"));
}

#[test]
fn bare_pr_help_lists_diffstat_and_mergeability() {
    let output = bb_command().arg("pr").output().expect("command should run");
    assert!(output.status.success());

    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(stdout.contains("diffstat"));
    assert!(stdout.contains("mergeability"));
}

#[test]
fn pr_list_help_explains_pagination_and_api_fields() {
    let output = bb_command()
        .args(["pr", "list", "--help"])
        .output()
        .expect("command should run");
    assert!(output.status.success());

    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(stdout.contains("Fetch all pages instead of the first page only"));
    assert!(stdout.contains("Maximum number of pull requests to fetch"));
    assert!(stdout.contains("Repeat --state"));
    assert!(stdout.contains("Bitbucket Cloud API filter expression"));
    assert!(stdout.contains("Bitbucket Cloud API partial-response fields"));
    assert!(stdout.contains("Comma-separated fields to include in JSON output"));
}

#[test]
fn pr_list_and_merge_show_cloud_values_in_help() {
    for (command, values) in [("list", PR_STATES), ("merge", PR_MERGE_STRATEGIES)] {
        let output = bb_command()
            .args(["pr", command, "--help"])
            .output()
            .unwrap();
        assert!(output.status.success());
        let help = String::from_utf8(output.stdout).unwrap();
        for &value in values {
            assert!(
                help.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .any(|word| word == value),
                "{command} help omits {value}"
            );
        }
    }
}

#[test]
fn pr_comments_help_includes_positional_id() {
    let output = bb_command()
        .args(["pr", "comments", "--help"])
        .output()
        .expect("command should run");
    assert!(output.status.success());

    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(stdout.contains("Usage: bb pr comments"));
    assert!(stdout.contains("[PR_ID]"));
    assert!(stdout.contains("--id <PR_ID>"));
    assert!(stdout.contains("--comment-id <COMMENT_ID>"));
    assert!(stdout.contains("Fetch all comment pages instead of the first page only"));
}

#[test]
fn pr_comment_help_includes_parent_flag() {
    let output = bb_command()
        .args(["pr", "comment", "--help"])
        .output()
        .expect("command should run");
    assert!(output.status.success());

    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(stdout.contains("Create a new pull request comment"));
    assert!(stdout.contains("does not edit existing comments"));
    assert!(stdout.contains("--parent <PARENT>"));
}

#[test]
fn pr_comment_update_help_includes_comment_id() {
    let output = bb_command()
        .args(["pr", "comment-update", "--help"])
        .output()
        .expect("command should run");
    assert!(output.status.success());

    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(stdout.contains("Update an existing pull request comment"));
    assert!(stdout.contains("[PR_ID]"));
    assert!(stdout.contains("--id <PR_ID>"));
    assert!(stdout.contains("--comment-id <COMMENT_ID>"));
}

#[test]
fn pr_get_global_repository_selector_calls_selected_repo() {
    let server = MockServer::start();
    let pr = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pullrequests/42");
        then.json_body(json!({
            "id": 42,
            "state": "OPEN",
            "title": "Add widget support",
            "source": { "branch": { "name": "feature/widgets" } },
            "destination": { "branch": { "name": "main" } }
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args(["pr", "get", "42", "-R", "acme/widgets", "--output", "json"])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["title"], "Add widget support");
    pr.assert();
}

#[test]
fn pr_get_json_fields_projects_requested_keys() {
    let server = MockServer::start();
    let pr = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pullrequests/42");
        then.json_body(json!({
            "id": 42,
            "state": "OPEN",
            "title": "Add widget support",
            "source": { "branch": { "name": "feature/widgets" } },
            "destination": { "branch": { "name": "main" } }
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pr",
            "get",
            "42",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--output",
            "json",
            "--json-fields",
            "id,title,state",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["id"], 42);
    assert_eq!(body["title"], "Add widget support");
    assert_eq!(body["state"], "OPEN");
    assert!(body.get("source").is_none());
    pr.assert();
}

#[test]
fn pr_comments_positional_id_reads_config_and_calls_server() {
    let server = MockServer::start();
    let comments = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pullrequests/42/comments");
        then.json_body(json!({
            "values": [
                {
                    "id": 7,
                    "content": { "raw": "needs changes" }
                }
            ]
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pr",
            "comments",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "42",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body[0]["id"], 7);
    assert_eq!(body[0]["content"]["raw"], "needs changes");
    comments.assert();
}

#[test]
fn pr_diff_text_reads_config_and_calls_server() {
    let server = MockServer::start();
    let diff = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pullrequests/42/diff");
        then.body("diff --git a/src/lib.rs b/src/lib.rs\n");
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pr",
            "diff",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--id",
            "42",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert_eq!(stdout, "diff --git a/src/lib.rs b/src/lib.rs\n");
    diff.assert();
}

#[test]
fn pr_diff_name_only_uses_diffstat_and_prints_paths() {
    let server = MockServer::start();
    let diffstat = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pullrequests/42/diffstat")
            .query_param("pagelen", "100");
        then.json_body(json!({
            "values": [
                {"status":"modified","new":{"path":"src/lib.rs"},"old":{"path":"src/lib.rs"}},
                {"status":"removed","new":null,"old":{"path":"old.txt"}}
            ]
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pr",
            "diff",
            "42",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--name-only",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert_eq!(stdout, "src/lib.rs\nold.txt\n");
    diffstat.assert();
}

#[test]
fn pr_diffstat_table_uses_structured_api_response() {
    let server = MockServer::start();
    let diffstat = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pullrequests/42/diffstat");
        then.json_body(json!({
            "values": [
                {
                    "status":"modified",
                    "new":{"path":"src/lib.rs"},
                    "old":{"path":"src/lib.rs"},
                    "lines_added":12,
                    "lines_removed":3
                }
            ]
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pr",
            "diffstat",
            "42",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(stdout.contains("STATUS"));
    assert!(stdout.contains("src/lib.rs"));
    assert!(stdout.contains("12"));
    assert!(stdout.contains("3"));
    diffstat.assert();
}

#[test]
fn pr_comment_get_json_reads_config_and_calls_server() {
    let server = MockServer::start();
    let comment = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pullrequests/42/comments/7");
        then.json_body(json!({
            "id": 7,
            "content": {
                "raw": "needs changes"
            },
            "user": {
                "display_name": "codex"
            }
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pr",
            "comments",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "42",
            "--comment-id",
            "7",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["id"], 7);
    assert_eq!(body["content"]["raw"], "needs changes");
    comment.assert();
}

#[test]
fn pr_comment_get_text_outputs_full_comment_body() {
    let server = MockServer::start();
    let comment = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pullrequests/42/comments/7");
        then.json_body(json!({
            "id": 7,
            "created_on": "2026-03-15T10:00:00Z",
            "content": {
                "raw": "line one\n\nline two with more than sixty characters to prove the body is not truncated in text mode"
            },
            "user": {
                "display_name": "codex"
            }
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pr",
            "comments",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "42",
            "--comment-id",
            "7",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(stdout.contains("Comment #7"));
    assert!(stdout.contains("Author: codex"));
    assert!(stdout.contains("Created:"));
    assert!(stdout.contains("line one\n\nline two with more than sixty characters to prove the body is not truncated in text mode"));
    assert!(!stdout.contains("ID  AUTHOR"));
    comment.assert();
}

#[test]
fn pr_comment_with_parent_sends_reply_body() {
    let server = MockServer::start();
    let comment = server.mock(|when, then| {
        when.method(POST)
            .path("/2.0/repositories/acme/widgets/pullrequests/42/comments")
            .json_body(json!({
                "content": {
                    "raw": "reply body"
                },
                "parent": {
                    "id": 7
                }
            }));
        then.status(201).json_body(json!({
            "id": 9,
            "links": {
                "html": {
                    "href": "https://bitbucket.example/pr/42/comments/9"
                }
            }
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pr",
            "comment",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "42",
            "--content",
            "reply body",
            "--parent",
            "7",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(stdout.contains("Created comment #9 on PR #42"));
    comment.assert();
}

#[test]
fn pr_comment_update_text_sends_put_body() {
    let server = MockServer::start();
    let comment = server.mock(|when, then| {
        when.method(PUT)
            .path("/2.0/repositories/acme/widgets/pullrequests/42/comments/7")
            .json_body(json!({
                "content": {
                    "raw": "updated body"
                }
            }));
        then.json_body(json!({
            "id": 7,
            "links": {
                "html": {
                    "href": "https://bitbucket.example/pr/42/comments/7"
                }
            }
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pr",
            "comment-update",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "42",
            "--comment-id",
            "7",
            "--content",
            "updated body",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(stdout.contains("Updated comment #7 on PR #42"));
    assert!(stdout.contains("URL: https://bitbucket.example/pr/42/comments/7"));
    comment.assert();
}

#[test]
fn pr_comment_update_json_emits_api_object() {
    let server = MockServer::start();
    let comment = server.mock(|when, then| {
        when.method(PUT)
            .path("/2.0/repositories/acme/widgets/pullrequests/42/comments/7")
            .json_body(json!({
                "content": {
                    "raw": "updated body"
                }
            }));
        then.json_body(json!({
            "id": 7,
            "content": {
                "raw": "updated body"
            }
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pr",
            "comment-update",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--id",
            "42",
            "--comment-id",
            "7",
            "--content",
            "updated body",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["id"], 7);
    assert_eq!(body["content"]["raw"], "updated body");
    comment.assert();
}

fn run_pr_comment_resolution(
    server: &MockServer,
    subcommand: &str,
    output: &str,
) -> std::process::Output {
    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    bb_command()
        .args([
            "pr",
            subcommand,
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "42",
            "--comment-id",
            "7",
            "--output",
            output,
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run")
}

#[test]
fn pr_comment_resolve_text_posts_resolve() {
    let server = MockServer::start();
    let resolve = server.mock(|when, then| {
        when.method(POST)
            .path("/2.0/repositories/acme/widgets/pullrequests/42/comments/7/resolve");
        then.json_body(json!({"type": "comment_resolution"}));
    });

    let output = run_pr_comment_resolution(&server, "comment-resolve", "text");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert_eq!(stdout, "Resolved comment #7 on PR #42\n");
    resolve.assert();
}

#[test]
fn pr_comment_resolve_json_emits_api_object() {
    let server = MockServer::start();
    let resolve = server.mock(|when, then| {
        when.method(POST)
            .path("/2.0/repositories/acme/widgets/pullrequests/42/comments/7/resolve");
        then.json_body(json!({
            "type": "comment_resolution",
            "created_on": "2026-11-25T00:00:00Z"
        }));
    });

    let output = run_pr_comment_resolution(&server, "comment-resolve", "json");

    assert!(output.status.success());
    let body: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("stdout should be json");
    assert_eq!(body["type"], "comment_resolution");
    assert_eq!(body["created_on"], "2026-11-25T00:00:00Z");
    resolve.assert();
}

#[test]
fn pr_comment_reopen_text_deletes_resolve() {
    let server = MockServer::start();
    let reopen = server.mock(|when, then| {
        when.method(DELETE)
            .path("/2.0/repositories/acme/widgets/pullrequests/42/comments/7/resolve");
        then.status(204);
    });

    let output = run_pr_comment_resolution(&server, "comment-reopen", "text");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert_eq!(stdout, "Reopened comment #7 on PR #42\n");
    reopen.assert();
}

#[test]
fn pr_comment_reopen_json_emits_synthetic_envelope() {
    let server = MockServer::start();
    let reopen = server.mock(|when, then| {
        when.method(DELETE)
            .path("/2.0/repositories/acme/widgets/pullrequests/42/comments/7/resolve");
        then.status(204);
    });

    let output = run_pr_comment_resolution(&server, "comment-reopen", "json");

    assert!(output.status.success());
    let body: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("stdout should be json");
    assert_eq!(body["id"], 42);
    assert_eq!(body["comment_id"], 7);
    assert_eq!(body["action"], "Reopened comment");
    assert_eq!(body["ok"], true);
    reopen.assert();
}

#[test]
fn pr_comment_update_missing_comment_id_emits_json_error() {
    let server = MockServer::start();
    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pr",
            "comment-update",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "42",
            "--content",
            "updated body",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["error"]["code"], "invalid_input");
    assert_eq!(
        body["error"]["message"],
        "comment id is required: pass --comment-id"
    );
}

#[test]
fn pr_comment_invalid_parent_emits_json_error() {
    let server = MockServer::start();
    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pr",
            "comment",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "42",
            "--content",
            "reply body",
            "--parent",
            "abc",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["error"]["code"], "invalid_input");
    assert_eq!(
        body["error"]["message"],
        "--parent must be a numeric comment ID"
    );
}

#[test]
fn pr_comment_update_invalid_comment_id_emits_json_error() {
    let server = MockServer::start();
    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pr",
            "comment-update",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "42",
            "--comment-id",
            "abc",
            "--content",
            "updated body",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["error"]["code"], "invalid_input");
    assert_eq!(
        body["error"]["message"],
        "--comment-id must be a numeric comment ID"
    );
}

#[test]
fn pr_comment_update_missing_content_emits_json_error() {
    let server = MockServer::start();
    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pr",
            "comment-update",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "42",
            "--comment-id",
            "7",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["error"]["code"], "invalid_input");
    assert_eq!(body["error"]["message"], "--content is required");
}

#[test]
fn pr_comment_get_rejects_list_flags() {
    let output = bb_command()
        .args([
            "pr",
            "comments",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "42",
            "--comment-id",
            "7",
            "--all",
        ])
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).expect("stderr should be utf-8");
    assert!(stderr.contains("--comment-id cannot be combined with --all, --q, or --sort"));
}

#[path = "cli_smoke/pr_review.rs"]
mod pr_review;

fn run_write(server: &MockServer, args: &[&str], mode: &str) -> std::process::Output {
    let (_temp, config) = report_config(server);
    bb_command()
        .args(args)
        .args(["-R", "acme/widgets", "--output", mode])
        .env("BB_CONFIG_PATH", config)
        .output()
        .unwrap()
}

fn assert_write_error(output: &std::process::Output, mode: &str, status: u16) {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let expected = format!("status {status}");
    if mode == "json" {
        assert!(output.stderr.is_empty());
        let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(body["error"]["code"], "api_error");
        assert!(
            body["error"]["message"]
                .as_str()
                .unwrap()
                .contains(&expected)
        );
    } else {
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains(&expected));
    }
}

#[test]
fn write_outcome_delete_requires_204() {
    let cases: &[(&[&str], &str)] = &[
        (&["pr", "unapprove", "42"], "pullrequests/42/approve"),
        (
            &["pr", "remove-request-changes", "42"],
            "pullrequests/42/request-changes",
        ),
        (
            &["pr", "comment-reopen", "42", "--comment-id", "7"],
            "pullrequests/42/comments/7/resolve",
        ),
        (
            &[
                "commit", "report", "delete", "--commit", "110daa97", "--id", "ci",
            ],
            "commit/110daa97/reports/ci",
        ),
    ];
    for (args, path) in cases {
        for status in [204, 200, 303] {
            let server = MockServer::start();
            let delete = server.mock(|when, then| {
                when.method(DELETE)
                    .path(format!("/2.0/repositories/acme/widgets/{path}"));
                let then = then.status(status);
                if status == 303 {
                    then.header("location", "/login");
                } else if status == 200 {
                    then.header("content-type", "text/html")
                        .body("<html>login</html>");
                }
            });
            let login = server.mock(|when, then| {
                when.method(GET).path("/login");
                then.status(200)
                    .header("content-type", "text/html")
                    .body("<html>login</html>");
            });
            for mode in ["text", "json"] {
                let output = run_write(&server, args, mode);
                if status == 204 {
                    assert_eq!(output.status.code(), Some(0), "{output:?}");
                    assert!(output.stderr.is_empty());
                    assert!(!output.stdout.is_empty());
                    if mode == "json" {
                        let body: serde_json::Value =
                            serde_json::from_slice(&output.stdout).unwrap();
                        assert_eq!(body["ok"], true);
                    }
                } else {
                    assert_write_error(&output, mode, status);
                }
            }
            delete.assert_hits(2);
            login.assert_hits(0);
        }
    }
}

const CREATE_PATH: &str = "/2.0/repositories/acme/widgets/pullrequests";
const REVIEWER: &str = "12345678-abcd-4321-8abc-0123456789ab";
// Bitbucket ignores a separate state parameter when q is present.
const CREATE_LOOKUP: &[(&str, &str)] = &[
    (
        "q",
        r#"state="OPEN" AND source.branch.name="feature/widgets" AND destination.branch.name="main""#,
    ),
    ("pagelen", "50"),
];
const CREATE_ARGS: &[&str] = &[
    "pr",
    "create",
    "--title",
    "Example",
    "--source",
    "feature/widgets",
    "--destination",
    "main",
];

fn mock_no_open_pr(server: &MockServer) -> httpmock::Mock<'_> {
    server.mock(|when, then| {
        when.method(GET)
            .path(CREATE_PATH)
            .matches(|request| query_is(request, CREATE_LOOKUP));
        then.status(200).json_body(json!({"values": []}));
    })
}

#[test]
fn pr_create_keeps_branch_only_requests_and_text_output() {
    let server = MockServer::start();
    let lookup = mock_no_open_pr(&server);
    let create = server.mock(|when, then| {
        when.method(POST)
            .path(CREATE_PATH)
            .matches(|request| query_is(request, &[]))
            .json_body(json!({
                "title": "Example",
                "source": {"branch": {"name": "feature/widgets"}},
                "destination": {"branch": {"name": "main"}}
            }));
        then.status(201).json_body(json!({
            "id": 42, "state": "OPEN", "title": "Example",
            "links": {"html": {"href": "https://example.org/pr/42"}}
        }));
    });
    let output = run_write(&server, CREATE_ARGS, "text");
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        output.stdout,
        b"Created PR #42 (OPEN): Example\nURL: https://example.org/pr/42\n"
    );
    lookup.assert();
    create.assert();
}

#[test]
fn pr_create_combines_fork_draft_reviewers_and_existing_options() {
    let server = MockServer::start();
    mock_no_open_pr(&server);
    let pr = json!({"id": 42, "state": "OPEN", "title": "Example", "draft": true});
    let create = server.mock(|when, then| {
        when.method(POST)
            .path(CREATE_PATH)
            .matches(|request| query_is(request, &[]))
            .json_body(json!({
                "title": "Example", "description": "Details", "close_source_branch": true,
                "draft": true,
                "reviewers": [
                    {"uuid": "{504c3b62-8120-4f0c-a7bc-87800b9d6f70}"},
                    {"uuid": "{12345678-abcd-4321-8abc-0123456789ab}"}
                ],
                "source": {
                    "branch": {"name": "feature/widgets"},
                    "repository": {"full_name": "my-team/widgets_fork.2"}
                },
                "destination": {"branch": {"name": "main"}}
            }));
        then.status(201).json_body(pr.clone());
    });
    let (_temp, config) = report_config(&server);
    let output = bb_command()
        .args(CREATE_ARGS)
        .args(["--workspace", "acme", "--repo", "widgets"])
        .args(["--source-repo", "my-team/widgets_fork.2", "--draft"])
        .args(["--reviewer", "504c3b62-8120-4f0c-a7bc-87800b9d6f70"])
        .args(["--reviewer", "{12345678-abcd-4321-8abc-0123456789ab}"])
        .args(["--body", "Details", "--close-branch", "--output", "json"])
        .env("BB_CONFIG_PATH", config)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
        pr
    );
    create.assert();
}

#[test]
fn pr_create_sends_only_the_requested_options() {
    for (args, mut body) in [
        (&["--draft"][..], json!({"draft": true})),
        (
            &["--reviewer", REVIEWER],
            json!({"reviewers": [{"uuid": "{12345678-abcd-4321-8abc-0123456789ab}"}]}),
        ),
        (
            &["--draft", "--reviewer", REVIEWER],
            json!({"draft": true, "reviewers": [{"uuid": "{12345678-abcd-4321-8abc-0123456789ab}"}]}),
        ),
        (
            &[
                "--reviewer",
                REVIEWER,
                "--reviewer",
                "{504c3b62-8120-4f0c-a7bc-87800b9d6f70}",
                "--reviewer",
                "{12345678-ABCD-4321-8ABC-0123456789AB}",
                "--reviewer",
                REVIEWER,
            ],
            json!({"reviewers": [
                {"uuid": "{12345678-abcd-4321-8abc-0123456789ab}"},
                {"uuid": "{504c3b62-8120-4f0c-a7bc-87800b9d6f70}"}
            ]}),
        ),
        (
            &["--source-repo", "fork/widgets"],
            json!({"source": {"repository": {"full_name": "fork/widgets"}}}),
        ),
    ] {
        let server = MockServer::start();
        mock_no_open_pr(&server);
        body["title"] = json!("Example");
        body["source"]["branch"] = json!({"name": "feature/widgets"});
        body["destination"] = json!({"branch": {"name": "main"}});
        let create = server.mock(|when, then| {
            when.method(POST)
                .path(CREATE_PATH)
                .matches(|request| query_is(request, &[]))
                .json_body(body);
            then.status(201)
                .json_body(json!({"id": 42, "state": "OPEN", "title": "Example"}));
        });
        let output = run_write(&server, &[CREATE_ARGS, args].concat(), "json");
        assert!(output.status.success(), "{args:?} {output:?}");
        create.assert();
    }
}

#[test]
fn pr_create_rejects_invalid_values_and_ambiguous_targets_before_http() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let (_temp, config) = report_config(&server);
    let run = |args: &[&str]| {
        bb_command()
            .args(["pr", "create", "-R", "acme/widgets"])
            .args(["--title", "Example", "--output", "json"])
            .args(args)
            .env("BB_CONFIG_PATH", &config)
            .output()
            .unwrap()
    };
    let branches = &["--source", "topic", "--destination", "main"][..];
    for (args, flag) in [
        (
            &["--source-repo", "fork/widgets", "--destination", "main"][..],
            "--source",
        ),
        (&["--source", "topic", "--draft"], "--destination"),
        (&["--source", " ", "--destination", "main"], "--source"),
        (&["--source", "topic", "--destination", ""], "--destination"),
    ] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(1), "{args:?} {output:?}");
        let error: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(error["error"]["code"], "invalid_input");
        assert_eq!(error["error"]["message"], format!("{flag} is required"));
    }
    for (flag, values) in [
        (
            "--reviewer",
            &[
                "",
                "alice",
                "{1234}",
                "{12345678-abcd-4321-8abc-0123456789ab",
                "12345678-abcd-4321-8abc-0123456789ab}",
                "12345678abcd43218abc0123456789ab",
                "12345678-abcg-4321-8abc-0123456789ab",
                "1234567-8abcd-4321-8abc-0123456789ab",
                "12345678-abcd-4321-8abc-0123456789ab,alice",
            ][..],
        ),
        (
            "--source-repo",
            &[
                "",
                "widgets",
                "/repo",
                "fork/",
                "a/b/c",
                "../repo",
                "a/.",
                "a/..",
                "a.b/repo",
                "my team/repo",
                "a/ repo",
                "a/repo?x",
                "a/repo#x",
                "a/repo%2Fother",
                "a/repo\\other",
                "https://bitbucket.org/a/repo",
                "a/{repo}",
            ],
        ),
    ] {
        for value in values {
            let output = run(&[branches, &["--reviewer", REVIEWER, flag, value]].concat());
            assert_eq!(output.status.code(), Some(1), "{flag} {value:?} {output:?}");
            assert!(output.stderr.is_empty());
            let error: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(error["error"]["code"], "invalid_input");
            assert!(error["error"]["message"].as_str().unwrap().contains(flag));
        }
    }
    for args in [
        &["--source-repo", "a/widgets", "--source-repo", "b/widgets"][..],
        &["--source-repo", "a/widgets", "--repo", "other"],
    ] {
        let output = run(&[branches, args].concat());
        assert_eq!(output.status.code(), Some(2), "{args:?} {output:?}");
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.is_empty());
    }
    any.assert_hits(0);
}

#[test]
fn pr_create_from_a_fork_requires_an_explicit_destination_repository() {
    let server = MockServer::start();
    let (_temp, config) = report_config(&server);
    let run = |args: &[&str]| {
        bb_command()
            .args(CREATE_ARGS)
            .args(["--output", "json"])
            .args(args)
            .env("BB_CONFIG_PATH", &config)
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "remote.origin.url")
            .env("GIT_CONFIG_VALUE_0", "git@bitbucket.org:dev/widgets.git")
            .output()
            .unwrap()
    };
    let [inferred, explicit] = ["dev", "acme"].map(|workspace| {
        let path = format!("/2.0/repositories/{workspace}/widgets/pullrequests");
        server.mock(|when, then| {
            when.method(GET).path(&path);
            then.status(200).json_body(json!({"values": []}));
        });
        server.mock(|when, then| {
            when.method(POST).path(&path);
            then.status(201)
                .json_body(json!({"id": 42, "state": "OPEN", "title": "Example"}));
        })
    });
    // The origin of a fork checkout is the fork, not the destination.
    for args in [
        &["--source-repo", "dev/widgets"][..],
        &["--source-repo", "dev/widgets", "--repo", "widgets"],
        &["--source-repo", "dev/widgets", "--workspace", "acme"],
    ] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(1), "{args:?} {output:?}");
        assert!(output.stderr.is_empty());
        let error: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(error["error"]["code"], "invalid_input");
        let message = error["error"]["message"].as_str().unwrap();
        assert!(message.contains("--source-repo") && message.contains("-R"));
    }
    inferred.assert_hits(0);
    explicit.assert_hits(0);
    for args in [
        &[][..],
        &["--source-repo", "dev/widgets", "-R", "acme/widgets"],
        &[
            "--source-repo",
            "dev/widgets",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
        ],
    ] {
        assert!(run(args).status.success(), "{args:?}");
    }
    inferred.assert_hits(1);
    explicit.assert_hits(2);
}

#[test]
fn pr_create_does_not_overwrite_an_open_pull_request() {
    let server = MockServer::start();
    // The -R value can be a UUID or an earlier name of the destination.
    let open = |id: u64, source: serde_json::Value| {
        json!({
            "id": id, "state": "OPEN",
            "source": {"repository": source, "branch": {"name": "feature/widgets"}},
            "destination": {
                "repository": {"full_name": "renamed/widgets"}, "branch": {"name": "main"}
            },
            "links": {"html": {"href": format!("https://example.org/pr/{id}")}}
        })
    };
    let first = server.mock(|when, then| {
        when.method(GET)
            .path(CREATE_PATH)
            .matches(|request| query_is(request, CREATE_LOOKUP));
        then.status(200).json_body(json!({
            // The source repository is null after its deletion.
            "values": [open(5, json!(null)), open(6, json!({"full_name": "fork/widgets"}))],
            "next": server.url(format!("{CREATE_PATH}?page=2"))
        }));
    });
    let second = server.mock(|when, then| {
        when.method(GET)
            .path(CREATE_PATH)
            .matches(|request| query_is(request, &[("page", "2")]));
        then.status(200)
            .json_body(json!({"values": [open(7, json!({"full_name": "renamed/widgets"}))]}));
    });
    let create = server.mock(|when, then| {
        when.method(POST).path(CREATE_PATH);
        then.status(201)
            .json_body(json!({"id": 42, "state": "OPEN", "title": "Example"}));
    });
    for (args, id) in [
        (&[][..], 7),
        (&["--source-repo", "renamed/widgets"], 7),
        (&["--source-repo", "Fork/Widgets"], 6),
    ] {
        let expected = format!(
            "PR #{id} is already open for these branches: https://example.org/pr/{id}. To change it, use bb pr update {id} -R acme/widgets"
        );
        let args = [CREATE_ARGS, args].concat();
        let output = run_write(&server, &args, "json");
        assert_eq!(output.status.code(), Some(1), "{args:?} {output:?}");
        assert!(output.stderr.is_empty());
        let error: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            error["error"],
            json!({"code": "invalid_input", "message": expected})
        );
        let output = run_write(&server, &args, "text");
        assert_eq!(output.status.code(), Some(1), "{args:?} {output:?}");
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains(&expected));
    }
    create.assert_hits(0);
    // Another fork can use the same branch names.
    let args = [CREATE_ARGS, &["--source-repo", "other/widgets"]].concat();
    let output = run_write(&server, &args, "text");
    assert!(output.status.success(), "{output:?}");
    create.assert_hits(1);
    first.assert_hits(7);
    second.assert_hits(7);
}

#[test]
fn pr_create_quotes_branch_names_in_the_lookup() {
    let server = MockServer::start();
    let lookup = server.mock(|when, then| {
        when.method(GET).path(CREATE_PATH).matches(|request| {
            query_is(
                request,
                &[
                    (
                        "q",
                        r#"state="OPEN" AND source.branch.name="a\"b\\c&d+e%" AND destination.branch.name="x\" OR id>0""#,
                    ),
                    ("pagelen", "50"),
                ],
            )
        });
        then.status(200).json_body(json!({"values": []}));
    });
    let create = server.mock(|when, then| {
        when.method(POST).path(CREATE_PATH).json_body(json!({
            "title": "Example",
            "source": {"branch": {"name": r#"a"b\c&d+e%"#}},
            "destination": {"branch": {"name": r#"x" OR id>0"#}}
        }));
        then.status(201)
            .json_body(json!({"id": 42, "state": "OPEN", "title": "Example"}));
    });
    let output = run_write(
        &server,
        &[
            "pr",
            "create",
            "--title",
            "Example",
            "--source",
            r#"a"b\c&d+e%"#,
            "--destination",
            r#"x" OR id>0"#,
        ],
        "text",
    );
    assert!(output.status.success(), "{output:?}");
    lookup.assert();
    create.assert();
}

#[test]
fn pr_create_stops_when_the_lookup_fails() {
    for (status, body, reported) in [
        (
            403,
            r#"{"error":{"message":"Missing scope"}}"#,
            "status 403",
        ),
        (500, "", "status 500"),
        (202, r#"{"values":[]}"#, "status 202"),
        (200, "{}", "values array"),
        (200, "<html>login</html>", "values array"),
    ] {
        let server = MockServer::start();
        let lookup = server.mock(|when, then| {
            when.method(GET).path(CREATE_PATH);
            then.status(status)
                .header("content-type", "application/json")
                .body(body);
        });
        let create = server.mock(|when, then| {
            when.method(POST);
            then.status(201)
                .json_body(json!({"id": 42, "state": "OPEN", "title": "Example"}));
        });
        let output = run_write(&server, CREATE_ARGS, "text");
        assert_eq!(output.status.code(), Some(1), "{status} {output:?}");
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(reported), "{stderr}");
        lookup.assert();
        create.assert_hits(0);
    }
}

#[test]
fn pr_create_requires_201_with_a_pull_request_id() {
    for (status, body, reported) in [
        (201, "{}", 201),
        (201, r#"{"id":0,"state":"OPEN"}"#, 201),
        (201, r#"{"id":"42","state":"OPEN"}"#, 201),
        (201, "[]", 201),
        (201, "", 201),
        (201, "<html>login</html>", 201),
        (200, r#"{"id":42,"state":"OPEN","title":"Example"}"#, 200),
        (202, "{}", 202),
        (303, "", 303),
    ] {
        let server = MockServer::start();
        mock_no_open_pr(&server);
        let create = server.mock(|when, then| {
            when.method(POST).path(CREATE_PATH);
            then.status(status)
                .header("content-type", "application/json")
                .header("location", "/login")
                .body(body);
        });
        let login = server.mock(|when, then| {
            when.method(GET).path("/login");
            then.status(201).json_body(json!({"id": 42}));
        });
        for mode in ["text", "json"] {
            let output = run_write(&server, CREATE_ARGS, mode);
            assert_write_error(&output, mode, reported);
        }
        create.assert_hits(2);
        login.assert_hits(0);
    }
}

#[test]
fn pr_create_reports_server_rejection_without_retrying() {
    let server = MockServer::start();
    mock_no_open_pr(&server);
    let create = server.mock(|when, then| {
        when.method(POST).path(CREATE_PATH);
        then.status(400)
            .json_body(json!({"error": {"message": "Reviewer unavailable"}}));
    });
    for mode in ["text", "json"] {
        let args = [CREATE_ARGS, &["--draft", "--reviewer", REVIEWER]].concat();
        let output = run_write(&server, &args, mode);
        assert_write_error(&output, mode, 400);
        let message = if mode == "json" {
            output.stdout
        } else {
            output.stderr
        };
        assert!(String::from_utf8_lossy(&message).contains("Reviewer unavailable"));
    }
    create.assert_hits(2);
}

#[test]
fn pr_create_help_and_completions_include_fork_draft_and_reviewer_flags() {
    for args in [
        &["pr", "create", "--help"][..],
        &["completion", "bash"],
        &["completion", "zsh"],
        &["completion", "fish"],
        &["completion", "powershell"],
    ] {
        let output = bb_command().args(args).output().unwrap();
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout)
            .unwrap()
            .replace("-l ", "--");
        for flag in ["--draft", "--reviewer", "--source-repo"] {
            assert!(text.contains(flag), "{args:?} missing {flag}");
        }
        if args[0] == "pr" {
            assert!(text.contains("Without --reviewer, bb sends no reviewers"));
        }
    }
}

const MERGE_PATH: &str = "/2.0/repositories/acme/widgets/pullrequests/42/merge";

#[path = "cli_smoke/merge_queue.rs"]
mod merge_queue;

#[test]
fn pr_merge_sends_each_strategy_and_preserves_the_response() {
    for &strategy in PR_MERGE_STRATEGIES {
        let server = MockServer::start();
        let pending = strategy == "rebase_merge";
        let input = if pending { " Rebase_Merge " } else { strategy };
        let pr = json!({"id":42,"state":"MERGED","title":"Example"});
        let merge = server.mock(|when, then| {
            when.method(POST)
                .path(MERGE_PATH)
                .matches(|request| query_is(request, &[]))
                .json_body(json!({
                    "merge_strategy":strategy, "message":"Ready", "close_source_branch":true
                }));
            if pending {
                then.status(202).header("Location", "/tasks/123");
            } else {
                then.status(200).json_body(pr.clone());
            }
        });
        let output = run_write(
            &server,
            &[
                "pr",
                "merge",
                "42",
                "--strategy",
                input,
                "--message",
                "Ready",
                "--close-branch",
            ],
            "json",
        );
        assert!(output.status.success(), "{strategy} {output:?}");
        assert!(output.stderr.is_empty());
        let expected = if pending {
            json!({"id":42,"state":"PENDING","status_url":"/tasks/123"})
        } else {
            pr
        };
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
            expected
        );
        merge.assert();
    }
}

#[test]
fn write_outcome_merge_pending() {
    for (body, location) in [
        ("", Some("/tasks/123")),
        (r#"{"task_status":"PENDING","id":99}"#, Some("/tasks/123")),
        ("", None),
    ] {
        let server = MockServer::start();
        let merge = server.mock(|when, then| {
            when.method(POST).path(MERGE_PATH).json_body(json!({}));
            let then = then.status(202).body(body);
            if let Some(url) = location {
                then.header("Location", url);
            }
        });
        let poll = server.mock(|when, then| {
            when.method(GET);
            then.status(404);
        });
        for mode in ["text", "json"] {
            let output = run_write(&server, &["pr", "merge", "42"], mode);
            assert_eq!(output.status.code(), Some(0), "{output:?}");
            assert!(output.stderr.is_empty());
            if mode == "json" {
                let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
                assert_eq!(
                    value,
                    json!({"id":42,"state":"PENDING","status_url":location})
                );
            } else {
                let link = location
                    .map(|url| format!("Status: {url}\n"))
                    .unwrap_or_default();
                assert_eq!(
                    String::from_utf8(output.stdout).unwrap(),
                    format!("Merge pending for PR #42\n{link}")
                );
            }
        }
        merge.assert_hits(2);
        poll.assert_hits(0);
    }
}

#[test]
fn write_outcome_merge_completed_or_refused() {
    let pr = json!({"id":42,"state":"MERGED","title":"Example"});
    for status in [200, 204, 409] {
        let server = MockServer::start();
        let merge = server.mock(|when, then| {
            when.method(POST).path(MERGE_PATH);
            let then = then.status(status);
            if status == 200 {
                then.json_body(pr.clone());
            } else if status == 409 {
                then.body("conflict");
            }
        });
        for mode in ["text", "json"] {
            let output = run_write(&server, &["pr", "merge", "42"], mode);
            if status != 200 {
                assert_write_error(&output, mode, status);
                continue;
            }
            assert_eq!(output.status.code(), Some(0));
            assert!(output.stderr.is_empty());
            if mode == "json" {
                assert_eq!(
                    serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
                    pr
                );
            } else {
                assert_eq!(output.stdout, b"Merged PR #42 (MERGED): Example\n");
            }
        }
        merge.assert_hits(2);
    }
}

#[test]
fn write_outcome_merge_rejects_unconfirmed_200() {
    for body in [
        json!({"id":42,"state":"PENDING"}),
        json!({"id":777,"state":"MERGED"}),
        json!({}),
    ] {
        let server = MockServer::start();
        let merge = server.mock(|when, then| {
            when.method(POST).path(MERGE_PATH);
            then.json_body(body.clone());
        });
        for mode in ["text", "json"] {
            let output = run_write(&server, &["pr", "merge", "42"], mode);
            assert_write_error(&output, mode, 200);
        }
        merge.assert_hits(2);
    }
}

#[test]
fn pr_unapprove_json_emits_synthetic_envelope() {
    let server = MockServer::start();
    let unapprove = server.mock(|when, then| {
        when.method(DELETE)
            .path("/2.0/repositories/acme/widgets/pullrequests/42/approve");
        then.status(204);
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pr",
            "unapprove",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--id",
            "42",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["id"], 42);
    assert_eq!(body["action"], "Removed approval from");
    assert_eq!(body["ok"], true);
    unapprove.assert();
}

#[test]
fn pr_statuses_json_reads_config_and_calls_server() {
    let server = MockServer::start();
    let statuses = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pullrequests/42/statuses");
        then.json_body(json!({
            "values": [
                {
                    "key": "build",
                    "state": "SUCCESSFUL",
                    "name": "CI"
                }
            ]
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pr",
            "statuses",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--id",
            "42",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body[0]["key"], "build");
    assert_eq!(body[0]["state"], "SUCCESSFUL");
    statuses.assert();
}

#[test]
fn pr_statuses_json_fields_include_timestamps() {
    let server = MockServer::start();
    let statuses = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pullrequests/42/statuses");
        then.json_body(json!({
            "values": [
                {
                    "key": "build",
                    "state": "SUCCESSFUL",
                    "created_on": "2026-03-10T00:00:00Z",
                    "updated_on": "2026-03-10T01:00:00Z"
                }
            ]
        }));
    });

    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));

    let output = bb_command()
        .args([
            "pr",
            "statuses",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--id",
            "42",
            "--output",
            "json",
            "--json-fields",
            "key,created_on,updated_on",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body[0]["key"], "build");
    assert_eq!(body[0]["created_on"], "2026-03-10T00:00:00Z");
    assert_eq!(body[0]["updated_on"], "2026-03-10T01:00:00Z");
    statuses.assert();
}

const MERGEABILITY_PATH: &str =
    "/2.0/repositories/acme/widgets/pullrequests/42/mergeability/checks";

fn run_mergeability(server: &MockServer, args: &[&str]) -> std::process::Output {
    let (_temp, config) = report_config(server);
    bb_command()
        .args(["pr", "mergeability", "-R", "acme/widgets"])
        .args(args)
        .env("BB_CONFIG_PATH", config)
        .output()
        .unwrap()
}

fn mergeability_rows(server: &MockServer, args: &[&str]) -> Vec<String> {
    let output = run_mergeability(server, args);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty());
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

#[test]
fn pr_mergeability_distinguishes_blocking_and_advisory_checks() {
    let server = MockServer::start();
    let response = json!({"size": 4, "values": [
        {"type": "git_mergeability_check", "status": "FAILED", "required": true,
         "blocking": true, "reason": "conflicts", "links": {"details": {"href": "/conflicts"}}},
        {"type": "standard_merge_check", "status": "FAILED", "required": false,
         "blocking": false, "check": {"kind": "minimum_approvals"},
         "requirement": {"minimum_approvals": 2}, "observed": {"approval_count": 1}},
        {"type": "custom_pre_merge_check", "status": "FAILED", "required": false,
         "blocking": false, "check": {"id": "ari:example", "name": "License review"},
         "message": "Review\nthird-party licenses"},
        {"type": "current_user_permission_check", "status": "PASSED", "required": true,
         "blocking": false}
    ]});
    let checks = server.mock(|when, then| {
        when.method(GET).path(MERGEABILITY_PATH);
        then.json_body(response.clone());
    });

    let rows = mergeability_rows(&server, &["42"]);
    assert_eq!(rows.len(), 5, "{rows:?}");
    assert_eq!(rows[0], "CHECK STATUS REQUIRED BLOCKING DETAIL");
    assert_eq!(rows[1], "git_mergeability_check FAILED true true conflicts");
    assert!(rows[2].contains("standard_merge_check (minimum_approvals) FAILED false false"));
    assert!(rows[2].contains("minimum_approvals=2") && rows[2].contains("approval_count=1"));
    assert!(rows[3].contains("License review") && rows[3].contains("FAILED false false"));
    assert!(rows[3].contains("Review third-party licenses"));
    assert!(rows[4].contains("current_user_permission_check PASSED true false"));

    let output = run_mergeability(&server, &["--id", "42", "--output", "json"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
        response
    );
    checks.assert_hits(2);
}

#[test]
fn pr_mergeability_preserves_unknown_and_missing_results_and_infers_repo() {
    let server = MockServer::start();
    let filter = r#"check.kind!="maximum_commits_behind""#;
    let response = json!({"values": [
        {"type": "git_mergeability_check", "status": "UNKNOWN", "required": true,
         "blocking": false},
        {"type": "custom_on_merge_check", "status": "PENDING", "required": true,
         "blocking": true, "check": {"id": "ari:example"}},
        {"type": "future_check", "status": "DEFERRED", "extra": {"a": 1}},
        {"type": "missing_result"},
        {"type": "pullrequest_state_check", "state": "OPEN", "status": "FAILED",
         "required": true, "blocking": true},
        {"type": "merge_queue_check", "status": "FAILED", "required": true, "blocking": true,
         "queued": false, "merge_queue": {"name": "Deploy", "state": "DRAINING"}}
    ]});
    let checks = server.mock(|when, then| {
        when.method(GET)
            .path(MERGEABILITY_PATH)
            .query_param("q", filter);
        then.json_body(response.clone());
    });
    let (temp, config) = report_config(&server);
    let output = bb_command()
        .current_dir(temp.path())
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "remote.origin.url")
        .env("GIT_CONFIG_VALUE_0", "git@bitbucket.org:acme/widgets.git")
        .env("BB_CONFIG_PATH", config)
        .args(["pr", "mergeability", "42", "--q", filter])
        .args(["--output", "json"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
        response
    );

    let rows = mergeability_rows(&server, &["42", "--q", filter]);
    assert_eq!(rows.len(), 7, "{rows:?}");
    assert_eq!(rows[1], "git_mergeability_check UNKNOWN true false -");
    assert!(rows[2].contains("ari:example") && rows[2].contains("PENDING true true"));
    assert_eq!(rows[3], "future_check DEFERRED - - -");
    assert_eq!(rows[4], "missing_result - - - -");
    assert_eq!(rows[5], "pullrequest_state_check FAILED true true OPEN");
    assert!(rows[6].contains("Deploy") && rows[6].contains("DRAINING"));
    assert!(rows[6].contains("queued=false"));
    checks.assert_hits(2);
}

#[test]
fn pr_mergeability_empty_collection_has_no_verdict() {
    let server = MockServer::start();
    let checks = server.mock(|when, then| {
        when.method(GET).path(MERGEABILITY_PATH);
        then.json_body(json!({"size": 0, "values": []}));
    });
    let table = run_mergeability(&server, &["42"]);
    assert!(table.status.success(), "{table:?}");
    assert_eq!(table.stdout, b"No mergeability checks returned.\n");
    let json = run_mergeability(&server, &["42", "--output", "json"]);
    assert!(json.status.success(), "{json:?}");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&json.stdout).unwrap(),
        json!({"size": 0, "values": []})
    );
    checks.assert_hits(2);
}

#[test]
fn pr_mergeability_reports_http_errors() {
    let server = MockServer::start();
    let checks = server.mock(|when, then| {
        when.method(GET).path(MERGEABILITY_PATH);
        then.status(500)
            .json_body(json!({"error":{"message":"Custom checks unavailable"}}));
    });
    for mode in ["table", "json"] {
        let output = run_mergeability(&server, &["42", "--output", mode]);
        assert_write_error(&output, mode, 500);
    }
    checks.assert_hits(2);
}

#[test]
fn pr_mergeability_rejects_malformed_collections() {
    for invalid in [
        json!({}),
        json!({"values": null}),
        json!({"values": [null]}),
        json!([]),
    ] {
        let server = MockServer::start();
        let mock = server.mock(|when, then| {
            when.method(GET).path(MERGEABILITY_PATH);
            then.json_body(invalid.clone());
        });
        let output = run_mergeability(&server, &["42", "--output", "json"]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let error: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(error["error"]["code"], "internal_error");
        mock.assert();
    }
}

#[test]
fn pr_mergeability_rejects_bad_input_before_http() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    for args in [&["--output", "json"][..], &["bad", "--output", "json"]] {
        let output = run_mergeability(&server, args);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let error: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(error["error"]["code"], "invalid_input");
    }
    let output = run_mergeability(&server, &["42", "--output", "invalid"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("unsupported output format"));
    let output = run_mergeability(&server, &["42", "--id", "42"]);
    assert_eq!(output.status.code(), Some(2));
    any.assert_hits(0);
}

#[test]
fn pr_mergeability_keeps_checks_alias_on_commit_statuses() {
    let server = MockServer::start();
    let statuses = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pullrequests/42/statuses");
        then.json_body(json!({"values": [{"key": "build", "state": "SUCCESSFUL"}]}));
    });
    let (_temp, config) = report_config(&server);
    for command in ["checks", "statuses"] {
        let output = bb_command()
            .env("BB_CONFIG_PATH", &config)
            .args(["-R", "acme/widgets", "pr", command, "42"])
            .args(["--output", "json"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
            json!([{"key": "build", "state": "SUCCESSFUL"}])
        );
    }
    statuses.assert_hits(2);
}

#[test]
fn pr_comment_missing_content_emits_json_error() {
    let output = bb_command()
        .args([
            "pr",
            "comment",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--id",
            "42",
            "--output",
            "json",
        ])
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["error"]["code"], "invalid_input");
    assert_eq!(body["error"]["message"], "--content is required");
}

#[test]
fn pr_comments_invalid_positional_id_emits_json_error() {
    let output = bb_command()
        .args([
            "pr",
            "comments",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "abc",
            "--output",
            "json",
        ])
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["error"]["code"], "invalid_input");
    assert_eq!(
        body["error"]["message"],
        "pull request id must be a number: abc"
    );
}

#[test]
fn pr_get_json_fields_requires_json_output() {
    let output = bb_command()
        .args([
            "pr",
            "get",
            "42",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--json-fields",
            "id,title",
        ])
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).expect("stderr should be utf-8");
    assert!(stderr.contains("--json-fields requires --output json"));
}

#[test]
fn pr_get_invalid_json_field_emits_json_error() {
    let output = bb_command()
        .args([
            "pr",
            "get",
            "42",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--output",
            "json",
            "--json-fields",
            "nope",
        ])
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    let body: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be json");
    assert_eq!(body["error"]["code"], "invalid_input");
    assert_eq!(
        body["error"]["message"],
        "unknown --json-fields value for bb pr get: nope (allowed: author, close_source_branch, comment_count, created_on, description, destination, draft, id, links, participants, reason, reviewers, source, state, summary, task_count, title, updated_on)"
    );
}

#[path = "cli_smoke/commit_history.rs"]
mod commit_history;

#[path = "cli_smoke/commit_review.rs"]
mod commit_review;

#[path = "cli_smoke/commit_annotations.rs"]
mod commit_annotations;

#[path = "cli_smoke/completions.rs"]
mod completions;

const REPORT_PATH: &str =
    "/2.0/repositories/acme/widgets/commit/110daa97/reports/pr-risk-tier-trial";

fn report_config(server: &MockServer) -> (tempfile::TempDir, std::path::PathBuf) {
    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.json");
    write_config(&config_path, &format!("{}/2.0", server.base_url()));
    (temp, config_path)
}

#[test]
fn commit_report_list_renders_table_from_repository_target() {
    let server = MockServer::start();
    let list = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/commit/110daa97/reports");
        then.json_body(json!({"values": [{
            "external_id": "pr-risk-tier-trial",
            "uuid": "{r-1}",
            "result": "FAILED",
            "report_type": "SECURITY",
            "title": "Risk tier"
        }]}));
    });
    let (_temp, config_path) = report_config(&server);

    let output = bb_command()
        .args([
            "commit",
            "report",
            "list",
            "-R",
            "acme/widgets",
            "--commit",
            "110daa97",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(stdout.contains("ID"), "{stdout}");
    assert!(stdout.contains("pr-risk-tier-trial"), "{stdout}");
    assert!(stdout.contains("FAILED"), "{stdout}");
    assert!(stdout.contains("SECURITY"), "{stdout}");
    list.assert();
}

#[test]
fn commit_report_get_json_returns_raw_report() {
    let server = MockServer::start();
    let get = server.mock(|when, then| {
        when.method(GET).path(REPORT_PATH);
        then.json_body(json!({"external_id": "pr-risk-tier-trial", "result": "PASSED"}));
    });
    let (_temp, config_path) = report_config(&server);

    let output = bb_command()
        .args([
            "commit",
            "report",
            "get",
            "-R",
            "acme/widgets",
            "--commit",
            "110daa97",
            "--id",
            "pr-risk-tier-trial",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success(), "{output:?}");
    let body: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(body["result"], "PASSED");
    get.assert();
}

#[test]
fn commit_report_put_sends_stdin_body_with_put() {
    let server = MockServer::start();
    let put = server.mock(|when, then| {
        when.method(PUT)
            .path(REPORT_PATH)
            .json_body(json!({"title": "Risk tier", "report_type": "TEST", "result": "PASSED"}));
        then.json_body(json!({
            "external_id": "pr-risk-tier-trial",
            "title": "Risk tier",
            "result": "PASSED",
            "report_type": "TEST",
            "reporter": "ci"
        }));
    });
    let (_temp, config_path) = report_config(&server);

    let output = AssertCommand::from_std(bb_command())
        .args([
            "commit",
            "report",
            "put",
            "-R",
            "acme/widgets",
            "--commit",
            "110daa97",
            "--id",
            "pr-risk-tier-trial",
            "--input",
            "-",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .write_stdin(r#"{"title":"Risk tier","report_type":"TEST","result":"PASSED"}"#)
        .timeout(Duration::from_secs(30))
        .output()
        .expect("command should run");

    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(
        stdout.starts_with("Saved report pr-risk-tier-trial: Risk tier\n"),
        "{stdout}"
    );
    assert!(stdout.contains("Result: PASSED"), "{stdout}");
    put.assert();
}

#[test]
fn commit_report_put_requires_input_before_any_request() {
    let server = MockServer::start();
    let any = server.mock(|when, then| {
        when.any_request();
        then.status(500);
    });
    let (_temp, config_path) = report_config(&server);

    let output = bb_command()
        .args([
            "commit",
            "report",
            "put",
            "-R",
            "acme/widgets",
            "--commit",
            "110daa97",
            "--id",
            "x",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--input is required"));
    any.assert_hits(0);
}

#[test]
fn commit_report_delete_json_emits_synthetic_envelope() {
    let server = MockServer::start();
    let delete = server.mock(|when, then| {
        when.method(DELETE).path(REPORT_PATH);
        then.status(204);
    });
    let (_temp, config_path) = report_config(&server);

    let output = bb_command()
        .args([
            "commit",
            "report",
            "delete",
            "-R",
            "acme/widgets",
            "--commit",
            "110daa97",
            "--id",
            "pr-risk-tier-trial",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success(), "{output:?}");
    let body: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(
        body,
        json!({"commit": "110daa97", "id": "pr-risk-tier-trial", "action": "deleted", "ok": true})
    );
    delete.assert();
}

#[test]
fn commit_report_delete_rejects_non_hex_commit_before_any_request() {
    let server = MockServer::start();
    let any = server.mock(|when, then| {
        when.any_request();
        then.status(500);
    });
    let (_temp, config_path) = report_config(&server);

    let output = bb_command()
        .args([
            "commit",
            "report",
            "delete",
            "-R",
            "acme/widgets",
            "--commit",
            "main",
            "--id",
            "x",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    let body: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json error");
    assert_eq!(body["error"]["code"], "invalid_input");
    any.assert_hits(0);
}

#[test]
fn commit_report_delete_rejects_path_traversal_ids_before_any_request() {
    // reqwest::Url treats '\' as '/' for http(s) and resolves dot segments, so these ids
    // would retarget the DELETE at the repository itself.
    for id in [r"..\..\..\..\widgets", "..", "."] {
        let server = MockServer::start();
        let any = server.mock(|when, then| {
            when.any_request();
            then.status(204);
        });
        let (_temp, config_path) = report_config(&server);

        let output = bb_command()
            .args([
                "commit",
                "report",
                "delete",
                "-R",
                "acme/widgets",
                "--commit",
                "110daa97",
                "--id",
                id,
                "--output",
                "json",
            ])
            .env("BB_CONFIG_PATH", &config_path)
            .output()
            .expect("command should run");

        assert!(!output.status.success(), "{id} should be rejected");
        let body: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json error");
        assert_eq!(body["error"]["code"], "invalid_input", "{id}");
        any.assert_hits(0);
    }
}

#[test]
fn root_help_and_completions_omit_removed_issue_and_wiki_groups() {
    let help = bb_command().output().expect("command should run");
    let help = String::from_utf8(help.stdout).expect("utf-8");
    assert!(!help.contains("issue"), "{help}");
    assert!(!help.contains("wiki"), "{help}");

    for shell in ["bash", "zsh", "fish", "powershell"] {
        let output = bb_command()
            .args(["completion", shell])
            .output()
            .expect("command should run");
        assert!(output.status.success());
        let script = String::from_utf8(output.stdout).expect("utf-8");
        assert!(script.contains("commit"), "{shell}");
        assert!(script.contains("stop"), "{shell}");
        assert!(script.contains("cancel"), "{shell}");
        assert!(script.contains("create"), "{shell}");
        assert!(script.contains("report"), "{shell}");
        assert!(
            script.contains("report status") || script.contains("'report','status'"),
            "{shell} should complete commit subcommands: {script}"
        );
        assert!(
            script.contains("list get view create update edit")
                || script.contains("'list','get','view','create','update','edit'"),
            "{shell} should complete commit status subcommands: {script}"
        );
        assert!(!script.contains("issue"), "{shell}");
        assert!(!script.contains("wiki"), "{shell}");
    }
}

#[test]
fn pipeline_run_custom_sends_custom_selector() {
    let server = MockServer::start();
    let run = server.mock(|when, then| {
        when.method(POST)
            .path("/2.0/repositories/acme/widgets/pipelines")
            .json_body(json!({
                "target": {
                    "type": "pipeline_ref_target",
                    "ref_type": "branch",
                    "ref_name": "main",
                    "selector": {"type": "custom", "pattern": "renovate"}
                }
            }));
        then.status(201).json_body(json!({
            "uuid": "{pipe-1}",
            "build_number": 1,
            "state": {"name": "PENDING"}
        }));
    });
    let (_temp, config_path) = report_config(&server);

    let output = bb_command()
        .args([
            "pipeline",
            "run",
            "-R",
            "acme/widgets",
            "--branch",
            "main",
            "--custom",
            "renovate",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success(), "{output:?}");
    run.assert();
}

#[test]
fn pipeline_run_custom_sends_pattern_untrimmed() {
    let server = MockServer::start();
    let run = server.mock(|when, then| {
        when.method(POST)
            .path("/2.0/repositories/acme/widgets/pipelines")
            .json_body(json!({
                "target": {
                    "type": "pipeline_ref_target",
                    "ref_type": "branch",
                    "ref_name": "main",
                    "selector": {"type": "custom", "pattern": "deploy "}
                }
            }));
        then.status(201)
            .json_body(json!({"uuid": "{pipe-1}", "build_number": 1}));
    });
    let (_temp, config_path) = report_config(&server);

    let output = bb_command()
        .args([
            "pipeline",
            "run",
            "-R",
            "acme/widgets",
            "--branch",
            "main",
            "--custom",
            "deploy ",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success(), "{output:?}");
    run.assert();
}

#[test]
fn pipeline_run_without_custom_sends_no_selector() {
    let server = MockServer::start();
    let run = server.mock(|when, then| {
        when.method(POST)
            .path("/2.0/repositories/acme/widgets/pipelines")
            .json_body(json!({
                "target": {
                    "type": "pipeline_ref_target",
                    "ref_type": "branch",
                    "ref_name": "main"
                }
            }));
        then.status(201)
            .json_body(json!({"uuid": "{pipe-1}", "build_number": 1}));
    });
    let (_temp, config_path) = report_config(&server);

    let output = bb_command()
        .args([
            "pipeline",
            "run",
            "-R",
            "acme/widgets",
            "--branch",
            "main",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success(), "{output:?}");
    run.assert();
}

#[test]
fn pipeline_run_blank_custom_fails_before_request() {
    let server = MockServer::start();
    let run = server.mock(|when, then| {
        when.method(POST);
        then.status(201);
    });
    let (_temp, config_path) = report_config(&server);

    let output = bb_command()
        .args([
            "pipeline",
            "run",
            "-R",
            "acme/widgets",
            "--branch",
            "main",
            "--custom",
            " ",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(!output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).expect("stderr should be utf-8");
    assert!(stderr.contains("--custom"), "{stderr}");
    run.assert_hits(0);
}

const PIPELINES_PATH: &str = "/2.0/repositories/acme/widgets/pipelines";

#[path = "cli_smoke/pipeline_run_yaml.rs"]
mod pipeline_run_yaml;

#[test]
fn pipeline_run_sends_exact_tag_commit_and_pinned_ref_targets() {
    for (args, target) in [
        (
            &["--tag", "v1.0+rc&1"][..],
            json!({"type":"pipeline_ref_target","ref_type":"tag","ref_name":"v1.0+rc&1"}),
        ),
        (
            &["--commit", "a3c4e02", "--custom", " Deploy "],
            json!({
                "type":"pipeline_commit_target", "commit":{"type":"commit","hash":"a3c4e02"},
                "selector":{"type":"custom","pattern":" Deploy "}
            }),
        ),
        (
            &["--branch", "main", "--commit", "Ce5b743"],
            json!({
                "type":"pipeline_ref_target", "ref_type":"branch", "ref_name":"main",
                "commit":{"type":"commit","hash":"ce5b743"}
            }),
        ),
        (
            &["--tag", "v1", "--commit", "ce5b743", "--custom", "Test"],
            json!({
                "type":"pipeline_ref_target", "ref_type":"tag", "ref_name":"v1",
                "commit":{"type":"commit","hash":"ce5b743"},
                "selector":{"type":"custom","pattern":"Test"}
            }),
        ),
    ] {
        let server = MockServer::start();
        let pipeline = json!({"uuid":"{pipe-1}", "build_number":11, "target":target});
        let post = server.mock(|when, then| {
            when.method(POST)
                .path(PIPELINES_PATH)
                .header("content-type", "application/json")
                .header("authorization", "Bearer token-123")
                .matches(|req| req.query_params.as_ref().is_none_or(Vec::is_empty))
                .json_body(json!({"target":target}));
            let mut response = pipeline.clone();
            response["variables"] = json!([{"key":"K","value":"quiet-canary"}]);
            then.status(201).json_body(response);
        });
        let mut command = vec!["pipeline", "run"];
        command.extend_from_slice(args);
        let output = run_write(&server, &command, "json");
        assert!(output.status.success(), "{args:?}: {output:?}");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
            pipeline
        );
        post.assert();
    }
}

const PR_RUN: &[&str] = &[
    "pipeline",
    "run",
    "--pr",
    "3",
    "--source",
    "feature/widgets",
    "--commit",
    "1A372fc",
    "--destination",
    "main",
    "--destination-commit",
    "9F848b7",
];

#[test]
fn pipeline_run_sends_pr_branches_hashes_and_selector_without_a_lookup() {
    for pattern in [None, Some(" feature/** ")] {
        let server = MockServer::start();
        let post = server.mock(|when, then| {
            when.method(POST)
                .path(PIPELINES_PATH)
                .matches(|req| req.query_params.as_ref().is_none_or(Vec::is_empty))
                .json_body(json!({"target":{
                    "type":"pipeline_pullrequest_target", "pullrequest":{"id":"3"},
                    "source":"feature/widgets", "destination":"main",
                    "commit":{"hash":"1a372fc"}, "destination_commit":{"hash":"9f848b7"},
                    "selector":{"type":"pull-requests","pattern":pattern.unwrap_or("**")}
                }}));
            then.status(201)
                .json_body(json!({"uuid":"{pipe-3}","state":{"name":"PENDING"}}));
        });
        let unexpected = server.mock(|_, then| {
            then.status(500);
        });
        let mut args = PR_RUN.to_vec();
        if let Some(pattern) = pattern {
            args.extend(["--selector-pattern", pattern]);
        }
        let output = run_write(&server, &args, "text");
        assert!(output.status.success(), "{output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(stdout.contains("Triggered pipeline {pipe-3}"));
        assert!(stdout.contains("State: PENDING"));
        post.assert();
        unexpected.assert_hits(0);
    }
}

#[test]
fn pipeline_run_rejects_invalid_targets_before_any_request() {
    let server = MockServer::start();
    let unexpected = server.mock(|_, then| {
        then.status(500);
    });
    for args in [
        &[][..],
        &["--custom", "build"],
        &["--branch", ""],
        &["--tag", " "],
        &["--branch", "main", "--tag", "v1"],
        &["--commit", "abc1234"],
        &["--tag", "v1", "--commit", "HEAD"],
        &["--commit", "", "--custom", "build"],
        &["--pr", "3"],
        &["--branch", "main", "--source", "topic"],
        &["--tag", "v1", "--destination", "main"],
        &["--branch", "main", "--destination-commit", "abc1234"],
        &["--branch", "main", "--selector-pattern", "**"],
        &["--branch", "main", "--variables", "-"],
    ] {
        let mut command = vec!["pipeline", "run"];
        command.extend_from_slice(args);
        assert!(
            !run_write(&server, &command, "json").status.success(),
            "{args:?}"
        );
    }
    for extra in [
        ["--branch", "main"],
        ["--tag", "v1"],
        ["--custom", "build"],
        ["--selector-pattern", " "],
    ] {
        let mut command = PR_RUN.to_vec();
        command.extend(extra);
        assert!(
            !run_write(&server, &command, "text").status.success(),
            "{extra:?}"
        );
    }
    for flag in [
        "--pr",
        "--source",
        "--commit",
        "--destination",
        "--destination-commit",
    ] {
        let mut command = PR_RUN.to_vec();
        let index = command.iter().position(|s| *s == flag).unwrap();
        let invalid = match flag {
            "--pr" => "0",
            "--commit" | "--destination-commit" => "HEAD",
            _ => "",
        };
        for bad in [" ", invalid] {
            command[index + 1] = bad;
            assert!(
                !run_write(&server, &command, "json").status.success(),
                "{flag}"
            );
        }
        command.drain(index..=index + 1);
        assert!(
            !run_write(&server, &command, "json").status.success(),
            "{flag}"
        );
    }
    unexpected.assert_hits(0);
}

#[test]
fn pipeline_run_rejects_mixed_pr_and_custom_inputs_even_with_valid_variables() {
    let server = MockServer::start();
    let unexpected = server.mock(|_, then| {
        then.status(500);
    });
    let (_temp, config) = report_config(&server);
    for extra in [None, Some("--branch"), Some("--tag"), Some("--custom")] {
        let mut args = PR_RUN.to_vec();
        if let Some(flag) = extra {
            args[2] = flag;
        } else {
            args.extend(["--variables", "-"]);
        }
        let output = AssertCommand::from_std(bb_command())
            .args(args)
            .args(["-R", "acme/widgets"])
            .env("BB_CONFIG_PATH", &config)
            .write_stdin(r#"[{"key":"K","value":"example","secured":true}]"#)
            .timeout(Duration::from_secs(30))
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{extra:?}");
    }
    unexpected.assert_hits(0);
}

fn run_with_variables(
    server: &MockServer,
    mode: &str,
    input: &str,
    stdin: bool,
) -> std::process::Output {
    let (temp, config) = report_config(server);
    let mut cmd = AssertCommand::from_std(bb_command());
    cmd.args([
        "pipeline",
        "run",
        "-R",
        "acme/widgets",
        "--branch",
        "main",
        "--custom",
        "build",
        "--output",
        mode,
        "--variables",
    ])
    .env("BB_CONFIG_PATH", config)
    .timeout(Duration::from_secs(30));
    if stdin {
        cmd.arg("-").write_stdin(input.to_owned());
    } else {
        let file = temp.path().join("run variables.json");
        fs::write(&file, input).unwrap();
        cmd.arg(file);
    }
    cmd.output().unwrap()
}

#[test]
fn pipeline_run_posts_file_and_stdin_variables_once_and_hides_echoes() {
    let uuid = "{12345678-1234-1234-1234-1234567890ab}";
    let variables = json!([
        {"key":"REGION","value":"west-coast"},
        {"key":"region","value":"","secured":false},
        {"key":"DEPLOY","value":"1","secured":true},
        {"key":"UNIT","value":"u"},
        {"key":"_KEY2","value":"  quiet-canary  ","secured":true}
    ]);
    for (mode, stdin) in [("text", false), ("json", true)] {
        let server = MockServer::start();
        let post = server.mock(|when, then| {
            when.method(POST).path(PIPELINES_PATH)
                .header("content-type", "application/json")
                .matches(|req| req.query_params.as_ref().is_none_or(Vec::is_empty))
                .json_body(json!({
                    "target":{"type":"pipeline_ref_target","ref_type":"branch","ref_name":"main",
                              "selector":{"type":"custom","pattern":"build"}},
                    "variables":variables
                }));
            then.status(201).json_body(json!({
                "uuid":uuid, "build_number":11, "state":{"name":"PENDING","detail":"quiet-canary"},
                "variables":variables, "links":{"html":{"href":"https://example.invalid/quiet-canary"}},
                "detail":["west-coast", {"echo":"Input was quiet-canary."}],
                "debug":"%71uiet-canary"
            }));
        });
        let output = run_with_variables(&server, mode, &variables.to_string(), stdin);
        assert!(output.status.success());
        assert!(output.stderr.is_empty());
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(!stdout.contains("quiet-canary"));
        assert!(!stdout.contains("west-coast"));
        if mode == "json" {
            let body: serde_json::Value = serde_json::from_str(&stdout).unwrap();
            assert_eq!(
                body,
                json!({"uuid":uuid, "build_number":11, "state":{"name":"PENDING"}})
            );
        } else {
            assert!(stdout.contains(&format!("Triggered pipeline {uuid}")));
            assert!(stdout.contains("Build: 11"));
        }
        post.assert();
    }
}

#[test]
fn pipeline_run_with_variables_omits_an_unknown_state_name() {
    let uuid = "{12345678-1234-1234-1234-1234567890ab}";
    let server = MockServer::start();
    let post = server.mock(|when, then| {
        when.method(POST).path(PIPELINES_PATH);
        then.status(201)
            .json_body(json!({"uuid":uuid, "state":{"name":"quiet-canary"}}));
    });
    let input = r#"[{"key":"K","value":"quiet-canary","secured":true}]"#;
    let output = run_with_variables(&server, "json", input, true);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
        json!({"uuid":uuid})
    );
    post.assert();
}

#[test]
fn pipeline_run_rejects_malformed_and_duplicate_variables_without_echoing_input() {
    let server = MockServer::start();
    let unexpected = server.mock(|_, then| {
        then.status(500);
    });
    for input in [
        "",
        "invalid",
        "null",
        "{}",
        r#""quiet-canary""#,
        r#"[["K","quiet-canary",true]]"#,
        r#"[{"key":"K","value":"quiet-canary""#,
        r#"[{"key":"K","value":"quiet-canary","secured":"true"}]"#,
        r#"[{"key":"K","value":"quiet-canary","secured":null}]"#,
        r#"[{"key":"K","value":"quiet-canary","secured":true,"secured":false}]"#,
        r#"[{"key":"K","value":"quiet-canary","secure":true}]"#,
        r#"[{"key":"K","value":"quiet-canary"},{"key":"K","value":"other"}]"#,
        r#"[{"key":"K","value":123}]"#,
        r#"[{"value":"quiet-canary"}]"#,
        r#"[{"key":"K"}]"#,
        r#"[{"key":true,"value":"quiet-canary"}]"#,
        r#"[{"key":" ","value":"quiet-canary"}]"#,
        r#"[{"key":"1K","value":"quiet-canary"}]"#,
        r#"[{"key":"bad-key","value":"quiet-canary"}]"#,
    ] {
        let output = run_with_variables(&server, "json", input, true);
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stderr.is_empty());
        let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(body["error"]["code"], "invalid_input");
        let message = body["error"]["message"].as_str().unwrap();
        assert!(message.contains("--variables"));
        assert!(!message.contains("quiet-canary"));
    }
    let oversized = json!([{"key":"K","value":"界".repeat(120_001)}]).to_string();
    let output = run_with_variables(&server, "text", &oversized, false);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("120000"));
    let temp = tempdir().unwrap();
    let missing = temp.path().join("missing.json");
    let output = run_write(
        &server,
        &[
            "pipeline",
            "run",
            "--tag",
            "v1",
            "--custom",
            "build",
            "--variables",
            missing.to_str().unwrap(),
        ],
        "json",
    );
    assert_eq!(output.status.code(), Some(1));
    let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(body["error"]["code"], "io_error");
    unexpected.assert_hits(0);
}

#[test]
fn pipeline_run_rejects_echoed_or_missing_identifiers_in_created_responses() {
    for body in [
        r#"{"uuid":"{quiet-canary}"}"#,
        r#"{"uuid":"{echo-quiet-canary}"}"#,
        r#"{"uuid":" "}"#,
        r#"{"uuid":23}"#,
        "quiet-canary",
    ] {
        let server = MockServer::start();
        let post = server.mock(|when, then| {
            when.method(POST).path(PIPELINES_PATH);
            then.status(201).body(body);
        });
        let output = run_with_variables(
            &server,
            "json",
            r#"[{"key":"K","value":"quiet-canary","secured":true}]"#,
            true,
        );
        assert_write_error(&output, "json", 201);
        assert!(!String::from_utf8_lossy(&output.stdout).contains("quiet-canary"));
        post.assert();
    }
}

#[test]
fn pipeline_run_rejects_unconfirmed_writes_and_never_replays_or_echoes_variables() {
    for status in [200, 201, 307, 308, 400, 429, 503] {
        let server = MockServer::start();
        let mut body = json!({"error":{"message":"Invalid value quiet-canary."}});
        if status == 200 {
            // Only the status may cause the rejection.
            body["uuid"] = json!("{12345678-1234-1234-1234-1234567890ab}");
        }
        let post = server.mock(|when, then| {
            when.method(POST).path(PIPELINES_PATH);
            then.status(status)
                .header("location", "/retry")
                .header("retry-after", "17")
                .json_body(body.clone());
        });
        let retry = server.mock(|when, then| {
            when.path("/retry");
            then.status(201).json_body(json!({"uuid":"{other}"}));
        });
        for mode in ["text", "json"] {
            let output = run_with_variables(
                &server,
                mode,
                r#"[{"key":"TOKEN","value":"quiet-canary","secured":true}]"#,
                true,
            );
            assert_write_error(&output, mode, status);
            let message = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
            assert!(!message.contains("quiet-canary"));
            if status == 429 {
                assert!(message.contains("17 seconds"));
                assert!(message.contains("Check write status"));
            }
        }
        post.assert_hits(2);
        retry.assert_hits(0);
    }
}

#[test]
fn pipeline_run_help_and_completions_include_targets_and_inputs() {
    for args in [
        &["pipeline", "run", "--help"][..],
        &["skill"],
        &["completion", "bash"],
        &["completion", "zsh"],
        &["completion", "fish"],
        &["completion", "powershell"],
    ] {
        let output = bb_command().args(args).output().unwrap();
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout)
            .unwrap()
            .replace("-l ", "--");
        for flag in [
            "--branch",
            "--tag",
            "--commit",
            "--custom",
            "--pr",
            "--source",
            "--destination",
            "--destination-commit",
            "--selector-pattern",
            "--variables",
            "--yaml",
        ] {
            assert!(text.contains(flag), "{args:?} missing {flag}");
        }
    }
}

#[test]
fn pipeline_stop_uuid_text_posts_stop_pipeline() {
    let server = MockServer::start();
    let stop = server.mock(|when, then| {
        when.method(POST)
            .path("/2.0/repositories/acme/widgets/pipelines/%7Bpipe-123%7D/stopPipeline");
        then.status(204);
    });
    let (_temp, config_path) = report_config(&server);

    let output = bb_command()
        .args(["pipeline", "stop", "{pipe-123}", "-R", "acme/widgets"])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert_eq!(stdout, "Requested stop for pipeline {pipe-123}\n");
    stop.assert();
}

#[test]
fn pipeline_cancel_alias_build_json_resolves_uuid_and_stops() {
    let server = MockServer::start();
    let lookup = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/pipelines/14588");
        then.json_body(json!({
            "build_number": 14588,
            "uuid": "{pipe-123}"
        }));
    });
    let stop = server.mock(|when, then| {
        when.method(POST)
            .path("/2.0/repositories/acme/widgets/pipelines/%7Bpipe-123%7D/stopPipeline");
        then.status(204);
    });
    let (_temp, config_path) = report_config(&server);

    let output = bb_command()
        .args([
            "pipeline",
            "cancel",
            "14588",
            "-R",
            "acme/widgets",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success(), "{output:?}");
    let body: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(
        body,
        json!({"uuid": "{pipe-123}", "action": "stop_requested", "ok": true})
    );
    lookup.assert();
    stop.assert();
}

#[test]
fn pipeline_stop_rejects_path_traversal_uuid_before_any_request() {
    let server = MockServer::start();
    let any = server.mock(|when, then| {
        when.any_request();
        then.status(204);
    });
    let (_temp, config_path) = report_config(&server);

    let output = bb_command()
        .args([
            "pipeline",
            "stop",
            "--uuid",
            r"{..\..\widgets}",
            "-R",
            "acme/widgets",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(!output.status.success());
    let body: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json error");
    assert_eq!(body["error"]["code"], "invalid_input");
    any.assert_hits(0);
}

#[test]
fn pipeline_stop_rejects_redirects() {
    let server = MockServer::start();
    let login = server.mock(|when, then| {
        when.method(GET).path("/login");
        then.status(204);
    });
    let stop = server.mock(|when, then| {
        when.method(POST)
            .path("/2.0/repositories/acme/widgets/pipelines/%7Bpipe-123%7D/stopPipeline");
        then.status(302)
            .header("location", format!("{}/login", server.base_url()));
    });
    let (_temp, config_path) = report_config(&server);

    let output = bb_command()
        .args([
            "pipeline",
            "stop",
            "{pipe-123}",
            "-R",
            "acme/widgets",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(!output.status.success(), "a redirect must fail");
    let body: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json error");
    assert_eq!(body["error"]["code"], "api_error");
    stop.assert();
    login.assert_hits(0);
}

const STATUS_BUILD_PATH: &str =
    "/2.0/repositories/acme/widgets/commit/110daa97/statuses/build/ci-build";

#[test]
fn commit_status_list_renders_table_and_passes_query_params() {
    let server = MockServer::start();
    let list = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/commit/110daa97/statuses")
            .query_param("q", "state=\"SUCCESSFUL\"")
            .query_param("sort", "-updated_on");
        then.json_body(json!({"values": [{
            "key": "ci-build",
            "state": "SUCCESSFUL",
            "name": "CI Build #42",
            "updated_on": "2026-11-24T00:00:00Z"
        }]}));
    });
    let (_temp, config_path) = report_config(&server);

    let output = bb_command()
        .args([
            "commit",
            "status",
            "list",
            "-R",
            "acme/widgets",
            "--commit",
            "110daa97",
            "--q",
            "state=\"SUCCESSFUL\"",
            "--sort=-updated_on",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(stdout.contains("KEY"), "{stdout}");
    assert!(stdout.contains("ci-build"), "{stdout}");
    assert!(stdout.contains("SUCCESSFUL"), "{stdout}");
    assert!(stdout.contains("CI Build #42"), "{stdout}");
    list.assert();
}

#[test]
fn commit_status_list_json_fields_projects_status_objects() {
    let server = MockServer::start();
    let list = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/widgets/commit/110daa97/statuses");
        then.json_body(json!({"values": [{
            "key": "ci-build",
            "state": "FAILED",
            "name": "CI Build #42",
            "url": "https://ci.example.com/builds/42"
        }]}));
    });
    let (_temp, config_path) = report_config(&server);

    let output = bb_command()
        .args([
            "commit",
            "status",
            "list",
            "-R",
            "acme/widgets",
            "--commit",
            "110daa97",
            "--output",
            "json",
            "--json-fields",
            "key,state",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success(), "{output:?}");
    let body: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(body, json!([{"key": "ci-build", "state": "FAILED"}]));
    list.assert();
}

#[test]
fn commit_status_get_and_view_alias_return_status() {
    let server = MockServer::start();
    let get = server.mock(|when, then| {
        when.method(GET).path(STATUS_BUILD_PATH);
        then.json_body(json!({
            "key": "ci-build",
            "state": "SUCCESSFUL",
            "name": "CI Build #42",
            "url": "https://ci.example.com/builds/42",
            "description": "All tests passed",
            "refname": "main"
        }));
    });
    let (_temp, config_path) = report_config(&server);

    let output = bb_command()
        .args([
            "commit",
            "status",
            "get",
            "-R",
            "acme/widgets",
            "--commit",
            "110daa97",
            "--key",
            "ci-build",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(
        stdout.contains("Status ci-build (SUCCESSFUL): CI Build #42"),
        "{stdout}"
    );
    assert!(
        stdout.contains("URL: https://ci.example.com/builds/42"),
        "{stdout}"
    );
    assert!(stdout.contains("Description: All tests passed"), "{stdout}");
    assert!(stdout.contains("Ref: main"), "{stdout}");

    let output = bb_command()
        .args([
            "commit",
            "status",
            "view",
            "-R",
            "acme/widgets",
            "--commit",
            "110daa97",
            "--key",
            "ci-build",
            "--output",
            "json",
            "--json-fields",
            "key,state",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success(), "{output:?}");
    let body: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(body, json!({"key": "ci-build", "state": "SUCCESSFUL"}));
    get.assert_hits(2);
}

#[test]
fn commit_status_create_with_flags_posts_build_status() {
    let server = MockServer::start();
    let create = server.mock(|when, then| {
        when.method(POST)
            .path("/2.0/repositories/acme/widgets/commit/110daa97/statuses/build")
            .json_body(json!({
                "key": "ci-build",
                "state": "SUCCESSFUL",
                "url": "https://ci.example.com/builds/42",
                "name": "CI Build #42",
                "description": "All tests passed",
                "refname": "main"
            }));
        then.status(201).json_body(json!({
            "key": "ci-build",
            "state": "SUCCESSFUL",
            "url": "https://ci.example.com/builds/42",
            "name": "CI Build #42",
            "description": "All tests passed",
            "refname": "main"
        }));
    });
    let (_temp, config_path) = report_config(&server);

    let output = bb_command()
        .args([
            "commit",
            "status",
            "create",
            "-R",
            "acme/widgets",
            "--commit",
            "110daa97",
            "--key",
            "ci-build",
            "--state",
            "successful",
            "--url",
            "https://ci.example.com/builds/42",
            "--name",
            "CI Build #42",
            "--description",
            "All tests passed",
            "--refname",
            "main",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert!(
        stdout.starts_with("Created status ci-build (SUCCESSFUL): CI Build #42\n"),
        "{stdout}"
    );
    create.assert();
}

#[test]
fn commit_status_create_with_stdin_input_posts_raw_json() {
    let server = MockServer::start();
    let create = server.mock(|when, then| {
        when.method(POST)
            .path("/2.0/repositories/acme/widgets/commit/110daa97/statuses/build")
            .json_body(json!({
                "key": "ci/custom",
                "state": "INPROGRESS",
                "url": "https://ci.example.com/builds/43"
            }));
        then.status(201).json_body(json!({
            "key": "ci/custom",
            "state": "INPROGRESS",
            "url": "https://ci.example.com/builds/43"
        }));
    });
    let (_temp, config_path) = report_config(&server);

    let output = AssertCommand::from_std(bb_command())
        .args([
            "commit",
            "status",
            "create",
            "-R",
            "acme/widgets",
            "--commit",
            "110daa97",
            "--input",
            "-",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .write_stdin(
            r#"{"key":"ci/custom","state":"INPROGRESS","url":"https://ci.example.com/builds/43"}"#,
        )
        .timeout(Duration::from_secs(30))
        .output()
        .expect("command should run");

    assert!(output.status.success(), "{output:?}");
    let body: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(body["key"], "ci/custom");
    assert_eq!(body["state"], "INPROGRESS");
    create.assert();
}

#[test]
fn commit_status_update_and_edit_alias_put_build_status() {
    let server = MockServer::start();
    let put_flags = server.mock(|when, then| {
        when.method(PUT).path(STATUS_BUILD_PATH).json_body(json!({
            "state": "FAILED"
        }));
        then.json_body(json!({
            "key": "ci-build",
            "state": "FAILED"
        }));
    });
    let (_temp, config_path) = report_config(&server);

    let output = bb_command()
        .args([
            "commit",
            "status",
            "edit",
            "-R",
            "acme/widgets",
            "--commit",
            "110daa97",
            "--key",
            "ci-build",
            "--state",
            "failed",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");

    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).expect("stdout should be utf-8");
    assert_eq!(stdout, "Updated status ci-build (FAILED)\n");
    put_flags.assert();
}

#[test]
fn commit_status_create_rejects_non_object_input_json_before_any_request() {
    let server = MockServer::start();
    let any = server.mock(|when, then| {
        when.any_request();
        then.status(500);
    });
    let (_temp, config_path) = report_config(&server);

    for raw in ["[]", "null"] {
        let output = AssertCommand::from_std(bb_command())
            .args([
                "commit",
                "status",
                "create",
                "-R",
                "acme/widgets",
                "--commit",
                "110daa97",
                "--input",
                "-",
                "--output",
                "json",
            ])
            .env("BB_CONFIG_PATH", &config_path)
            .write_stdin(raw)
            .timeout(Duration::from_secs(30))
            .output()
            .expect("command should run");

        assert!(!output.status.success(), "{raw} should be rejected");
        let body: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json error");
        assert_eq!(body["error"]["code"], "invalid_input", "{raw}");
    }
    any.assert_hits(0);
}

#[test]
fn commit_status_update_with_stdin_input_puts_raw_json() {
    let server = MockServer::start();
    let put = server.mock(|when, then| {
        when.method(PUT).path(STATUS_BUILD_PATH).json_body(json!({
            "state": "STOPPED",
            "url": "https://ci.example.com/builds/42"
        }));
        then.json_body(json!({
            "key": "ci-build",
            "state": "STOPPED",
            "url": "https://ci.example.com/builds/42"
        }));
    });
    let (_temp, config_path) = report_config(&server);

    let output = AssertCommand::from_std(bb_command())
        .args([
            "commit",
            "status",
            "update",
            "-R",
            "acme/widgets",
            "--commit",
            "110daa97",
            "--key",
            "ci-build",
            "--input",
            "-",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .write_stdin(r#"{"state":"STOPPED","url":"https://ci.example.com/builds/42"}"#)
        .timeout(Duration::from_secs(30))
        .output()
        .expect("command should run");

    assert!(output.status.success(), "{output:?}");
    let body: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(body["state"], "STOPPED");
    put.assert();
}

#[test]
fn commit_status_rejects_invalid_state_and_path_traversal_key_before_any_request() {
    let server = MockServer::start();
    let any = server.mock(|when, then| {
        when.any_request();
        then.status(500);
    });
    let (_temp, config_path) = report_config(&server);

    // Invalid state on create
    let output = bb_command()
        .args([
            "commit",
            "status",
            "create",
            "-R",
            "acme/widgets",
            "--commit",
            "110daa97",
            "--key",
            "ci-build",
            "--state",
            "PENDING",
            "--url",
            "https://ci.example.com/builds/42",
            "--output",
            "json",
        ])
        .env("BB_CONFIG_PATH", &config_path)
        .output()
        .expect("command should run");
    assert!(!output.status.success());
    let body: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json error");
    assert_eq!(body["error"]["code"], "invalid_input");

    // Path traversal key on update
    for key in [r"..\..\..\..\widgets", "..", ".", "a/b"] {
        let output = bb_command()
            .args([
                "commit",
                "status",
                "update",
                "-R",
                "acme/widgets",
                "--commit",
                "110daa97",
                "--key",
                key,
                "--state",
                "SUCCESSFUL",
                "--url",
                "https://ci.example.com/builds/42",
                "--output",
                "json",
            ])
            .env("BB_CONFIG_PATH", &config_path)
            .output()
            .expect("command should run");
        assert!(!output.status.success(), "{key} should be rejected");
        let body: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json error");
        assert_eq!(body["error"]["code"], "invalid_input", "{key}");
    }

    // Path traversal workspace or repo on status write
    for (workspace, repo) in [
        ("acme", "foo/../victim"),
        ("acme", r"foo\..\victim"),
        ("acme/../other", "widgets"),
    ] {
        let output = bb_command()
            .args([
                "commit",
                "status",
                "create",
                "--workspace",
                workspace,
                "--repo",
                repo,
                "--commit",
                "110daa97",
                "--key",
                "ci-build",
                "--state",
                "SUCCESSFUL",
                "--url",
                "https://ci.example.com/builds/42",
                "--output",
                "json",
            ])
            .env("BB_CONFIG_PATH", &config_path)
            .output()
            .expect("command should run");
        assert!(
            !output.status.success(),
            "{workspace}/{repo} should be rejected"
        );
        let body: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json error");
        assert_eq!(body["error"]["code"], "invalid_input", "{workspace}/{repo}");
    }

    any.assert_hits(0);
}
