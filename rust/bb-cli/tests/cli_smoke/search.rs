use super::*;
use serde_json::Value;

const SEARCH: &str = "/2.0/workspaces/acme/codesearch";

fn run(server: &MockServer, args: &[&str]) -> std::process::Output {
    let (temp, config) = report_config(server);
    AssertCommand::from_std(bb_command())
        .current_dir(temp.path())
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "remote.origin.url")
        .env(
            "GIT_CONFIG_VALUE_0",
            "https://bitbucket.org/acme/widgets.git",
        )
        .env("BB_CONFIG_PATH", config)
        .args(["search", "code"])
        .args(args)
        .timeout(Duration::from_secs(30))
        .output()
        .unwrap()
}

fn success(server: &MockServer, args: &[&str]) -> String {
    let output = run(server, args);
    assert!(output.status.success(), "{args:?}: {output:?}");
    assert!(output.stderr.is_empty());
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn infers_workspace_and_shows_locations_from_the_first_page_only() {
    let server = MockServer::start();
    let file = json!({
        "path":"src/lib.rs", "language":null, "branch_or_tag_name":"main",
        "url":"https://bitbucket.org/acme/other/src/abc/src/lib.rs",
        "matched_chunks":[
            {"matched_line_numbers":[4,6], "line_range":{"start":3,"end":7}},
            {"matched_line_numbers":[], "matched_ranges":[], "line_range":{"start":9,"end":12}}
        ]
    });
    let first = server.mock(|when, then| {
        when.method(POST)
            .path(SEARCH)
            .header("content-type", "application/json")
            .header("authorization", "Bearer token-123")
            .matches(|req| query_is(req, &[]))
            .json_body(json!({"query":{"search_term":"logr"}}));
        then.json_body(json!({"matched_files":[file], "pagination":{"has_more":true}}));
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    let table = success(&server, &["logr"]);
    for field in [
        "src/lib.rs",
        "main",
        "4,6",
        "9-12",
        "bitbucket.org/acme/other",
    ] {
        assert!(table.contains(field), "{table}");
    }
    let json = success(&server, &["logr", "--output", "json"]);
    assert_eq!(serde_json::from_str::<Value>(&json).unwrap(), json!([file]));
    first.assert_hits(2);
    extra.assert_hits(0);
}

#[test]
fn table_replaces_control_characters_in_paths_and_falls_back_to_the_commit_hash() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(POST).path(SEARCH);
        then.json_body(json!({
            "matched_files":[{"path":"src/\u{1b}[31m\na.rs", "version":"abc123"}],
            "pagination":{"has_more":false}
        }));
    });
    let table = success(&server, &["logr"]);
    let row = table.lines().last().unwrap();
    assert!(row.contains("src/ [31m a.rs"), "{table:?}");
    assert!(row.contains("abc123"), "{table:?}");
}

#[test]
fn searches_for_a_literal_flag_after_the_option_terminator() {
    let server = MockServer::start();
    let page = server.mock(|when, then| {
        when.method(POST)
            .path(SEARCH)
            .json_body(json!({"query":{"search_term":"--token"}}));
        then.json_body(json!({"matched_files":[],"pagination":{"has_more":false}}));
    });
    assert_eq!(
        success(&server, &["--output", "json", "--", "--token"]).trim(),
        "[]"
    );
    page.assert();
}

#[test]
fn all_preserves_query_and_uses_the_previous_id_and_cursor_even_after_an_empty_page() {
    let server = MockServer::start();
    let path = "/2.0/workspaces/other/codesearch";
    let term = "  Find  me  ";
    let filters = json!({"and":[
        {"attribute":"repository","wildcard":"App-*"},
        {"or":[
            {"attribute":"path","wildcard":"src/?/*"},
            {"not":{"attribute":"extension","eq":"py"}},
            {"attribute":"language","eq":"Go"}
        ]},
        {"attribute":"project","eq":"My Project"}
    ]});
    let query = json!({"search_term":term,"filters":filters});
    let first = server.mock(|when, then| {
        when.method(POST)
            .path(path)
            .json_body(json!({"query":query}));
        then.json_body(json!({
            "matched_files":[{"path":"a"}], "metadata":{"total_count":1},
            "id":" first/? ", "pagination":{"has_more":true,"next_cursor":" +c/= # "}
        }));
    });
    let empty = server.mock(|when, then| {
        when.method(POST).path(path).matches(|req| query_is(req, &[]))
            .json_body(json!({"query":query,"request_id":" first/? ","pagination":{"next_cursor":" +c/= # "}}));
        then.json_body(json!({
            "matched_files":[], "metadata":{"total_count":0},
            "id":"second", "pagination":{"has_more":true,"next_cursor":"cursor 2"}
        }));
    });
    let last = server.mock(|when, then| {
        when.method(POST).path(path).json_body(json!({
            "query":query, "request_id":"second", "pagination":{"next_cursor":"cursor 2"}
        }));
        then.json_body(json!({
            "matched_files":[{"path":"b","version":"abc","extra":1}],
            "pagination":{"has_more":false,"next_cursor":"cursor 2"}
        }));
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    let output = success(
        &server,
        &[
            term,
            "--workspace",
            "other",
            "--filters",
            &filters.to_string(),
            "--all",
            "--output",
            "json",
        ],
    );
    assert_eq!(
        serde_json::from_str::<Value>(&output).unwrap(),
        json!([
            {"path":"a"}, {"path":"b","version":"abc","extra":1}
        ])
    );
    first.assert();
    empty.assert();
    last.assert();
    extra.assert_hits(0);
}

#[test]
fn limit_caps_each_post_and_stops_at_the_requested_file_count() {
    let server = MockServer::start();
    let files: Vec<_> = (0..100).map(|i| json!({"path":i.to_string()})).collect();
    let first = server.mock(|when, then| {
        when.method(POST).path(SEARCH).json_body(json!({
            "query":{"search_term":"x"}, "config":{"max_results":100}
        }));
        then.json_body(json!({
            "matched_files":files, "id":"one", "pagination":{"has_more":true,"next_cursor":"two"}
        }));
    });
    let last = server.mock(|when, then| {
        when.method(POST).path(SEARCH).json_body(json!({
            "query":{"search_term":"x"}, "config":{"max_results":1},
            "request_id":"one", "pagination":{"next_cursor":"two"}
        }));
        then.json_body(json!({
            "matched_files":[{"path":"100"},{"path":"101"}], "pagination":{"has_more":true}
        }));
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    let output = success(&server, &["x", "-L", "101", "--output", "json"]);
    let result: Vec<Value> = serde_json::from_str(&output).unwrap();
    assert_eq!(result.len(), 101);
    assert_eq!(&result[..100], files);
    assert_eq!(result[100]["path"], "100");
    first.assert();
    last.assert();
    extra.assert_hits(0);
}

#[test]
fn empty_final_page_accepts_standalone_filters_and_unicode_term_at_the_limit() {
    let server = MockServer::start();
    let term = "가".repeat(1024);
    for (attribute, value) in [("branches", "true"), ("forks", "true"), ("forks", "false")] {
        let filters = json!({"attribute":attribute,"eq":value});
        let page = server.mock(|when, then| {
            when.method(POST).path(SEARCH).json_body(json!({
                "query":{"search_term":term,"filters":filters}, "config":{"max_results":3}
            }));
            then.json_body(json!({"matched_files":[],"pagination":{"has_more":false}}));
        });
        let filter = filters.to_string();
        let mut args = vec![term.as_str(), "--filters", &filter, "--limit", "3"];
        assert_eq!(success(&server, &args), "No matching files.\n");
        args.extend(["--output", "json"]);
        assert_eq!(success(&server, &args).trim(), "[]");
        page.assert_hits(2);
    }
}

#[test]
fn malformed_pages_and_missing_continuations_fail_without_partial_results() {
    for (page, field) in [
        (json!({"values":[]}), "matched_files"),
        (json!({"matched_files":{}}), "matched_files"),
        (json!({"matched_files":[null]}), "matched_files"),
        (json!({"matched_files":[]}), "has_more"),
        (
            json!({"matched_files":[],"pagination":{"has_more":"false"}}),
            "has_more",
        ),
        (
            json!({"matched_files":[],"pagination":{"has_more":true,"next_cursor":"next"}}),
            "id",
        ),
        (
            json!({"matched_files":[],"id":"  ","pagination":{"has_more":true,"next_cursor":"next"}}),
            "id",
        ),
        (
            json!({"matched_files":[],"id":"ok","pagination":{"has_more":true}}),
            "next_cursor",
        ),
        (
            json!({"matched_files":[],"id":"ok","pagination":{"has_more":true,"next_cursor":3}}),
            "next_cursor",
        ),
        (
            json!({"matched_files":[],"id":"ok","pagination":{"has_more":true,"next_cursor":" "}}),
            "next_cursor",
        ),
    ] {
        let server = MockServer::start();
        let first = server.mock(|when, then| {
            when.method(POST)
                .path(SEARCH)
                .json_body(json!({"query":{"search_term":"x"}}));
            then.json_body(json!({"matched_files":[{"path":"partial"}],"id":"id",
                "pagination":{"has_more":true,"next_cursor":"next"}}));
        });
        let second = server.mock(|when, then| {
            when.method(POST).path(SEARCH);
            then.json_body(page.clone());
        });
        let output = run(&server, &["x", "--all", "--output", "json"]);
        assert_eq!(output.status.code(), Some(1), "{page}");
        assert!(output.stderr.is_empty());
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["error"]["code"], "internal_error", "{page}");
        assert!(
            value["error"]["message"].as_str().unwrap().contains(field),
            "{value}"
        );
        first.assert();
        second.assert();
    }
}

#[test]
fn inaccessible_workspace_fails_instead_of_reporting_no_matches() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(POST).path(SEARCH);
        then.json_body(json!({
            "id":"request-1",
            "matched_files":[],
            "metadata":{"empty_result_cause":{"reason":"REQUESTED_WORKSPACES_NOT_ACCESSIBLE"}},
            "pagination":{"has_more":false}
        }));
    });
    for args in [&["logr"][..], &["logr", "--all", "--output", "json"]] {
        let output = run(&server, args);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        let text = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
        assert!(text.contains("cannot access workspace acme"), "{text}");
    }
}

#[test]
fn detects_a_cursor_cycle_even_if_request_ids_change() {
    let server = MockServer::start();
    let pages: Vec<_> = [
        (None, "id-1", "a"),
        (Some(("id-1", "a")), "id-1", "b"),
        (Some(("id-1", "b")), "id-2", "a"),
    ]
    .into_iter()
    .map(|(previous, id, cursor)| {
        let mut body = json!({"query":{"search_term":"x"}});
        if let Some((previous_id, previous_cursor)) = previous {
            body["request_id"] = json!(previous_id);
            body["pagination"] = json!({"next_cursor":previous_cursor});
        }
        server.mock(|when, then| {
            when.method(POST).path(SEARCH).json_body(body);
            then.json_body(json!({"matched_files":[],"id":id,
                    "pagination":{"has_more":true,"next_cursor":cursor}}));
        })
    })
    .collect();
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    let output = run(&server, &["x", "--all"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("repeated"));
    for page in pages {
        page.assert();
    }
    extra.assert_hits(0);
}

#[test]
fn reports_http_failures_and_requires_a_direct_200() {
    for status in [201, 302, 307, 400, 403] {
        let server = MockServer::start();
        let page = server.mock(|when, then| {
            when.method(POST).path(SEARCH);
            then.status(status)
                .header("location", "/other")
                .json_body(json!({"matched_files":[],"pagination":{"has_more":false}}));
        });
        let extra = server.mock(|_, then| {
            then.json_body(json!({"matched_files":[],"pagination":{"has_more":false}}));
        });
        let output = run(&server, &["x", "--output", "json"]);
        assert_eq!(output.status.code(), Some(1), "{status}");
        assert!(output.stderr.is_empty());
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["error"]["code"], "api_error");
        assert!(
            value["error"]["message"]
                .as_str()
                .unwrap()
                .contains(&status.to_string())
        );
        page.assert();
        extra.assert_hits(0);
    }
}

#[test]
fn invalid_terms_filters_and_flags_fail_before_http() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let long = "가".repeat(1025);
    let mut invalid = vec![
        vec!["  "],
        vec![long.as_str()],
        vec!["x", "--workspace", "../other"],
        vec!["x", "--filters", "not-json"],
    ];
    for filters in [
        r#"[]"#,
        r#"{}"#,
        r#"{"attribute":"unknown","eq":"x"}"#,
        r#"{"attribute":"project","eq":" "}"#,
        r#"{"attribute":"repository","eq":"a","wildcard":"b"}"#,
        r#"{"attribute":"language","wildcard":"py*"}"#,
        r#"{"attribute":"extension","eq":".py"}"#,
        r#"{"attribute":"branches","eq":"false"}"#,
        r#"{"attribute":"forks","eq":true}"#,
        r#"{"and":[{"attribute":"branches","eq":"true"},{"attribute":"language","eq":"go"}]}"#,
        r#"{"not":{"attribute":"forks","eq":"true"}}"#,
        r#"{"or":[]}"#,
        r#"{"not":{"not":{"not":{"not":{"attribute":"path","eq":"src"}}}}}"#,
    ] {
        invalid.push(vec!["x", "--filters", filters]);
    }
    for mut args in invalid {
        args.extend(["--output", "json"]);
        let output = run(&server, &args);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(output.stderr.is_empty());
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["error"]["code"], "invalid_input", "{args:?}");
    }
    for args in [
        &[][..],
        &["x", "--limit", "0"],
        &["x", "--limit", "2", "--all"],
        &["x", "-R", "acme/widgets"],
        &["x", "--repo", "widgets"],
    ] {
        let output = run(&server, args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty());
    }
    let output = run(&server, &["x", "--output", "xml"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("unsupported output"));
    any.assert_hits(0);
}

#[test]
fn search_is_discoverable_in_help_skill_and_completions() {
    let stdout = |args: &[&str]| {
        let output = bb_command().args(args).output().unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    assert!(stdout(&[]).contains("search"));
    for args in [&["search"][..], &["search", "--help"]] {
        assert!(stdout(args).contains("code"));
    }
    let help = stdout(&["search", "code", "--help"]);
    for word in [
        "<TERM>",
        "--workspace",
        "--filters",
        "--limit",
        "--all",
        "--output",
        "first page",
    ] {
        assert!(help.contains(word), "{help}");
    }
    assert!(!help.contains("--repository"));
    assert!(stdout(&["skill"]).contains("bb search code"));
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let script = stdout(&["completion", shell]);
        for word in ["search", "code", "filters"] {
            assert!(
                script
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .any(|s| s == word),
                "{shell} omits {word}"
            );
        }
    }
}
