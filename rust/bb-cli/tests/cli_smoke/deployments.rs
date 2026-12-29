use super::*;
use serde_json::Value;
use std::process::Output;

const UUID: &str = "e5244b8e-4f92-4cf4-a184-ff2a8189a021";
const BRACED: &str = "{e5244b8e-4f92-4cf4-a184-ff2a8189a021}";
const DEPLOYMENTS: &str = "/2.0/repositories/acme/widgets/deployments";
const ENVIRONMENTS: &str = "/2.0/repositories/acme/widgets/environments";
const DEPLOYMENT: &str =
    "/2.0/repositories/acme/widgets/deployments/%7Be5244b8e-4f92-4cf4-a184-ff2a8189a021%7D";
const ENVIRONMENT: &str =
    "/2.0/repositories/acme/widgets/environments/%7Be5244b8e-4f92-4cf4-a184-ff2a8189a021%7D";
const CREATE: &[&str] = &[
    "environment",
    "create",
    "--name",
    "Preview",
    "--type",
    "staging",
];
const UPDATE: &[&str] = &["environment", "update", UUID, "--input", "-"];
const CONFIRM: &str = "acme/widgets/e5244b8e-4f92-4cf4-a184-ff2a8189a021";
const REMOVE: &[&str] = &[
    "environment",
    "delete",
    UUID,
    "-R",
    "acme/widgets",
    "--confirm",
    CONFIRM,
];
const CHANGE: &str = r#"{"change":{"name":"QA Preview","extra":["b","a","b"]}}"#;

fn run(server: &MockServer, args: &[&str], input: &str) -> Output {
    let (temp, config) = report_config(server);
    AssertCommand::from_std(bb_command())
        .current_dir(temp.path())
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "remote.origin.url")
        .env("GIT_CONFIG_VALUE_0", "git@bitbucket.org:acme/widgets.git")
        .env("BB_CONFIG_PATH", config)
        .arg("deployment")
        .args(args)
        .write_stdin(input)
        .timeout(Duration::from_secs(30))
        .output()
        .unwrap()
}

fn existing_environment(server: &MockServer) -> httpmock::Mock<'_> {
    server.mock(|when, then| {
        when.method(GET)
            .path(ENVIRONMENT)
            .matches(|r| query_is(r, &[]));
        then.json_body(json!({"type":"deployment_environment","uuid":BRACED}));
    })
}

fn success(output: Output) -> String {
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{output:?}"
    );
    String::from_utf8(output.stdout).unwrap()
}

fn as_json(server: &MockServer, args: &[&str], input: &str) -> Value {
    let output = run(server, &[args, &["--output", "json"]].concat(), input);
    serde_json::from_str(&success(output)).unwrap()
}

#[test]
fn lists_default_to_one_page_and_follow_only_the_opaque_next_with_all() {
    for (args, path, item, fields) in [
        (
            &["list"][..],
            DEPLOYMENTS,
            json!({"type":"deployment","uuid":BRACED,"state":{"name":"COMPLETED","status":{"name":"SUCCESSFUL"}},
                "environment":{"name":"Preview"},"release":{"name":"release-42"}}),
            &["STATE", "COMPLETED", "SUCCESSFUL", "Preview", "release-42"][..],
        ),
        (
            &["environment", "list"][..],
            ENVIRONMENTS,
            json!({"type":"deployment_environment","uuid":BRACED,"name":"Preview","environment_type":{"name":"Test"}}),
            &["NAME", "Preview", "Test"][..],
        ),
    ] {
        let server = MockServer::start();
        let first = server.mock(|when, then| {
            when.method(GET)
                .path(path)
                .header("authorization", "Bearer token-123")
                .matches(|r| query_is(r, &[]) && r.body.as_deref().unwrap_or_default().is_empty());
            then.json_body(json!({"values":[item],"next":"/do-not-fetch"}));
        });
        let paged = server.mock(|when, then| {
            when.method(GET)
                .path(path)
                .matches(|r| query_is(r, &[("fields", "values.uuid,next"), ("pagelen", "100")]));
            then.json_body(json!({"values":[{"uuid":BRACED}],"next":"/page?opaque=k%2B1%2Fv"}));
        });
        let next = server.mock(|when, then| {
            when.method(GET)
                .path("/page")
                .matches(|r| query_is(r, &[("opaque", "k+1/v"), ("fields", "values.uuid,next")]));
            then.json_body(json!({"values":[{"extra":true}]}));
        });
        let other = server.mock(|_, then| {
            then.status(500);
        });
        let table = success(run(&server, args, ""));
        for label in ["UUID", BRACED].iter().chain(fields) {
            assert!(table.contains(label), "{table}");
        }
        assert_eq!(
            as_json(
                &server,
                &[args, &["--all", "--fields", "values.uuid,next"]].concat(),
                ""
            ),
            json!([{"uuid":BRACED},{"extra":true}])
        );
        first.assert();
        paged.assert();
        next.assert();
        other.assert_hits(0);
    }
}

#[test]
fn get_accepts_both_uuid_forms_and_checks_the_returned_identity() {
    for (args, path, item, label) in [
        (
            &["get", UUID][..],
            DEPLOYMENT,
            json!({"type":"deployment","uuid":BRACED,"state":{"name":"IN_PROGRESS"},"extra":42}),
            "IN_PROGRESS",
        ),
        (
            &["environment", "view", BRACED][..],
            ENVIRONMENT,
            json!({"type":"deployment_environment","uuid":UUID.to_uppercase(),"name":"Preview","extra":42}),
            "Preview",
        ),
    ] {
        let server = MockServer::start();
        let get = server.mock(|when, then| {
            when.method(GET).path(path).matches(|r| query_is(r, &[]));
            then.json_body(item.clone());
        });
        let text = success(run(&server, args, ""));
        assert!(
            text.contains(label) && text.to_lowercase().contains(UUID),
            "{text}"
        );
        assert_eq!(as_json(&server, args, ""), item);
        get.assert_hits(2);
    }
    let server = MockServer::start();
    let partial = server.mock(|when, then| {
        when.method(GET)
            .path(ENVIRONMENT)
            .matches(|r| query_is(r, &[("fields", "name")]));
        then.json_body(json!({"name":"Preview"}));
    });
    assert_eq!(
        as_json(
            &server,
            &["environment", "get", UUID, "--fields", "name"],
            ""
        ),
        json!({"name":"Preview"})
    );
    partial.assert();
}

#[test]
fn create_sends_name_and_environment_type_and_reports_only_safe_locations() {
    let server = MockServer::start();
    let env = json!({"type":"deployment_environment","uuid":BRACED,"name":"Preview",
        "environment_type":{"name":"Staging"},"extra":true});
    let create = server.mock(|when, then| {
        when.method(POST)
            .path(ENVIRONMENTS)
            .header("authorization", "Bearer token-123")
            .header("content-type", "application/json")
            .matches(|r| query_is(r, &[]))
            .json_body(json!({"name":"Preview","environment_type":{"name":"STAGING"}}));
        then.status(201)
            .header("location", ENVIRONMENT)
            .json_body(env.clone());
    });
    let other = server.mock(|_, then| {
        then.status(500);
    });
    let mut expected = env.clone();
    expected["location"] = json!(ENVIRONMENT);
    assert_eq!(as_json(&server, CREATE, ""), expected);
    create.assert();
    other.assert_hits(0);

    let server = MockServer::start();
    let create = server.mock(|when, then| {
        when.method(POST).path(ENVIRONMENTS);
        then.status(201)
            .header("location", "/unsafe?key=private")
            .json_body(env.clone());
    });
    let text = success(run(&server, CREATE, ""));
    assert!(
        text.contains("Created") && text.contains("Preview") && text.contains(UUID),
        "{text}"
    );
    assert!(!text.contains("private"));
    create.assert();
}

#[test]
fn update_preserves_the_change_document_and_reports_acceptance_only() {
    let server = MockServer::start();
    let submit = server.mock(|when, then| {
        when.method(POST)
            .path(format!("{ENVIRONMENT}/changes"))
            .header("content-type", "application/json")
            .matches(|r| query_is(r, &[]))
            .json_body(serde_json::from_str::<Value>(CHANGE).unwrap());
        then.status(202)
            .header("Location", "/do-not-poll")
            .json_body(json!({"state":"COMPLETED"}));
    });
    let other = server.mock(|_, then| {
        then.status(500);
    });
    assert_eq!(
        as_json(&server, UPDATE, CHANGE),
        json!({"workspace":"acme","repo":"widgets","environment_uuid":UUID,"state":"ACCEPTED","http_status":202})
    );
    submit.assert();
    let temp = tempdir().unwrap();
    let file = temp.path().join("my change.json");
    fs::write(&file, CHANGE).unwrap();
    let text = success(run(
        &server,
        &[
            "environment",
            "edit",
            BRACED,
            "--input",
            file.to_str().unwrap(),
        ],
        "",
    ));
    assert!(
        text.contains("accepted") && text.contains("202") && text.contains(UUID),
        "{text}"
    );
    assert!(!text.contains("Updated") && !text.contains("COMPLETED"));
    submit.assert_hits(2);
    other.assert_hits(0);
}

#[test]
fn deletion_requires_the_explicit_target_and_a_bodyless_204() {
    let server = MockServer::start();
    let lookup = existing_environment(&server);
    let delete = server.mock(|when, then| {
        when.method(DELETE)
            .path(ENVIRONMENT)
            .matches(|r| query_is(r, &[]) && r.body.as_deref().unwrap_or_default().is_empty());
        then.status(204);
    });
    let other = server.mock(|_, then| {
        then.status(500);
    });
    assert_eq!(
        as_json(&server, REMOVE, ""),
        json!({"workspace":"acme","repo":"widgets","environment_uuid":UUID,"action":"deleted","ok":true})
    );
    delete.assert();
    let text = success(run(
        &server,
        &[
            "environment",
            "delete",
            BRACED,
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--confirm",
            &format!("acme/widgets/{BRACED}"),
        ],
        "",
    ));
    assert!(
        text.contains("Deleted") && text.contains(UUID) && text.contains("acme/widgets"),
        "{text}"
    );
    lookup.assert_hits(2);
    delete.assert_hits(2);
    other.assert_hits(0);
}

#[test]
fn deletion_stops_unless_the_lookup_finds_the_environment() {
    let environment = |uuid: &str| json!({"type":"deployment_environment","uuid":uuid});
    let deployment = json!({"type":"deployment","uuid":BRACED});
    let other = environment("{00000000-0000-4000-8000-000000000000}");
    for (code, body) in [
        (404, json!({"error":{"message":"not found"}})),
        (403, json!({"error":{"message":"denied"}})),
        (307, environment(BRACED)),
        (202, environment(BRACED)),
        (200, deployment),
        (200, other),
        (200, json!({"type":"deployment_environment"})),
        (200, json!([])),
    ] {
        let server = MockServer::start();
        let lookup = server.mock(|when, then| {
            when.method(GET).path(ENVIRONMENT);
            then.status(code)
                .header("location", "/do-not-follow")
                .json_body(body.clone());
        });
        let extra = server.mock(|_, then| {
            then.status(204);
        });
        let output = run(&server, REMOVE, "");
        assert_eq!(output.status.code(), Some(1), "{code} {body}: {output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let message = String::from_utf8(output.stderr).unwrap();
        assert!(!message.contains("admin:pipeline"), "{message}");
        assert_eq!(
            message.contains("read:pipeline:bitbucket"),
            code == 403,
            "{message}"
        );
        lookup.assert();
        extra.assert_hits(0);
    }
}

#[test]
fn invalid_targets_confirmations_and_payloads_never_reach_http() {
    let server = MockServer::start();
    let requests = server.mock(|_, then| {
        then.status(500);
    });
    let invalid = |args: &[&str], input: &str| {
        let output = run(&server, &[args, &["--output", "json"]].concat(), input);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        let error: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(error["error"]["code"], "invalid_input", "{args:?}: {error}");
        assert!(!error.to_string().contains("quiet-canary"));
    };
    for bad in [
        "",
        "e5244b8e",
        "{e5244b8e-4f92-4cf4-a184-ff2a8189a021",
        "e5244b8e-4f92-4cf4-a184-ff2a8189a02g",
        "%7Be5244b8e-4f92-4cf4-a184-ff2a8189a021%7D",
        "../settings",
        r"..\..",
        " name ",
        "x?fields=name",
    ] {
        invalid(&["get", bad], "");
        invalid(&["environment", "get", bad], "");
        invalid(&["environment", "update", bad, "--input", "-"], CHANGE);
        invalid(
            &[
                "environment",
                "delete",
                bad,
                "-R",
                "acme/widgets",
                "--confirm",
                &format!("acme/widgets/{bad}"),
            ],
            "",
        );
    }
    for args in [
        &["environment", "create", "--name", "   ", "--type", "TEST"][..],
        &["environment", "delete", UUID, "--confirm", CONFIRM],
        &[
            "environment",
            "delete",
            UUID,
            "--workspace",
            "acme",
            "--confirm",
            CONFIRM,
        ],
        &[
            "environment",
            "delete",
            UUID,
            "--repo",
            "widgets",
            "--confirm",
            CONFIRM,
        ],
        &[
            "environment",
            "delete",
            UUID,
            "-R",
            "acme/widgets",
            "--confirm",
            UUID,
        ],
        &[
            "environment",
            "delete",
            UUID,
            "-R",
            "acme/other",
            "--confirm",
            CONFIRM,
        ],
        &[
            "environment",
            "delete",
            UUID,
            "--workspace",
            r"a\..\victim",
            "--repo",
            "widgets",
            "--confirm",
            &format!(r"a\..\victim/widgets/{UUID}"),
        ],
        &["environment", "list", "--all", "--fields", "values.uuid"],
        &[
            "environment",
            "update",
            UUID,
            "-R",
            "acme/..",
            "--input",
            "-",
        ],
        &["list", "--workspace", ".."],
    ] {
        invalid(args, CHANGE);
    }
    for body in [
        "",
        "null",
        "[]",
        "{}",
        r#"{"change":"quiet-canary"}"#,
        r#"{"change":{}}"#,
        r#"{"change":{"name":" "}}"#,
        r#"{"quiet-canary":"#,
    ] {
        invalid(UPDATE, body);
    }
    for args in [CREATE, UPDATE, REMOVE] {
        let output = run(&server, &[args, &["--output", "table"]].concat(), CHANGE);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty());
    }
    let missing = run(
        &server,
        &["environment", "update", UUID, "--input", "absent.json"],
        "",
    );
    assert_eq!(missing.status.code(), Some(1));
    for args in [
        &["environment", "delete", UUID, "-R", "acme/widgets"][..],
        &["environment", "update", UUID],
        &["environment", "create", "--name", "test"],
        &["environment", "create", "--type", "TEST"],
        &[
            "environment",
            "create",
            "--name",
            "test",
            "--type",
            "unknown",
        ],
        &[
            "environment",
            "create",
            "--name",
            "test",
            "--type",
            "TEST",
            "--rank",
            "2",
        ],
        &[
            "environment",
            "list",
            "-R",
            "acme/widgets",
            "--repo",
            "widgets",
        ],
        &[
            "--profile",
            "one",
            "environment",
            "update",
            UUID,
            "--profile",
            "two",
            "--input",
            "-",
        ],
        &[
            "-R",
            "acme/other",
            "environment",
            "delete",
            UUID,
            "-R",
            "acme/widgets",
            "--confirm",
            CONFIRM,
        ],
    ] {
        let output = run(&server, args, CHANGE);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty());
    }
    requests.assert_hits(0);
}

#[test]
fn reads_reject_unexpected_status_conflicting_identity_and_bad_pages() {
    for (args, code, body) in [
        (&["get", UUID][..], 404, json!({})),
        (&["get", UUID], 202, json!({"uuid":UUID})),
        (
            &["get", UUID],
            200,
            json!({"uuid":UUID,"type":"deployment_environment"}),
        ),
        (
            &["get", UUID],
            200,
            json!({"uuid": "10000000-0000-0000-0000-000000000000"}),
        ),
        (
            &["environment", "get", UUID],
            200,
            json!({"name":"missing UUID"}),
        ),
        (
            &["environment", "get", UUID, "--fields", "uuid"],
            200,
            json!({"uuid":"bad"}),
        ),
        (
            &["environment", "get", UUID],
            200,
            json!({"error":{},"uuid":UUID}),
        ),
        (&["list"], 201, json!({"values":[]})),
        (&["list"], 200, json!({"values":[null]})),
        (
            &["environment", "list"],
            200,
            json!({"values":[{"uuid":"bad"}]}),
        ),
        (&["environment", "list"], 200, json!({"values":{}})),
    ] {
        let server = MockServer::start();
        let read = server.mock(|when, then| {
            when.method(GET);
            then.status(code).json_body(body.clone());
        });
        let output = run(&server, &[args, &["--output", "json"]].concat(), "");
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(result["error"]["message"].is_string(), "{output:?}");
        if code != 200 {
            assert_write_error(&output, "json", code);
        }
        read.assert();
    }
}

#[test]
fn later_page_failures_never_print_partial_results_or_advise_admin_access_for_reads() {
    for code in [403, 410, 202] {
        let server = MockServer::start();
        let first = server.mock(|when, then| {
            when.method(GET).path(ENVIRONMENTS);
            then.json_body(json!({"values":[{"uuid":UUID,"name":"Preview"}],"next":"/next"}));
        });
        let next = server.mock(|when, then| {
            when.method(GET).path("/next");
            then.status(code).json_body(json!({"values":[]}));
        });
        let output = run(
            &server,
            &["environment", "list", "--all", "--output", "json"],
            "",
        );
        assert_write_error(&output, "json", code);
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(
            !text.contains("Preview")
                && !text.contains("admin:")
                && !text.contains("repository:admin")
        );
        if code == 403 {
            assert!(text.contains("read:pipeline:bitbucket"));
        }
        first.assert();
        next.assert();
    }
}

#[test]
fn permission_denial_unexpected_status_and_redirects_never_replay_writes() {
    let changes = format!("{ENVIRONMENT}/changes");
    for (path, args, codes) in [
        (
            ENVIRONMENTS,
            CREATE,
            &[200, 202, 303, 307, 403, 409, 410][..],
        ),
        (
            changes.as_str(),
            UPDATE,
            &[200, 201, 204, 302, 308, 403, 404, 410],
        ),
        (ENVIRONMENT, REMOVE, &[200, 202, 303, 307, 403, 404, 410]),
    ] {
        for &code in codes {
            let server = MockServer::start();
            let lookup = existing_environment(&server);
            let write = server.mock(|when, then| {
                when.method(if args == REMOVE { DELETE } else { POST })
                    .path(path);
                then.status(code)
                    .header("location", "/do-not-follow")
                    .json_body(json!({"error":{"message":"token-123"}}));
            });
            let other = server.mock(|_, then| {
                then.status(204);
            });
            let output = run(&server, &[args, &["--output", "json"]].concat(), CHANGE);
            assert_write_error(&output, "json", code);
            let message = String::from_utf8(output.stdout).unwrap();
            assert!(!message.contains("token-123") && !message.contains("do-not-follow"));
            let denied = matches!(code, 403 | 410);
            assert_eq!(
                message.contains("admin:pipeline:bitbucket"),
                denied,
                "{message}"
            );
            assert_eq!(message.contains("repository:admin"), denied, "{message}");
            if code == 410 {
                assert!(message.contains("CHANGE-3517"), "{message}");
            }
            lookup.assert_hits(usize::from(args == REMOVE));
            write.assert();
            other.assert_hits(0);
        }
    }
}

#[test]
fn create_fails_on_unconfirmed_201_without_echoing_the_response() {
    for body in [
        json!(null),
        json!({"uuid":"bad","name":"Preview"}),
        json!({"type":"deployment","uuid":UUID,"name":"Preview"}),
        json!({"uuid":UUID,"name":"quiet-canary"}),
        json!({"uuid":UUID,"name":"Preview","environment_type":{"name":"Production"}}),
        json!({"error":{"message":"quiet-canary"},"uuid":UUID,"name":"Preview"}),
    ] {
        let server = MockServer::start();
        let create = server.mock(|when, then| {
            when.method(POST).path(ENVIRONMENTS);
            then.status(201).json_body(body.clone());
        });
        let output = run(&server, CREATE, "");
        assert_write_error(&output, "text", 201);
        assert!(!String::from_utf8_lossy(&output.stderr).contains("quiet-canary"));
        create.assert();
    }
}

#[test]
fn reads_respect_the_explicit_repository_and_reject_foreign_continuations() {
    let server = MockServer::start();
    let foreign = MockServer::start();
    let leaked = foreign.mock(|_, then| {
        then.json_body(json!({"values":[]}));
    });
    let redirect = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/team/service/deployments");
        then.status(302).header("location", "/current");
    });
    let current = server.mock(|when, then| {
        when.method(GET)
            .path("/current")
            .header("authorization", "Bearer token-123");
        then.json_body(json!({"values":[], "next":foreign.url("/foreign")}));
    });
    let detail = server.mock(|when, then| {
        when.method(GET).path(ENVIRONMENT);
        then.status(307).header("location", foreign.url("/foreign"));
    });
    let (temp, config) = report_config(&server);
    let mut list = bb_command();
    list.current_dir(temp.path())
        .env("BB_CONFIG_PATH", config)
        .args([
            "-R",
            "team/service",
            "deployment",
            "list",
            "--output",
            "json",
        ]);
    assert_eq!(success(list.output().unwrap()).trim(), "[]");
    for output in [
        list.arg("--all").output().unwrap(),
        run(
            &server,
            &["environment", "get", UUID, "--output", "json"],
            "",
        ),
    ] {
        assert_eq!(output.status.code(), Some(1));
        let err: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(err["error"]["message"].as_str().unwrap().contains("origin"));
    }
    redirect.assert_hits(2);
    current.assert_hits(2);
    detail.assert();
    leaked.assert_hits(0);
}

#[test]
fn change_errors_do_not_echo_the_change_body() {
    let server = MockServer::start();
    let submit = server.mock(|when, then| {
        when.method(POST).path(format!("{ENVIRONMENT}/changes"));
        then.status(410)
            .json_body(json!({"error":{"message":"QA Preview"}}));
    });
    let output = run(&server, UPDATE, CHANGE);
    assert_write_error(&output, "text", 410);
    let text = String::from_utf8(output.stderr).unwrap();
    assert!(
        text.contains("CHANGE-3517") && !text.contains("QA Preview"),
        "{text}"
    );
    submit.assert();
}

#[test]
fn usage_and_completions_cover_both_command_levels() {
    for (args, labels) in [
        (&[][..], &["deployment"][..]),
        (&["deployment"], &["list", "get", "environment"]),
        (
            &["deployment", "environment"],
            &[
                "create",
                "update",
                "delete",
                "--confirm",
                "202",
                "Deletion needs the read scope",
            ],
        ),
        (
            &["deployment", "environment", "--help"],
            &[
                "admin:pipeline:bitbucket",
                "repository:admin",
                "Deletion needs the read scope",
                "410",
            ],
        ),
        (
            &["deployment", "environment", "create", "--help"],
            &["--name", "--type", "TEST", "STAGING", "PRODUCTION"],
        ),
        (
            &["deployment", "environment", "delete", "--help"],
            &["--confirm", "WORKSPACE/REPO/UUID"],
        ),
    ] {
        let text = success(bb_command().args(args).output().unwrap());
        for label in labels {
            assert!(text.contains(label), "{text}");
        }
    }
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let script = success(bb_command().args(["completion", shell]).output().unwrap());
        for marker in ["deployment", "environment", "STAGING", "PRODUCTION"] {
            assert!(script.contains(marker), "{shell} missing {marker}");
        }
    }
}
