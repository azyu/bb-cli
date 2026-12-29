use super::*;
use serde_json::Value;

const STEP: &str = "/2.0/repositories/acme/widgets/pipelines/%7Bpipe-1%7D/steps/%7B5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093%7D";
const TARGET: &[&str] = &[
    "{pipe-1}",
    "--step",
    "{5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093}",
];

fn run(server: &MockServer, args: &[&str]) -> std::process::Output {
    let (_temp, config) = report_config(server);
    bb_command()
        .args(["-R", "acme/widgets", "pipeline", "step"])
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

fn json_output(server: &MockServer, args: &[&str]) -> Value {
    let text = success(server, &[args, &["--output", "json"]].concat());
    serde_json::from_str(&text).unwrap()
}

#[test]
fn get_resolves_build_and_shows_pending_stage_or_full_step() {
    let server = MockServer::start();
    let lookup = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{PIPELINES_PATH}/17"))
            .matches(|r| query_is(r, &[]));
        then.json_body(json!({"uuid":"{pipe-1}","build_number":17}));
    });
    let step = json!({
        "uuid":"{5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093}", "name":"Deploy",
        "state":{"name":"PENDING","stage":{"name":"HALTED"}},
        "image":{"name":"example/build"}, "extra":{"key":1},
        "services":[{"name":"db","image":{"name":"example/db","username":"ci"}}]
    });
    let get = server.mock(|when, then| {
        when.method(GET).path(STEP).matches(|r| query_is(r, &[]));
        let mut response = step.clone();
        let canary = json!("registry-canary");
        response["image"]["password"] = canary.clone();
        response["image"]["auth"] = json!({"type":"BASIC","username":"ci","password":canary});
        response["image"]["aws"] = json!({"access-key":canary,"secret-key":canary});
        response["services"][0]["image"]["password"] = canary.clone();
        response["services"][0]["image"]["aws"] = json!({"secret-key":canary});
        then.json_body(response);
    });
    let text = success(
        &server,
        &[
            "get",
            "17",
            "--step",
            "5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093",
        ],
    );
    for field in [
        "{5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093}",
        "Deploy",
        "State: PENDING",
        "Stage: HALTED",
    ] {
        assert!(text.contains(field), "{text}");
    }
    assert_eq!(
        json_output(
            &server,
            &[
                "get",
                "--uuid",
                "pipe-1",
                "--step",
                "%7B5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093%7D"
            ]
        ),
        step
    );
    lookup.assert();
    get.assert_hits(2);
}

#[test]
fn report_and_reasons_preserve_unfamiliar_payloads_and_case_uuid() {
    let server = MockServer::start();
    let summary = json!({"suite":{"checks":4},"duration_ms":82,"flaky":1});
    let reasons = json!({"values":[{"message":"expected 4","trace":["line 7"]}],"size":1});
    let report = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{STEP}/test_reports"))
            .matches(|r| query_is(r, &[]));
        then.json_body(summary.clone());
    });
    let output = server.mock(|when, then| {
        when.method(GET)
            .path(format!(
                "{STEP}/test_reports/test_cases/%7Bcase-3%7D/test_case_reasons"
            ))
            .matches(|r| query_is(r, &[]));
        then.json_body(reasons.clone());
    });
    let args = [&["test-report"][..], TARGET].concat();
    assert_eq!(json_output(&server, &args), summary);
    let text = success(&server, &args);
    assert!(text.contains("flaky") && text.contains("82"), "{text}");
    let args = [
        &["test-case-reasons"][..],
        TARGET,
        &["--test-case", "case-3"],
    ]
    .concat();
    assert_eq!(json_output(&server, &args), reasons);
    let text = success(&server, &args);
    assert!(
        text.contains("expected 4") && text.contains("line 7"),
        "{text}"
    );
    report.assert_hits(2);
    output.assert_hits(2);
}

#[test]
fn empty_test_data_succeeds_but_missing_reports_are_api_errors() {
    for (command, suffix, flags, body, expected) in [
        ("test-report", "test_reports", &[][..], json!({}), json!({})),
        (
            "test-cases",
            "test_reports/test_cases",
            &[][..],
            json!({"values":[]}),
            json!([]),
        ),
        (
            "test-case-reasons",
            "test_reports/test_cases/%7Bcase-3%7D/test_case_reasons",
            &["--test-case", "{case-3}"][..],
            json!([]),
            json!([]),
        ),
    ] {
        let server = MockServer::start();
        let mut empty = server.mock(|when, then| {
            when.method(GET).path(format!("{STEP}/{suffix}"));
            then.json_body(body.clone());
        });
        let args = [&[command][..], TARGET, flags].concat();
        assert_eq!(json_output(&server, &args), expected);
        assert!(success(&server, &args).starts_with("No test"));
        empty.assert_hits(2);
        empty.delete();
        let missing = server.mock(|when, then| {
            when.method(GET).path(format!("{STEP}/{suffix}"));
            then.status(404);
        });
        let output = run(&server, &[&args[..], &["--output", "json"]].concat());
        assert_write_error(&output, "json", 404);
        missing.assert();
    }
}

#[test]
fn cases_default_to_one_page_and_follow_only_the_opaque_next_link_with_all() {
    let server = MockServer::start();
    let case = json!({"uuid":"{case-3}", "name":"add numbers", "result":"FAILED", "other":42});
    let extra = json!({"unexpected":"custom data"});
    let cases = format!("{STEP}/test_reports/test_cases");
    let first = server.mock(|when, then| {
        when.method(GET).path(&cases).matches(|r| query_is(r, &[]));
        then.json_body(json!({"values":[case],"next":"/never"}));
    });
    let all = server.mock(|when, then| {
        when.method(GET)
            .path(&cases)
            .matches(|r| query_is(r, &[("pagelen", "100")]));
        then.json_body(
            json!({"values":[case],"next":format!("{}/cursor?k=a%2Bb%3D", server.base_url())}),
        );
    });
    let next = server.mock(|when, then| {
        when.method(GET)
            .path("/cursor")
            .matches(|r| query_is(r, &[("k", "a+b=")]));
        then.json_body(json!({"values":[extra]}));
    });
    let other = server.mock(|_, then| {
        then.status(400);
    });
    let mut args = [&["test-cases"][..], TARGET].concat();
    assert_eq!(json_output(&server, &args), json!([case]));
    args.push("--all");
    assert_eq!(json_output(&server, &args), json!([case, extra]));
    let text = success(&server, &args);
    for field in ["UUID", "{case-3}", "add numbers", "FAILED", "custom data"] {
        assert!(text.contains(field), "{text}");
    }
    first.assert();
    all.assert_hits(2);
    next.assert_hits(2);
    other.assert_hits(0);
}

#[test]
fn cases_reject_bad_pages_without_printing_partial_results() {
    let server = MockServer::start();
    let first = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{STEP}/test_reports/test_cases"));
        then.json_body(json!({"values":[{"name":"partial record"}],"next":"/bad-page"}));
    });
    let next = server.mock(|when, then| {
        when.method(GET).path("/bad-page");
        then.json_body(json!({"values":null}));
    });
    let output = run(
        &server,
        &[&["test-cases"][..], TARGET, &["--all", "--output=json"]].concat(),
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let body: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(body["error"]["code"], "internal_error");
    assert!(!body.to_string().contains("partial record"));
    first.assert();
    next.assert();
}

#[test]
fn invalid_identifiers_and_conflicts_fail_before_even_a_build_lookup() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    for args in [
        &["start", "17"][..],
        &[
            "start",
            "0",
            "--step",
            "5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093",
        ],
        &[
            "start",
            "--uuid",
            "../other",
            "--step",
            "5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093",
        ],
        &["start", "17", "--step", r"..\other"],
        &[
            "get",
            "17",
            "--step",
            "{5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093",
        ],
        &["test-report", "17", "--step", "a/b"],
        &["test-cases", "17", "--step", "%7B%7D"],
        &[
            "test-case-reasons",
            "17",
            "--step",
            "5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093",
        ],
        &[
            "test-case-reasons",
            "17",
            "--step",
            "5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093",
            "--test-case",
            "x%2Fy",
        ],
        &[
            "test-case-reasons",
            "17",
            "--step",
            "5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093",
            "--test-case",
            "{bad}x",
        ],
    ] {
        let output = run(&server, &[args, &["--output=json"]].concat());
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        let body: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(body["error"]["code"], "invalid_input", "{args:?}");
    }
    for args in [
        &[
            "get",
            "17",
            "--uuid",
            "{pipe-1}",
            "--step",
            "5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093",
        ][..],
        &[
            "start",
            "--build",
            "17",
            "--uuid",
            "pipe-1",
            "--step",
            "5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093",
        ],
        &[
            "start",
            "17",
            "--step",
            "5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093",
            "--test-case",
            "case-3",
        ],
        &[
            "test-report",
            "17",
            "--step",
            "5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093",
            "--all",
        ],
    ] {
        assert_eq!(run(&server, args).status.code(), Some(2), "{args:?}");
    }
    for (cmd, mode) in [("start", "table"), ("test-cases", "text")] {
        let output = run(
            &server,
            &[
                cmd,
                "17",
                "--step",
                "5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093",
                "--output",
                mode,
            ],
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&output.stderr).contains("unsupported output"));
    }
    any.assert_hits(0);
}

#[test]
fn every_command_rejects_a_step_that_is_not_a_uuid_before_any_request() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    for command in [
        &["get"][..],
        &["test-report"],
        &["test-cases"],
        &["test-case-reasons", "--test-case", "case-3"],
        &["start"],
    ] {
        for step in ["build", "{build}", "%7Bbuild%7D", "2"] {
            let args = [command, &["17", "--step", step, "--output=json"]].concat();
            let output = run(&server, &args);
            assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
            let body: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(body["error"]["code"], "invalid_input", "{args:?}");
            assert_eq!(
                body["error"]["message"], "--step must be a Bitbucket UUID",
                "{args:?}"
            );
        }
    }
    any.assert_hits(0);
}

#[test]
fn start_never_posts_after_a_mismatched_build_or_unsafe_lookup_uuid() {
    for lookup_body in [
        json!({"uuid":"{pipe-1}","build_number":18}),
        json!({"uuid":"{../other}","build_number":17}),
    ] {
        let server = MockServer::start();
        let lookup = server.mock(|when, then| {
            when.method(GET).path(format!("{PIPELINES_PATH}/17"));
            then.json_body(lookup_body.clone());
        });
        let other = server.mock(|_, then| {
            then.status(202);
        });
        let output = run(
            &server,
            &[
                "start",
                "17",
                "--step",
                "5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093",
                "--output=json",
            ],
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(serde_json::from_slice::<Value>(&output.stdout).unwrap()["error"].is_object());
        lookup.assert();
        other.assert_hits(0);
    }
}

#[test]
fn start_reports_only_acceptance_and_optional_location_without_polling() {
    for location in [
        Some("/steps/%7B5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093%7D?view=full"),
        None,
    ] {
        let server = MockServer::start();
        let lookup = server.mock(|when, then| {
            when.method(GET).path(format!("{PIPELINES_PATH}/17"));
            then.json_body(json!({"uuid":"{pipe-1}","build_number":17}));
        });
        let post = server.mock(|when, then| {
            when.method(POST)
                .path(format!("{STEP}/start"))
                .matches(|r| query_is(r, &[]) && r.body.as_ref().is_none_or(Vec::is_empty));
            let then = then.status(202);
            if let Some(url) = location {
                then.header("Location", url)
                    .json_body(json!({"state":"COMPLETED"}));
            }
        });
        let other = server.mock(|_, then| {
            then.status(400);
        });
        let text = success(&server, &[&["start"][..], TARGET].concat());
        let link = location
            .map(|url| format!("Location: {url}\n"))
            .unwrap_or_default();
        assert_eq!(
            text,
            format!(
                "Start request accepted for step {{5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093}} in pipeline {{pipe-1}} (HTTP 202)\n{link}"
            )
        );
        let body = json_output(
            &server,
            &[
                "start",
                "--build",
                "17",
                "--step",
                "5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093",
            ],
        );
        assert_eq!(
            body,
            json!({
                "pipeline_uuid":"{pipe-1}", "step_uuid":"{5f0c6a1e-3b7d-4c52-9a8e-2d41f7b6c093}",
                "http_status":202, "location":location
            })
        );
        lookup.assert();
        post.assert_hits(2);
        other.assert_hits(0);
    }
}

#[test]
fn start_rejects_redirects_access_denial_wrong_state_and_other_statuses_once() {
    for status in [
        200, 201, 204, 301, 302, 303, 307, 308, 403, 404, 409, 429, 503,
    ] {
        let server = MockServer::start();
        let post = server.mock(|when, then| {
            when.method(POST).path(format!("{STEP}/start"));
            then.status(status)
                .header("Location", "/retry")
                .json_body(json!({"error":{"message":"Invalid step state."}}));
        });
        let retry = server.mock(|_, then| {
            then.status(202);
        });
        for mode in ["text", "json"] {
            let args = [&["start"][..], TARGET, &["--output", mode]].concat();
            let output = run(&server, &args);
            assert_write_error(&output, mode, status);
            if status == 409 {
                let message = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
                assert!(message.contains("Invalid step state."));
            }
        }
        post.assert_hits(2);
        retry.assert_hits(0);
    }
}

#[test]
fn step_help_skill_and_completions_cover_all_actions() {
    let text = |args: &[&str]| {
        let output = bb_command().args(args).output().unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    for args in [&["pipeline"][..], &["pipeline", "--help"]] {
        assert!(text(args).split_whitespace().any(|word| word == "step"));
    }
    let actions = [
        "get",
        "test-report",
        "test-cases",
        "test-case-reasons",
        "start",
    ];
    let skill = text(&["skill"]);
    let usage = text(&["pipeline", "step"]);
    let help = text(&["pipeline", "step", "--help"]);
    for action in actions {
        assert!(skill.contains(&format!("`step {action}`")));
        for page in [&usage, &help] {
            assert!(page.split_whitespace().any(|word| word == action), "{page}");
        }
        let detail = text(&["pipeline", "step", action, "--help"]);
        for flag in ["--step", "--build", "--uuid", "--output"] {
            assert!(detail.contains(flag), "{detail}");
        }
        assert_eq!(
            detail.contains("--test-case"),
            action == "test-case-reasons"
        );
        assert_eq!(detail.contains("--all"), action == "test-cases");
        if action == "start" {
            for term in ["PENDING", "PAUSED", "HALTED", "HTTP 202"] {
                assert!(detail.contains(term), "{detail}");
            }
        }
    }
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let script = text(&["completion", shell]);
        let words: Vec<_> = script
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .map(|s| s.trim_start_matches('-'))
            .collect();
        for word in actions
            .into_iter()
            .chain(["step", "test-case", "all", "uuid", "build"])
        {
            assert!(words.contains(&word), "{shell} omits {word}");
        }
    }
}
