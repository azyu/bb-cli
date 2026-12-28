use super::*;
use serde_json::Value;

const REPO: &str = "/2.0/repositories/acme/widgets";

fn run(server: &MockServer, args: &[&str]) -> std::process::Output {
    let (temp, config) = report_config(server);
    AssertCommand::from_std(bb_command())
        .current_dir(temp.path())
        .env("BB_CONFIG_PATH", config)
        .args(["commit"])
        .args(args)
        .args(["-R", "acme/widgets"])
        .timeout(Duration::from_secs(30))
        .output()
        .unwrap()
}

fn success(server: &MockServer, args: &[&str]) -> Vec<u8> {
    let output = run(server, args);
    assert!(output.status.success(), "{args:?}: {output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    output.stdout
}

fn as_json(server: &MockServer, args: &[&str]) -> Value {
    let mut args = args.to_vec();
    args.extend(["--output", "json"]);
    serde_json::from_slice(&success(server, &args)).unwrap()
}

fn no_query_or_body(req: &HttpMockRequest) -> bool {
    query_is(req, &[]) && req.body.as_deref().unwrap_or_default().is_empty()
}

#[test]
fn history_defaults_to_one_page_across_all_refs() {
    let server = MockServer::start();
    let item = json!({
        "type":"commit", "hash":"0123456789abcdef", "date":"2026-03-05T12:00:00Z",
        "author":{"raw":"A. User <a@example.org>"}, "message":"Add widgets\n\nLonger body.",
        "parents":[], "extra":42
    });
    let first = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{REPO}/commits"))
            .header("authorization", "Bearer token-123")
            .matches(no_query_or_body);
        then.json_body(json!({"values":[item], "next":"/not-requested"}));
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    let table = String::from_utf8(success(&server, &["list"])).unwrap();
    for field in [
        "HASH",
        "AUTHOR",
        "DATE",
        "MESSAGE",
        "0123456789ab",
        "A. User",
        "Add widgets",
    ] {
        assert!(table.contains(field), "{table}");
    }
    assert!(!table.contains("Longer body") && !table.contains("0123456789abcdef"));
    assert_eq!(as_json(&server, &["list"]), json!([item]));
    first.assert_hits(2);
    extra.assert_hits(0);
}

#[test]
fn revision_is_one_encoded_segment_and_history_follows_opaque_next_even_after_an_empty_page() {
    let server = MockServer::start();
    let first = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{REPO}/commits/feature%2Fone%23%ED%95%9C%252F"))
            .matches(|req| query_is(req, &[("fields", "values.hash,next"), ("pagelen", "100")]));
        then.json_body(json!({"values":[], "next":server.url("/cursor?token=a%2Fb%2B9")}));
    });
    let next = server.mock(|when, then| {
        when.method(GET)
            .path("/cursor")
            .header("authorization", "Bearer token-123")
            .matches(|req| query_is(req, &[("token", "a/b+9"), ("fields", "values.hash,next")]));
        then.json_body(json!({"values":[{"hash":"a123","extra":1},{"hash":"b234"}]}));
    });
    assert_eq!(
        as_json(
            &server,
            &[
                "list",
                "--revision",
                "feature/one#한%2F",
                "--all",
                "--fields",
                "values.hash,next",
                "--json-fields",
                "hash",
            ]
        ),
        json!([{"hash":"a123"},{"hash":"b234"}])
    );
    first.assert();
    next.assert();
}

#[test]
fn limit_stops_history_at_the_requested_commit() {
    let server = MockServer::start();
    let first = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{REPO}/commits/abc123"))
            .matches(|req| query_is(req, &[("pagelen", "10")]));
        then.json_body(json!({"values":[{"hash":"abc123"}], "next":"?cursor=opaque"}));
    });
    let next = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{REPO}/commits/abc123"))
            .matches(|req| query_is(req, &[("cursor", "opaque")]));
        then.json_body(json!({"values":[{"hash":"def456"},{"hash":"789abc"}], "next":"/stop"}));
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    assert_eq!(
        as_json(&server, &["list", "--revision", "abc123", "-L", "2"]),
        json!([{"hash":"abc123"},{"hash":"def456"}])
    );
    first.assert();
    next.assert();
    extra.assert_hits(0);
}

#[test]
fn get_uses_the_singular_commit_path_and_retains_the_message_and_parents() {
    let server = MockServer::start();
    let item = json!({
        "hash":"abc123456789", "author":{"user":{"display_name":"Ada"}},
        "date":"2026-03-05T12:00:00Z", "message":"Merge topic\n\nKeep both.\n\n",
        "parents":[{"hash":"123456"},{"hash":"987654"}],
        "links":{"html":{"href":"https://example.org/commit"}},"extra":42
    });
    let get = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{REPO}/commit/ABC123"))
            .matches(no_query_or_body);
        then.json_body(item.clone());
    });
    let text = String::from_utf8(success(&server, &["get", "ABC123"])).unwrap();
    for field in [
        "abc123456789",
        "Ada",
        "2026-03-05T12:00:00Z",
        "123456",
        "987654",
        "https://example.org/commit",
    ] {
        assert!(text.contains(field), "{text}");
    }
    assert!(text.ends_with("Merge topic\n\nKeep both.\n\n"), "{text:?}");
    assert_eq!(as_json(&server, &["view", "ABC123"]), item);
    get.assert_hits(2);
    let partial = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{REPO}/commit/abc123"))
            .query_param("fields", "message,parents");
        then.json_body(json!({"message":"subject", "parents":[]}));
    });
    assert_eq!(
        as_json(
            &server,
            &[
                "get",
                "abc123",
                "--fields",
                "message,parents",
                "--json-fields",
                "message"
            ]
        ),
        json!({"message":"subject"})
    );
    partial.assert();
}

#[test]
fn diff_and_patch_preserve_bytes_and_cloud_source_first_order() {
    let server = MockServer::start();
    for command in ["diff", "patch"] {
        let bytes = b"From abc123\r\n--- a/file\r\n+++ b/file\r\n+\x00\xff\xfe";
        let pair = server.mock(|when, then| {
            when.method(GET)
                .path(format!(
                    "{REPO}/{command}/feature%2Fa%23b%252F..release%2F1.2"
                ))
                .header("authorization", "Bearer token-123")
                .matches(no_query_or_body);
            then.header("content-type", "text/plain; charset=utf-8")
                .body(bytes);
        });
        assert_eq!(
            success(&server, &[command, "feature/a#b%2F..release/1.2"]),
            bytes
        );
        pair.assert();
        let single = server.mock(|when, then| {
            when.method(GET)
                .path(format!("{REPO}/{command}/abc123"))
                .matches(no_query_or_body);
            then.header("content-type", "application/json")
                .body(b"{  \"raw\": true  }");
        });
        assert_eq!(
            success(&server, &[command, "abc123"]),
            b"{  \"raw\": true  }"
        );
        single.assert();
        let empty = server.mock(|when, then| {
            when.method(GET)
                .path(format!("{REPO}/{command}/a1..a1"))
                .matches(no_query_or_body);
            then.status(200);
        });
        assert!(success(&server, &[command, "a1..a1"]).is_empty());
        empty.assert();
    }
}

#[test]
fn diff_and_diffstat_send_only_explicit_topic_and_preserve_both_file_sides() {
    let server = MockServer::start();
    let diff = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{REPO}/diff/a1..b2"))
            .matches(|req| query_is(req, &[("topic", "false")]));
        then.body("changes");
    });
    assert_eq!(
        success(&server, &["diff", "a1..b2", "--topic", "false"]),
        b"changes"
    );
    diff.assert();
    let added = json!({"type":"diffstat", "status":"added", "old":null,"new":{"path":"new.rs"},"lines_added":12,"lines_removed":0});
    let removed = json!({"status":"removed", "old":{"path":"old.rs"},"new":null,"lines_added":0,"lines_removed":7});
    let first = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{REPO}/diffstat/feature%2Fui..main"))
            .matches(|req| query_is(req, &[("topic", "true"), ("pagelen", "100")]));
        then.json_body(json!({"values":[added], "next":"/more?cursor=2"}));
    });
    let next = server.mock(|when, then| {
        when.method(GET)
            .path("/more")
            .matches(|req| query_is(req, &[("cursor", "2")]));
        then.json_body(json!({"values":[removed]}));
    });
    let args = ["diffstat", "feature/ui..main", "--topic", "true", "--all"];
    let table = String::from_utf8(success(&server, &args)).unwrap();
    for field in [
        "STATUS", "PATH", "ADDED", "REMOVED", "new.rs", "old.rs", "12", "7",
    ] {
        assert!(table.contains(field), "{table}");
    }
    assert_eq!(as_json(&server, &args), json!([added, removed]));
    first.assert_hits(2);
    next.assert_hits(2);
    let empty = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{REPO}/diffstat/abc123"))
            .matches(no_query_or_body);
        then.json_body(json!({"values":[]}));
    });
    assert_eq!(as_json(&server, &["diffstat", "abc123"]), json!([]));
    empty.assert();
}

#[test]
fn diffstat_table_shows_a_dash_for_missing_line_counts() {
    for (args, path) in [
        (
            &["commit", "diffstat", "a1..b2"][..],
            format!("{REPO}/diffstat/a1..b2"),
        ),
        (
            &["pr", "diffstat", "42"],
            format!("{REPO}/pullrequests/42/diffstat"),
        ),
    ] {
        let server = MockServer::start();
        let changes = server.mock(|when, then| {
            when.method(GET).path(&path);
            then.json_body(json!({"values":[
                {"status":"modified","new":{"path":"partial.rs"}},
                {"status":"renamed","new":{"path":"full.rs"},"lines_added":0,"lines_removed":7}
            ]}));
        });
        let output = run_write(&server, args, "table");
        assert!(output.status.success(), "{output:?}");
        let table = String::from_utf8(output.stdout).unwrap();
        let rows: Vec<Vec<_>> = table
            .lines()
            .map(|line| line.split_whitespace().collect())
            .collect();
        assert!(
            rows.contains(&vec!["modified", "partial.rs", "-", "-"]),
            "{table}"
        );
        assert!(
            rows.contains(&vec!["renamed", "full.rs", "0", "7"]),
            "{table}"
        );
        changes.assert();
    }
}

#[test]
fn diffstat_uses_the_selected_profile_and_repository_with_partial_results() {
    let server = MockServer::start();
    let temp = tempdir().unwrap();
    let config = temp.path().join("config.json");
    fs::write(
        &config,
        json!({"profiles":{"work":{
            "base_url":server.url("/2.0"), "token":"mock-profile", "username":""
        }}})
        .to_string(),
    )
    .unwrap();
    let changes = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/team/project/diffstat/1a..2b")
            .header("authorization", "Bearer mock-profile")
            .matches(|req| query_is(req, &[("fields", "values.old,next"), ("pagelen", "10")]));
        then.json_body(
            json!({"values":[{"old":null,"extra":true},{"old":{"path":"a"}}],"next":"/stop"}),
        );
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    for args in [
        &["commit", "diffstat", "1a..2b"][..],
        &["-R", "team/project", "commit", "diffstat", "1a..2b"],
        &[
            "commit",
            "diffstat",
            "1a..2b",
            "--workspace",
            "team",
            "--repo",
            "project",
        ],
    ] {
        let output = bb_command()
            .current_dir(temp.path())
            .env("BB_CONFIG_PATH", &config)
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "remote.origin.url")
            .env("GIT_CONFIG_VALUE_0", "git@bitbucket.org:team/project.git")
            .args(["--profile", "work"])
            .args(args)
            .args([
                "--limit",
                "1",
                "--fields",
                "values.old,next",
                "--output",
                "json",
                "--json-fields",
                "old",
            ])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            json!([{"old":null}])
        );
    }
    changes.assert_hits(3);
    extra.assert_hits(0);
}

#[test]
fn invalid_json_fields_fail_before_loading_credentials() {
    let temp = tempdir().unwrap();
    for args in [&["list"][..], &["get", "abc"], &["diffstat", "a..b"]] {
        let output = bb_command()
            .env("BB_CONFIG_PATH", temp.path().join("absent.json"))
            .args(["-R", "acme/widgets", "commit"])
            .args(args)
            .args(["--output", "json", "--json-fields", "unknown"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap()["error"]["code"],
            "invalid_input",
            "{args:?}: {output:?}"
        );
    }
}

#[test]
fn invalid_selectors_and_incompatible_flags_never_send_a_request() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    for rev in [
        "", " ", " main", "main ", "/x", "x/", "x//y", "a/../b", "a/./b", r"a\b", ".", "..", "a?b",
        "a..b", "a\nb", "x.lock", "a~1", "a^{tree}",
    ] {
        let output = run(&server, &["list", "--revision", rev, "--output", "json"]);
        assert_eq!(output.status.code(), Some(1), "{rev:?}: {output:?}");
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap()["error"]["code"],
            "invalid_input"
        );
    }
    for spec in [
        "",
        ".",
        "..",
        "../other",
        "a..",
        "..b",
        "a...b",
        "a..b..c",
        "a..b/../c",
        r"a\b..main",
        "a..release/",
        "a?..b",
        "a..b\n",
        "a.. b",
    ] {
        let output = run(&server, &["diff", spec]);
        assert_eq!(output.status.code(), Some(1), "{spec:?}: {output:?}");
        assert!(output.stdout.is_empty() && !output.stderr.is_empty());
    }
    for args in [
        &["patch", "main.."][..],
        &["diffstat", "a...b"],
        &["get", "main"],
        &["get", "abc/../a"],
        &["get", ""],
        &["get", "12345678901234567890123456789012345678901"],
        &["list", "--all", "--fields", "values.hash"],
        &[
            "diffstat",
            "abc123",
            "--limit",
            "1",
            "--fields",
            "values,next,-size",
        ],
        &["get", "abc123", "--json-fields", "hash"],
        &[
            "diffstat",
            "abc123",
            "--output",
            "json",
            "--json-fields",
            "hash",
        ],
    ] {
        let output = run(&server, args);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
    }
    for args in [
        &["list", "-L", "0"][..],
        &["list", "--limit", "1", "--all"],
        &["list", "--repo", "another"],
        &["get"],
        &["diff"],
        &["patch"],
        &["diffstat"],
        &["diff", "a", "--topic", "maybe"],
        &["patch", "a", "--topic", "true"],
        &["diff", "a", "--output", "json"],
        &["patch", "a", "--output", "json"],
    ] {
        let output = run(&server, args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty() && !output.stderr.is_empty());
    }
    any.assert_hits(0);
}

#[test]
fn failed_comparisons_keep_raw_stdout_empty_and_structured_errors_in_json() {
    let server = MockServer::start();
    for command in ["diff", "patch", "diffstat"] {
        let timeout = server.mock(|when, then| {
            when.method(GET).path(format!("{REPO}/{command}/a..b"));
            then.status(555)
                .json_body(json!({"error":{"message":"Timed out"}}));
        });
        let (args, mode) = if command == "diffstat" {
            (vec![command, "a..b", "--output", "json"], "json")
        } else {
            (vec![command, "a..b"], "text")
        };
        assert_write_error(&run(&server, &args), mode, 555);
        timeout.assert();
    }
    let missing = server.mock(|when, then| {
        when.method(GET).path(format!("{REPO}/commit/abc123"));
        then.status(404)
            .json_body(json!({"error":{"message":"No such commit"}}));
    });
    assert_write_error(
        &run(&server, &["view", "abc123", "--output", "json"]),
        "json",
        404,
    );
    missing.assert();
}

#[test]
fn unexpected_success_codes_and_foreign_redirects_do_not_return_content() {
    let server = MockServer::start();
    let other = MockServer::start();
    let foreign = other.mock(|_, then| {
        then.body("outside");
    });
    let redirect = server.mock(|when, then| {
        when.method(GET).path(format!("{REPO}/patch/abc"));
        then.status(302).header("location", other.base_url());
    });
    let output = run(&server, &["patch", "abc"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    redirect.assert();
    foreign.assert_hits(0);
    for (path, args) in [
        ("diff/abc", &["diff", "abc"][..]),
        ("commit/abc", &["get", "abc"]),
        ("commits", &["list"]),
        ("diffstat/abc", &["diffstat", "abc"]),
    ] {
        let unexpected = server.mock(|when, then| {
            when.method(GET).path(format!("{REPO}/{path}"));
            then.status(202)
                .json_body(json!({"hash":"abc", "values":[]}));
        });
        assert_write_error(&run(&server, args), "text", 202);
        unexpected.assert();
    }
}

#[test]
fn malformed_commit_responses_and_later_pages_fail_without_partial_results() {
    for (path, args, body) in [
        (
            "commit/abc123",
            &["get", "abc123"][..],
            json!({"hash":"def456"}),
        ),
        (
            "commit/abc123",
            &["get", "abc123"],
            json!({"error":{"message":"not a commit"}}),
        ),
        ("commits", &["list"], json!({"values":[null]})),
        (
            "diffstat/a..b",
            &["diffstat", "a..b"],
            json!({"values":[{"type":"commit"}]}),
        ),
    ] {
        let server = MockServer::start();
        let bad = server.mock(|when, then| {
            when.method(GET).path(format!("{REPO}/{path}"));
            then.json_body(body);
        });
        let output = run(&server, args);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty());
        bad.assert();
    }
    let server = MockServer::start();
    let first = server.mock(|when, then| {
        when.method(GET).path(format!("{REPO}/commits"));
        then.json_body(json!({"values":[{"hash":"decade"}], "next":"/broken"}));
    });
    let broken = server.mock(|when, then| {
        when.method(GET).path("/broken");
        then.status(403)
            .json_body(json!({"error":{"message":"token-123"}}));
    });
    let output = run(&server, &["list", "--all", "--output", "json"]);
    assert_write_error(&output, "json", 403);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(!text.contains("decade") && !text.contains("token-123"));
    first.assert();
    broken.assert();
}

#[test]
fn commit_help_and_completions_include_history_and_comparisons() {
    for args in [&["commit"][..], &["commit", "--help"]] {
        let output = bb_command().args(args).output().unwrap();
        assert!(output.status.success());
        let help = String::from_utf8(output.stdout).unwrap();
        for command in [
            "list", "get", "diff", "diffstat", "patch", "report", "status",
        ] {
            assert!(
                help.lines()
                    .any(|line| line.split_whitespace().next() == Some(command)),
                "{help}"
            );
        }
    }
    for command in ["diff", "diffstat", "patch"] {
        let output = bb_command()
            .args(["commit", command, "--help"])
            .output()
            .unwrap();
        assert!(output.status.success());
        let help = String::from_utf8(output.stdout).unwrap();
        assert!(help.contains("SOURCE..DESTINATION"), "{help}");
        assert_eq!(help.contains("--topic"), command != "patch", "{help}");
    }
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let output = bb_command().args(["completion", shell]).output().unwrap();
        assert!(output.status.success());
        let script = String::from_utf8(output.stdout).unwrap();
        for word in ["patch", "revision", "topic", "diffstat"] {
            assert!(script.contains(word), "{shell} lacks {word}");
        }
    }
}
