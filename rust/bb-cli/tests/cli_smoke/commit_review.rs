use super::*;
use serde_json::Value;

const SHORT: &str = "110daa97";
const SHA: &str = "110daa97c3f0e1b2a4d5968778695a4b3c2d1e0f";
const COMMIT: &str = "/2.0/repositories/acme/widgets/commit/110daa97";
const COMMENTS: &str = "/2.0/repositories/acme/widgets/commit/110daa97/comments";
const COMMENT: &str = "/2.0/repositories/acme/widgets/commit/110daa97/comments/7";
const SAVE_COMMENTS: &str =
    "/2.0/repositories/acme/widgets/commit/110daa97c3f0e1b2a4d5968778695a4b3c2d1e0f/comments";
const SAVE_COMMENT: &str =
    "/2.0/repositories/acme/widgets/commit/110daa97c3f0e1b2a4d5968778695a4b3c2d1e0f/comments/7";
const APPROVE: &str =
    "/2.0/repositories/acme/widgets/commit/110daa97c3f0e1b2a4d5968778695a4b3c2d1e0f/approve";

fn review_commit(
    server: &MockServer,
    args: &[&str],
    commit: &str,
    mode: &str,
) -> std::process::Output {
    run_write(
        server,
        &[&["commit"], args, &["--commit", commit]].concat(),
        mode,
    )
}

/// Reads use a prefix. Writes use the full hash, so they need no commit lookup.
fn review(server: &MockServer, args: &[&str], mode: &str) -> std::process::Output {
    let read = args
        .iter()
        .any(|arg| matches!(*arg, "list" | "get" | "view"));
    review_commit(server, args, if read { SHORT } else { SHA }, mode)
}

fn success(server: &MockServer, args: &[&str], mode: &str) -> String {
    let output = review(server, args, mode);
    assert!(output.status.success(), "{args:?}: {output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn as_json(server: &MockServer, args: &[&str]) -> Value {
    serde_json::from_str(&success(server, args, "json")).unwrap()
}

fn no_query_or_body(request: &HttpMockRequest) -> bool {
    query_is(request, &[]) && request.body.as_deref().unwrap_or_default().is_empty()
}

#[test]
fn list_keeps_deleted_parents_and_follows_the_opaque_next_link_only_with_all() {
    let server = MockServer::start();
    let parent = json!({"id":3,"deleted":true,"content":{"raw":""}});
    let reply = json!({"id":7,"parent":{"id":3},"content":{"raw":"detail"},"extra":true});
    let single = server.mock(|when, then| {
        when.method(GET).path(COMMENTS).matches(no_query_or_body);
        then.json_body(json!({"values":[parent],"next":"/unused"}));
    });
    let first = server.mock(|when, then| {
        when.method(GET)
            .path(COMMENTS)
            .header("authorization", "Bearer token-123")
            .matches(|req| {
                query_is(
                    req,
                    &[
                        ("q", r#"user.display_name="Ana""#),
                        ("sort", "-created_on"),
                        ("fields", "values,next"),
                        ("pagelen", "100"),
                    ],
                )
            });
        then.json_body(json!({"values":[parent],"next":"?cursor=a%2Fb%2B1"}));
    });
    let second = server.mock(|when, then| {
        when.method(GET)
            .path(COMMENTS)
            .matches(|req| query_is(req, &[("cursor", "a/b+1"), ("fields", "values,next")]));
        then.json_body(json!({"values":[reply]}));
    });
    let other = server.mock(|_, then| {
        then.status(500);
    });
    let table = success(&server, &["comment", "list"], "table");
    for word in ["ID", "PARENT", "AUTHOR", "CONTENT", "[deleted]"] {
        assert!(table.contains(word), "{table}");
    }
    assert_eq!(
        as_json(
            &server,
            &[
                "comment",
                "list",
                "--all",
                "--q",
                r#"user.display_name="Ana""#,
                "--sort=-created_on",
                "--fields",
                "values,next"
            ]
        ),
        json!([parent, reply])
    );
    single.assert();
    first.assert();
    second.assert();
    other.assert_hits(0);
}

#[test]
fn get_preserves_inline_details_and_allows_partial_fields() {
    let server = MockServer::start();
    let item = json!({"id":7, "commit":{"hash":"110DAA97ac23"}, "parent":{"id":3}, "inline":{"path":"src/main.rs","to":11},
        "user":{"display_name":"Ana"},"content":{"raw":"one\n  two"}});
    let get = server.mock(|when, then| {
        when.method(GET).path(COMMENT).matches(no_query_or_body);
        then.json_body(item.clone());
    });
    let partial = server.mock(|when, then| {
        when.method(GET)
            .path(COMMENT)
            .matches(|req| query_is(req, &[("fields", "content.raw")]));
        then.json_body(json!({"content":{"raw":"one\n  two"}}));
    });
    assert_eq!(
        as_json(&server, &["comment", "get", "--comment-id", "7"]),
        item
    );
    let detail = success(&server, &["comment", "view", "--comment-id", "7"], "text");
    for word in [
        "Comment #7 on commit 110daa97",
        "Parent: #3",
        "Ana",
        "src/main.rs",
        "one\n  two",
    ] {
        assert!(detail.contains(word), "{detail}");
    }
    assert_eq!(
        as_json(
            &server,
            &[
                "comment",
                "get",
                "--comment-id",
                "7",
                "--fields",
                "content.raw"
            ]
        ),
        json!({"content":{"raw":"one\n  two"}})
    );
    get.assert_hits(2);
    partial.assert();
}

#[test]
fn create_accepts_an_empty_201_without_fetching_location() {
    let server = MockServer::start();
    let content = "  첫 줄\r\n  second line  \n";
    let create = server.mock(|when, then| {
        when.method(POST)
            .path(SAVE_COMMENTS)
            .header("authorization", "Bearer token-123")
            .header("content-type", "application/json")
            .matches(|req| query_is(req, &[]))
            .json_body(json!({"content":{"raw":content},"parent":{"id":3}}));
        then.status(201).header("location", SAVE_COMMENT);
    });
    let other = server.mock(|_, then| {
        then.status(500);
    });
    let reply = ["comment", "create", "--body", content, "--parent", "3"];
    assert_eq!(
        as_json(&server, &reply),
        json!({"commit":SHA,"action":"created","ok":true,"location":SAVE_COMMENT})
    );
    assert_eq!(
        success(&server, &reply, "text"),
        format!("Created comment on commit {SHA}\nLocation: {SAVE_COMMENT}\n")
    );
    create.assert_hits(2);
    other.assert_hits(0);
}

#[test]
fn update_accepts_the_documented_201_with_or_without_a_body() {
    let saved = json!({"id":7,"content":{"raw":"text"}});
    for (body, expected) in [
        (saved.to_string(), saved),
        (
            String::new(),
            json!({"commit":SHA,"comment_id":7,"action":"updated","ok":true,"location":SAVE_COMMENT}),
        ),
    ] {
        let server = MockServer::start();
        let update = server.mock(|when, then| {
            when.method(PUT).path(SAVE_COMMENT);
            then.status(201).header("location", SAVE_COMMENT).body(body);
        });
        assert_eq!(as_json(&server, UPDATE), expected);
        assert_eq!(
            success(&server, UPDATE, "text"),
            format!("Updated comment #7 on commit {SHA}\nLocation: {SAVE_COMMENT}\n")
        );
        update.assert_hits(2);
    }
}

#[test]
fn plain_text_stdin_and_file_preserve_whitespace_and_return_saved_objects() {
    let server = MockServer::start();
    let (temp, config) = report_config(&server);
    let file = temp.path().join("comment.md");
    let content = "  # Review\n\n\t한글  \r\n";
    fs::write(&file, content).unwrap();
    let item = json!({"type":"commit_comment","id":7,"content":{"raw":content},"extra":true});
    for (method, path, status, action, input) in [
        (POST, SAVE_COMMENTS, 201, "create", "-"),
        (PUT, SAVE_COMMENT, 200, "edit", file.to_str().unwrap()),
    ] {
        let write = server.mock(|when, then| {
            when.method(method)
                .path(path)
                .matches(|req| query_is(req, &[]))
                .json_body(json!({"content":{"raw":content}}));
            then.status(status).json_body(item.clone());
        });
        let mut cmd = AssertCommand::from_std(bb_command());
        cmd.env("BB_CONFIG_PATH", &config).args([
            "-R",
            "acme/widgets",
            "commit",
            "comment",
            action,
            "--commit",
            SHA,
            "--input",
            input,
            "--output",
            "json",
        ]);
        if input == "-" {
            cmd.write_stdin(content);
        } else {
            cmd.args(["--comment-id", "7"]);
        }
        let output = cmd.timeout(Duration::from_secs(30)).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            item
        );
        write.assert();
    }
}

#[test]
fn approvals_and_comment_deletion_use_bodyless_commit_endpoints() {
    let server = MockServer::start();
    let participant =
        json!({"type":"participant","user":{"display_name":"Ana"},"approved":true,"state":null});
    let approve = server.mock(|when, then| {
        when.method(POST).path(APPROVE).matches(no_query_or_body);
        then.json_body(participant.clone());
    });
    let unapprove = server.mock(|when, then| {
        when.method(DELETE).path(APPROVE).matches(no_query_or_body);
        then.status(204);
    });
    let delete = server.mock(|when, then| {
        when.method(DELETE)
            .path(SAVE_COMMENT)
            .matches(no_query_or_body);
        then.status(204);
    });
    let remove = ["comment", "delete", "--comment-id", "7"];
    assert_eq!(as_json(&server, &["approve"]), participant);
    assert_eq!(
        success(&server, &["approve"], "text"),
        format!("Approved commit {SHA}\n")
    );
    assert_eq!(
        as_json(&server, &["unapprove"]),
        json!({"commit":SHA,"action":"unapproved","ok":true})
    );
    assert_eq!(
        success(&server, &["unapprove"], "text"),
        format!("Removed approval from commit {SHA}\n")
    );
    assert_eq!(
        as_json(&server, &remove),
        json!({"commit":SHA,"comment_id":7,"action":"deleted","ok":true})
    );
    assert_eq!(
        success(&server, &remove, "text"),
        format!("Deleted comment #7 on commit {SHA}\n")
    );
    approve.assert_hits(2);
    unapprove.assert_hits(2);
    delete.assert_hits(2);
}

const CREATE: &[&str] = &["comment", "create", "--content", "text"];
const UPDATE: &[&str] = &[
    "comment",
    "update",
    "--comment-id",
    "7",
    "--content",
    "text",
];

#[test]
fn writes_require_the_original_status_and_never_retry_or_follow_redirects() {
    for status in [
        200, 201, 202, 204, 301, 302, 303, 307, 308, 403, 404, 429, 500,
    ] {
        for (args, method, path, expected) in [
            (CREATE, POST, SAVE_COMMENTS, 201),
            (UPDATE, PUT, SAVE_COMMENT, 200),
            (
                &["comment", "delete", "--comment-id", "7"],
                DELETE,
                SAVE_COMMENT,
                204,
            ),
            (&["approve"], POST, APPROVE, 200),
            (&["unapprove"], DELETE, APPROVE, 204),
        ] {
            if status == expected || (args == UPDATE && status == 201) {
                continue;
            }
            let server = MockServer::start();
            let write = server.mock(|when, then| {
                when.method(method).path(path);
                then.status(status)
                    .header("location", "/elsewhere")
                    .json_body(json!({"id":7,"approved":true,"message":"Bearer token-123"}));
            });
            let follow = server.mock(|_, then| {
                then.status(expected)
                    .json_body(json!({"id":7, "approved":true}));
            });
            let mode = if status == 403 { "text" } else { "json" };
            let output = review(&server, args, mode);
            assert_write_error(&output, mode, status);
            assert!(
                !String::from_utf8_lossy(&[output.stdout, output.stderr].concat())
                    .contains("token-123")
            );
            write.assert();
            follow.assert_hits(0);
        }
    }
}

#[test]
fn success_status_with_an_unconfirmed_write_body_is_an_error() {
    for (args, method, path, status, body) in [
        (CREATE, POST, SAVE_COMMENTS, 201, r#"{"id":0}"#),
        (
            CREATE,
            POST,
            SAVE_COMMENTS,
            201,
            r#"{"content":{"raw":"text"}}"#,
        ),
        (
            CREATE,
            POST,
            SAVE_COMMENTS,
            201,
            r#"{"type":"pullrequest_comment","id":7}"#,
        ),
        (
            CREATE,
            POST,
            SAVE_COMMENTS,
            201,
            r#"{"error":{"message":"denied"}}"#,
        ),
        (UPDATE, PUT, SAVE_COMMENT, 200, r#"{"id":8}"#),
        (
            UPDATE,
            PUT,
            SAVE_COMMENT,
            200,
            r#"{"id":7,"commit":{"hash":"deadbeef"}}"#,
        ),
        (UPDATE, PUT, SAVE_COMMENT, 200, "{"),
        (UPDATE, PUT, SAVE_COMMENT, 200, ""),
        (UPDATE, PUT, SAVE_COMMENT, 201, "{"),
        (UPDATE, PUT, SAVE_COMMENT, 201, r#"{"id":8}"#),
        (&["approve"], POST, APPROVE, 200, ""),
        (&["approve"], POST, APPROVE, 200, "{}"),
        (&["approve"], POST, APPROVE, 200, r#"{"approved":false}"#),
        (
            &["approve"],
            POST,
            APPROVE,
            200,
            r#"{"type":"error","approved":true}"#,
        ),
        (
            &["approve"],
            POST,
            APPROVE,
            200,
            r#"{"state":"changes_requested","approved":true}"#,
        ),
    ] {
        let server = MockServer::start();
        let write = server.mock(|when, then| {
            when.method(method).path(path);
            then.status(status).body(body);
        });
        let output = review(&server, args, "json");
        assert_write_error(&output, "json", status);
        assert!(String::from_utf8_lossy(&output.stdout).contains("before retrying"));
        write.assert();
    }
}

#[test]
fn reads_reject_invalid_pages_and_wrong_ids_without_partial_output() {
    for (status, body) in [
        (202, json!({"values":[],"id":7})),
        (403, json!({"error":{"message":"Access denied"}})),
        (200, json!({"values":null})),
        (200, json!({"values":[null],"id":8})),
        (200, json!({"values":[{"id":0}],"id":0})),
        (200, json!({"values":[{}],"id":"7"})),
        (
            200,
            json!({"values":[{"type":"pullrequest_comment","id":7}],"type":"pullrequest_comment","id":7}),
        ),
        (
            200,
            json!({"values":[{"id":7,"commit":{"hash":"bad"}}],"id":7,"commit":{"hash":"bad"}}),
        ),
    ] {
        let server = MockServer::start();
        let first = server.mock(|when, then| {
            when.method(GET).path(COMMENTS);
            then.json_body(
                json!({"values":[{"id":42,"content":{"raw":"first page"}}],"next":"/more"}),
            );
        });
        let next = server.mock(|when, then| {
            when.method(GET).path("/more");
            then.status(status).json_body(body.clone());
        });
        let get = server.mock(|when, then| {
            when.method(GET).path(COMMENT);
            then.status(status).json_body(body);
        });
        for args in [
            &["comment", "list", "--all"][..],
            &["comment", "get", "--comment-id", "7"],
        ] {
            let output = review(&server, args, "json");
            if status == 200 {
                assert_eq!(output.status.code(), Some(1), "{output:?}");
                assert_eq!(
                    serde_json::from_slice::<Value>(&output.stdout).unwrap()["error"]["code"],
                    "internal_error"
                );
            } else {
                assert_write_error(&output, "json", status);
            }
            assert!(!String::from_utf8_lossy(&output.stdout).contains("first page"));
        }
        first.assert();
        next.assert();
        get.assert();
    }
}

#[test]
fn invalid_selectors_and_content_fail_before_http() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let invalid = |output: std::process::Output| {
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["error"]["code"], "invalid_input", "{value}");
    };
    for args in [
        &["commit", "approve"][..],
        &["commit", "unapprove", "--commit", "HEAD"],
        &["commit", "approve", "--commit", &"a".repeat(41)],
        &["commit", "comment", "list", "--commit", "  "],
        &[
            "commit",
            "comment",
            "delete",
            "--commit",
            r"..\..\widgets",
            "--comment-id",
            "7",
        ],
        &[
            "commit",
            "comment",
            "create",
            "--commit",
            "12%2f34",
            "--content",
            "ok",
        ],
    ] {
        invalid(run_write(&server, args, "json"));
    }
    for args in [
        &["comment", "get"][..],
        &["comment", "delete"],
        &["comment", "create"],
        &["comment", "create", "--content", "  \n\t"],
        &["comment", "update", "--content", "note"],
        &["comment", "update", "--comment-id", "7"],
        &["comment", "update", "--comment-id", "7", "--body", ""],
        &["comment", "list", "--all", "--fields", "values.id"],
    ] {
        invalid(review(&server, args, "json"));
    }
    for id in [
        "",
        "0",
        "+1",
        "-1",
        "1.5",
        "1/2",
        "..",
        r"7\other",
        "18446744073709551616",
    ] {
        invalid(review(
            &server,
            &["comment", "delete", &format!("--comment-id={id}")],
            "json",
        ));
        invalid(review(
            &server,
            &[
                "comment",
                "create",
                "--body",
                "ok",
                &format!("--parent={id}"),
            ],
            "json",
        ));
    }
    let (temp, config) = report_config(&server);
    for repo in ["acme/..", r"acme/..\widgets", "acme%2Frepo/widgets"] {
        invalid(
            bb_command()
                .env("BB_CONFIG_PATH", &config)
                .args([
                    "commit", "approve", "--commit", "deadbeef", "-R", repo, "--output", "json",
                ])
                .output()
                .unwrap(),
        );
    }
    let file = temp.path().join("review.md");
    for data in [None, Some(&b""[..]), Some(b" \r\n"), Some(b"\xff")] {
        if let Some(bytes) = data {
            fs::write(&file, bytes).unwrap();
        }
        let output = review(
            &server,
            &["comment", "create", "--input", file.to_str().unwrap()],
            "json",
        );
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let body: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(matches!(
            body["error"]["code"].as_str(),
            Some("io_error" | "invalid_input")
        ));
    }
    for args in [
        &["comment", "get", "--id", "7"][..],
        &["comment", "list", "--comment-id", "7"],
        &["comment", "create", "--body", "ok", "--input", "-"],
        &[
            "comment",
            "update",
            "--comment-id",
            "7",
            "--parent",
            "3",
            "--body",
            "reply",
        ],
        &["approve", "--comment-id", "7"],
        &["unapprove", "--workspace", "other"],
    ] {
        let output = review(&server, args, "json");
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty() && !output.stderr.is_empty());
    }
    for args in [
        &["approve"][..],
        &["unapprove"],
        &["comment", "delete", "--comment-id", "7"],
        CREATE,
        UPDATE,
    ] {
        assert_eq!(review(&server, args, "table").status.code(), Some(1));
    }
    any.assert_hits(0);
}

#[test]
fn empty_results_and_missing_location_do_not_trigger_another_request() {
    let server = MockServer::start();
    let empty = server.mock(|when, then| {
        when.method(GET).path(COMMENTS);
        then.json_body(json!({"values":[]}));
    });
    let post = server.mock(|when, then| {
        when.method(POST).path(SAVE_COMMENTS);
        then.status(201);
    });
    assert_eq!(as_json(&server, &["comment", "list"]), json!([]));
    assert_eq!(
        as_json(&server, CREATE),
        json!({"commit":SHA,"action":"created","ok":true,"location":null})
    );
    empty.assert();
    post.assert();
}

#[test]
fn an_empty_201_does_not_expose_credentials_in_location() {
    for location in [
        "/comments/7?access_token=token-123",
        "https://example:private@example.org/comments/7",
    ] {
        let server = MockServer::start();
        let write = server.mock(|when, then| {
            when.method(POST).path(SAVE_COMMENTS);
            then.status(201).header("location", location);
        });
        assert_eq!(
            as_json(&server, CREATE),
            json!({"commit":SHA,"action":"created","ok":true,"location":null})
        );
        assert_eq!(
            success(&server, CREATE, "text"),
            format!("Created comment on commit {SHA}\n")
        );
        write.assert_hits(2);
    }
}

#[test]
fn list_accepts_items_without_an_id_only_with_fields() {
    let server = MockServer::start();
    let items = json!([{"content":{"raw":"detail"}}]);
    let partial = server.mock(|when, then| {
        when.method(GET)
            .path(COMMENTS)
            .matches(|req| query_is(req, &[("fields", "values.content.raw")]));
        then.json_body(json!({"values":items}));
    });
    let full = server.mock(|when, then| {
        when.method(GET).path(COMMENTS).matches(no_query_or_body);
        then.json_body(json!({"values":items}));
    });
    let fields = ["comment", "list", "--fields", "values.content.raw"];
    assert_eq!(as_json(&server, &fields), items);
    let output = review(&server, &["comment", "list"], "json");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    partial.assert();
    full.assert();
}

const DELETE_COMMENT: &[&str] = &["comment", "delete", "--comment-id", "7"];

#[test]
fn writes_resolve_a_short_hash_and_send_the_full_hash() {
    for (args, method, path, status, body) in [
        (
            &["approve"][..],
            "POST",
            APPROVE,
            200,
            r#"{"approved":true}"#,
        ),
        (&["unapprove"], "DELETE", APPROVE, 204, ""),
        (CREATE, "POST", SAVE_COMMENTS, 201, r#"{"id":7}"#),
        (UPDATE, "PUT", SAVE_COMMENT, 200, r#"{"id":7}"#),
        (DELETE_COMMENT, "DELETE", SAVE_COMMENT, 204, ""),
    ] {
        let server = MockServer::start();
        let lookup = server.mock(|when, then| {
            when.method(GET)
                .path("/2.0/repositories/acme/widgets/commit/110DAA97")
                .matches(no_query_or_body);
            then.json_body(json!({"type":"commit","hash":SHA}));
        });
        let write = server.mock(|when, then| {
            when.method(method).path(path);
            then.status(status).body(body);
        });
        let output = review_commit(&server, args, "110DAA97", "text");
        assert!(output.status.success(), "{args:?}: {output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains("commit 110DAA97"));
        lookup.assert();
        write.assert();
        // A full hash needs no lookup.
        let output = review(&server, args, "text");
        assert!(output.status.success(), "{args:?}: {output:?}");
        lookup.assert();
        write.assert_hits(2);
    }
}

#[test]
fn a_saved_comment_must_name_the_resolved_commit() {
    let other = format!("{SHORT}{}", "f".repeat(32));
    for (args, method, path, status) in [
        (CREATE, "POST", SAVE_COMMENTS, 201),
        (UPDATE, "PUT", SAVE_COMMENT, 200),
    ] {
        for (hash, saved) in [(SHA, true), (&other, false)] {
            let server = MockServer::start();
            server.mock(|when, then| {
                when.method(GET).path(COMMIT);
                then.json_body(json!({"type":"commit","hash":SHA}));
            });
            let write = server.mock(|when, then| {
                when.method(method).path(path);
                then.status(status)
                    .json_body(json!({"id":7,"commit":{"hash":hash}}));
            });
            let output = review_commit(&server, args, SHORT, "json");
            assert_eq!(output.status.success(), saved, "{args:?}: {output:?}");
            if !saved {
                assert_write_error(&output, "json", status);
            }
            write.assert();
        }
    }
}

#[test]
fn an_unconfirmed_short_hash_stops_every_write() {
    for (status, body) in [
        (
            200,
            json!({"type":"commit","hash":"feed0000c3f0e1b2a4d5968778695a4b3c2d1e0f"}),
        ),
        (200, json!({"type":"commit","hash":"110daa97c3f0"})),
        (200, json!({"type":"commit"})),
        (302, json!({"type":"commit","hash":SHA})),
        (404, json!({"error":{"message":"Commit not found"}})),
    ] {
        for args in [
            &["approve"][..],
            &["unapprove"],
            CREATE,
            UPDATE,
            DELETE_COMMENT,
        ] {
            let server = MockServer::start();
            let lookup = server.mock(|when, then| {
                when.method(GET).path(COMMIT);
                then.status(status)
                    .header("location", "/elsewhere")
                    .json_body(body.clone());
            });
            let other = server.mock(|_, then| {
                then.json_body(json!({"id":7,"approved":true,"hash":SHA}));
            });
            let output = review_commit(&server, args, SHORT, "json");
            if status == 200 {
                assert_eq!(output.status.code(), Some(1), "{output:?}");
                let value: Value = serde_json::from_slice(&output.stdout).unwrap();
                let message = value["error"]["message"].as_str().unwrap();
                assert!(message.contains("40-character"), "{message}");
            } else {
                assert_write_error(&output, "json", status);
            }
            lookup.assert();
            other.assert_hits(0);
        }
    }
}

#[test]
fn help_and_completion_scripts_cover_review_commands() {
    let stdout = |args: &[&str]| {
        let output = bb_command().args(args).output().unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    for help in [stdout(&["commit"]), stdout(&["commit", "--help"])] {
        for command in ["comment", "approve", "unapprove"] {
            assert!(
                help.lines()
                    .any(|line| line.split_whitespace().next() == Some(command)),
                "{help}"
            );
        }
    }
    for help in [
        stdout(&["commit", "comment"]),
        stdout(&["commit", "comment", "--help"]),
    ] {
        for word in ["list", "get", "view", "create", "update", "edit", "delete"] {
            assert!(help.contains(word), "{help}");
        }
    }
    for command in ["create", "update"] {
        let help = stdout(&["commit", "comment", command, "--help"]);
        for flag in ["--commit <SHA>", "--content", "--body", "--input", "stdin"] {
            assert!(help.contains(flag), "{help}");
        }
        assert_eq!(help.contains("--parent"), command == "create");
        assert_eq!(help.contains("--comment-id"), command == "update");
    }
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let script = stdout(&["completion", shell]).replace("-l ", "--");
        let words = script
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>();
        assert!(
            words
                .windows(3)
                .any(|w| w == ["comment", "approve", "unapprove"]),
            "{shell}"
        );
        for flag in [
            "--commit",
            "--parent",
            "--comment-id",
            "--input",
            "--content",
            "--body",
        ] {
            assert!(words.contains(&flag), "{shell} missing {flag}");
        }
    }
}
