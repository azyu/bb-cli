use super::*;
use serde_json::Value;
use std::process::Output;

const ACCOUNT: &str = "557058:8a1cf265-5c6b-419c-abb2-a655567e92b4";
const UUID: &str = "cef87f8d-59c1-4144-8872-113344556677";
const USER: &str = "/2.0/users/557058:8a1cf265-5c6b-419c-abb2-a655567e92b4/ssh-keys";
const REPO: &str = "/2.0/repositories/acme/widgets/deploy-keys";
const PROJECT: &str = "/2.0/workspaces/acme/projects/APP/deploy-keys";
// SSH wire fields for "ssh-ed25519" and 32 synthetic bytes.
const KEY: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEB";

fn run(server: &MockServer, args: &[&str], stdin: &str) -> Output {
    let (temp, config) = report_config(server);
    let output = AssertCommand::from_std(bb_command())
        .current_dir(temp.path())
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "remote.origin.url")
        .env(
            "GIT_CONFIG_VALUE_0",
            "https://bitbucket.org/acme/widgets.git",
        )
        .env("BB_CONFIG_PATH", config)
        .args(args)
        .write_stdin(stdin.to_owned())
        .timeout(Duration::from_secs(30))
        .output()
        .unwrap();
    if !output.status.success() {
        for stream in [&output.stdout, &output.stderr] {
            let text = String::from_utf8_lossy(stream);
            for marker in ["AAAAC3Nz", "hidden-", "token-123", "PRIVATE KEY"] {
                assert!(!text.contains(marker), "key diagnostics leaked data");
            }
        }
    }
    output
}

fn success(output: Output) -> String {
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{output:?}"
    );
    String::from_utf8(output.stdout).unwrap()
}

fn as_json(server: &MockServer, args: &[&str], stdin: &str) -> Value {
    let args = [args, &["--output", "json"]].concat();
    serde_json::from_str(&success(run(server, &args, stdin))).unwrap()
}

fn empty_request(request: &HttpMockRequest) -> bool {
    query_is(request, &[]) && request.body.as_deref().unwrap_or_default().is_empty()
}

fn private_key_placeholder(kind: &str) -> String {
    format!("-----BEGIN {kind}-----\nhidden-placeholder\n-----END {kind}-----")
}

#[test]
fn adds_one_public_key_from_file_or_stdin_at_the_selected_scope() {
    let temp = tempdir().unwrap();
    let file = temp.path().join("synthetic key.pub");
    let line = format!("{KEY} build runner");
    fs::write(&file, format!("{line}\r\n")).unwrap();
    for (args, path, status, mut saved) in [
        (
            &[
                "ssh-key",
                "add",
                "--user",
                ACCOUNT,
                "--input",
                file.to_str().unwrap(),
            ][..],
            USER,
            201,
            json!({"type":"ssh_key","uuid":format!("{{{UUID}}}"),"owner":{"account_id":ACCOUNT}}),
        ),
        (
            &[
                "repo",
                "deploy-key",
                "add",
                "-R",
                "acme/widgets",
                "--input",
                "-",
            ],
            REPO,
            200,
            json!({"type":"deploy_key","id":25,"repository":{"full_name":"acme/widgets"}}),
        ),
        (
            &[
                "project",
                "deploy-key",
                "add",
                "--workspace",
                "acme",
                "--key",
                "APP",
                "--input",
                "-",
            ],
            PROJECT,
            200,
            json!({"type":"project_deploy_key","id":"dk-2","project":{"key":"APP"}}),
        ),
    ] {
        let server = MockServer::start();
        saved["key"] = json!(KEY);
        saved["comment"] = json!("build runner");
        saved["label"] = json!("Build agent");
        let post = server.mock(|when, then| {
            when.method(POST)
                .path(path)
                .header("authorization", "Bearer token-123")
                .header("content-type", "application/json")
                .matches(|req| query_is(req, &[]))
                .json_body(json!({"key":line,"label":"Build agent"}));
            then.status(status).json_body(saved.clone());
        });
        let result = as_json(
            &server,
            &[args, &["--label", "Build agent"]].concat(),
            &line,
        );
        assert_eq!(result["label"], "Build agent");
        assert_eq!(result["key"], KEY);
        let id = if path == USER { "uuid" } else { "id" };
        assert_eq!(result[id], saved[id]);
        post.assert();
    }
}

#[test]
fn malformed_or_private_input_never_reaches_http_or_errors() {
    let server = MockServer::start();
    let http = server.mock(|_, then| {
        then.status(500);
    });
    for input in [
        "",
        "  ",
        "hidden-invalid",
        "ssh-ed25519",
        "ssh-ed25519 !!!hidden-base64",
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5",
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA==",
        &private_key_placeholder("OPENSSH PRIVATE KEY"),
        &format!("{KEY}\n{KEY}"),
        &format!("{KEY} {KEY}"),
        &format!("{KEY} hidden-\0data"),
        &format!("{KEY} -----BEGIN PRIVATE KEY-----"),
        &KEY.replace("ssh-ed25519", "ssh-rsa"),
    ] {
        let output = run(
            &server,
            &[
                "ssh-key", "add", "--user", ACCOUNT, "--input", "-", "--output", "json",
            ],
            input,
        );
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stderr.is_empty());
        let failure: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(failure["error"]["code"], "invalid_input");
    }
    http.assert_hits(0);
}

#[test]
fn list_and_get_use_distinct_ids_and_opaque_next_links() {
    let user_item = format!("{USER}/%7B{UUID}%7D");
    for (command, target, collection, id, item, key) in [
        (
            &["ssh-key"][..],
            &["--user", ACCOUNT][..],
            USER,
            UUID,
            user_item,
            json!({"uuid":format!("{{{UUID}}}"),"label":"Runner","fingerprint":"test-fingerprint"}),
        ),
        (
            &["repo", "deploy-key"],
            &["--workspace", "acme", "--repo", "widgets"],
            REPO,
            "25",
            format!("{REPO}/25"),
            json!({"id":25,"label":"Runner","repository":{"full_name":"acme/widgets"}}),
        ),
        (
            &["project", "deploy-key"],
            &["--workspace", "acme", "--key", "APP"],
            PROJECT,
            "dk_2-test.1",
            format!("{PROJECT}/dk_2-test.1"),
            json!({"id":"dk_2-test.1","label":"Runner","project":{"key":"APP"}}),
        ),
    ] {
        let server = MockServer::start();
        let first = server.mock(|when, then| {
            when.method(GET).path(collection).matches(empty_request);
            then.json_body(json!({"values":[key],"next":"/not-requested"}));
        });
        let paged = server.mock(|when, then| {
            when.method(GET)
                .path(collection)
                .matches(|req| query_is(req, &[("pagelen", "100")]));
            then.json_body(json!({"values":[],"next":"/another-path?cursor=a%2Fb%2Bc"}));
        });
        let next = server.mock(|when, then| {
            when.method(GET)
                .path("/another-path")
                .matches(|req| query_is(req, &[("cursor", "a/b+c")]));
            then.json_body(json!({"values":[key]}));
        });
        let get = server.mock(|when, then| {
            when.method(GET).path(item).matches(empty_request);
            then.json_body(key.clone());
        });
        let extra = server.mock(|_, then| {
            then.status(500);
        });
        let table = success(run(&server, &[command, &["list"], target].concat(), ""));
        assert!(
            table.contains("LABEL") && table.contains("Runner") && table.contains(id),
            "{table}"
        );
        let all = as_json(&server, &[command, &["list", "--all"], target].concat(), "");
        assert_eq!(all.as_array().unwrap().len(), 1);
        let one = as_json(&server, &[command, &["get", id], target].concat(), "");
        assert_eq!(one, all[0]);
        assert_eq!(one["label"], "Runner");
        first.assert();
        paged.assert();
        next.assert();
        get.assert();
        extra.assert_hits(0);
    }
}

#[test]
fn user_update_sends_only_the_label_and_braces_the_key_uuid() {
    let server = MockServer::start();
    let put = server.mock(|when, then| {
        when.method(PUT)
            .path(format!(
                "/2.0/users/%7B98765432-1234-1234-1234-123456789abc%7D/ssh-keys/%7B{UUID}%7D"
            ))
            .json_body(json!({"label":"Laptop"}));
        then.json_body(json!({"uuid":UUID,"key":KEY,"label":"Laptop","comment":"unchanged"}));
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    let result = success(run(
        &server,
        &[
            "ssh-key",
            "update",
            &format!("{{{UUID}}}"),
            "--user",
            "{98765432-1234-1234-1234-123456789abc}",
            "--label",
            "Laptop",
        ],
        "",
    ));
    assert!(result.contains("Laptop") && result.contains(UUID) && !result.contains(KEY));
    put.assert();
    extra.assert_hits(0);
}

#[test]
fn repo_update_preserves_the_public_key_and_omitted_fields() {
    for (args, label, comment) in [
        (&["--label", "New label"][..], "New label", "old comment"),
        (&["--comment", "new comment"], "Old label", "new comment"),
        (&["--label", "New label", "--comment", ""], "New label", ""),
    ] {
        let server = MockServer::start();
        let get = server.mock(|when,then| {
            when.method(GET).path(format!("{REPO}/25")).matches(empty_request);
            then.json_body(json!({"id":25,"key":KEY,"comment":"old comment","label":"Old label","extra":"hidden-extra"}));
        });
        let put = server.mock(|when, then| {
            let key = if comment.is_empty() {
                KEY.to_string()
            } else {
                format!("{KEY} {comment}")
            };
            when.method(PUT)
                .path(format!("{REPO}/25"))
                .json_body(json!({"label":label,"key":key}));
            then.json_body(json!({"id":25,"key":KEY,"label":label,"comment":comment}));
        });
        let result = as_json(
            &server,
            &[
                &["-R", "acme/widgets", "repo", "deploy-key", "update", "25"][..],
                args,
            ]
            .concat(),
            "",
        );
        assert_eq!(result["label"], label);
        assert_eq!(result["comment"], comment);
        get.assert();
        put.assert();
    }
}

#[test]
fn delete_requires_the_exact_owner_and_key_and_a_bodyless_204() {
    for (args, target, path) in [
        (
            &["ssh-key", "delete", UUID, "--user", ACCOUNT][..],
            format!("user/{ACCOUNT}/{UUID}"),
            format!("{USER}/%7B{UUID}%7D"),
        ),
        (
            &["repo", "deploy-key", "delete", "25", "-R", "acme/widgets"],
            "repo/acme/widgets/25".to_string(),
            format!("{REPO}/25"),
        ),
        (
            &[
                "project",
                "deploy-key",
                "delete",
                "abc",
                "--workspace",
                "acme",
                "--key",
                "APP",
            ],
            "project/acme/APP/abc".to_string(),
            format!("{PROJECT}/abc"),
        ),
    ] {
        let server = MockServer::start();
        let delete = server.mock(|when, then| {
            when.method(DELETE).path(path).matches(empty_request);
            then.status(204);
        });
        let other = server.mock(|_, then| {
            then.status(500);
        });
        assert_eq!(run(&server, args, "").status.code(), Some(2));
        for wrong in ["yes", &format!("{target}x"), &format!("other/{target}")] {
            let output = run(&server, &[args, &["--confirm", wrong]].concat(), "");
            assert_eq!(output.status.code(), Some(1));
            assert!(String::from_utf8_lossy(&output.stderr).contains("--confirm"));
        }
        delete.assert_hits(0);
        let result = as_json(&server, &[args, &["--confirm", &target]].concat(), "");
        assert_eq!(
            result,
            json!({"target":target,"action":"deleted","ok":true})
        );
        delete.assert();
        other.assert_hits(0);
    }
}

#[test]
fn invalid_or_ambiguous_selectors_and_labels_fail_before_http_even_in_a_clone() {
    let server = MockServer::start();
    let http = server.mock(|_, then| {
        then.status(500);
    });
    let invalid: &[&[&str]] = &[
        &["ssh-key", "list", "--user", "alice@example.org"],
        &["ssh-key", "list", "--user", "{not-a-uuid}"],
        &["ssh-key", "list", "--user", ".."],
        &["ssh-key", "list", "--user", UUID],
        &["ssh-key", "get", "25", "--user", ACCOUNT],
        &["ssh-key", "update", UUID, "--user", ACCOUNT, "--label", " "],
        &[
            "ssh-key",
            "add",
            "--user",
            ACCOUNT,
            "--input",
            "hidden-file.pub",
        ],
        &["repo", "deploy-key", "list"],
        &["repo", "deploy-key", "list", "--workspace", "acme"],
        &[
            "repo",
            "deploy-key",
            "add",
            "--repo",
            "widgets",
            "--input",
            "-",
        ],
        &[
            "repo",
            "deploy-key",
            "add",
            "-R",
            "acme/widgets",
            "--input",
            "-",
            "--label",
            "two\nlines",
        ],
        &["repo", "deploy-key", "get", "25", "-R", "../widgets"],
        &["repo", "deploy-key", "get", "25", "-R", "acme/.."],
        &[
            "repo",
            "deploy-key",
            "update",
            "25",
            "-R",
            "acme/widgets",
            "--comment",
            "hidden-\nextra",
        ],
        &["project", "deploy-key", "list", "--key", "APP"],
        &[
            "project",
            "deploy-key",
            "get",
            "25",
            "--workspace",
            "acme",
            "--key",
            "../APP",
        ],
        &[
            "project",
            "deploy-key",
            "get",
            "25",
            "--workspace",
            "acme?bad",
            "--key",
            "APP",
        ],
        &[
            "project",
            "deploy-key",
            "add",
            "--workspace",
            "acme",
            "--key",
            "APP",
            "--input",
            "-",
            "--label",
            "",
        ],
    ];
    for args in invalid {
        let output = run(&server, args, KEY);
        assert_eq!(output.status.code(), Some(1), "{args:?} {output:?}");
        assert!(output.stdout.is_empty());
    }
    for id in [
        "",
        ".",
        "..",
        "..\\widgets",
        "x/y",
        "a%2fb",
        "x?y",
        "x#y",
        "a\nb",
        "foo bar",
    ] {
        let args = [
            "repo",
            "deploy-key",
            "delete",
            id,
            "-R",
            "acme/widgets",
            "--confirm",
            &format!("repo/acme/widgets/{id}"),
        ];
        assert_eq!(run(&server, &args, "").status.code(), Some(1), "{id:?}");
        let args = [
            "project",
            "deploy-key",
            "get",
            id,
            "--workspace",
            "acme",
            "--key",
            "APP",
        ];
        assert_eq!(run(&server, &args, "").status.code(), Some(1), "{id:?}");
    }
    let parse_errors: &[&[&str]] = &[
        &["ssh-key", "list"],
        &["ssh-key", "add", "--user", ACCOUNT],
        &[
            "ssh-key", "update", UUID, "--user", ACCOUNT, "--label", "Work", "--input", "-",
        ],
        &["ssh-key", "list", "--user", ACCOUNT, "-R", "acme/widgets"],
        &[
            "ssh-key", "add", "--user", ACCOUNT, "--input", "one", "--input", "two",
        ],
        &[
            "--profile",
            "other",
            "ssh-key",
            "list",
            "--user",
            ACCOUNT,
            "--profile",
            "default",
        ],
        &[
            "repo",
            "deploy-key",
            "list",
            "-R",
            "acme/widgets",
            "--workspace",
            "acme",
        ],
        &["repo", "deploy-key", "update", "25", "-R", "acme/widgets"],
        &[
            "-Rother/repo",
            "repo",
            "deploy-key",
            "list",
            "--repository=acme/widgets",
        ],
        &["project", "deploy-key", "list", "--workspace", "acme"],
        &[
            "project",
            "deploy-key",
            "list",
            "--workspace",
            "acme",
            "--key",
            "APP",
            "-R",
            "acme/widgets",
        ],
        &[
            "project",
            "--workspace",
            "other",
            "deploy-key",
            "list",
            "--key",
            "APP",
            "--workspace",
            "acme",
        ],
        &[
            "project",
            "deploy-key",
            "update",
            "25",
            "--workspace",
            "acme",
            "--key",
            "APP",
            "--label",
            "New",
        ],
    ];
    for args in parse_errors {
        let output = run(&server, args, "");
        assert_eq!(output.status.code(), Some(2), "{args:?} {output:?}");
        assert!(output.stdout.is_empty());
    }
    http.assert_hits(0);
}

#[test]
fn only_direct_expected_statuses_confirm_keys_and_server_details_are_suppressed() {
    let single = format!("{USER}/%7B{UUID}%7D");
    for (args, method, path, statuses) in [
        (
            &["ssh-key", "list", "--user", ACCOUNT][..],
            "GET",
            USER,
            &[201, 302, 403][..],
        ),
        (
            &["ssh-key", "get", UUID, "--user", ACCOUNT],
            "GET",
            &single,
            &[202, 307, 404],
        ),
        (
            &["ssh-key", "add", "--user", ACCOUNT, "--input", "-"],
            "POST",
            USER,
            &[200, 303, 307, 403],
        ),
        (
            &[
                "ssh-key", "update", UUID, "--user", ACCOUNT, "--label", "Laptop",
            ],
            "PUT",
            &single,
            &[201, 302, 308, 403],
        ),
        (
            &[
                "repo",
                "deploy-key",
                "add",
                "-R",
                "acme/widgets",
                "--input",
                "-",
            ],
            "POST",
            REPO,
            &[201, 307, 403],
        ),
        (
            &[
                "project",
                "deploy-key",
                "add",
                "--workspace",
                "acme",
                "--key",
                "APP",
                "--input",
                "-",
            ],
            "POST",
            PROJECT,
            &[201, 308, 403],
        ),
        (
            &[
                "repo",
                "deploy-key",
                "delete",
                "25",
                "-R",
                "acme/widgets",
                "--confirm",
                "repo/acme/widgets/25",
            ],
            "DELETE",
            "/2.0/repositories/acme/widgets/deploy-keys/25",
            &[200, 202, 303, 403],
        ),
    ] {
        for &status in statuses {
            let server = MockServer::start();
            let request = server.mock(|when, then| {
                when.method(method).path(path);
                then.status(status)
                    .header("location", "/hidden-redirect")
                    .json_body(json!({"error":{"message":format!("hidden-echo {KEY}")}}));
            });
            let other = server.mock(|_, then| {
                then.status(204);
            });
            let mode = if status == 404 { "text" } else { "json" };
            let output = run(&server, &[args, &["--output", mode]].concat(), KEY);
            assert_write_error(&output, mode, status);
            request.assert();
            other.assert_hits(0);
        }
    }
}

#[test]
fn invalid_repository_lookup_cannot_trigger_put() {
    for (status, body) in [
        (302, json!({})),
        (403, json!({"error":{"message":KEY}})),
        (200, json!({"id":25})),
        (200, json!({"id":26,"key":KEY})),
        (
            200,
            json!({"id":25,"key":KEY,"repository":{"full_name":"other/widgets"}}),
        ),
        (200, json!({"id":25,"key":"hidden-invalid"})),
        (200, json!({"id":25,"key":KEY,"comment":"hidden-\nextra"})),
        (
            200,
            json!({"id":25,"key":format!("{KEY} inline"),"comment":"different"}),
        ),
    ] {
        let server = MockServer::start();
        let get = server.mock(|when, then| {
            when.method(GET).path(format!("{REPO}/25"));
            then.status(status)
                .header("location", "/hidden-redirect")
                .json_body(body);
        });
        let other = server.mock(|_, then| {
            then.status(500);
        });
        let output = run(
            &server,
            &[
                "repo",
                "deploy-key",
                "update",
                "25",
                "-R",
                "acme/widgets",
                "--label",
                "New",
            ],
            "",
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        get.assert();
        other.assert_hits(0);
    }
}

#[test]
fn conflicting_identity_label_or_key_cannot_confirm_a_write() {
    for body in [
        json!({"uuid":UUID,"key":KEY,"label":"Wrong"}),
        json!({"uuid":UUID,"key":KEY,"label":"Work","owner":{"account_id":"other"}}),
        json!({"uuid":UUID,"key":KEY,"label":"Work","type":"deploy_key"}),
        json!({"uuid":UUID,"key":format!("{KEY} changed"),"label":"Work","comment":""}),
        json!({"uuid":UUID,"key":KEY,"label":"Work","error":{"message":"hidden-detail"}}),
        json!({"uuid":UUID,"key":"ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgIC","label":"Work"}),
        json!({"key":KEY,"label":"Work"}),
    ] {
        let server = MockServer::start();
        let post = server.mock(|when, then| {
            when.method(POST).path(USER);
            then.status(201).json_body(body);
        });
        let output = run(
            &server,
            &[
                "ssh-key", "add", "--user", ACCOUNT, "--input", "-", "--label", "Work", "--output",
                "json",
            ],
            KEY,
        );
        assert_write_error(&output, "json", 201);
        post.assert();
    }
}

#[test]
fn invalid_or_cross_origin_next_page_fails_without_partial_output() {
    let foreign = MockServer::start();
    let leak = foreign.mock(|_, then| {
        then.status(200);
    });
    for next in [foreign.url("/hidden-page"), "/more".into()] {
        let server = MockServer::start();
        let first = server.mock(|when, then| {
            when.method(GET).path(PROJECT);
            then.json_body(
                json!({"values":[{"id":7,"label":"hidden-first","key":KEY}],"next":next}),
            );
        });
        let later = server.mock(|when, then| {
            when.method(GET).path("/more");
            then.json_body(json!({"values":[{"id":9,"project":{"key":"OTHER"}}]}));
        });
        let output = run(
            &server,
            &[
                "project",
                "deploy-key",
                "list",
                "--workspace",
                "acme",
                "--key",
                "APP",
                "--all",
                "--output",
                "json",
            ],
            "",
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(serde_json::from_slice::<Value>(&output.stdout).unwrap()["error"].is_object());
        first.assert();
        later.assert_hits(usize::from(next == "/more"));
    }
    leak.assert_hits(0);
}

#[test]
fn add_omits_an_unspecified_label_and_filters_unrelated_fields() {
    let server = MockServer::start();
    let post = server.mock(|when, then| {
        when.method(POST).path(USER).json_body(json!({"key":KEY}));
        then.status(201).json_body(json!({
            "uuid":UUID, "key":KEY, "label":"", "comment":null,
            "owner":{"account_id":ACCOUNT,"display_name":"hidden-owner"},
            "links":{"self":{"href":"hidden-link"}}
        }));
    });
    let output = as_json(
        &server,
        &["ssh-key", "add", "--user", ACCOUNT, "--input", "-"],
        KEY,
    );
    assert_eq!(
        output,
        json!({"uuid":UUID,"key":KEY,"label":"","comment":null})
    );
    post.assert();
}

#[test]
fn private_and_multiple_key_files_are_rejected_locally() {
    let server = MockServer::start();
    let http = server.mock(|_, then| {
        then.status(500);
    });
    let temp = tempdir().unwrap();
    let file = temp.path().join("hidden-input.pub");
    for bytes in [
        &private_key_placeholder("PRIVATE KEY"),
        &format!("{KEY}\r\n{KEY}\r\n"),
    ] {
        fs::write(&file, bytes).unwrap();
        let args = [
            "repo",
            "deploy-key",
            "add",
            "-R",
            "acme/widgets",
            "--input",
            file.to_str().unwrap(),
        ];
        let output = run(&server, &args, "");
        assert_eq!(output.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&output.stderr).contains("OpenSSH public key"));
    }
    http.assert_hits(0);
}

#[test]
fn repository_update_never_replays_a_failed_put() {
    for status in [201, 307, 403] {
        let server = MockServer::start();
        let get = server.mock(|when, then| {
            when.method(GET)
                .path(format!("{REPO}/25"))
                .matches(empty_request);
            then.json_body(json!({"id":25,"key":format!("{KEY} keep this")}));
        });
        let put = server.mock(|when, then| {
            when.method(PUT)
                .path(format!("{REPO}/25"))
                .json_body(json!({"key":format!("{KEY} keep this"),"label":"New"}));
            then.status(status)
                .header("location", "/hidden-redirect")
                .json_body(json!({"error":{"message":format!("hidden-body {KEY}")}}));
        });
        let extra = server.mock(|_, then| {
            then.status(200);
        });
        let args = [
            "repo",
            "deploy-key",
            "edit",
            "25",
            "-R",
            "acme/widgets",
            "--label",
            "New",
            "--output",
            "json",
        ];
        assert_write_error(&run(&server, &args, ""), "json", status);
        get.assert();
        put.assert();
        extra.assert_hits(0);
    }
}

#[test]
fn help_and_completions_expose_only_supported_key_actions() {
    let text = |args: &[&str]| success(bb_command().args(args).output().unwrap());
    assert!(text(&["--help"]).contains("ssh-key"));
    for group in [
        &["ssh-key"][..],
        &["repo", "deploy-key"],
        &["project", "deploy-key"],
    ] {
        let help = text(&[group, &["--help"]].concat());
        for action in ["list", "get", "add", "update", "delete"] {
            let supported = group[0] != "project" || action != "update";
            assert_eq!(
                help.lines()
                    .any(|line| line.split_whitespace().next() == Some(action)),
                supported,
                "{help}"
            );
            if !supported {
                continue;
            }
            let flags = text(&[group, &[action, "--help"]].concat());
            for (name, visible) in [
                ("--user", group[0] == "ssh-key"),
                ("--key", group[0] == "project"),
                ("--repository", group[0] == "repo"),
                ("--input", action == "add"),
                ("--label", matches!(action, "add" | "update")),
                ("--comment", group[0] == "repo" && action == "update"),
                ("--confirm", action == "delete"),
                ("--all", action == "list"),
                ("--output", true),
            ] {
                assert_eq!(flags.contains(name), visible, "{name} in {flags}");
            }
        }
    }
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let script = text(&["completion", shell]).replace("-l ", "--");
        for word in [
            "ssh-key",
            "deploy-key",
            "--input",
            "--label",
            "--comment",
            "--confirm",
        ] {
            assert!(script.contains(word), "{shell} missing {word}");
        }
    }
}
