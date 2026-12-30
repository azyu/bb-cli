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

// SSH wire fields for a type name and synthetic bytes. Bitbucket can still hold such keys.
const SHORT_RSA: &str =
    "ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAAAIQCqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqg==";
const SECURITY_KEY: &str = "sk-ssh-ed25519@openssh.com AAAAGnNrLXNzaC1lZDI1NTE5QG9wZW5zc2guY29tAAAAIAEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAAAABHNzaDo=";

#[test]
fn stored_keys_that_input_rejects_stay_visible_but_cannot_be_added() {
    let stored = [
        json!({"id":1,"key":KEY,"label":"Private key of CI","comment":"build\trunner"}),
        json!({"id":2,"key":SHORT_RSA,"label":"Old \u{1b}[31mserver","comment":"old"}),
        json!({"id":3,"key":SECURITY_KEY,"label":"Laptop","comment":null}),
        json!({"id":4,"key":format!("{KEY} inline\n"),"label":"Trailing"}),
        json!({"id":5,"key":format!("{KEY} inline"),"label":"Both","comment":"other"}),
    ];
    let server = MockServer::start();
    let list = server.mock(|when, then| {
        when.method(GET).path(REPO);
        then.json_body(json!({"values":stored}));
    });
    let args = ["repo", "deploy-key", "list", "-R", "acme/widgets"];
    assert_eq!(as_json(&server, &args, ""), json!(stored));
    let table = success(run(&server, &args, ""));
    for text in [
        "Private key of CI",
        "build runner",
        "Old [31mserver",
        "Both",
    ] {
        assert!(table.contains(text), "{table}");
    }
    assert!(!table.contains(['\t', '\u{1b}']), "{table:?}");
    list.assert_hits(2);

    for item in &stored {
        let server = MockServer::start();
        let id = item["id"].to_string();
        let get = server.mock(|when, then| {
            when.method(GET).path(format!("{REPO}/{id}"));
            then.json_body(item.clone());
        });
        let args = ["repo", "deploy-key", "get", &id, "-R", "acme/widgets"];
        assert_eq!(&as_json(&server, &args, ""), item);
        let text = success(run(&server, &args, ""));
        assert!(
            text.contains("Label: ") && !text.contains(['\t', '\u{1b}']),
            "{text:?}"
        );
        get.assert_hits(2);
    }

    // The help tells the user to replace such a key before the deletion.
    for key in [SHORT_RSA, SECURITY_KEY] {
        let server = MockServer::start();
        let post = server.mock(|_, then| {
            then.status(500);
        });
        let args = [
            "repo",
            "deploy-key",
            "add",
            "-R",
            "acme/widgets",
            "--input",
            "-",
        ];
        let output = run(&server, &args, key);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        post.assert_hits(0);
    }
}

#[test]
fn normalized_metadata_confirms_a_write() {
    for (input, key, comment) in [
        (
            "build runner",
            format!("{KEY} build runner\n"),
            json!("build runner "),
        ),
        ("me@host\u{a0}", KEY.to_owned(), json!("me@host\u{a0}")),
        ("me@host\u{a0}", KEY.to_owned(), json!("me@host")),
        ("me@host\u{a0}", format!("{KEY} me@host\u{a0}"), Value::Null),
    ] {
        let server = MockServer::start();
        let line = format!("{KEY} {input}");
        let post = server.mock(|when, then| {
            when.method(POST)
                .path(REPO)
                .json_body(json!({"key":line,"label":" CI "}));
            then.json_body(json!({"id":25,"key":key,"label":"CI","comment":comment}));
        });
        let args = [
            "repo",
            "deploy-key",
            "add",
            "-R",
            "acme/widgets",
            "--input",
            "-",
            "--label",
            " CI ",
        ];
        let text = success(run(&server, &args, &line));
        assert!(text.contains("Label: CI"), "{text}");
        post.assert();
    }
}

#[test]
fn an_accepted_write_with_an_unreadable_body_advises_checking_the_key() {
    for body in ["", "<html>hidden-page</html>", "[]"] {
        let server = MockServer::start();
        let post = server.mock(|when, then| {
            when.method(POST).path(REPO);
            then.status(200).body(body);
        });
        let args = [
            "repo",
            "deploy-key",
            "add",
            "-R",
            "acme/widgets",
            "--input",
            "-",
        ];
        let output = run(&server, &args, KEY);
        assert_write_error(&output, "text", 200);
        let message = String::from_utf8(output.stderr).unwrap();
        assert!(
            message.contains("Check the key before retrying"),
            "{message}"
        );
        post.assert();
    }
}

#[test]
fn another_key_owner_or_comment_cannot_confirm_a_write() {
    let account = "{98765432-1234-1234-1234-123456789abc}";
    let other = "{00000000-0000-4000-8000-000000000000}";
    let user_path =
        format!("/2.0/users/%7B98765432-1234-1234-1234-123456789abc%7D/ssh-keys/%7B{UUID}%7D");
    for body in [
        json!({"uuid":other,"label":"Laptop"}),
        json!({"uuid":UUID,"label":"Laptop","owner":{"uuid":other}}),
    ] {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(GET).path(&user_path);
            then.json_body(json!({"uuid":UUID,"key":KEY}));
        });
        let put = server.mock(|when, then| {
            when.method(PUT).path(&user_path);
            then.json_body(body);
        });
        let args = [
            "ssh-key", "update", UUID, "--user", account, "--label", "Laptop",
        ];
        assert_write_error(&run(&server, &args, ""), "text", 200);
        put.assert();
    }

    let server = MockServer::start();
    let post = server.mock(|when, then| {
        when.method(POST).path(REPO);
        then.json_body(json!({"id":25,"key":KEY,"comment":"old"}));
    });
    let args = [
        "repo",
        "deploy-key",
        "add",
        "-R",
        "acme/widgets",
        "--input",
        "-",
    ];
    assert_write_error(&run(&server, &args, &format!("{KEY} new")), "text", 200);
    post.assert();
}

#[test]
fn a_key_that_echoes_the_token_is_never_printed() {
    let server = MockServer::start();
    let get = server.mock(|when, then| {
        when.method(GET).path(format!("{REPO}/25"));
        then.json_body(json!({"id":25,"key":KEY,"label":"see token-123"}));
    });
    let args = ["repo", "deploy-key", "get", "25", "-R", "acme/widgets"];
    let output = run(&server, &args, "");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    get.assert();
}

#[test]
fn user_update_keeps_the_stored_comment_and_braces_the_key_uuid() {
    let path =
        format!("/2.0/users/%7B98765432-1234-1234-1234-123456789abc%7D/ssh-keys/%7B{UUID}%7D");
    let with_comment = json!({"label":"Laptop","key":format!("{KEY} me@old host")});
    for (stored, comment, sent) in [
        (KEY.to_owned(), json!("me@old host"), &with_comment),
        (format!("{KEY} me@old host"), Value::Null, &with_comment),
        (KEY.to_owned(), json!(""), &json!({"label":"Laptop"})),
    ] {
        let server = MockServer::start();
        let get = server.mock(|when, then| {
            when.method(GET).path(&path).matches(empty_request);
            then.json_body(json!({"uuid":UUID,"key":stored,"label":"Old","comment":comment}));
        });
        let put = server.mock(|when, then| {
            when.method(PUT).path(&path).json_body(sent.clone());
            then.json_body(json!({"uuid":UUID,"key":stored,"label":"Laptop","comment":comment}));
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
        get.assert();
        put.assert();
    }
}

#[test]
fn user_update_fails_if_the_response_lost_the_comment_or_changed_the_key() {
    let path = format!("{USER}/%7B{UUID}%7D");
    let other = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgIC";
    for (key, comment) in [(KEY, ""), (KEY, "other"), (other, "me@host")] {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(GET).path(&path);
            then.json_body(json!({"uuid":UUID,"key":KEY,"label":"Old","comment":"me@host"}));
        });
        let put = server.mock(|when, then| {
            when.method(PUT).path(&path);
            then.json_body(json!({"uuid":UUID,"key":key,"label":"Laptop","comment":comment}));
        });
        let args = [
            "ssh-key", "update", UUID, "--user", ACCOUNT, "--label", "Laptop",
        ];
        assert_write_error(&run(&server, &args, ""), "text", 200);
        put.assert();
    }
}

#[test]
fn user_update_sends_nothing_without_a_usable_stored_key() {
    let path = format!("{USER}/%7B{UUID}%7D");
    let other = "{00000000-0000-4000-8000-000000000000}";
    for (status, body) in [
        (404, json!({"error":{"message":"hidden-detail"}})),
        (302, json!({})),
        (200, json!({"uuid":other,"key":KEY,"comment":"me@host"})),
        (200, json!({"uuid":UUID,"label":"Old","comment":"me@host"})),
        (
            200,
            json!({"uuid":UUID,"key":format!("{KEY} one"),"comment":"two"}),
        ),
    ] {
        let server = MockServer::start();
        let get = server.mock(|when, then| {
            when.method(GET).path(&path);
            then.status(status)
                .header("location", "/hidden-redirect")
                .json_body(body);
        });
        let extra = server.mock(|_, then| {
            then.status(500);
        });
        let args = [
            "ssh-key", "update", UUID, "--user", ACCOUNT, "--label", "Laptop",
        ];
        let output = run(&server, &args, "");
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        get.assert();
        extra.assert_hits(0);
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
            if method == "PUT" {
                server.mock(|when, then| {
                    when.method(GET).path(path);
                    then.json_body(json!({"uuid":UUID,"key":KEY}));
                });
            }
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
fn an_invalid_or_conflicting_lookup_prints_no_key() {
    for (status, body) in [
        (302, json!({})),
        (403, json!({"error":{"message":KEY}})),
        (200, json!({"id":26,"key":KEY})),
        (
            200,
            json!({"id":25,"key":KEY,"repository":{"full_name":"other/widgets"}}),
        ),
        (200, json!({"id":25,"key":"hidden-invalid"})),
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
        let args = ["-R", "acme/widgets", "repo", "deploy-key", "get", "25"];
        let output = run(&server, &args, "");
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
fn deploy_keys_reject_update_and_edit_before_http() {
    let server = MockServer::start();
    let http = server.mock(|_, then| {
        then.status(500);
    });
    for (group, target) in [
        ("repo", &["-R", "acme/widgets"][..]),
        ("project", &["--workspace", "acme", "--key", "APP"]),
    ] {
        for action in ["update", "edit"] {
            let command = [group, "deploy-key", action, "25", "--label", "New"];
            let output = run(&server, &[&command[..], target].concat(), "");
            assert_eq!(output.status.code(), Some(2), "{command:?} {output:?}");
            let error = String::from_utf8(output.stderr).unwrap();
            assert!(
                error.contains(&format!("unrecognized subcommand '{action}'")),
                "{error}"
            );
        }
    }
    http.assert_hits(0);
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
        let rule = "Bitbucket cannot change a deploy key";
        assert!(text(group).contains(rule));
        assert_eq!(help.contains(rule), group[0] != "ssh-key", "{help}");
        for action in ["list", "get", "add", "update", "delete"] {
            let supported = group[0] == "ssh-key" || action != "update";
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
            assert!(!flags.contains("account IDs without a colon"), "{flags}");
            for (name, visible) in [
                ("--user", group[0] == "ssh-key"),
                ("--key", group[0] == "project"),
                ("--repository", group[0] == "repo"),
                ("--input", action == "add"),
                ("--label", matches!(action, "add" | "update")),
                ("--comment", false),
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
        for word in ["ssh-key", "deploy-key", "--input", "--label", "--confirm"] {
            assert!(script.contains(word), "{shell} missing {word}");
        }
        let words = |c: char| !c.is_ascii_alphanumeric() && c != '-';
        assert!(!script.split(words).any(|word| word == "--comment"));
    }
    // The completion tests skip fish if it is not installed.
    let fish = text(&["completion", "fish"]);
    assert!(!fish.contains("deploy-key:update") && !fish.contains("deploy-key:edit"));
    let actions = "'__bb_repo_at repo,project deploy-key' -a \"list get view add delete\"";
    assert!(fish.contains(actions), "missing {actions}");
}
