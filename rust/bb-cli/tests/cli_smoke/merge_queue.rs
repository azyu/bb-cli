use super::*;
use serde_json::Value;

const TASK: &str = "/2.0/repositories/acme/widgets/pullrequests/42/merge/task-status/job_9.1-abc";
const QUEUES: &str = "/2.0/repositories/acme/widgets/merge-queues";
const UUID: &str = "d883ebdf-87eb-448d-98db-39119936e494";
const STATUS_ARGS: &[&str] = &["pr", "merge-status", "42", "--task-id", "job_9.1-abc"];
const REMOVE_ARGS: &[&str] = &[
    "pr",
    "merge-queue",
    "entry",
    "remove",
    "42",
    "--queue-uuid",
    UUID,
];

fn no_query_or_body(request: &HttpMockRequest) -> bool {
    query_is(request, &[]) && request.body.as_deref().unwrap_or_default().is_empty()
}

fn read_json(server: &MockServer, args: &[&str]) -> Value {
    let output = run_write(server, args, "json");
    assert!(output.status.success(), "{args:?}: {output:?}");
    assert!(output.stderr.is_empty());
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn merge_status_reads_once_without_resubmitting_or_following_body_links() {
    for (body, expected) in [
        (json!({"task_status":"PENDING"}), "unknown or expired"),
        (
            json!({"task_status":"PENDING", "queued_pullrequest":{
                "status":"PROCESSING", "rank":3, "merge_queue":{"uuid":UUID}
            }}),
            "PROCESSING",
        ),
        (
            json!({"task_status":"SUCCESS", "merge_result":{
                "id":42, "state":"MERGED", "title":"Ready", "extra":true
            }}),
            "Merged PR #42 (MERGED): Ready",
        ),
    ] {
        let server = MockServer::start();
        let mut body = body;
        body["links"] = json!({"self":{"href":server.url("/do-not-poll")}});
        let check = server.mock(|when, then| {
            when.method(GET).path(TASK).matches(no_query_or_body);
            then.json_body(body.clone());
        });
        let extra = server.mock(|_, then| {
            then.status(500);
        });
        assert_eq!(read_json(&server, STATUS_ARGS), body);
        check.assert();
        let output = run_write(
            &server,
            &[
                "pr",
                "merge-status",
                "--id",
                "42",
                "--task-id",
                "job_9.1-abc",
            ],
            "text",
        );
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains(expected), "{text}");
        if body["task_status"] == "PENDING" {
            assert!(text.contains("Merge pending for PR #42"), "{text}");
            assert!(!text.contains("Merged PR"));
        }
        if body.get("queued_pullrequest").is_some() {
            assert!(text.contains(UUID) && text.contains("Rank: 3"), "{text}");
        }
        check.assert_hits(2);
        extra.assert_hits(0);
    }
}

#[test]
fn merge_status_uses_the_task_id_from_location_only_on_request() {
    let server = MockServer::start();
    let location = server.url(TASK);
    let merge = server.mock(|when, then| {
        when.method(POST).path(MERGE_PATH).json_body(json!({}));
        then.status(202).header("Location", &location);
    });
    let check = server.mock(|when, then| {
        when.method(GET).path(TASK);
        then.status(303).header("Location", "/redirect");
    });
    let redirect = server.mock(|_, then| {
        then.json_body(json!({"task_status":"PENDING"}));
    });
    let pending = read_json(&server, &["pr", "merge", "42"]);
    assert_eq!(
        pending,
        json!({"id":42, "state":"PENDING", "status_url":location})
    );
    check.assert_hits(0);
    let task_id = pending["status_url"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap();
    let output = run_write(
        &server,
        &["pr", "merge-status", "42", "--task-id", task_id],
        "json",
    );
    assert_write_error(&output, "json", 303);
    merge.assert();
    check.assert();
    redirect.assert_hits(0);
}

#[test]
fn merge_status_rejects_errors_and_unconfirmed_results() {
    for (status, body) in [
        (
            400,
            json!({"type":"error","error":{"message":"Left the queue"}}),
        ),
        (403, json!({})),
        (409, json!({})),
        (
            200,
            json!({"type":"error","error":{"message":"[details](https://example.org/private)"}}),
        ),
        (
            200,
            json!({"task_status":"PENDING","error":{"message":"Failed"}}),
        ),
        (
            200,
            json!({"type":"error", "error":{"message":"Left the queue"}}),
        ),
        (200, json!({"task_status":"FAILED"})),
        (200, json!({"task_status":"SUCCESS"})),
        (
            200,
            json!({"task_status":"SUCCESS","merge_result":{"id":42,"state":"OPEN"}}),
        ),
        (
            200,
            json!({"task_status":"SUCCESS","merge_result":{"id":17,"state":"MERGED"}}),
        ),
        (
            202,
            json!({"task_status":"SUCCESS","merge_result":{"id":42,"state":"MERGED"}}),
        ),
    ] {
        let server = MockServer::start();
        let check = server.mock(|when, then| {
            when.method(GET).path(TASK);
            then.status(status).json_body(body.clone());
        });
        for mode in ["text", "json"] {
            let output = run_write(&server, STATUS_ARGS, mode);
            assert_write_error(&output, mode, status);
            let message = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
            assert!(!message.contains("example.org"));
            if body["error"]["message"] == "Left the queue" {
                assert!(message.contains("Left the queue"));
            }
        }
        check.assert_hits(2);
    }
}

#[test]
fn queue_reads_report_failed_pages_and_missing_entries_without_partial_results() {
    let server = MockServer::start();
    let first = server.mock(|when, then| {
        when.method(GET).path(QUEUES);
        then.json_body(
            json!({"values":[{"uuid":UUID,"name":"Release","state":"ACTIVE"}],"next":"/more"}),
        );
    });
    let next = server.mock(|when, then| {
        when.method(GET).path("/more");
        then.status(403)
            .json_body(json!({"error":{"message":"Access denied"}}));
    });
    let missing = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{QUEUES}/%7B{UUID}%7D/queue/42"));
        then.status(404);
    });
    for mode in ["table", "json"] {
        let output = run_write(&server, &["pr", "merge-queue", "list", "--all"], mode);
        assert_write_error(&output, mode, 403);
        assert!(!String::from_utf8_lossy(&output.stdout).contains("Release"));
    }
    for mode in ["text", "json"] {
        let args = [
            "pr",
            "merge-queue",
            "entry",
            "get",
            "42",
            "--queue-uuid",
            UUID,
        ];
        assert_write_error(&run_write(&server, &args, mode), mode, 404);
    }
    first.assert_hits(2);
    next.assert_hits(2);
    missing.assert_hits(2);
}

#[test]
fn queue_reads_reject_malformed_pages_and_unexpected_success_codes() {
    let server = MockServer::start();
    let list = server.mock(|when, then| {
        when.method(GET).path(QUEUES);
        then.json_body(json!({"values":[null]}));
    });
    let entries = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{QUEUES}/%7B{UUID}%7D/queue"));
        then.json_body(json!({"values":[42]}));
    });
    let queue = server.mock(|when, then| {
        when.method(GET).path(format!("{QUEUES}/%7B{UUID}%7D"));
        then.status(202).json_body(json!({"uuid":UUID}));
    });
    let entry = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{QUEUES}/%7B{UUID}%7D/queue/42"));
        then.status(202).json_body(json!({"pullrequest":{"id":42}}));
    });
    for args in [
        &["pr", "merge-queue", "list"][..],
        &["pr", "merge-queue", "entry", "list", "--queue-uuid", UUID],
    ] {
        let output = run_write(&server, args, "json");
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        let failure: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(failure["error"]["code"], "internal_error");
    }
    for args in [
        &["pr", "merge-queue", "get", "--queue-uuid", UUID][..],
        &[
            "pr",
            "merge-queue",
            "entry",
            "get",
            "42",
            "--queue-uuid",
            UUID,
        ],
    ] {
        assert_write_error(&run_write(&server, args, "json"), "json", 202);
    }
    list.assert();
    entries.assert();
    queue.assert();
    entry.assert();
}

#[test]
fn queue_reads_reject_another_queue_or_pull_request() {
    let other = "e77d4788-d467-43a3-a01d-43adba7ae6a7";
    let get = ["pr", "merge-queue", "get", "--queue-uuid", UUID];
    let entry = [
        "pr",
        "merge-queue",
        "entry",
        "get",
        "42",
        "--queue-uuid",
        UUID,
    ];
    for (suffix, args, body) in [
        (
            "",
            &get[..],
            json!({"uuid":other, "name":"Other", "state":"ACTIVE"}),
        ),
        (
            "/queue/42",
            &entry[..],
            json!({"pullrequest":{"id":11},"status":"QUEUED"}),
        ),
        (
            "/queue/42",
            &entry[..],
            json!({"pullrequest":{"id":42},"merge_queue":{"uuid":other},"status":"QUEUED"}),
        ),
    ] {
        let server = MockServer::start();
        let lookup = server.mock(|when, then| {
            when.method(GET)
                .path(format!("{QUEUES}/%7B{UUID}%7D{suffix}"));
            then.json_body(body.clone());
        });
        let output = run_write(&server, args, "json");
        assert_eq!(output.status.code(), Some(1), "{body}: {output:?}");
        let failure: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(failure["error"]["code"], "internal_error");
        lookup.assert();
    }
}

#[test]
fn queues_filter_only_the_first_page_and_preserve_queue_state() {
    let server = MockServer::start();
    let queue = json!({"uuid":UUID,"name":"Release","state":"DRAINING"});
    let other =
        json!({"uuid":"e77d4788-d467-43a3-a01d-43adba7ae6a7","name":"Next","state":"FUTURE"});
    let first = server.mock(|when, then| {
        when.method(GET)
            .path(QUEUES)
            .matches(|req| query_is(req, &[("target_branch", "release/x+y"), ("pagelen", "100")]));
        then.json_body(json!({"values":[queue],"next":"/more?cursor=opaque"}));
    });
    let next = server.mock(|when, then| {
        when.method(GET)
            .path("/more")
            .matches(|req| query_is(req, &[("cursor", "opaque")]));
        then.json_body(json!({"values":[other]}));
    });
    let args = [
        "pr",
        "merge-queue",
        "list",
        "--target-branch",
        "release/x+y",
        "--all",
    ];
    assert_eq!(read_json(&server, &args), json!([queue, other]));
    let output = run_write(&server, &args, "table");
    assert!(output.status.success(), "{output:?}");
    let table = String::from_utf8(output.stdout).unwrap();
    for field in [UUID, "Release", "DRAINING", "FUTURE"] {
        assert!(table.contains(field), "{table}");
    }
    first.assert_hits(2);
    next.assert_hits(2);

    let get = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{QUEUES}/%7B{UUID}%7D"))
            .matches(no_query_or_body);
        then.json_body(queue.clone());
    });
    let braced = format!("{{{UUID}}}");
    let args = ["pr", "merge-queue", "get", "--queue-uuid", &braced];
    assert_eq!(read_json(&server, &args), queue);
    let output = run_write(&server, &args, "text");
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("Release") && text.contains("DRAINING") && text.contains(UUID));
    get.assert_hits(2);
}

#[test]
fn entries_follow_next_and_show_pr_rank_and_status() {
    let server = MockServer::start();
    let path = format!("{QUEUES}/%7B{UUID}%7D/queue");
    let entry = json!({"type":"queued_pullrequest","status":"AWAITING_MERGE","rank":2,
        "merge_queue":{"uuid":UUID},"pullrequest":{"id":42,"title":"Add a widget"}});
    let first = server.mock(|when, then| {
        when.method(GET)
            .path(&path)
            .matches(|req| query_is(req, &[("pagelen", "100")]));
        then.json_body(json!({"values":[],"next":server.url("/entries?after=42")}));
    });
    let next = server.mock(|when, then| {
        when.method(GET)
            .path("/entries")
            .matches(|req| query_is(req, &[("after", "42")]));
        then.json_body(json!({"values":[entry]}));
    });
    let get = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{path}/42"))
            .matches(no_query_or_body);
        then.json_body(entry.clone());
    });
    let list = [
        "pr",
        "merge-queue",
        "entry",
        "list",
        "--queue-uuid",
        UUID,
        "--all",
    ];
    let one = [
        "pr",
        "merge-queue",
        "entry",
        "get",
        "--queue-uuid",
        UUID,
        "--id",
        "42",
    ];
    assert_eq!(read_json(&server, &list), json!([entry]));
    assert_eq!(read_json(&server, &one), entry);
    for (args, mode) in [(&list[..], "table"), (&one[..], "text")] {
        let output = run_write(&server, args, mode);
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        for field in ["42", "AWAITING_MERGE", "Add a widget"] {
            assert!(text.contains(field), "{text}");
        }
        assert!(text.split_whitespace().any(|word| word == "2"), "{text}");
    }
    first.assert_hits(2);
    next.assert_hits(2);
    get.assert_hits(2);
}

#[test]
fn all_rejects_a_list_that_ends_before_the_reported_size() {
    let entries = format!("{QUEUES}/%7B{UUID}%7D/queue");
    for (path, args) in [
        (QUEUES, &["pr", "merge-queue", "list"][..]),
        (
            &entries,
            &["pr", "merge-queue", "entry", "list", "--queue-uuid", UUID],
        ),
    ] {
        let server = MockServer::start();
        let first = server.mock(|when, then| {
            when.method(GET).path(path);
            then.json_body(json!({"values":[{"name":"one"}],"size":3,"next":"/more"}));
        });
        let next = server.mock(|when, then| {
            when.method(GET).path("/more");
            then.json_body(json!({"values":[{"name":"two"}],"size":3}));
        });
        let all = [args, &["--all"]].concat();
        let output = run_write(&server, &all, "json");
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let failure: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(failure["error"]["code"], "internal_error");
        let message = failure["error"]["message"].as_str().unwrap();
        assert!(message.contains("2 of 3"), "{message}");
        let output = run_write(&server, &all, "table");
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty());
        first.assert_hits(2);
        next.assert_hits(2);
        assert_eq!(read_json(&server, args), json!([{"name":"one"}]));
    }
}

#[test]
fn all_accepts_the_final_size_and_ignores_it_for_a_filtered_list() {
    let server = MockServer::start();
    let filtered = server.mock(|when, then| {
        when.method(GET)
            .path(QUEUES)
            .query_param("target_branch", "main");
        then.json_body(json!({"values":[{"name":"one"}],"size":3}));
    });
    let first = server.mock(|when, then| {
        when.method(GET).path(QUEUES);
        then.json_body(json!({"values":[{"name":"one"}],"size":3,"next":"/more"}));
    });
    // An entry left the queue between the pages.
    let next = server.mock(|when, then| {
        when.method(GET).path("/more");
        then.json_body(json!({"values":[{"name":"two"}],"size":2}));
    });
    let list = ["pr", "merge-queue", "list", "--all"];
    assert_eq!(
        read_json(&server, &[&list[..], &["--target-branch", "main"]].concat()),
        json!([{"name":"one"}])
    );
    assert_eq!(
        read_json(&server, &list),
        json!([{"name":"one"},{"name":"two"}])
    );
    filtered.assert();
    first.assert();
    next.assert();
}

#[test]
fn queue_uuids_match_in_any_case() {
    let server = MockServer::start();
    let upper = UUID.to_uppercase();
    let queue = server.mock(|when, then| {
        when.method(GET).path(format!("{QUEUES}/%7B{UUID}%7D"));
        then.json_body(json!({"uuid":format!("{{{upper}}}")}));
    });
    let entry = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{QUEUES}/%7B{UUID}%7D/queue/42"));
        then.json_body(json!({"merge_queue":{"uuid":upper},"pullrequest":{"id":42}}));
    });
    read_json(&server, &["pr", "merge-queue", "get", "--queue-uuid", UUID]);
    read_json(
        &server,
        &[
            "pr",
            "merge-queue",
            "entry",
            "get",
            "42",
            "--queue-uuid",
            UUID,
        ],
    );
    queue.assert();
    entry.assert();
}

#[test]
fn empty_queue_lists_stop_at_the_first_page_by_default() {
    for (path, args) in [
        (QUEUES.to_string(), &["pr", "merge-queue", "list"][..]),
        (
            format!("{QUEUES}/%7B{UUID}%7D/queue"),
            &["pr", "merge-queue", "entry", "list", "--queue-uuid", UUID],
        ),
    ] {
        let server = MockServer::start();
        let empty = server.mock(|when, then| {
            when.method(GET).path(&path).matches(no_query_or_body);
            then.json_body(json!({"values":[],"next":"/ignored"}));
        });
        let extra = server.mock(|_, then| {
            then.status(500);
        });
        assert_eq!(read_json(&server, args), json!([]));
        let output = run_write(&server, args, "table");
        assert!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).starts_with("No "),
            "{output:?}"
        );
        empty.assert_hits(2);
        extra.assert_hits(0);
    }
}

#[test]
fn removal_requires_direct_202_and_never_replays_or_polls() {
    for status in [202, 200, 204, 303, 307, 403, 404] {
        let server = MockServer::start();
        let delete = server.mock(|when, then| {
            when.method(DELETE)
                .path(format!("{QUEUES}/%7B{UUID}%7D/queue/42"))
                .matches(no_query_or_body);
            then.status(status).header("Location", "/redirect");
        });
        let extra = server.mock(|_, then| {
            then.status(202);
        });
        for mode in ["text", "json"] {
            let output = run_write(&server, REMOVE_ARGS, mode);
            if status != 202 {
                assert_write_error(&output, mode, status);
            } else if mode == "json" {
                assert!(output.status.success(), "{output:?}");
                assert_eq!(
                    serde_json::from_slice::<Value>(&output.stdout).unwrap(),
                    json!({"id":42,"queue_uuid":UUID,"state":"PENDING"})
                );
            } else {
                assert!(output.status.success(), "{output:?}");
                assert_eq!(
                    String::from_utf8(output.stdout).unwrap(),
                    format!("Removal pending for PR #42 from merge queue {UUID}\n")
                );
            }
        }
        delete.assert_hits(2);
        extra.assert_hits(0);
    }
}

#[test]
fn invalid_selectors_and_conflicts_send_no_requests() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let mut invalid = vec![
        vec!["pr", "merge-status", "--task-id", "job"],
        vec!["pr", "merge-status", "0", "--task-id", "job"],
        vec!["pr", "merge-queue", "list", "--target-branch", " "],
        vec!["pr", "merge-queue", "entry", "remove", "--queue-uuid", UUID],
    ];
    for id in [
        "",
        "0",
        "+42",
        "abc",
        "18446744073709551616",
        "../42",
        r"42\..",
    ] {
        invalid.push(vec![
            "pr",
            "merge-queue",
            "entry",
            "remove",
            "--queue-uuid",
            UUID,
            id,
        ]);
    }
    for task_id in [
        "",
        ".",
        "..",
        r"..\x",
        "a/b",
        "a?b",
        "a#b",
        "%2f",
        "https://example.org/42",
    ] {
        invalid.push(vec!["pr", "merge-status", "42", "--task-id", task_id]);
    }
    for queue in [
        "",
        "not-a-uuid",
        "d883ebdf87eb448d98db39119936e494",
        "{d883ebdf-87eb-448d-98db-39119936e494",
        "../foo",
        r"..\x",
        "a?b",
        "a#b",
        "%2F",
    ] {
        invalid.push(vec![
            "pr",
            "merge-queue",
            "entry",
            "remove",
            "42",
            "--queue-uuid",
            queue,
        ]);
    }
    for args in invalid {
        let output = run_write(&server, &args, "json");
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap()["error"]["code"],
            "invalid_input"
        );
    }
    for args in [
        &["pr", "merge-status", "42"][..],
        &["pr", "merge-queue", "get"],
        &["pr", "merge-queue", "entry", "remove", "42"],
        &[REMOVE_ARGS, &["--id", "42"]].concat(),
        &[REMOVE_ARGS, &["--workspace", "other"]].concat(),
        &[REMOVE_ARGS, &["--target-branch", "main"]].concat(),
        &["pr", "merge-status", "42", "--task-id", "job", "--id", "42"],
    ] {
        let output = run_write(&server, args, "json");
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
    }
    for args in [STATUS_ARGS, REMOVE_ARGS, &["pr", "merge-queue", "list"]] {
        let output = run_write(&server, args, "xml");
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("unsupported output format"));
    }
    any.assert_hits(0);
}

#[test]
fn merge_help_and_completions_include_nested_commands_and_selectors() {
    let checks: &[(&[&str], &[&str])] = &[
        (&["pr"], &["merge-status", "merge-queue"]),
        (&["pr", "--help"], &["merge-status", "merge-queue"]),
        (
            &["pr", "merge-status", "--help"],
            &["--task-id", "expired", "PENDING"],
        ),
        (&["pr", "merge-queue"], &["list", "get", "entry"]),
        (
            &["pr", "merge-queue", "list", "--help"],
            &["--target-branch", "--all"],
        ),
        (&["pr", "merge-queue", "entry"], &["list", "get", "remove"]),
        (
            &["pr", "merge-queue", "entry", "remove", "--help"],
            &["--id", "--queue-uuid", "202", "pending"],
        ),
    ];
    for (args, expected) in checks {
        let output = bb_command().args(*args).output().unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        let help = String::from_utf8(output.stdout).unwrap();
        for word in *expected {
            assert!(help.contains(word), "{args:?} missing {word}");
        }
    }
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let output = bb_command().args(["completion", shell]).output().unwrap();
        assert!(output.status.success());
        let script = String::from_utf8(output.stdout)
            .unwrap()
            .replace("-l ", "--");
        for word in [
            "merge-status",
            "merge-queue",
            "entry",
            "remove",
            "--task-id",
            "--queue-uuid",
            "--target-branch",
        ] {
            assert!(
                script
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
                    .any(|w| w == word),
                "{shell} missing {word}"
            );
        }
    }
}
