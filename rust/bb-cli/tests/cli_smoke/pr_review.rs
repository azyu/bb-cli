use super::*;
use serde_json::Value;

const COMMENTS: &str = "/2.0/repositories/acme/widgets/pullrequests/42/comments";
const TASKS: &str = "/2.0/repositories/acme/widgets/pullrequests/42/tasks";

fn run(server: &MockServer, args: &[&str]) -> std::process::Output {
    let (_temp, config) = report_config(server);
    bb_command()
        .args(["-R", "acme/widgets", "pr"])
        .args(args)
        .env("BB_CONFIG_PATH", config)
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
fn comment_accepts_global_file_and_each_side_of_the_diff() {
    let path = "src/a b#1.rs";
    for (flags, inline) in [
        (&[][..], None),
        (&["--path", path], Some(json!({"path":path}))),
        (
            &["--path", path, "--from", "1"],
            Some(json!({"path":path,"from":1})),
        ),
        (
            &["--path", path, "--to", "27"],
            Some(json!({"path":path,"to":27})),
        ),
    ] {
        let server = MockServer::start();
        let mut body = json!({"content":{"raw":"Check this"}});
        if let Some(inline) = inline {
            body["inline"] = inline;
        }
        let mut created = body.clone();
        created["id"] = json!(7);
        let comment = server.mock(|when, then| {
            when.method(POST).path(COMMENTS).json_body(body.clone());
            then.status(201).json_body(created.clone());
        });
        let mut args = vec!["comment", "42", "--body", "Check this", "--output", "json"];
        args.extend_from_slice(flags);
        let value: Value = serde_json::from_str(&success(&server, &args)).unwrap();
        assert_eq!(value, created);
        comment.assert();
    }
}

#[test]
fn pagination_uses_different_first_page_sizes_for_activity_and_comments() {
    for (command, size) in [("activity", "50"), ("comments", "100")] {
        let server = MockServer::start();
        let path = format!("/2.0/repositories/acme/widgets/pullrequests/42/{command}");
        let default = server.mock(|when, then| {
            when.method(GET).path(&path).matches(|r| query_is(r, &[]));
            then.json_body(json!({"values":[], "next":"?cursor=more"}));
        });
        let first = server.mock(|when, then| {
            when.method(GET)
                .path(&path)
                .query_param("pagelen", size)
                .query_param("sort", "-created_on");
            then.json_body(json!({"values":[{"id":2}], "next":"?cursor=more"}));
        });
        let next = server.mock(|when, then| {
            when.method(GET)
                .path(&path)
                .matches(|r| query_is(r, &[("cursor", "more")]));
            then.json_body(json!({"values":[{"id":1}]}));
        });
        let single = success(&server, &[command, "42", "--output", "json"]);
        assert_eq!(serde_json::from_str::<Value>(&single).unwrap(), json!([]));
        let all = success(
            &server,
            &[
                command,
                "42",
                "--all",
                "--sort=-created_on",
                "--output",
                "json",
            ],
        );
        assert_eq!(
            serde_json::from_str::<Value>(&all).unwrap(),
            json!([{"id":2},{"id":1}])
        );
        default.assert();
        first.assert();
        next.assert();
    }
}

#[test]
fn task_list_defaults_to_one_page_and_follows_opaque_next_with_all() {
    let server = MockServer::start();
    let task =
        json!({"id":91,"state":"UNRESOLVED","comment":{"id":7},"content":{"raw":"Fix\nthis"}});
    let first = server.mock(|when, then| {
        when.method(GET).path(TASKS).matches(|r| query_is(r, &[]));
        then.json_body(json!({"values":[task],"next":"/cursor?key=abc"}));
    });
    let filtered = server.mock(|when, then| {
        when.method(GET).path(TASKS).matches(|r| {
            query_is(
                r,
                &[
                    ("q", "state=\"UNRESOLVED\""),
                    ("sort", "-created_on"),
                    ("fields", "values.id,next"),
                    ("pagelen", "100"),
                ],
            )
        });
        then.json_body(json!({"values":[{"id":91}],"next":"/cursor?key=abc"}));
    });
    let next = server.mock(|when, then| {
        when.method(GET)
            .path("/cursor")
            .matches(|r| query_is(r, &[("key", "abc"), ("fields", "values.id,next")]));
        then.json_body(json!({"values":[{"id":92}]}));
    });
    let table = success(&server, &["task", "list", "42"]);
    assert_eq!(
        table.split_whitespace().collect::<Vec<_>>(),
        [
            "ID",
            "STATE",
            "COMMENT",
            "CONTENT",
            "91",
            "UNRESOLVED",
            "7",
            "Fix",
            "this"
        ]
    );
    first.assert();
    next.assert_hits(0);
    let all = success(
        &server,
        &[
            "task",
            "list",
            "--id",
            "42",
            "--q",
            "state=\"UNRESOLVED\"",
            "--sort=-created_on",
            "--fields",
            "values.id,next",
            "--all",
            "--output",
            "json",
        ],
    );
    assert_eq!(
        serde_json::from_str::<Value>(&all).unwrap(),
        json!([{"id":91},{"id":92}])
    );
    filtered.assert();
    next.assert();
}

#[test]
fn task_create_links_a_comment_and_get_shows_the_full_task() {
    let server = MockServer::start();
    let task = json!({"id":91,"state":"UNRESOLVED","comment":{"id":7},
        "content":{"raw":"Fix this\nThen retest"},"links":{"html":{"href":"https://example.test/task/91"}}});
    let create = server.mock(|when, then| {
        when.method(POST).path(TASKS).json_body(json!({
            "content":{"raw":"Fix this\nThen retest"},"comment":{"id":7}
        }));
        then.status(201).json_body(task.clone());
    });
    let get = server.mock(|when, then| {
        when.method(GET).path(format!("{TASKS}/91"));
        then.json_body(task.clone());
    });
    let created = success(
        &server,
        &[
            "task",
            "create",
            "--id",
            "42",
            "--content",
            "Fix this\nThen retest",
            "--comment-id",
            "7",
            "--output",
            "json",
        ],
    );
    assert_eq!(serde_json::from_str::<Value>(&created).unwrap(), task);
    let text = success(&server, &["task", "get", "42", "--task-id", "91"]);
    for detail in [
        "Task #91",
        "UNRESOLVED",
        "Comment: #7",
        "Fix this\nThen retest",
        "https://example.test/task/91",
    ] {
        assert!(text.contains(detail), "{text}");
    }
    create.assert();
    get.assert();
}

#[test]
fn task_get_preserves_partial_responses_and_rejects_a_different_task() {
    let server = MockServer::start();
    let partial = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{TASKS}/91"))
            .matches(|r| query_is(r, &[("fields", "state")]));
        then.json_body(json!({"state":"RESOLVED"}));
    });
    let wrong = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{TASKS}/91"))
            .matches(|r| query_is(r, &[]));
        then.json_body(json!({"id":92, "state":"UNRESOLVED"}));
    });
    let args = &["task", "view", "42", "--task-id=91", "--output=json"][..];
    let value = success(&server, &[args, &["--fields=state"]].concat());
    assert_eq!(
        serde_json::from_str::<Value>(&value).unwrap(),
        json!({"state":"RESOLVED"})
    );
    assert_write_error(&run(&server, args), "json", 200);
    partial.assert();
    wrong.assert();
}

#[test]
fn task_list_does_not_print_partial_results_after_a_bad_page() {
    let server = MockServer::start();
    let first = server.mock(|when, then| {
        when.method(GET).path(TASKS);
        then.json_body(json!({"values":[{"id":91}],"next":"/more"}));
    });
    let next = server.mock(|when, then| {
        when.method(GET).path("/more");
        then.json_body(json!({"values":[null]}));
    });
    let output = run(&server, &["task", "list", "42", "--all", "--output=json"]);
    assert_eq!(output.status.code(), Some(1));
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["error"]["code"], "internal_error");
    first.assert();
    next.assert();
}

#[test]
fn task_writes_omit_unselected_fields_and_normalize_state() {
    let server = MockServer::start();
    let create = server.mock(|when, then| {
        when.method(POST)
            .path(TASKS)
            .json_body(json!({"content":{"raw":"Review"}}));
        then.status(201)
            .json_body(json!({"id":91,"state":"UNRESOLVED"}));
    });
    let text = success(&server, &["task", "create", "42", "--content", "Review"]);
    assert!(text.contains("Created task #91 on PR #42"));
    create.assert();
    for (changes, body) in [
        (&["--state", "resolved"][..], json!({"state":"RESOLVED"})),
        (
            &["--content", "  Code\n"],
            json!({"content":{"raw":"  Code\n"}}),
        ),
        (
            &["--content", "Retest", "--state", "UNRESOLVED"],
            json!({"content":{"raw":"Retest"},"state":"UNRESOLVED"}),
        ),
    ] {
        let mut updated = body.clone();
        updated["id"] = json!(91);
        let update = server.mock(|when, then| {
            when.method(PUT)
                .path(format!("{TASKS}/91"))
                .json_body(body.clone());
            then.json_body(updated.clone());
        });
        let mut args = vec![
            "task",
            "update",
            "42",
            "--task-id",
            "91",
            "--output",
            "json",
        ];
        args.extend_from_slice(changes);
        let value: Value = serde_json::from_str(&success(&server, &args)).unwrap();
        assert_eq!(value, updated);
        update.assert();
    }
}

#[test]
fn unconfirmed_writes_do_not_report_success() {
    let server = MockServer::start();
    let post = server.mock(|when, then| {
        when.method(POST).path(TASKS);
        then.status(201).json_body(json!({"state":"UNRESOLVED"}));
    });
    let put = server.mock(|when, then| {
        when.method(PUT).path(format!("{TASKS}/91"));
        then.json_body(json!({"id":92, "state":"RESOLVED"}));
    });
    let create = run(
        &server,
        &["task", "create", "42", "--content=Fix", "--output=json"],
    );
    assert_write_error(&create, "json", 201);
    let update = run(
        &server,
        &["task", "edit", "42", "--task-id=91", "--state=RESOLVED"],
    );
    assert_write_error(&update, "text", 200);
    post.assert();
    put.assert();
}

#[test]
fn task_writes_confirm_the_requested_state_and_comment_link() {
    for (args, method, path, status, bodies) in [
        (
            &[
                "pr",
                "task",
                "update",
                "42",
                "--task-id=91",
                "--state=resolved",
            ][..],
            "PUT",
            format!("{TASKS}/91"),
            200,
            [json!({"id":91,"state":"UNRESOLVED"}), json!({"id":91})],
        ),
        (
            &[
                "pr",
                "task",
                "create",
                "42",
                "--content=Fix",
                "--comment-id=7",
            ],
            "POST",
            TASKS.to_owned(),
            201,
            [json!({"id":91,"comment":{"id":8}}), json!({"id":91})],
        ),
    ] {
        for body in bodies {
            let server = MockServer::start();
            let write = server.mock(|when, then| {
                when.method(method).path(&path);
                then.status(status).json_body(body);
            });
            for mode in ["text", "json"] {
                let output = run_write(&server, args, mode);
                assert_write_error(&output, mode, status);
                let message = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
                assert!(
                    message.contains("task #91") && message.contains("before retrying"),
                    "{message}"
                );
            }
            write.assert_hits(2);
        }
    }
}

#[test]
fn review_writes_reject_redirects_without_following_them() {
    let cases: [(&[&str], _, _, _); 5] = [
        (
            &["pr", "comment", "42", "--content=Fix", "--path=a"],
            "POST",
            COMMENTS.to_owned(),
            201,
        ),
        (
            &["pr", "task", "create", "42", "--content=Fix"],
            "POST",
            TASKS.to_owned(),
            201,
        ),
        (
            &[
                "pr",
                "task",
                "update",
                "42",
                "--task-id=91",
                "--state=RESOLVED",
            ],
            "PUT",
            format!("{TASKS}/91"),
            200,
        ),
        (
            &["pr", "comment-delete", "42", "--comment-id=7"],
            "DELETE",
            format!("{COMMENTS}/7"),
            204,
        ),
        (
            &["pr", "task", "delete", "42", "--task-id=91"],
            "DELETE",
            format!("{TASKS}/91"),
            204,
        ),
    ];
    for (args, method, path, target_status) in cases {
        for status in [301, 302, 303, 307, 308] {
            for mode in ["text", "json"] {
                let server = MockServer::start();
                let original = server.mock(|when, then| {
                    when.method(method).path(&path);
                    then.status(status).header("location", "/unrelated");
                });
                let unexpected = server.mock(|_, then| {
                    let then = then.status(target_status);
                    if target_status != 204 {
                        then.json_body(json!({"id":91, "state":"UNRESOLVED"}));
                    }
                });
                let output = run_write(&server, args, mode);
                assert_write_error(&output, mode, status);
                original.assert();
                unexpected.assert_hits(0);
            }
        }
    }
}

#[test]
fn task_get_follows_same_origin_redirects() {
    let server = MockServer::start();
    let redirect = server.mock(|when, then| {
        when.method(GET).path(format!("{TASKS}/91"));
        then.status(303).header("location", "/task");
    });
    let task = json!({"id":91, "state":"UNRESOLVED"});
    let target = server.mock(|when, then| {
        when.method(GET).path("/task");
        then.json_body(task.clone());
    });
    let output = success(
        &server,
        &["task", "get", "42", "--task-id=91", "--output=json"],
    );
    assert_eq!(serde_json::from_str::<Value>(&output).unwrap(), task);
    redirect.assert();
    target.assert();
}

#[test]
fn deletion_reports_the_pr_and_nested_id() {
    for (args, path, text, envelope) in [
        (
            &["pr", "comment-delete", "42", "--comment-id", "7"][..],
            format!("{COMMENTS}/7"),
            "Deleted comment #7 on PR #42\n",
            json!({"id":42,"comment_id":7,"action":"Deleted comment","ok":true}),
        ),
        (
            &["pr", "task", "delete", "--id", "42", "--task-id", "91"],
            format!("{TASKS}/91"),
            "Deleted task #91 on PR #42\n",
            json!({"id":42,"task_id":91,"action":"Deleted task","ok":true}),
        ),
    ] {
        let server = MockServer::start();
        let delete = server.mock(|when, then| {
            when.method(DELETE)
                .path(&path)
                .matches(|r| query_is(r, &[]));
            then.status(204);
        });
        let output = run_write(&server, args, "text");
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, text.as_bytes());
        let output = run_write(&server, args, "json");
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            envelope
        );
        delete.assert_hits(2);
    }
}

#[test]
fn rejects_invalid_review_inputs_before_http() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let invalid: &[&[&str]] = &[
        &["comment", "42", "--content", "x", "--path", " "],
        &["comment", "42", "--content", "x", "--path", "../file"],
        &["comment", "42", "--content", "x", "--parent", "0"],
        &["comment", "42", "--content", "x", "--parent", " "],
        &["comment-delete", "42"],
        &["comment-delete", "42", "--comment-id", "0"],
        &["comment-delete", "42", "--comment-id", "+7"],
        &["comment-delete", "42", "--comment-id", "7/resolve"],
        &["task", "list", "0"],
        &["task", "list", "42", "--all", "--fields", "values.id"],
        &["task", "get", "42"],
        &["task", "get", "42", "--task-id", ".."],
        &["task", "delete", "42", "--task-id", "0"],
        &["task", "delete", "42", "--task-id", "91?x=1"],
        &["task", "create", "42", "--content", "   "],
        &[
            "task",
            "create",
            "42",
            "--content",
            "x",
            "--comment-id",
            "0",
        ],
        &["task", "update", "42", "--task-id", "91"],
        &["task", "update", "42", "--task-id", "91", "--state", "OPEN"],
        &[
            "task",
            "update",
            "42",
            "--task-id",
            "91",
            "--state",
            "RESOLVED",
            "--content",
            " ",
        ],
    ];
    for &args in invalid {
        let output = run(&server, &[args, &["--output", "json"]].concat());
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        assert!(output.stderr.is_empty());
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["error"]["code"], "invalid_input", "{args:?}: {value}");
    }
    let conflicts: &[&[&str]] = &[
        &["comment", "42", "--content", "x", "--from", "1"],
        &["comment", "42", "--content", "x", "--to", "1"],
        &[
            "comment",
            "42",
            "--content",
            "x",
            "--path",
            "a",
            "--from",
            "0",
        ],
        &["comment", "42", "--content", "x", "--path", "a", "--to=-1"],
        &[
            "comment",
            "42",
            "--content",
            "x",
            "--path",
            "a",
            "--from",
            "1",
            "--to",
            "2",
        ],
        &[
            "comment",
            "42",
            "--content",
            "x",
            "--path",
            "a",
            "--parent",
            "7",
        ],
        &["task", "list", "42", "--id", "43"],
        &[
            "task",
            "create",
            "42",
            "--content",
            "x",
            "--state",
            "RESOLVED",
        ],
        &[
            "task",
            "update",
            "42",
            "--task-id",
            "91",
            "--comment-id",
            "7",
        ],
        &[
            "task",
            "get",
            "42",
            "--task-id",
            "91",
            "--workspace",
            "acme",
        ],
    ];
    for args in conflicts {
        let output = run(&server, args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty());
    }
    any.assert_hits(0);
}

#[test]
fn rejects_unexpected_statuses_and_reports_http_failures() {
    let cases: [(&[&str], _, _, _); 8] = [
        (
            &["pr", "comment", "42", "--content", "x", "--path", "a"],
            POST,
            "comments",
            200,
        ),
        (
            &["pr", "task", "create", "42", "--content", "x"],
            POST,
            "tasks",
            200,
        ),
        (
            &["pr", "task", "get", "42", "--task-id", "91"],
            GET,
            "tasks/91",
            404,
        ),
        (
            &[
                "pr",
                "task",
                "update",
                "42",
                "--task-id",
                "91",
                "--state",
                "RESOLVED",
            ],
            PUT,
            "tasks/91",
            202,
        ),
        (
            &["pr", "task", "delete", "42", "--task-id", "91"],
            DELETE,
            "tasks/91",
            200,
        ),
        (
            &["pr", "comment-delete", "42", "--comment-id", "7"],
            DELETE,
            "comments/7",
            200,
        ),
        (
            &["pr", "task", "delete", "42", "--task-id", "91"],
            DELETE,
            "tasks/91",
            403,
        ),
        (
            &["pr", "comment-delete", "42", "--comment-id", "7"],
            DELETE,
            "comments/7",
            404,
        ),
    ];
    for (args, method, path, status) in cases {
        let server = MockServer::start();
        let mock = server.mock(|when, then| {
            when.method(method).path(format!(
                "/2.0/repositories/acme/widgets/pullrequests/42/{path}"
            ));
            then.status(status)
                .json_body(json!({"id":91,"error":{"message":"review failure"}}));
        });
        for mode in ["text", "json"] {
            let output = run_write(&server, args, mode);
            assert_write_error(&output, mode, status);
        }
        mock.assert_hits(2);
    }
}

#[test]
fn review_help_skill_and_completions_include_the_review_commands() {
    let stdout = |args: &[&str]| {
        let output = bb_command().args(args).output().unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    for args in [&["pr"][..], &["pr", "--help"]] {
        let help = stdout(args);
        assert!(help.contains("comment-delete"));
        assert!(help.contains("task"));
    }
    let comment = stdout(&["pr", "comment", "--help"]);
    for flag in ["--path", "--from", "--to", "--parent"] {
        assert!(comment.contains(flag));
    }
    let skill = stdout(&["skill"]);
    for args in [&["pr", "task"][..], &["pr", "task", "--help"]] {
        let help = stdout(args);
        for action in ["list", "get", "create", "update", "delete"] {
            assert!(help.split_whitespace().any(|word| word == action));
            assert!(skill.contains(&format!("`task {action}`")));
        }
    }
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let script = stdout(&["completion", shell]);
        let words: Vec<_> = script
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .map(|word| word.trim_start_matches('-'))
            .collect();
        for word in [
            "comment-delete",
            "task",
            "task-id",
            "comment-id",
            "path",
            "from",
            "to",
            "RESOLVED",
            "UNRESOLVED",
        ] {
            assert!(words.contains(&word), "{shell} omits {word}");
        }
    }
}
