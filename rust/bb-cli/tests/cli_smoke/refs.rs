use super::*;
use serde_json::Value;

const BRANCHES: &str = "/2.0/repositories/acme/widgets/refs/branches";
const TAGS: &str = "/2.0/repositories/acme/widgets/refs/tags";
const KINDS: [(&str, &str); 2] = [("branch", BRANCHES), ("tag", TAGS)];

fn success(server: &MockServer, args: &[&str], mode: &str) -> String {
    let output = run_write(server, args, mode);
    assert!(output.status.success(), "{args:?}: {output:?}");
    assert!(output.stderr.is_empty());
    String::from_utf8(output.stdout).unwrap()
}

fn as_json(server: &MockServer, args: &[&str]) -> Value {
    serde_json::from_str(&success(server, args, "json")).unwrap()
}

fn no_query_or_body(request: &HttpMockRequest) -> bool {
    query_is(request, &[]) && request.body.as_deref().unwrap_or_default().is_empty()
}

#[test]
fn lists_use_separate_namespaces_and_follow_only_the_opaque_next_link() {
    for (kind, collection) in KINDS {
        let server = MockServer::start();
        let item = json!({"type":kind,"name":"feature/one","target":{"hash":"ab12"}});
        let last = json!({"type":kind,"name":"topic","target":{"hash":"beef"}});
        let single = server.mock(|when, then| {
            when.method(GET).path(collection).matches(no_query_or_body);
            then.json_body(json!({"values":[item],"next":"/not-requested"}));
        });
        let first = server.mock(|when, then| {
            when.method(GET)
                .path(collection)
                .header("authorization", "Bearer token-123")
                .matches(|req| {
                    query_is(
                        req,
                        &[
                            ("q", r#"name ~ "e""#),
                            ("sort", "-name"),
                            ("fields", "values,next"),
                            ("pagelen", "100"),
                        ],
                    )
                });
            then.json_body(json!({"values":[item],"next":server.url("/more?cursor=a%2Fb%2B9")}));
        });
        let next = server.mock(|when, then| {
            when.method(GET)
                .path("/more")
                .matches(|req| query_is(req, &[("cursor", "a/b+9"), ("fields", "values,next")]));
            then.json_body(json!({"values":[last]}));
        });
        let extra = server.mock(|_, then| {
            then.status(500);
        });
        let table = success(&server, &[kind, "list"], "table");
        for word in ["NAME", "TARGET", "feature/one", "ab12"] {
            assert!(table.contains(word), "{table}");
        }
        assert_eq!(
            as_json(
                &server,
                &[
                    kind,
                    "list",
                    "--all",
                    "--q",
                    r#"name ~ "e""#,
                    "--sort=-name",
                    "--fields",
                    "values,next"
                ]
            ),
            json!([item, last])
        );
        single.assert();
        first.assert();
        next.assert();
        extra.assert_hits(0);
    }
}

#[test]
fn get_and_delete_use_one_encoded_segment_in_the_selected_namespace() {
    let server = MockServer::start();
    let name = "feature/one#한%2F";
    for (kind, collection) in KINDS {
        let path = format!("{collection}/feature%2Fone%23%ED%95%9C%252F");
        let item = json!({"type":kind,"name":name,"target":{"hash":"a1b2c3"},"extra":42});
        let get = server.mock(|when, then| {
            when.method(GET).path(&path).matches(no_query_or_body);
            then.json_body(item.clone());
        });
        let delete = server.mock(|when, then| {
            when.method(DELETE).path(&path).matches(no_query_or_body);
            then.status(204);
        });
        assert_eq!(as_json(&server, &[kind, "get", name]), item);
        let text = success(&server, &[kind, "view", name], "text");
        assert!(text.contains(name) && text.contains("a1b2c3"), "{text}");
        assert_eq!(
            as_json(&server, &[kind, "delete", name]),
            json!({"workspace":"acme","repo":"widgets","type":kind,"name":name,"action":"deleted","ok":true})
        );
        let text = success(&server, &[kind, "delete", name], "text");
        assert_eq!(text, format!("Deleted {kind} {name} in acme/widgets\n"));
        get.assert_hits(2);
        delete.assert_hits(2);
    }
}

#[test]
fn tags_can_use_names_git_reserves_for_branches() {
    let server = MockServer::start();
    let (_temp, config) = report_config(&server);
    for name in ["HEAD", "-candidate"] {
        let tag = server.mock(|when, then| {
            when.method(GET).path(format!("{TAGS}/{name}"));
            then.json_body(json!({"name":name,"type":"tag"}));
        });
        for (kind, code) in [("branch", 1), ("tag", 0)] {
            let output = bb_command()
                .env("BB_CONFIG_PATH", &config)
                .args([
                    "-R",
                    "acme/widgets",
                    kind,
                    "get",
                    "--output",
                    "json",
                    "--",
                    name,
                ])
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(code), "{output:?}");
            let value: Value = serde_json::from_slice(&output.stdout).unwrap();
            if kind == "branch" {
                assert_eq!(value["error"]["code"], "invalid_input");
            } else {
                assert_eq!(value["name"], name);
            }
        }
        tag.assert();
    }
}

#[test]
fn explicit_and_inferred_repositories_support_partial_and_empty_results() {
    let server = MockServer::start();
    let (temp, config) = report_config(&server);
    let get = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{TAGS}/releases%2F1.0"))
            .matches(|req| query_is(req, &[("fields", "target.hash")]));
        then.json_body(json!({"target":{"hash":"abcd"}}));
    });
    let list = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/team/project/refs/branches");
        then.json_body(json!({"values":[]}));
    });
    for (args, expected) in [
        (
            &[
                "-R",
                "acme/widgets",
                "tag",
                "get",
                "releases/1.0",
                "--fields",
                "target.hash",
            ][..],
            json!({"target":{"hash":"abcd"}}),
        ),
        (&["branch", "list"], json!([])),
        (
            &["branch", "list", "--workspace", "team", "--repo", "project"],
            json!([]),
        ),
    ] {
        let output = bb_command()
            .current_dir(temp.path())
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "remote.origin.url")
            .env("GIT_CONFIG_VALUE_0", "git@bitbucket.org:team/project.git")
            .env("BB_CONFIG_PATH", &config)
            .args(args)
            .args(["--output", "json"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            expected
        );
    }
    get.assert();
    list.assert_hits(2);
}

#[test]
fn lookup_and_creation_require_the_requested_ref() {
    for wrong in [
        r#"{"type":"branch","name":"other"}"#,
        r#"{"type":"tag","name":"topic"}"#,
        r#"{"type":"error","error":{"message":"Ref already exists"}}"#,
        "{}",
        "[]",
        "",
        "{",
    ] {
        let server = MockServer::start();
        let get = server.mock(|when, then| {
            when.method(GET).path(format!("{BRANCHES}/topic"));
            then.body(wrong);
        });
        let create = server.mock(|when, then| {
            when.method(POST).path(BRANCHES);
            then.status(201).body(wrong);
        });
        let output = run_write(&server, &["branch", "get", "topic"], "json");
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap()["error"]["code"],
            "internal_error"
        );
        let output = run_write(
            &server,
            &["branch", "create", "topic", "--target", "main"],
            "json",
        );
        assert_write_error(&output, "json", 201);
        assert!(String::from_utf8_lossy(&output.stdout).contains("before retrying"));
        get.assert();
        create.assert();
    }
}

#[test]
fn reads_reject_failed_or_malformed_pages_without_partial_output() {
    for (status, body) in [
        (202, json!({"values":[]})),
        (404, json!({"error":{"message":"Not found"}})),
        (200, json!({"values":[null]})),
        (200, json!({"values":[{"type":"branch","name":"wrong"}]})),
        (200, json!({"values":[{}]})),
        (200, json!({"values":null})),
    ] {
        let server = MockServer::start();
        let list = server.mock(|when, then| {
            when.method(GET).path(TAGS);
            then.json_body(json!({"values":[{"name":"first-tag"}],"next":"/next?cursor=next"}));
        });
        let next = server.mock(|when, then| {
            when.method(GET).path("/next").query_param("cursor", "next");
            then.status(status).json_body(body);
        });
        let output = run_write(&server, &["tag", "list", "--all"], "json");
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(!String::from_utf8_lossy(&output.stdout).contains("first-tag"));
        if status != 200 {
            assert_write_error(&output, "json", status);
        } else {
            assert_eq!(
                serde_json::from_slice::<Value>(&output.stdout).unwrap()["error"]["code"],
                "internal_error"
            );
        }
        list.assert();
        next.assert();
    }
}

#[test]
fn get_requires_200_and_filters_sensitive_error_details() {
    for status in [202, 404] {
        let server = MockServer::start();
        let get = server.mock(|when, then| {
            when.method(GET).path(format!("{TAGS}/missing"));
            then.status(status)
                .json_body(json!({"name":"missing","message":"Bearer token-123"}));
        });
        let output = run_write(&server, &["tag", "get", "missing"], "json");
        assert_write_error(&output, "json", status);
        assert!(!String::from_utf8_lossy(&output.stdout).contains("token-123"));
        get.assert();
    }
}

#[test]
fn create_preserves_names_revisions_and_optional_tag_messages() {
    for (kind, collection, target, message) in [
        ("branch", BRANCHES, "release/next", None),
        ("tag", TAGS, "1234abcd", None),
        ("tag", TAGS, "1234abcd", Some("")),
        ("tag", TAGS, "1234abcd", Some("  release\nnotes  ")),
    ] {
        let server = MockServer::start();
        let name = "feature/one#50%";
        let mut args = vec![kind, "create", name, "--target", target];
        let mut body = json!({"name":name,"target":{"hash":target}});
        let mut item = json!({"type":kind,"name":name,"target":{"hash":"1234abcdee"},"extra":true});
        if let Some(message) = message {
            args.extend(["--message", message]);
            body["message"] = json!(message);
            item["message"] = json!(message);
        }
        let create = server.mock(|when, then| {
            when.method(POST)
                .path(collection)
                .header("content-type", "application/json")
                .header("authorization", "Bearer token-123")
                .matches(|req| query_is(req, &[]))
                .json_body(body);
            then.status(201).json_body(item.clone());
        });
        let other = server.mock(|_, then| {
            then.status(500);
        });
        assert_eq!(as_json(&server, &args), item);
        let text = success(&server, &args, "text");
        assert!(
            text.contains(&format!("Created {kind} {name}")) && text.contains("1234abcdee"),
            "{text}"
        );
        if let Some(message) = message {
            assert!(text.contains(message));
        }
        create.assert_hits(2);
        other.assert_hits(0);
    }
}

#[test]
fn writes_require_direct_confirmation_and_never_replay_or_follow_redirects() {
    for (kind, collection) in KINDS {
        for status in [200, 202, 301, 302, 303, 307, 308, 400, 403, 404, 409, 429] {
            let server = MockServer::start();
            let create = server.mock(|when, then| {
                when.method(POST).path(collection);
                then.status(status)
                    .header("location", "/redirect")
                    .json_body(json!({"error":{"message":"Ref already exists"}}));
            });
            let delete = server.mock(|when, then| {
                when.method(DELETE).path(format!("{collection}/release"));
                then.status(status)
                    .header("location", "/redirect")
                    .json_body(json!({"error":{"message":"Protected ref"}}));
            });
            let extra = server.mock(|_, then| {
                then.status(204);
            });
            for (args, message) in [
                (
                    &[kind, "create", "release", "--target", "1234abcd"][..],
                    "Ref already exists",
                ),
                (&[kind, "delete", "release"], "Protected ref"),
            ] {
                let mode = if status == 403 { "text" } else { "json" };
                let output = run_write(&server, args, mode);
                assert_write_error(&output, mode, status);
                if matches!(status, 400 | 403 | 409) {
                    assert!(
                        String::from_utf8([output.stdout, output.stderr].concat())
                            .unwrap()
                            .contains(message)
                    );
                }
            }
            create.assert();
            delete.assert();
            extra.assert_hits(0);
        }
    }
}

#[test]
fn invalid_refs_targets_and_conflicting_flags_never_send_a_request() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(204);
    });
    for kind in ["branch", "tag"] {
        for name in [
            "",
            " ",
            " release",
            "release ",
            "rel ease",
            ".",
            "..",
            "../x",
            "x/../y",
            "x/./y",
            "x/.hidden",
            "/x",
            "x/",
            "x//y",
            "a..b",
            "a.lock/b",
            "x.lock",
            "x.",
            "@",
            "x@{1}",
            r"x\y",
            "x?y",
            "x~1",
            "x^",
            "x:y",
            "x*",
            "[x]",
            "x\n",
            "x\u{7f}",
            "refs/heads/main",
            "refs/tags/v1",
        ] {
            let output = run_write(&server, &[kind, "delete", name], "json");
            assert_eq!(output.status.code(), Some(1), "{kind} {name:?}: {output:?}");
            assert_eq!(
                serde_json::from_slice::<Value>(&output.stdout).unwrap()["error"]["code"],
                "invalid_input"
            );
        }
        for args in [
            &[kind, "get", "a/../b"][..],
            &[kind, "create", "a/../b", "--target", "abcd"],
            &[kind, "create", "release", "--target", " "],
            &[kind, "create", "release", "--target", "../other"],
            &[kind, "list", "--all", "--fields", "values.name"],
        ] {
            let output = run_write(&server, args, "json");
            assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
            assert_eq!(
                serde_json::from_slice::<Value>(&output.stdout).unwrap()["error"]["code"],
                "invalid_input"
            );
        }
        for args in [
            &[kind, "get"][..],
            &[kind, "create", "--target", "abcd"],
            &[kind, "create", "release"],
            &[kind, "delete"],
            &[kind, "delete", "one", "two"],
            &[kind, "delete", "--all"],
            &[kind, "delete", "one", "--repo", "other"],
            &[kind, "list", "--workspace", "other"],
        ] {
            let output = run_write(&server, args, "json");
            assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
            assert!(output.stdout.is_empty() && !output.stderr.is_empty());
        }
    }
    assert_eq!(
        run_write(
            &server,
            &[
                "branch",
                "create",
                "one",
                "--target",
                "main",
                "--message",
                "oops"
            ],
            "json"
        )
        .status
        .code(),
        Some(2)
    );
    assert_eq!(
        run_write(&server, &["tag", "delete", "one"], "table")
            .status
            .code(),
        Some(1)
    );
    any.assert_hits(0);
}

#[test]
fn creation_rejects_a_semicolon_in_the_name_before_http() {
    for (kind, collection) in KINDS {
        let server = MockServer::start();
        let any = server.mock(|_, then| {
            then.status(500);
        });
        let output = run_write(
            &server,
            &[kind, "create", "topic;x", "--target", "main"],
            "json",
        );
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["error"]["code"], "invalid_input", "{value}");
        assert!(
            value["error"]["message"].as_str().unwrap().contains("';'"),
            "{value}"
        );
        any.assert_hits(0);

        let server = MockServer::start();
        let create = server.mock(|when, then| {
            when.method(POST)
                .path(collection)
                .json_body(json!({"name":"topic","target":{"hash":"old;x"}}));
            then.status(201).json_body(json!({"name":"topic"}));
        });
        as_json(&server, &[kind, "create", "topic", "--target", "old;x"]);
        create.assert();
    }
}

#[test]
fn help_and_completions_expose_the_two_ref_commands() {
    let stdout = |args: &[&str]| {
        let output = bb_command().args(args).output().unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let root = stdout(&[]);
    for kind in ["branch", "tag"] {
        assert!(
            root.lines()
                .any(|line| line.split_whitespace().next() == Some(kind))
        );
        for help in [stdout(&[kind]), stdout(&[kind, "--help"])] {
            for command in ["list", "get", "view", "create", "delete"] {
                assert!(help.contains(command), "{help}");
            }
        }
        let create = stdout(&[kind, "create", "--help"]);
        assert!(create.contains("--target <REVISION>") && create.contains("<NAME>"));
        assert_eq!(create.contains("--message"), kind == "tag");
        let delete = stdout(&[kind, "delete", "--help"]);
        assert!(delete.contains("without prompting") && delete.contains("<NAME>"));
    }
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let script = stdout(&["completion", shell]).replace("-l ", "--");
        for word in ["branch", "tag", "--target", "--message"] {
            assert!(
                script
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
                    .any(|token| token == word),
                "{shell} missing {word}"
            );
        }
    }
}
