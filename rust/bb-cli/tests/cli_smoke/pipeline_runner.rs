use super::*;
use serde_json::Value;
use std::process::Output;

const ID: &str = "b0aa2ab8-41ee-44c9-b211-6449464f9e31";
const BRACED: &str = "{b0aa2ab8-41ee-44c9-b211-6449464f9e31}";
const OTHER: &str = "{a59b41ac-7852-4bd8-81c6-ea9796c71bf4}";
const REPO: &str = "/2.0/repositories/acme/widgets/pipelines-config/runners";
const WORKSPACE: &str = "/2.0/workspaces/acme/pipelines-config/runners";
const SCOPES: [(&str, &[&str]); 2] = [
    (REPO, &["-R", "acme/widgets"]),
    (WORKSPACE, &["--workspace", "acme"]),
];

const DISCARDED: &str = "A runner from this request cannot be installed, because the CLI did not keep its one-time credentials. Delete it and create another one with --credentials-file PATH";

fn detail(collection: &str) -> String {
    format!("{collection}/%7B{ID}%7D")
}

fn runner() -> Value {
    json!({
        "type":"pipeline_runner", "uuid":BRACED, "name":"Builder",
        "labels":["self.hosted","linux","ci.fast"],
        "state":{"status":"ONLINE","cordoned":false,"version":{"version":"hidden.version"}},
        "oauth_client":{"id":"hidden.id","client_id":"hidden.client","secret":"hidden.secret",
                        "token_endpoint":"https://hidden.endpoint","audience":"hidden.audience"},
        "registration_token":"hidden.registration",
        "extra":{"registration":{"command":"hidden.command"},"nested":"hidden.metadata"}
    })
}

fn run(server: &MockServer, args: &[&str]) -> Output {
    run_at(&format!("{}/2.0", server.base_url()), args)
}

fn run_at(base_url: &str, args: &[&str]) -> Output {
    let temp = tempdir().unwrap();
    let config = temp.path().join("config.json");
    write_config(&config, base_url);
    let output = bb_command()
        .current_dir(temp.path())
        .env("BB_CONFIG_PATH", config)
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "remote.origin.url")
        .env("GIT_CONFIG_VALUE_0", "git@bitbucket.org:other/inferred.git")
        .args(["pipeline", "runner"])
        .args(args)
        .output()
        .unwrap();
    for stream in [&output.stdout, &output.stderr] {
        let text = String::from_utf8_lossy(stream);
        for private in ["hidden.", "token-123", "oauth_client", "registration_token"] {
            assert!(!text.contains(private), "sensitive runner output");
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

// Creation always says that the new runner cannot be installed.
fn created(output: Output) -> String {
    let notice = String::from_utf8(output.stderr.clone()).unwrap();
    assert!(
        output.status.success() && notice.contains("cannot be installed"),
        "{output:?}"
    );
    assert_eq!(notice.lines().count(), 1, "{notice}");
    String::from_utf8(output.stdout).unwrap()
}

// httpmock cannot change its answer to a repeated GET.
fn answer_in_order(answers: Vec<Value>) -> (String, std::thread::JoinHandle<Vec<String>>) {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/2.0", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let answer_one = |answer: Value| {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            let mut request = String::new();
            reader.read_line(&mut request).unwrap();
            let mut length = 0;
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                match header.trim_end().split_once(": ") {
                    Some((name, value)) if name.eq_ignore_ascii_case("content-length") => {
                        length = value.parse().unwrap();
                    }
                    Some(_) => {}
                    None => break,
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let answer = answer.to_string();
            write!(
                &stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{answer}",
                answer.len()
            )
            .unwrap();
            let method = request.split(' ').next().unwrap();
            format!("{method} {}", String::from_utf8(body).unwrap())
        };
        answers.into_iter().map(answer_one).collect()
    });
    (url, server)
}

fn requests(server: std::thread::JoinHandle<Vec<String>>) -> Vec<String> {
    for _ in 0..200 {
        if server.is_finished() {
            return server.join().unwrap();
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("the CLI sent fewer requests than expected");
}

fn as_json(server: &MockServer, args: &[&str]) -> Value {
    let output = run(server, &[args, &["--output", "json"]].concat());
    serde_json::from_str(&success(output)).unwrap()
}

fn no_query_or_body(request: &HttpMockRequest) -> bool {
    query_is(request, &[]) && request.body.as_deref().unwrap_or_default().is_empty()
}

#[test]
fn list_selects_explicit_scopes_and_follows_opaque_next_only_with_all() {
    let server = MockServer::start();
    let first = server.mock(|when, then| {
        when.method(GET).path(REPO).matches(no_query_or_body);
        then.json_body(json!({"values":[runner()],"next":"/unused"}));
    });
    let paged = server.mock(|when, then| {
        when.method(GET)
            .path(WORKSPACE)
            .matches(|r| query_is(r, &[("pagelen", "100")]));
        then.json_body(json!({"values":[runner()],"next":"/more?cursor=x%2Fy%2B1"}));
    });
    let next = server.mock(|when, then| {
        when.method(GET)
            .path("/more")
            .matches(|r| query_is(r, &[("cursor", "x/y+1")]));
        let mut second = runner();
        second["uuid"] = json!(OTHER);
        second["state"]["status"] = json!("UNHEALTHY");
        then.json_body(json!({"values":[second]}));
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    let table = success(run(
        &server,
        &["--workspace", "acme", "--repo", "widgets", "list"],
    ));
    for word in [
        "UUID", "NAME", "STATUS", "LABELS", BRACED, "Builder", "ONLINE", "ci.fast",
    ] {
        assert!(table.contains(word), "{table}");
    }
    let list = as_json(&server, &["list", "--all", "--workspace", "acme"]);
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert_eq!(
        list[0],
        json!({
            "uuid":BRACED, "name":"Builder", "labels":["self.hosted","linux","ci.fast"],
            "state":{"status":"ONLINE"}
        })
    );
    assert_eq!(list[1]["uuid"], OTHER);
    assert_eq!(list[1]["state"], json!({"status":"UNHEALTHY"}));
    first.assert();
    paged.assert();
    next.assert();
    extra.assert_hits(0);
}

#[test]
fn create_sends_only_name_and_labels_and_omits_one_time_credentials() {
    for (collection, scope) in SCOPES {
        let server = MockServer::start();
        let create = server.mock(|when, then| {
            when.method(POST)
                .path(collection)
                .matches(|r| query_is(r, &[]))
                .json_body(json!({"name":"Builder","labels":["self.hosted","linux","ci.fast"]}));
            let mut value = runner();
            value["state"]["status"] = json!("UNREGISTERED");
            then.status(200).json_body(value);
        });
        let args = [
            scope,
            &[
                "create",
                "--name",
                "Builder",
                "--label",
                "self.hosted",
                "--label",
                "linux",
                "--label",
                "ci.fast",
            ],
        ]
        .concat();
        let text = created(run(&server, &args));
        for word in ["Builder", BRACED, "UNREGISTERED", "ci.fast"] {
            assert!(text.contains(word));
        }
        let saved = created(run(&server, &[&args[..], &["--output", "json"]].concat()));
        assert_eq!(
            serde_json::from_str::<Value>(&saved).unwrap(),
            json!({
                "uuid":BRACED,"name":"Builder","labels":["self.hosted","linux","ci.fast"],
                "state":{"status":"UNREGISTERED"}
            })
        );
        create.assert_hits(2);
    }
}

#[test]
fn get_uses_the_runner_uuid_for_both_scopes_and_reports_all_documented_statuses() {
    for (i, status) in [
        "ONLINE",
        "OFFLINE",
        "UNHEALTHY",
        "ENABLED",
        "DISABLED",
        "UNREGISTERED",
    ]
    .into_iter()
    .enumerate()
    {
        let (collection, scope) = SCOPES[i % 2];
        let server = MockServer::start();
        let get = server.mock(|when, then| {
            when.method(GET)
                .path(detail(collection))
                .matches(no_query_or_body);
            let mut value = runner();
            value["state"]["status"] = json!(status);
            then.json_body(value);
        });
        let text = success(run(&server, &[&["view", BRACED], scope].concat()));
        for word in [BRACED, "Builder", status, "self.hosted", "linux", "ci.fast"] {
            assert!(text.contains(word));
        }
        assert_eq!(
            as_json(&server, &[scope, &["get", ID]].concat()),
            json!({
                "name":"Builder","uuid":BRACED,"labels":["self.hosted","linux","ci.fast"],
                "state":{"status":status}
            })
        );
        get.assert_hits(2);
    }
}

#[test]
fn create_accepts_zero_or_ten_custom_labels_in_addition_to_system_defaults() {
    let mut labels = vec!["self.hosted", "linux.arm64"];
    labels.extend(["a", "b", "c", "d", "e", "f", "g", "h", "i", "ci.10"]);
    for supplied in [&[][..], &labels[..]] {
        let server = MockServer::start();
        let create = server.mock(|when, then| {
            when.method(POST)
                .path(WORKSPACE)
                .json_body(json!({"name":"Builder","labels":supplied}));
            let mut value = runner();
            value["labels"] = if supplied.is_empty() {
                json!(["self.hosted", "linux"])
            } else {
                json!(labels)
            };
            then.json_body(value);
        });
        let mut args = vec!["create", "--workspace", "acme", "--name", "Builder"];
        for label in supplied {
            args.extend(["--label", label]);
        }
        args.extend(["--output", "json"]);
        let value: Value = serde_json::from_str(&created(run(&server, &args))).unwrap();
        assert_eq!(
            value["labels"].as_array().unwrap().len(),
            supplied.len().max(2)
        );
        create.assert();
    }
}

#[test]
fn update_preserves_omitted_fields_and_sends_only_name_and_labels() {
    for (collection, scope) in SCOPES {
        let server = MockServer::start();
        let get = server.mock(|when, then| {
            when.method(GET)
                .path(detail(collection))
                .matches(no_query_or_body);
            then.json_body(runner());
        });
        for (changes, name, labels) in [
            (
                &["--name", "New name"][..],
                "New name",
                vec!["self.hosted", "linux", "ci.fast"],
            ),
            (
                &["--label", "gpu", "--label", "ci.2"],
                "Builder",
                vec!["self.hosted", "linux", "gpu", "ci.2"],
            ),
            (
                &["--name", "Renamed", "--label", "linux", "--label", "gpu"],
                "Renamed",
                vec!["self.hosted", "linux", "gpu"],
            ),
        ] {
            let put = server.mock(|when, then| {
                when.method(PUT)
                    .path(detail(collection))
                    .matches(|r| query_is(r, &[]))
                    .json_body(json!({"name":name, "labels":labels}));
                let mut saved = runner();
                saved["name"] = json!(name);
                saved["labels"] = json!(labels.iter().rev().collect::<Vec<_>>());
                then.json_body(saved);
            });
            let value = as_json(&server, &[&["edit", ID], scope, changes].concat());
            assert_eq!(value["name"], name);
            assert_eq!(value["labels"][0], *labels.last().unwrap());
            assert_eq!(value["state"], json!({"status":"ONLINE"}));
            assert_eq!(put.hits(), 1);
        }
        get.assert_hits(3);
    }
}

#[test]
fn update_reads_again_when_put_answers_with_the_previous_runner() {
    let mut updated = runner();
    updated["name"] = json!("Renamed");
    updated["labels"] = json!(["linux", "self.hosted", "gpu"]);
    let args = |mode| {
        let changes = ["--name", "Renamed", "--label", "gpu", "--output", mode];
        [&["update", ID, "-R", "acme/widgets"][..], &changes].concat()
    };
    for mode in ["text", "json"] {
        let (url, server) = answer_in_order(vec![runner(), runner(), updated.clone()]);
        let text = success(run_at(&url, &args(mode)));
        assert!(text.contains("Renamed") && text.contains("gpu"), "{text}");
        assert!(!text.contains("ci.fast"), "{text}");
        let requests = requests(server);
        assert_eq!(
            (requests[0].as_str(), requests[2].as_str()),
            ("GET ", "GET ")
        );
        let body: Value = serde_json::from_str(requests[1].strip_prefix("PUT ").unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"name":"Renamed","labels":["self.hosted","linux","gpu"]})
        );
    }

    let mut other = updated.clone();
    other["uuid"] = json!(OTHER);
    let mut echo = updated.clone();
    echo["oauth_client"]["secret"] = json!("gpu");
    let mut half = updated.clone();
    half["labels"] = runner()["labels"].clone();
    let mut secret_label = runner();
    secret_label["oauth_client"]["secret"] = json!("gpu");
    for (put, last) in [
        (runner(), runner()),
        (runner(), other),
        (runner(), echo),
        (runner(), half),
        (runner(), json!([])),
        (secret_label, updated),
    ] {
        let (url, server) = answer_in_order(vec![runner(), put, last]);
        let output = run_at(&url, &args("json"));
        assert_write_error(&output, "json", 200);
        let message = String::from_utf8(output.stdout).unwrap();
        assert!(message.contains("accepted the update"), "{message}");
        assert_eq!(requests(server).len(), 3);
    }
}

#[test]
fn an_accepted_write_with_an_unreadable_body_advises_checking_the_runner() {
    for body in ["", "<html>hidden.page</html>", "[]"] {
        for (method, args) in [
            (POST, &["create", "--name", "Renamed"][..]),
            (PUT, &["update", ID, "--name", "Renamed"]),
        ] {
            let server = MockServer::start();
            let update = args[0] == "update";
            let get = server.mock(|when, then| {
                when.method(GET).path(detail(WORKSPACE));
                then.json_body(runner());
            });
            let write = server.mock(|when, then| {
                when.method(method);
                then.status(200).body(body);
            });
            let output = run(&server, &[args, &["--workspace", "acme"]].concat());
            assert_write_error(&output, "text", 200);
            let message = String::from_utf8(output.stderr).unwrap();
            assert!(
                message.contains("Check the runner before retrying"),
                "{message}"
            );
            assert_eq!(message.contains(DISCARDED), !update, "{message}");
            assert_eq!(get.hits(), usize::from(update));
            write.assert();
        }
    }
}

#[test]
fn update_keeps_or_replaces_the_single_platform_label() {
    for platform in ["linux", "linux.arm64", "linux.shell", "windows", "macos"] {
        for (label, expected) in [
            ("gpu", json!(["self.hosted", platform, "gpu"])),
            ("macos", json!(["self.hosted", "macos"])),
        ] {
            let mut current = runner();
            current["labels"] = json!(["self.hosted", platform, "ci.fast"]);
            let mut saved = current.clone();
            saved["labels"] = expected.clone();
            let (url, server) = answer_in_order(vec![current, saved]);
            success(run_at(
                &url,
                &["update", ID, "--workspace", "acme", "--label", label],
            ));
            let requests = requests(server);
            let body = requests[1].strip_prefix("PUT ").unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(body).unwrap(),
                json!({"name":"Builder","labels":expected})
            );
        }
    }
}

#[test]
fn delete_requires_exact_scope_and_uuid_confirmation_before_a_bodyless_request() {
    for (collection, scope) in SCOPES {
        let server = MockServer::start();
        let delete = server.mock(|when, then| {
            when.method(DELETE)
                .path(detail(collection))
                .matches(no_query_or_body);
            then.status(204);
        });
        let target = if collection == REPO {
            "acme/widgets"
        } else {
            "acme"
        };
        let confirm = format!("{target}/{BRACED}");
        for wrong in [
            BRACED,
            target,
            &format!("other/{BRACED}"),
            &format!("{target}/{ID}"),
            &format!("{target}/{OTHER}"),
        ] {
            let output = run(
                &server,
                &[scope, &["delete", BRACED, "--confirm", wrong]].concat(),
            );
            assert_eq!(output.status.code(), Some(1));
        }
        delete.assert_hits(0);
        let args = [scope, &["delete", BRACED, "--confirm", &confirm]].concat();
        assert_eq!(
            as_json(&server, &args),
            json!({"target":confirm,"action":"deleted","ok":true})
        );
        assert!(success(run(&server, &args)).contains(&confirm));
        delete.assert_hits(2);
    }
}

#[test]
fn ambiguous_scopes_invalid_identifiers_and_bad_changes_make_no_requests() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    for args in [
        &["list", "-R", "acme/widgets", "--repo", "widgets"][..],
        &[
            "list",
            "--workspace",
            "acme",
            "--repository",
            "acme/widgets",
        ],
        &["-Rother/tools", "list", "-R", "acme/widgets"],
        &["--workspace", "other", "list", "--workspace=acme"],
        &[
            "--repo",
            "tools",
            "list",
            "--repo",
            "widgets",
            "--workspace",
            "acme",
        ],
        &[
            "--profile",
            "other",
            "list",
            "--profile",
            "default",
            "--workspace",
            "acme",
        ],
        &["list", "-R", " acme/widgets "],
        &["create", "-R", "acme/widgets"],
        &["delete", ID, "--workspace", "acme"],
        &["update", ID, "--workspace", "acme", "--status", "DISABLED"],
        &["update", ID, "--workspace", "acme", "--cordoned"],
    ] {
        let output = run(&server, args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty());
    }
    for args in [
        &["list"][..],
        &["list", "--repo", "widgets"],
        &["create", "--name", "Builder"],
        &["get", ID, "--workspace", ".."],
        &["list", "--workspace", "a/b"],
        &["list", "--workspace", "acme", "--repo", "..\\other"],
        &["list", "-R", "acme/.."],
        &["list", "-R", "acme/widgets", "--output", "text"],
        &["update", ID, "--workspace", "acme"],
        &["update", ID, "--workspace", "acme", "--name", "bad\nname"],
        &["create", "--workspace", "acme", "--name", "  "],
        &["create", "--workspace", "acme", "--name", &"x".repeat(51)],
        &[
            "update",
            ID,
            "--workspace",
            "acme",
            "--name",
            &"\u{1f680}".repeat(26),
        ],
        &[
            "create",
            "--workspace",
            "acme",
            "--name",
            "Builder",
            "--label",
            "linux",
            "--label",
            "windows",
        ],
        &[
            "create",
            "--workspace",
            "acme",
            "--name",
            "Builder",
            "--label",
            "ci",
            "--label",
            "ci",
        ],
        &[
            "update",
            ID,
            "--workspace",
            "acme",
            "--label",
            "a",
            "--label",
            "b",
            "--label",
            "c",
            "--label",
            "d",
            "--label",
            "e",
            "--label",
            "f",
            "--label",
            "g",
            "--label",
            "h",
            "--label",
            "i",
            "--label",
            "j",
            "--label",
            "k",
        ],
    ] {
        let output = run(&server, args);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(output.stdout.is_empty());
    }
    for uuid in [
        "",
        "42",
        "{bad}",
        "not-a-uuid",
        "..\\other",
        "../other",
        &format!("{ID}%2f"),
        &format!("{{{ID}"),
    ] {
        let output = run(
            &server,
            &["get", uuid, "--workspace", "acme", "--output", "json"],
        );
        assert_eq!(output.status.code(), Some(1));
        let error: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(error["error"]["code"], "invalid_input");
    }
    for label in [
        "", ".", "CI", "é", "gpu-2", "a_b", "ci fast", "ci,fast", "bad\n", "ci ",
    ] {
        let output = run(
            &server,
            &["update", ID, "--workspace", "acme", "--label", label],
        );
        assert_eq!(output.status.code(), Some(1), "{label:?}");
    }
    any.assert_hits(0);
}

#[test]
fn update_rejects_invalid_or_redirected_lookups_before_put() {
    for (status, patch) in [
        (200, json!({"uuid":OTHER})),
        (200, json!({"type":"pipeline"})),
        (200, json!({"error":{"message":"hidden.message"}})),
        (200, json!({"labels":null})),
        (200, json!({"labels":["ci","ci"]})),
        (200, json!({"labels":["bad label"]})),
        (200, json!({"name":null})),
        (200, json!({"state":["ONLINE"]})),
        (200, json!({"state":{"status":"hidden.status"}})),
        (200, json!({"name":"hidden.client"})),
        (201, json!({})),
        (302, json!({})),
        (403, json!({})),
        (404, json!({})),
    ] {
        let server = MockServer::start();
        let get = server.mock(|when, then| {
            when.method(GET).path(detail(REPO));
            let mut value = runner();
            value
                .as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            then.status(status)
                .header("Location", "/hidden.redirect")
                .json_body(value);
        });
        let extra = server.mock(|_, then| {
            then.status(200);
        });
        let output = run(
            &server,
            &[
                "update",
                ID,
                "-R",
                "acme/widgets",
                "--label",
                "gpu",
                "--output",
                "json",
            ],
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stderr.is_empty());
        let error: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(error["error"]["message"].is_string());
        get.assert();
        extra.assert_hits(0);
    }
}

#[test]
fn update_blocks_lookup_credentials_in_new_settings_before_put() {
    for (collection, scope) in SCOPES {
        let server = MockServer::start();
        let current = runner();
        let secret = current["oauth_client"]["secret"].as_str().unwrap();
        let setting = format!("build.{secret}.fast");
        let get = server.mock(|when, then| {
            when.method(GET).path(detail(collection));
            then.json_body(current);
        });
        let extra = server.mock(|_, then| {
            then.status(500);
        });
        for flag in ["--name", "--label"] {
            for mode in ["text", "json"] {
                let output = run(
                    &server,
                    &[scope, &["update", ID, flag, &setting, "--output", mode]].concat(),
                );
                assert_eq!(extra.hits(), 0, "unsafe update reached the server");
                assert_eq!(output.status.code(), Some(1));
                if mode == "json" {
                    assert!(output.stderr.is_empty());
                    let body: Value = serde_json::from_slice(&output.stdout).unwrap();
                    assert_eq!(body["error"]["code"], "invalid_input");
                } else {
                    assert!(output.stdout.is_empty());
                    assert!(!output.stderr.is_empty());
                }
            }
        }
        get.assert_hits(4);
    }
}

#[test]
fn update_rejects_status_echoes_from_either_get_or_put() {
    for (collection, scope) in SCOPES {
        for source in ["GET", "PUT"] {
            let server = MockServer::start();
            let mut current = runner();
            current["state"]["version"]["version"] = json!("5.1.0");
            let mut saved = json!({
                "uuid": BRACED, "name": "Builder 5.1.0", "labels": current["labels"],
                "state": {"status": "UNHEALTHY"}
            });
            if source == "GET" {
                current["oauth_client"]["secret"] = saved["state"]["status"].clone();
            } else {
                saved["oauth_client"] = json!({"secret": saved["state"]["status"]});
            }
            let get = server.mock(|when, then| {
                when.method(GET).path(detail(collection));
                then.json_body(current);
            });
            let put = server.mock(|when, then| {
                when.method(PUT).path(detail(collection));
                then.json_body(saved);
            });
            for mode in ["text", "json"] {
                let args = ["update", ID, "--name", "Builder 5.1.0", "--output", mode];
                let output = run(&server, &[scope, &args].concat());
                for stream in [&output.stdout, &output.stderr] {
                    assert!(!String::from_utf8_lossy(stream).contains("UNHEALTHY"));
                }
                assert_write_error(&output, mode, 200);
            }
            get.assert_hits(2);
            put.assert_hits(2);
        }
    }
}

#[test]
fn writes_require_matching_identity_name_and_labels_even_on_200() {
    for (method, patch) in [
        ("POST", json!({"uuid":"hidden.uuid"})),
        ("POST", json!({"name":"different"})),
        ("POST", json!({"labels":["self.hosted","linux"]})),
        ("POST", json!({"labels":["ci.fast","unexpected"]})),
        ("POST", json!({"error":{"message":"hidden.error"}})),
        ("PUT", json!({"uuid":OTHER})),
        ("PUT", json!({"name":"different"})),
        ("PUT", json!({"labels":["ci.fast"]})),
        (
            "PUT",
            json!({"labels":["self.hosted","linux","ci.fast","unexpected"]}),
        ),
    ] {
        let server = MockServer::start();
        let get = server.mock(|when, then| {
            when.method(GET).path(detail(WORKSPACE));
            then.json_body(runner());
        });
        let write = server.mock(|when, then| {
            when.method(method).path(if method == "POST" {
                WORKSPACE.to_owned()
            } else {
                detail(WORKSPACE)
            });
            let mut value = runner();
            value
                .as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            then.status(200).json_body(value);
        });
        let args = if method == "POST" {
            &["create", "--name", "Builder", "--label", "ci.fast"][..]
        } else {
            &["update", ID, "--name", "Renamed"]
        };
        let output = run(
            &server,
            &[args, &["--workspace", "acme", "--output", "json"]].concat(),
        );
        assert_write_error(&output, "json", 200);
        let message = String::from_utf8(output.stdout).unwrap();
        assert!(!message.contains("Builder"));
        assert_eq!(message.contains(DISCARDED), method == "POST", "{message}");
        // Only a valid answer for the selected runner justifies another read.
        let reads = match (method, patch.get("uuid")) {
            ("POST", _) => 0,
            (_, Some(_)) => 1,
            _ => 2,
        };
        assert_eq!(get.hits(), reads, "{method} {patch}");
        assert_eq!(write.hits(), 1);
    }
}

#[test]
fn echoed_credentials_are_not_printed_in_text_tables_or_json() {
    for (field, value) in [
        ("name", json!("prefix hidden.id suffix")),
        ("name", json!("hidden.client")),
        ("name", json!("token-123")),
        ("labels", json!(["hidden.secret"])),
        ("labels", json!(["hidden.audience"])),
        ("state", json!({"status":"hidden.secret"})),
    ] {
        let server = MockServer::start();
        let mut unsafe_runner = runner();
        unsafe_runner[field] = value;
        let get = server.mock(|when, then| {
            when.method(GET).path(detail(WORKSPACE));
            then.json_body(unsafe_runner.clone());
        });
        let list = server.mock(|when, then| {
            when.method(GET).path(WORKSPACE);
            then.json_body(json!({"values":[runner(),unsafe_runner]}));
        });
        for command in [
            &["get", ID][..],
            &["list"],
            &["get", ID, "--output", "json"],
        ] {
            let output = run(&server, &[command, &["--workspace", "acme"]].concat());
            assert_eq!(output.status.code(), Some(1));
            assert!(!String::from_utf8_lossy(&output.stdout).contains("Builder"));
        }
        get.assert_hits(2);
        list.assert();
    }
}

#[test]
fn public_version_in_a_name_is_safe_but_credentials_from_later_pages_are_not() {
    let server = MockServer::start();
    let get = server.mock(|when, then| {
        when.method(GET).path(detail(WORKSPACE));
        let mut value = runner();
        value["name"] = json!("Builder 5.1.0");
        value["state"]["version"]["version"] = json!("5.1.0");
        then.json_body(value);
    });
    let first = server.mock(|when, then| {
        when.method(GET).path(WORKSPACE);
        let mut value = runner();
        value["name"] = json!("Builder hidden.crosspage");
        then.json_body(json!({"values":[value], "next":"/more"}));
    });
    let next = server.mock(|when, then| {
        when.method(GET).path("/more");
        let mut value = runner();
        value["uuid"] = json!(OTHER);
        value["oauth_client"]["secret"] = json!("hidden.crosspage");
        then.json_body(json!({"values":[value]}));
    });
    let value = as_json(&server, &["get", ID, "--workspace", "acme"]);
    assert_eq!(value["name"], "Builder 5.1.0");
    let output = run(
        &server,
        &["list", "--all", "--workspace", "acme", "--output", "json"],
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let error: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(error.get("error").is_some());
    get.assert();
    first.assert();
    next.assert();
}

#[test]
fn create_rejects_an_echo_even_when_the_public_fields_match_the_request() {
    for key in ["id", "client_id", "secret"] {
        let server = MockServer::start();
        let create = server.mock(|when, then| {
            when.method(POST).path(REPO);
            let mut value = runner();
            value["oauth_client"][key] = json!("Builder");
            then.json_body(value);
        });
        let output = run(
            &server,
            &[
                "create",
                "-R",
                "acme/widgets",
                "--name",
                "Builder",
                "--label",
                "ci.fast",
                "--output",
                "json",
            ],
        );
        assert_write_error(&output, "json", 200);
        assert!(!String::from_utf8_lossy(&output.stdout).contains("Builder"));
        create.assert();
    }
}

// Bitbucket returns the secret once, in the answer to POST.
fn new_runner() -> Value {
    json!({
        "uuid":BRACED, "name":"Builder", "labels":["self.hosted","linux"],
        "state":{"status":"UNREGISTERED"},
        "oauth_client":{"id":"hidden.id","secret":"hidden.secret","audience":"hidden.audience",
                        "token_endpoint":"https://hidden.endpoint"}
    })
}

fn create_with_file(server: &MockServer, path: &std::path::Path, mode: &str) -> Output {
    let path = path.to_str().unwrap();
    let args = ["create", "-R", "acme/widgets", "--name", "Builder"];
    run(
        server,
        &[&args[..], &["--credentials-file", path, "--output", mode]].concat(),
    )
}

#[test]
fn create_saves_the_one_time_credentials_in_a_new_private_file() {
    for mode in ["text", "json"] {
        let server = MockServer::start();
        let create = server.mock(|when, then| {
            when.method(POST)
                .path(REPO)
                .json_body(json!({"name":"Builder","labels":[]}));
            then.json_body(new_runner());
        });
        let temp = tempdir().unwrap();
        let path = temp.path().join("runner.json");
        let text = success(create_with_file(&server, &path, mode));
        if mode == "text" {
            assert!(text.contains(path.to_str().unwrap()), "{text}");
        } else {
            let value: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(value["uuid"], BRACED);
        }
        let saved = fs::read_to_string(&path).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&saved).unwrap(),
            json!({"uuid":BRACED,"oauth_client":new_runner()["oauth_client"]})
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
        create.assert();
    }
}

#[test]
fn create_checks_the_credentials_file_before_the_request() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.json_body(new_runner());
    });
    let temp = tempdir().unwrap();
    let existing = temp.path().join("existing");
    fs::write(&existing, "keep").unwrap();
    let mut paths = vec![
        existing.clone(),
        temp.path().join("missing/runner.json"),
        temp.path().to_owned(),
        "-".into(),
        temp.path().join("new/"),
        temp.path().join("new/."),
    ];
    #[cfg(unix)]
    {
        let link = temp.path().join("link");
        std::os::unix::fs::symlink(temp.path().join("target"), &link).unwrap();
        paths.push(link);
    }
    for path in &paths {
        let output = create_with_file(&server, path, "json");
        assert_eq!(output.status.code(), Some(1), "{path:?} {output:?}");
        let error: Value = serde_json::from_slice(&output.stdout).unwrap();
        let message = error["error"]["message"].as_str().unwrap();
        assert!(message.contains("--credentials-file"), "{message}");
    }
    assert_eq!(fs::read_to_string(&existing).unwrap(), "keep");
    assert!(!temp.path().join("target").exists());
    assert!(!temp.path().join("new").exists());
    any.assert_hits(0);
}

#[test]
fn create_leaves_no_file_without_credentials() {
    let mut no_secret = new_runner();
    no_secret["oauth_client"]
        .as_object_mut()
        .unwrap()
        .remove("secret");
    for (status, body, expected) in [
        (400, json!({}).to_string(), "Bad Request"),
        (200, "[]".into(), DISCARDED),
        (200, "".into(), DISCARDED),
        (200, no_secret.to_string(), "returned no credentials"),
    ] {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(POST).path(REPO);
            then.status(status).body(&body);
        });
        let temp = tempdir().unwrap();
        let path = temp.path().join("runner.json");
        let output = create_with_file(&server, &path, "json");
        assert_write_error(&output, "json", status);
        let message = String::from_utf8(output.stdout).unwrap();
        assert!(message.contains(expected), "{message}");
        assert_eq!(message.contains(ID), body.contains(ID), "{message}");
        assert!(!path.exists());
    }
}

#[test]
fn create_keeps_the_credentials_when_the_settings_are_unconfirmed() {
    for patch in [
        json!({"name":"different"}),
        json!({"labels":["unexpected"]}),
        json!({"state":{"status":"NEW"}}),
    ] {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(POST).path(REPO);
            let mut value = new_runner();
            value
                .as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            then.json_body(value);
        });
        let temp = tempdir().unwrap();
        let path = temp.path().join("runner.json");
        let output = create_with_file(&server, &path, "json");
        assert_write_error(&output, "json", 200);
        let message = String::from_utf8(output.stdout).unwrap();
        assert!(message.contains("credentials were saved"), "{message}");
        assert!(!message.contains("cannot be installed"), "{message}");
        assert!(
            fs::read_to_string(&path).unwrap().contains("hidden.secret"),
            "{patch}"
        );
    }
}

#[test]
fn create_keeps_the_secret_when_the_client_id_is_missing() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(POST).path(REPO);
        let mut value = new_runner();
        value["oauth_client"].as_object_mut().unwrap().remove("id");
        then.json_body(value);
    });
    let temp = tempdir().unwrap();
    let path = temp.path().join("runner.json");
    let output = create_with_file(&server, &path, "json");
    assert_write_error(&output, "json", 200);
    let message = String::from_utf8(output.stdout).unwrap();
    assert!(message.contains("no OAuth client ID"), "{message}");
    assert!(fs::read_to_string(&path).unwrap().contains("hidden.secret"));
}

#[test]
fn create_never_shows_a_uuid_that_repeats_the_secret() {
    for (mode, secret) in [
        ("text", ID.into()),
        ("json", ID.into()),
        ("json", format!("{{{ID}}}")),
    ] {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(POST).path(REPO);
            let mut value = new_runner();
            value["uuid"] = json!(format!("{{{ID}}}"));
            value["oauth_client"] = json!({"secret":secret});
            then.json_body(value);
        });
        let temp = tempdir().unwrap();
        let path = temp.path().join("runner.json");
        let output = create_with_file(&server, &path, mode);
        assert_write_error(&output, mode, 200);
        for stream in [&output.stdout, &output.stderr] {
            assert!(!String::from_utf8_lossy(stream).contains(ID), "{output:?}");
        }
        assert!(fs::read_to_string(&path).unwrap().contains(ID));
    }
}

/// Runs `change` after the CLI has sent the request and before it receives the answer.
fn create_while(
    path: &std::path::Path,
    status: u16,
    answer: Value,
    change: impl FnOnce() + Send,
) -> Output {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/2.0", listener.local_addr().unwrap());
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 2 {
                line.clear();
            }
            change();
            let body = answer.to_string();
            write!(
                &stream,
                "HTTP/1.1 {status} Status\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            stream.shutdown(std::net::Shutdown::Write).unwrap();
            let _ = std::io::copy(&mut reader, &mut std::io::sink());
        });
        let path = path.to_str().unwrap();
        let args = ["create", "-R", "acme/widgets", "--name", "Builder"];
        run_at(
            &url,
            &[&args[..], &["--credentials-file", path, "--output", "json"]].concat(),
        )
    })
}

#[cfg(unix)]
#[test]
fn create_leaves_a_file_that_replaced_the_reserved_file() {
    for (status, answer) in [(200, new_runner()), (400, json!({}))] {
        let temp = tempdir().unwrap();
        let path = temp.path().join("runner.json");
        let moved = temp.path().join("moved.json");
        let output = create_while(&path, status, answer, || {
            fs::rename(&path, &moved).unwrap();
            fs::write(&path, "other").unwrap();
        });
        assert_write_error(&output, "json", status);
        if status == 200 {
            let message = String::from_utf8(output.stdout).unwrap();
            assert!(message.contains("could not save"), "{message}");
            assert!(message.contains(ID), "{message}");
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), "other");
        assert_eq!(fs::read_to_string(&moved).unwrap(), "");
    }
}

#[test]
fn create_saves_valid_json_when_another_process_wrote_to_the_reserved_file() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("runner.json");
    success(create_while(&path, 200, new_runner(), || {
        fs::write(&path, "x".repeat(4096)).unwrap();
    }));
    let saved: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved["oauth_client"], new_runner()["oauth_client"]);
}

#[test]
fn unrecognized_fields_and_stored_names_do_not_hide_the_list() {
    let server = MockServer::start();
    let mut with_platform = runner();
    with_platform["platform"] = json!("linux");
    with_platform["name"] = json!("see https://example.org/builder");
    let mut other = runner();
    other["uuid"] = json!(OTHER);
    other["name"] = json!("two\nlines\u{1b}[31m");
    server.mock(|when, then| {
        when.method(GET).path(WORKSPACE);
        then.json_body(json!({"values":[with_platform, other]}));
    });
    let list = as_json(&server, &["list", "--workspace", "acme"]);
    assert_eq!(list[0]["name"], "see https://example.org/builder");
    assert_eq!(list[0].as_object().unwrap().len(), 4);
    assert_eq!(list[1]["name"], "two\nlines\u{1b}[31m");
    let table = success(run(&server, &["list", "--workspace", "acme"]));
    assert_eq!(table.lines().count(), 3, "{table}");
    assert!(!table.contains('\u{1b}'));

    let get = server.mock(|when, then| {
        when.method(GET).path(format!(
            "{WORKSPACE}/%7B{}%7D",
            OTHER.trim_matches(['{', '}'])
        ));
        then.json_body(other.clone());
    });
    let text = success(run(&server, &["get", OTHER, "--workspace", "acme"]));
    assert_eq!(text.lines().count(), 4, "{text}");
    assert!(!text.contains('\u{1b}'));
    get.assert();
}

#[test]
fn strict_status_checks_never_replay_writes_or_print_api_errors_and_redirects() {
    let confirm = format!("acme/{ID}");
    for (args, method, path, statuses) in [
        (
            &["list"][..],
            "GET",
            WORKSPACE.to_owned(),
            &[201, 302, 403][..],
        ),
        (
            &["get", ID],
            "GET",
            detail(WORKSPACE),
            &[202, 307, 401, 404],
        ),
        (
            &["create", "--name", "Builder"],
            "POST",
            WORKSPACE.to_owned(),
            &[201, 202, 303, 307, 400, 403, 409],
        ),
        (
            &["update", ID, "--name", "Builder"],
            "PUT",
            detail(WORKSPACE),
            &[201, 302, 308, 403, 404],
        ),
        (
            &["delete", ID, "--confirm", &confirm],
            "DELETE",
            detail(WORKSPACE),
            &[200, 202, 303, 307, 403, 404],
        ),
    ] {
        for &status in statuses {
            let server = MockServer::start();
            let response = server.mock(|when, then| {
                when.method(method).path(path.clone());
                then.status(status)
                    .header("Location", "/hidden.redirect")
                    .json_body(json!({"error":{"message":"hidden.message"},"oauth_client":{"secret":"hidden.secret"}}));
            });
            let get = server.mock(|when, then| {
                when.method(GET).path(detail(WORKSPACE));
                then.json_body(runner());
            });
            let extra = server.mock(|_, then| {
                then.status(204);
            });
            let mode = if status == 403 && method != "GET" {
                "text"
            } else {
                "json"
            };
            let output = run(
                &server,
                &[args, &["--workspace", "acme", "--output", mode]].concat(),
            );
            assert_write_error(&output, mode, status);
            let message = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
            assert!(!message.contains("cannot be installed"), "{message}");
            assert_eq!(get.hits(), usize::from(method == "PUT"));
            assert_eq!(response.hits(), 1);
            extra.assert_hits(0);
        }
    }
}

#[test]
fn list_rejects_invalid_or_foreign_pages_without_partial_output() {
    let foreign = MockServer::start();
    let leak = foreign.mock(|_, then| {
        then.status(200);
    });
    for (link, status, page) in [
        (foreign.url("/hidden.page"), 200, json!({"values":[]})),
        ("/next".into(), 201, json!({"values":[]})),
        (
            "/next".into(),
            403,
            json!({"error":{"message":"hidden.error"}}),
        ),
        ("/next".into(), 200, json!({"values":null})),
        ("/next".into(), 200, json!({"values":[{"uuid":OTHER}]})),
        ("/next".into(), 200, json!({"values":[["hidden.array"]]})),
    ] {
        let server = MockServer::start();
        let first = server.mock(|when, then| {
            when.method(GET).path(REPO);
            then.json_body(json!({"values":[runner()], "next":link}));
        });
        let next = server.mock(|when, then| {
            when.method(GET).path("/next");
            then.status(status).json_body(page);
        });
        let output = run(
            &server,
            &["list", "-R", "acme/widgets", "--all", "--output", "json"],
        );
        assert_eq!(output.status.code(), Some(1));
        let error: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(error.get("error").is_some());
        assert!(!error.to_string().contains(ID));
        first.assert();
        next.assert_hits(usize::from(link == "/next"));
    }
    leak.assert_hits(0);
}

#[test]
fn runner_help_and_completions_describe_the_lifecycle() {
    let text = |args: &[&str]| success(bb_command().args(args).output().unwrap());
    for args in [&["pipeline"][..], &["pipeline", "--help"]] {
        assert!(
            text(args)
                .lines()
                .any(|line| line.split_whitespace().next() == Some("runner"))
        );
    }
    for args in [
        &["pipeline", "runner"][..],
        &["pipeline", "runner", "--help"],
    ] {
        let help = text(args);
        for action in ["list", "get", "create", "update", "delete"] {
            assert!(
                help.lines()
                    .any(|line| line.split_whitespace().next() == Some(action))
            );
        }
        assert!(help.contains("--credentials-file"));
    }
    for action in ["list", "get", "create", "update", "delete"] {
        let help = text(&["pipeline", "runner", action, "--help"]);
        for option in ["--workspace", "--repo ", "--repository", "--output"] {
            assert!(help.contains(option), "{action} missing {option}");
        }
        assert_eq!(help.contains("--all"), action == "list");
        assert_eq!(
            help.contains("--name"),
            matches!(action, "create" | "update")
        );
        assert_eq!(
            help.contains("--label"),
            matches!(action, "create" | "update")
        );
        assert_eq!(help.contains("--confirm"), action == "delete");
        assert_eq!(help.contains("--credentials-file"), action == "create");
    }
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let script = text(&["completion", shell]).replace("-l ", "--");
        assert!(script.contains("pipeline:runner"));
        assert!(
            script
                .lines()
                .any(|line| line.contains("--name") && line.contains("--label"))
        );
    }
}
