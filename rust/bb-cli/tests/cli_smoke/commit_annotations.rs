use super::*;
use serde_json::Value;
use std::process::Output;

const REPORT: &str = "pr-risk-tier-trial";
const ID: &str = "lint-42";
const ITEM: &[&str] = &["--annotation-id", ID];
const PUT_ARGS: &[&str] = &["--annotation-id", ID, "--input", "-"];
const BULK_ARGS: &[&str] = &["--input", "-"];

fn run(server: &MockServer, action: &str, args: &[&str], stdin: &str, json: bool) -> Output {
    let (temp, config) = report_config(server);
    let mut cmd = AssertCommand::from_std(bb_command());
    cmd.current_dir(temp.path())
        .env("BB_CONFIG_PATH", config)
        .args([
            "-R",
            "acme/widgets",
            "commit",
            "report",
            "annotation",
            action,
        ])
        .args(["--commit", "110daa97", "--id", REPORT])
        .args(args)
        .write_stdin(stdin.as_bytes())
        .timeout(Duration::from_secs(30));
    if json {
        cmd.args(["--output", "json"]);
    }
    cmd.output().unwrap()
}

fn success(output: Output) -> String {
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn json_output(output: Output) -> Value {
    serde_json::from_str(&success(output)).unwrap()
}

fn finding() -> Value {
    json!({
        "annotation_type": "BUG", "summary": "Check the return value",
        "severity": "HIGH", "result": "FAILED", "path": "src/a b.rs", "line": 42,
        "details": "Keep both\nlines", "link": "https://example.org/lint/42"
    })
}

#[test]
fn list_defaults_to_one_page_and_renders_report_file_and_line_findings() {
    let server = MockServer::start();
    let rows = json!([
        {"external_id": ID, "uuid": "{first}", "annotation_type":"BUG", "severity":"HIGH",
         "summary":"Check the return value", "path":"src/a b.rs", "line":42, "extra": true},
        {"uuid": "{second}", "path":"src/lib.rs", "line":0, "summary":"File check"},
        {"external_id":"whole-report", "summary":"Report check"}
    ]);
    let first = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{REPORT_PATH}/annotations"))
            .header("authorization", "Bearer token-123")
            .matches(|req| {
                query_is(req, &[]) && req.body.as_deref().unwrap_or_default().is_empty()
            });
        then.json_body(json!({"values":rows, "next":"/unused"}));
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    let table = success(run(&server, "list", &[], "", false));
    for field in [
        ID,
        "BUG",
        "HIGH",
        "src/a b.rs:42",
        "Check the return value",
        "{second}",
        "src/lib.rs",
        "whole-report",
    ] {
        assert!(table.contains(field), "{table}");
    }
    assert!(!table.contains("{first}") && !table.contains("src/lib.rs:0"));
    assert_eq!(json_output(run(&server, "list", &[], "", true)), rows);
    first.assert_hits(2);
    extra.assert_hits(0);
}

#[test]
fn list_follows_opaque_next_with_fields_without_sending_credentials_elsewhere() {
    let server = MockServer::start();
    let first = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{REPORT_PATH}/annotations"))
            .matches(|req| {
                query_is(
                    req,
                    &[("fields", "values.summary,next"), ("pagelen", "100")],
                )
            });
        then.json_body(
            json!({"values":[{"summary":"first"}], "next":server.url("/cursor?pos=a%2Fb%2B9")}),
        );
    });
    let next = server.mock(|when, then| {
        when.method(GET)
            .path("/cursor")
            .matches(|req| query_is(req, &[("pos", "a/b+9"), ("fields", "values.summary,next")]));
        then.json_body(json!({"values":[{"summary":"second"}]}));
    });
    assert_eq!(
        json_output(run(
            &server,
            "list",
            &["--all", "--fields", "values.summary,next"],
            "",
            true
        )),
        json!([{"summary":"first"},{"summary":"second"}])
    );
    first.assert();
    next.assert();
    let other = MockServer::start();
    let foreign = other.mock(|_, then| {
        then.status(500);
    });
    let redirect = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{REPORT_PATH}/annotations"))
            .matches(|req| query_is(req, &[("pagelen", "100")]));
        then.json_body(json!({"values":[{"external_id":ID}],"next":other.url("/stolen")}));
    });
    let output = run(&server, "list", &["--all"], "", false);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    redirect.assert();
    foreign.assert_hits(0);
}

#[test]
fn all_pages_work_when_bitbucket_links_to_the_plural_commits_path() {
    const FIELDS: &str = "values.external_id,next";
    let sha = "110daa97".repeat(5);
    for collection in ["reports", "reports/pr-risk-tier-trial/annotations"] {
        let server = MockServer::start();
        let first = server.mock(|when, then| {
            when.method(GET)
                .path(format!(
                    "/2.0/repositories/acme/widgets/commit/110daa97/{collection}"
                ))
                .matches(|req| query_is(req, &[("fields", FIELDS), ("pagelen", "100")]));
            then.json_body(json!({
                "values":[{"external_id":"one"}],
                "next":server.url(format!(
                    "/2.0/repositories/acme/widgets/commits/{sha}/{collection}?page=2&pagelen=100"
                ))
            }));
        });
        let second = server.mock(|when, then| {
            when.method(GET)
                .path(format!(
                    "/2.0/repositories/acme/widgets/commit/{sha}/{collection}"
                ))
                .matches(|req| {
                    query_is(
                        req,
                        &[("page", "2"), ("pagelen", "100"), ("fields", FIELDS)],
                    )
                });
            then.json_body(json!({"values":[{"external_id":"two"}]}));
        });
        let output = if collection == "reports" {
            let (_temp, config) = report_config(&server);
            bb_command()
                .env("BB_CONFIG_PATH", config)
                .args(["commit", "report", "list", "-R", "acme/widgets"])
                .args(["--commit", "110daa97", "--all", "--output", "json"])
                .args(["--fields", FIELDS])
                .output()
                .unwrap()
        } else {
            run(&server, "list", &["--all", "--fields", FIELDS], "", true)
        };
        assert_eq!(
            json_output(output),
            json!([{"external_id":"one"}, {"external_id":"two"}])
        );
        first.assert();
        second.assert();
    }
}

#[test]
fn get_and_put_keep_the_report_and_annotation_ids_separate() {
    let server = MockServer::start();
    let mut saved = finding();
    saved["external_id"] = json!(ID);
    saved["uuid"] = json!("{generated}");
    let get = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{REPORT_PATH}/annotations/{ID}"))
            .matches(|req| query_is(req, &[("fields", "summary,path,line")]));
        then.json_body(json!({"summary":"Partial","path":"docs/x.md","line":1}));
    });
    let put = server.mock(|when, then| {
        when.method(PUT)
            .path(format!("{REPORT_PATH}/annotations/{ID}"))
            .header("content-type", "application/json")
            .matches(|req| query_is(req, &[]))
            .json_body(finding());
        then.json_body(saved.clone());
    });
    let text = success(run(
        &server,
        "get",
        &["--annotation-id", ID, "--fields", "summary,path,line"],
        "",
        false,
    ));
    assert!(
        text.contains(ID) && text.contains("Partial") && text.contains("docs/x.md:1"),
        "{text}"
    );
    assert_eq!(
        json_output(run(&server, "put", PUT_ARGS, &finding().to_string(), true)),
        saved
    );
    get.assert();
    put.assert();
}

#[test]
fn bulk_posts_a_bare_array_from_a_file_and_accepts_one_to_one_hundred_items() {
    for count in [1, 100] {
        let server = MockServer::start();
        let batch: Vec<_> = (0..count)
            .map(|i| {
                json!({
                    "external_id": format!("issue-{i}"), "annotation_type":"CODE_SMELL",
                    "summary":format!("Item {i}"), "title":"Lint", "custom": i
                })
            })
            .collect();
        let mut saved = batch.clone();
        saved.reverse();
        saved[0]["uuid"] = json!("{generated}");
        let post = server.mock(|when, then| {
            when.method(POST)
                .path(format!("{REPORT_PATH}/annotations"))
                .header("content-type", "application/json")
                .matches(|req| query_is(req, &[]))
                .json_body(json!(batch));
            then.json_body(json!(saved));
        });
        let temp = tempdir().unwrap();
        let file = temp.path().join("findings.json");
        fs::write(&file, serde_json::to_vec(&batch).unwrap()).unwrap();
        let output = run(
            &server,
            "bulk",
            &["--input", file.to_str().unwrap()],
            "",
            true,
        );
        assert_eq!(json_output(output), json!(saved));
        post.assert();
    }
}

#[test]
fn uuid_selectors_work_with_external_ids_and_file_level_annotations() {
    let server = MockServer::start();
    let uuid = "fab72d90-a1bf-4e71-9c41-be63797a5801";
    let path = format!("{REPORT_PATH}/annotations/%7B{uuid}%7D");
    let annotation = json!({
        "external_id": ID, "uuid": uuid, "path": "한글/파일.rs", "summary":"  File check  ",
        "annotation_type":"VULNERABILITY", "result":"IGNORED", "severity":"CRITICAL"
    });
    let put = server.mock(|when, then| {
        when.method(PUT).path(&path).json_body(annotation.clone());
        then.json_body(annotation.clone());
    });
    let get = server.mock(|when, then| {
        when.method(GET)
            .path(&path)
            .matches(|req| query_is(req, &[]));
        then.json_body(annotation.clone());
    });
    let temp = tempdir().unwrap();
    let file = temp.path().join("finding.json");
    fs::write(&file, annotation.to_string()).unwrap();
    let id = format!("{{{uuid}}}");
    let text = success(run(
        &server,
        "put",
        &["--annotation-id", &id, "--input", file.to_str().unwrap()],
        "",
        false,
    ));
    assert!(
        text.contains("Saved annotation") && text.contains("한글/파일.rs"),
        "{text}"
    );
    assert_eq!(
        json_output(run(&server, "get", &["--annotation-id", &id], "", true)),
        annotation
    );
    put.assert();
    get.assert();
}

#[test]
fn bulk_accepts_stdin_and_reports_the_saved_count_in_text() {
    let server = MockServer::start();
    let batch = json!([{"external_id":ID,"annotation_type":"BUG","summary":"Report check"}]);
    let post = server.mock(|when, then| {
        when.method(POST)
            .path(format!("{REPORT_PATH}/annotations"))
            .json_body(batch.clone());
        then.json_body(json!([{"uuid":"{generated}"}]));
    });
    let text = success(run(&server, "bulk", BULK_ARGS, &batch.to_string(), false));
    assert_eq!(
        text,
        format!("Saved 1 annotation on report {REPORT} on commit 110daa97\n")
    );
    post.assert();
}

#[test]
fn delete_requires_a_direct_204_and_reports_both_ids() {
    let server = MockServer::start();
    let delete = server.mock(|when, then| {
        when.method(DELETE)
            .path(format!("{REPORT_PATH}/annotations/{ID}"))
            .matches(|req| {
                query_is(req, &[]) && req.body.as_deref().unwrap_or_default().is_empty()
            });
        then.status(204);
    });
    assert_eq!(
        json_output(run(&server, "delete", ITEM, "", true)),
        json!({"commit":"110daa97","id":REPORT,"annotation_id":ID,"action":"deleted","ok":true})
    );
    let text = success(run(&server, "delete", ITEM, "", false));
    assert!(
        text.contains(REPORT) && text.contains(ID) && text.contains("110daa97"),
        "{text}"
    );
    delete.assert_hits(2);
}

#[test]
fn invalid_ids_and_flags_never_send_a_request() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    for bad in [
        "",
        ".",
        "..",
        "a/b",
        r"..\..\widgets",
        "%2e%2e",
        "a?x",
        "a#x",
        "a b",
        "bad?key=private-marker",
    ] {
        for (report, annotation) in [(bad, ID), (REPORT, bad)] {
            let output = run_write(
                &server,
                &[
                    "commit",
                    "report",
                    "annotation",
                    "delete",
                    "--commit",
                    "110daa97",
                    "--id",
                    report,
                    "--annotation-id",
                    annotation,
                ],
                "json",
            );
            assert_eq!(output.status.code(), Some(1), "{output:?}");
            let error: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(error["error"]["code"], "invalid_input");
            assert!(!error.to_string().contains("private-marker"));
            assert!(output.stderr.is_empty());
        }
    }
    for (cmd, flags, code) in [
        ("put", ITEM, 2),
        ("bulk", ITEM, 2),
        ("get", &[], 2),
        ("delete", &[], 2),
        ("list", &["--all", "--fields", "values.uuid"], 1),
        ("list", ITEM, 2),
        ("list", &["--workspace", "other"], 2),
        (
            "put",
            &["--annotation-id", ID, "--input", "-", "--output", "table"],
            1,
        ),
    ] {
        let output = run(&server, cmd, flags, &finding().to_string(), false);
        assert_eq!(
            output.status.code(),
            Some(code),
            "{cmd} {flags:?} {output:?}"
        );
        assert!(output.stdout.is_empty());
    }
    let output = run_write(
        &server,
        &[
            "commit",
            "report",
            "annotation",
            "list",
            "--commit",
            "main",
            "--id",
            REPORT,
        ],
        "json",
    );
    assert_eq!(output.status.code(), Some(1));
    any.assert_hits(0);
}

#[test]
fn invalid_single_and_bulk_bodies_fail_before_any_write() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let reject = |action, args: &[&str], body: &str| {
        let output = run(&server, action, args, body, true);
        assert_eq!(output.status.code(), Some(1), "{action} {output:?}");
        assert!(output.stderr.is_empty());
        let error: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(error["error"]["code"], "invalid_input", "{action} {error}");
    };
    for body in [
        "{",
        "null",
        "[]",
        "{}",
        r#"{"annotation_type":"BUG"}"#,
        r#"{"summary":"Missing type"}"#,
    ] {
        reject("put", PUT_ARGS, body);
    }
    for (field, invalid) in [
        ("summary", json!(" ")),
        ("summary", json!(12)),
        ("annotation_type", json!("TEST")),
        ("severity", json!("FATAL")),
        ("result", json!("PENDING")),
        ("details", json!([])),
        ("link", json!("invalid URL")),
        ("uuid", json!("../bad")),
        ("path", json!(null)),
        ("path", json!(" ")),
        ("path", json!("/a")),
        ("path", json!("src/../a")),
        ("path", json!(r"src\a")),
        ("path", json!("src//a")),
        ("path", json!("C:/a")),
        ("path", json!("src/a\nb")),
        ("line", json!(0)),
        ("line", json!(-1)),
        ("line", json!(1.5)),
        ("line", json!("1")),
        ("external_id", json!("other")),
        ("external_id", json!(null)),
    ] {
        let mut value = finding();
        value[field] = invalid;
        reject("put", PUT_ARGS, &value.to_string());
    }
    let valid = json!({"external_id":"one","annotation_type":"BUG","summary":"valid"});
    let oversized: Vec<_> = (0..101)
        .map(|i| {
            json!({"external_id": format!("id-{i}"), "annotation_type":"BUG", "summary":"valid"})
        })
        .collect();
    for invalid in [
        json!([]),
        json!(oversized),
        json!({"values":[valid]}),
        json!([valid, null]),
        json!([valid, valid]),
        json!([valid,{"external_id":" ","annotation_type":"BUG","summary":"x"}]),
        json!([finding()]),
        json!([valid, {"external_id":"two","annotation_type":"BUG","summary":" "}]),
        json!([{"external_id":"../bad","annotation_type":"BUG","summary":"x"}]),
    ] {
        reject("bulk", BULK_ARGS, &invalid.to_string());
    }
    any.assert_hits(0);
}

#[test]
fn reads_reject_unexpected_statuses_and_return_empty_lists() {
    for (action, args) in [("list", &[][..]), ("get", ITEM)] {
        for status in [202, 404] {
            let server = MockServer::start();
            let request = server.mock(|when, then| {
                when.method(GET);
                then.status(status)
                    .json_body(json!({"external_id": ID, "values":[]}));
            });
            assert_write_error(&run(&server, action, args, "", true), "json", status);
            request.assert();
        }
    }
    let server = MockServer::start();
    let empty = server.mock(|when, then| {
        when.method(GET).path(format!("{REPORT_PATH}/annotations"));
        then.json_body(json!({"values":[]}));
    });
    assert_eq!(json_output(run(&server, "list", &[], "", true)), json!([]));
    empty.assert();
}

#[test]
fn unexpected_statuses_and_redirects_cannot_confirm_a_write_or_trigger_a_second_request() {
    let mut item = finding();
    item["external_id"] = json!(ID);
    for status in [201, 303, 307, 403, 500] {
        for (method, action, args, path, input) in [
            (
                PUT,
                "put",
                PUT_ARGS,
                format!("{REPORT_PATH}/annotations/{ID}"),
                item.clone(),
            ),
            (
                POST,
                "bulk",
                BULK_ARGS,
                format!("{REPORT_PATH}/annotations"),
                json!([item]),
            ),
            (
                DELETE,
                "delete",
                ITEM,
                format!("{REPORT_PATH}/annotations/{ID}"),
                Value::Null,
            ),
        ] {
            let status = if action == "delete" && status == 201 {
                200
            } else {
                status
            };
            let server = MockServer::start();
            let write = server.mock(|when, then| {
                when.method(method).path(&path);
                then.status(status)
                    .header("location", "/redirect")
                    .json_body(json!({"error":{"message":"token-123"}}));
            });
            let extra = server.mock(|_, then| {
                then.status(204);
            });
            let output = run(&server, action, args, &input.to_string(), true);
            assert_write_error(&output, "json", status);
            assert!(!String::from_utf8_lossy(&output.stdout).contains("token-123"));
            write.assert();
            extra.assert_hits(0);
        }
    }
}

#[test]
fn malformed_success_responses_and_failed_later_pages_leave_no_partial_results() {
    let mut item = finding();
    item["external_id"] = json!(ID);
    let mut other = item.clone();
    other["external_id"] = json!("other");
    for (cmd, args, input, response) in [
        ("list", &[][..], Value::Null, json!({"values":[null]})),
        ("get", ITEM, Value::Null, json!({"external_id":"wrong"})),
        ("put", PUT_ARGS, item.clone(), json!([])),
        (
            "put",
            PUT_ARGS,
            item.clone(),
            json!({"external_id":"wrong"}),
        ),
        (
            "put",
            PUT_ARGS,
            item.clone(),
            json!({"error":{"message":"bad"}}),
        ),
        ("bulk", BULK_ARGS, json!([item]), json!({"values":[item]})),
        ("bulk", BULK_ARGS, json!([item]), json!([null])),
        ("bulk", BULK_ARGS, json!([item]), json!([])),
        ("bulk", BULK_ARGS, json!([item, other]), json!([item, item])),
        (
            "bulk",
            BULK_ARGS,
            json!([item]),
            json!([{"external_id":"wrong"}]),
        ),
        (
            "bulk",
            BULK_ARGS,
            json!([item]),
            json!([{"external_id":123,"uuid":"{u}"}]),
        ),
        (
            "bulk",
            BULK_ARGS,
            json!([item, other]),
            json!([
                {"uuid":"fab72d90-a1bf-4e71-9c41-be63797a5801"},
                {"uuid":"{FAB72D90-A1BF-4E71-9C41-BE63797A5801}"}
            ]),
        ),
    ] {
        let server = MockServer::start();
        let bad = server.mock(|_, then| {
            then.json_body(response);
        });
        let output = run(&server, cmd, args, &input.to_string(), false);
        assert_eq!(output.status.code(), Some(1), "{cmd} {output:?}");
        assert!(output.stdout.is_empty());
        if matches!(cmd, "put" | "bulk") {
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains("Check the report before retrying"),
                "{stderr}"
            );
        }
        bad.assert();
    }
    let server = MockServer::start();
    let first = server.mock(|when, then| {
        when.method(GET).path(format!("{REPORT_PATH}/annotations"));
        then.json_body(json!({"values":[{"external_id":ID}], "next":"/failed"}));
    });
    let failed = server.mock(|when, then| {
        when.method(GET).path("/failed");
        then.status(404);
    });
    assert_write_error(&run(&server, "list", &["--all"], "", true), "json", 404);
    first.assert();
    failed.assert();
}

#[test]
fn help_and_completions_distinguish_reports_from_annotations() {
    let stdout = |args: &[&str]| success(bb_command().args(args).output().unwrap());
    for suffix in [&[][..], &["--help"]] {
        let mut args = vec!["commit", "report"];
        let report = stdout(&[args.as_slice(), suffix].concat());
        assert!(report.contains("annotation"), "{report}");
        args.push("annotation");
        let help = stdout(&[args.as_slice(), suffix].concat());
        for command in ["list", "get", "put", "bulk", "delete"] {
            assert!(
                help.lines()
                    .any(|line| line.split_whitespace().next() == Some(command)),
                "{help}"
            );
        }
    }
    for cmd in ["list", "get", "put", "bulk", "delete"] {
        let help = stdout(&["commit", "report", "annotation", cmd, "--help"]);
        assert!(
            help.contains("--commit <SHA>") && help.contains("--id <REPORT_ID>"),
            "{help}"
        );
        assert_eq!(
            help.contains("--annotation-id"),
            matches!(cmd, "get" | "put" | "delete")
        );
        assert_eq!(help.contains("--input"), matches!(cmd, "put" | "bulk"));
        assert_eq!(help.contains("--all"), cmd == "list");
    }
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let script = stdout(&["completion", shell]).replace("-l ", "--");
        for token in ["annotation", "--annotation-id", "bulk"] {
            assert!(script.contains(token), "{shell} lacks {token}");
        }
    }
}
