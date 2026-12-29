use super::*;
use serde_json::Value;
use std::process::Output;

const ID: &str = "d40eb921-2a54-46c9-a7b4-5678abcdef01";
const BRACED: &str = "{d40eb921-2a54-46c9-a7b4-5678abcdef01}";
const OTHER: &str = "{6cf341b0-3324-4cb6-9adc-d9f00db98a98}";
const REPO: &[&str] = &["-R", "acme/widgets"];
const WORKSPACE: &[&str] = &["--workspace", "acme"];
const REPO_HOOKS: &str = "/2.0/repositories/acme/widgets/hooks";
const WORKSPACE_HOOKS: &str = "/2.0/workspaces/acme/hooks";
const URL: &str = "https://example.org/hidden-path?key=hidden-query";
const SETTINGS: &[&str] = &[
    "--url",
    URL,
    "--active",
    "false",
    "--description",
    "Builds",
    "--event",
    "repo:push",
    "--event",
    "pullrequest:created",
];

fn path(collection: &str) -> String {
    format!("{collection}/%7B{ID}%7D")
}

fn settings() -> Value {
    json!({"url":URL,"active":false,"description":"Builds","events":["repo:push","pullrequest:created"]})
}

fn hook() -> Value {
    let mut value = settings();
    value["uuid"] = json!(BRACED);
    value["secret"] = json!("hidden-key");
    value["secret_set"] = json!(true);
    value["links"] = json!({"self":{"href":"https://hidden-user:hidden-pass@example.org"}});
    value["extra"] = json!({"secret":"hidden-nested"});
    value
}

fn run(server: &MockServer, args: &[&str]) -> Output {
    let (temp, config) = report_config(server);
    let output = bb_command()
        .current_dir(temp.path())
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "remote.origin.url")
        .env("GIT_CONFIG_VALUE_0", "git@bitbucket.org:other/inferred.git")
        .env("BB_CONFIG_PATH", config)
        .arg("webhook")
        .args(args)
        .output()
        .unwrap();
    for stream in [&output.stdout, &output.stderr] {
        let text = String::from_utf8_lossy(stream);
        for private in [
            "hidden-",
            "token-123",
            "example.org",
            "hooks.example.invalid",
        ] {
            assert!(!text.contains(private), "unexpected sensitive output");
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

fn as_json(server: &MockServer, args: &[&str]) -> Value {
    let output = run(server, &[args, &["--output", "json"]].concat());
    serde_json::from_str(&success(output)).unwrap()
}

fn no_query_or_body(request: &HttpMockRequest) -> bool {
    query_is(request, &[]) && request.body.as_deref().unwrap_or_default().is_empty()
}

#[test]
fn list_uses_explicit_scope_and_follows_next_only_with_all() {
    let server = MockServer::start();
    let first = server.mock(|when, then| {
        when.method(GET).path(REPO_HOOKS).matches(no_query_or_body);
        then.json_body(json!({"values":[hook()],"next":"/unused"}));
    });
    let paged = server.mock(|when, then| {
        when.method(GET)
            .path(WORKSPACE_HOOKS)
            .matches(|r| query_is(r, &[("pagelen", "100")]));
        then.json_body(json!({"values":[hook()],"next":"/more?cursor=x%2Fy%2B1"}));
    });
    let next = server.mock(|when, then| {
        when.method(GET)
            .path("/more")
            .matches(|r| query_is(r, &[("cursor", "x/y+1")]));
        let mut second = hook();
        second["uuid"] = json!(OTHER);
        second["description"] = json!("hidden-key");
        then.json_body(json!({"values":[second]}));
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    let table = success(run(
        &server,
        &["--workspace", "acme", "--repo", "widgets", "list"],
    ));
    for label in [
        "UUID",
        "ACTIVE",
        "EVENTS",
        "DESCRIPTION",
        BRACED,
        "false",
        "repo:push",
        "pullrequest:created",
        "Builds",
    ] {
        assert!(table.contains(label), "{table}");
    }
    let list = as_json(&server, &["list", "--all", "--workspace", "acme"]);
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert_eq!(
        list[0],
        json!({"uuid":BRACED,"active":false,"events":["repo:push","pullrequest:created"],"description":"Builds","secret_set":true})
    );
    assert_eq!(list[1]["uuid"], OTHER);
    first.assert();
    paged.assert();
    next.assert();
    extra.assert_hits(0);
}

#[test]
fn get_validates_identity_and_hides_callback_credentials_in_both_formats() {
    let server = MockServer::start();
    let get = server.mock(|when, then| {
        when.method(GET)
            .path(path(REPO_HOOKS))
            .matches(no_query_or_body);
        let mut body = hook();
        body["subject_type"] = json!("repository");
        body["subject"] = json!({"type":"repository","full_name":"hidden-subject"});
        body["url"] = json!("https://hidden-user:hidden-password@example.org/hidden-path");
        then.json_body(body);
    });
    let text = success(run(&server, &["get", ID, "-R", "acme/widgets"]));
    for word in [
        BRACED,
        "Builds",
        "false",
        "repo:push",
        "pullrequest:created",
    ] {
        assert!(text.contains(word), "{text}");
    }
    let value = as_json(&server, &["view", BRACED, "-R", "acme/widgets"]);
    assert_eq!(value["subject_type"], "repository");
    assert!(value.get("url").is_none() && value.get("secret").is_none());
    get.assert_hits(2);
}

#[test]
fn labels_cannot_echo_callback_credentials_signing_keys_or_the_profile_token() {
    let server = MockServer::start();
    let list = server.mock(|when, then| {
        when.method(GET).path(REPO_HOOKS);
        let values = [
            "hidden-user",
            "hidden-password",
            "hidden-path",
            "example.org",
            "hidden-query",
            "hidden-key",
            "token-123",
            URL,
        ]
        .map(|label| {
            let mut item = hook();
            item["url"] = json!(
                "https://hidden-user:hidden-password@example.org/hidden-path?sig=hidden-query"
            );
            item["description"] = json!(format!("Builds {label}"));
            item
        });
        then.json_body(json!({"values":values}));
    });
    let (temp, config) = report_config(&server);
    let data = success(
        bb_command()
            .current_dir(temp.path())
            .env("BB_CONFIG_PATH", config)
            .args(["-R", "acme/widgets", "webhook", "list", "--output", "json"])
            .output()
            .unwrap(),
    );
    let values: Vec<Value> = serde_json::from_str(&data).unwrap();
    assert_eq!(values.len(), 8);
    assert!(
        values
            .iter()
            .all(|hook| hook["description"] == "[redacted]")
    );
    list.assert();
}

fn description_mismatches(server: &MockServer, args: &[&str], expected: &str) -> usize {
    let text = success(run(server, args));
    let json = as_json(server, args);
    let description = text.lines().find_map(|s| s.strip_prefix("Description: "));
    usize::from(description != Some(expected)) + usize::from(json["description"] != expected)
}

fn synthetic_callback(user: &str, password: &str, route: &str) -> String {
    format!("https://{user}:{password}@hooks.example.invalid/{route}")
}

#[test]
fn get_redacts_encoded_and_decoded_callback_components() {
    let pairs = [
        ["fixture%40demo", "fixture@demo"],
        ["item%2Bcheck", "item+check"],
        ["chapter%3Dindex", "chapter=index"],
        ["page%2Bnumber", "page+number"],
    ];
    let [account, item, segment, query] = pairs.map(|[encoded, _]| encoded);
    let callback = synthetic_callback(account, item, &format!("{segment}?key={query}"));
    let mut mismatches = 0;
    for (target, collection) in [(REPO, REPO_HOOKS), (WORKSPACE, WORKSPACE_HOOKS)] {
        for label in pairs.into_iter().flatten() {
            let server = MockServer::start();
            let get = server.mock(|when, then| {
                when.method(GET)
                    .path(path(collection))
                    .matches(no_query_or_body);
                let mut item = hook();
                item["url"] = json!(callback);
                item["description"] = json!(label);
                then.json_body(item);
            });
            mismatches +=
                description_mismatches(&server, &[&["get", ID], target].concat(), "[redacted]");
            get.assert_hits(2);
        }
    }
    assert_eq!(mismatches, 0);
}

#[test]
fn list_redacts_each_callback_independently_without_hiding_ordinary_labels() {
    let callback = synthetic_callback(
        "team+sample%40studio",
        "blue+tile%2Bbox",
        concat!(
            "part%2Ftwo/a%20path/topic%3dtitle/%ED%85%8C%EC%8A%A4%ED%8A%B8/plain+path?",
            "key=paint%2Bbrush&&key=marker+pair&bare%3Dtoken&blank=+&empty=%20&tiny=Q"
        ),
    );
    let private = [
        "team+sample%40studio",
        "team+sample@studio",
        "blue+tile%2Bbox",
        "blue+tile+box",
        "blue%2btile%2bbox",
        "HOOKS.Example.Invalid",
        "part/two",
        "part%2ftwo",
        "a path",
        "topic=title",
        "topic%3Dtitle",
        "테스트",
        "plain+path",
        "plain%2Bpath",
        "paint%2bbrush",
        "paint+brush",
        "marker+pair",
        "marker%2Bpair",
        "marker pair",
        "bare=token",
        "bare%3dtoken",
        "stage Q",
        "hidden%2Dkey",
        "token%2d123",
        "Build \u{1b}[31mred",
        "see https://other.invalid/notes",
    ];
    let public = [
        "CI + CD release notifications",
        "Build notes for the branch",
        "key blank empty",
        "team sample@studio and blue tile+box",
        "plain path",
        "marker%252Bpair",
    ];
    for (target, collection) in [(REPO, REPO_HOOKS), (WORKSPACE, WORKSPACE_HOOKS)] {
        let server = MockServer::start();
        let list = server.mock(|when, then| {
            when.method(GET).path(collection).matches(no_query_or_body);
            let values = private
                .iter()
                .chain(&public)
                .map(|label| {
                    let mut item = hook();
                    item["url"] = json!(callback);
                    item["description"] = json!(label);
                    item
                })
                .collect::<Vec<_>>();
            then.json_body(json!({"values":values}));
        });
        let args = [&["list"][..], target].concat();
        let table = success(run(&server, &args));
        let json = as_json(&server, &args);
        let rows = json.as_array().unwrap();
        assert_eq!(rows.len(), private.len() + public.len());
        assert_eq!(table.matches("[redacted]").count(), private.len());
        assert!(
            rows[..private.len()]
                .iter()
                .all(|v| v["description"] == "[redacted]")
        );
        for (row, label) in rows[private.len()..].iter().zip(public) {
            assert!(table.contains(label) && row["description"] == label);
        }
        list.assert_hits(2);
    }
}

#[test]
fn partial_update_redacts_previous_secrets_and_both_callbacks_only_in_output() {
    let old = "https://hooks.example.invalid/previous%2Froute";
    let new = "https://hooks.example.invalid/current%2Broute";
    let mut mismatches = 0;
    for (target, collection) in [(REPO, REPO_HOOKS), (WORKSPACE, WORKSPACE_HOOKS)] {
        for (label, replacement, change_url, expected) in [
            ("prior+key", None, false, "[redacted]"),
            ("previous/route", None, true, "[redacted]"),
            ("Builds", Some("prior%2bkey"), false, "[redacted]"),
            ("Builds", Some("previous%2froute"), true, "[redacted]"),
            ("Builds", Some("current+route"), true, "[redacted]"),
            ("Builds", None, true, "Builds"),
        ] {
            let server = MockServer::start();
            let get = server.mock(|when, then| {
                when.method(GET)
                    .path(path(collection))
                    .matches(no_query_or_body);
                let mut current = hook();
                current["url"] = json!(old);
                current["secret"] = json!("prior+key");
                current["description"] = json!(label);
                then.json_body(current);
            });
            let put = server.mock(|when, then| {
                let mut body = settings();
                body["active"] = json!(!change_url);
                body["url"] = json!(if change_url { new } else { old });
                body["description"] = json!(replacement.unwrap_or(label));
                when.method(PUT)
                    .path(path(collection))
                    .json_body(body.clone());
                body["uuid"] = json!(ID);
                body["secret_set"] = json!(true);
                body["events"].as_array_mut().unwrap().reverse();
                then.json_body(body);
            });
            let extra = server.mock(|_, then| {
                then.status(500);
            });
            let mut args = [&["update", ID], target].concat();
            args.extend(if change_url {
                ["--url", new]
            } else {
                ["--active", "true"]
            });
            if let Some(description) = replacement {
                args.extend(["--description", description]);
            }
            mismatches += description_mismatches(&server, &args, expected);
            get.assert_hits(2);
            put.assert_hits(2);
            extra.assert_hits(0);
        }
    }
    assert_eq!(mismatches, 0);
}

#[test]
fn full_writes_redact_the_submitted_callback_and_the_previous_signing_key() {
    let callback = "https://hooks.example.invalid/build%2Fchannel?sig=marker+pair";
    let mut mismatches = 0;
    for (target, collection) in [(REPO, REPO_HOOKS), (WORKSPACE, WORKSPACE_HOOKS)] {
        for (command, method, endpoint, status, label) in [
            (
                &["create"][..],
                POST,
                collection.to_owned(),
                201,
                "build/channel",
            ),
            (&["update", ID], PUT, path(collection), 200, "marker%2Bpair"),
            (&["update", ID], PUT, path(collection), 200, "prior%2bkey"),
        ] {
            let server = MockServer::start();
            let write = server.mock(|when, then| {
                let mut body = json!({
                    "url": callback, "description": label, "active": false, "events": ["repo:push"]
                });
                when.method(method).path(endpoint).json_body(body.clone());
                body.as_object_mut().unwrap().remove("url");
                body["uuid"] = json!(ID);
                then.status(status).json_body(body);
            });
            let lookup = server.mock(|when, then| {
                when.method(GET)
                    .path(path(collection))
                    .matches(no_query_or_body);
                let mut current = hook();
                current["secret"] = json!("prior+key");
                then.json_body(current);
            });
            let extra = server.mock(|_, then| {
                then.status(500);
            });
            let flags = [
                "--url",
                callback,
                "--description",
                label,
                "--active",
                "false",
                "--event",
                "repo:push",
            ];
            mismatches +=
                description_mismatches(&server, &[command, target, &flags].concat(), "[redacted]");
            write.assert_hits(2);
            lookup.assert_hits(if status == 200 { 2 } else { 0 });
            extra.assert_hits(0);
        }
    }
    assert_eq!(mismatches, 0);
}

#[test]
fn one_hook_with_a_new_event_or_no_description_never_hides_the_others() {
    let server = MockServer::start();
    let mut new_event = hook();
    new_event["events"] = json!(["repo:push", "repo:branch_created"]);
    let mut null_description = hook();
    null_description["description"] = Value::Null;
    let mut missing = hook();
    missing.as_object_mut().unwrap().remove("description");
    let values = json!([hook(), new_event, null_description, missing]);
    let list = server.mock(|when, then| {
        when.method(GET).path(REPO_HOOKS);
        then.json_body(json!({"values":values}));
    });
    let rows = as_json(&server, &[&["list"], REPO].concat());
    assert_eq!(rows.as_array().unwrap().len(), 4);
    assert_eq!(rows[1]["events"], new_event["events"]);
    assert!(rows[2]["description"].is_null() && rows[3]["description"].is_null());
    list.assert();

    let mut padded = hook();
    padded["description"] = json!(" Builds ");
    for current in [new_event, null_description, missing, padded] {
        let server = MockServer::start();
        let mut sent = json!({"url":URL,"active":true,"events":current["events"]});
        if current["description"].is_string() {
            sent["description"] = current["description"].clone();
        }
        let get = server.mock(|when, then| {
            when.method(GET).path(path(REPO_HOOKS));
            then.json_body(current.clone());
        });
        let put = server.mock(|when, then| {
            when.method(PUT).path(path(REPO_HOOKS)).json_body(sent);
            let mut saved = current.clone();
            saved["active"] = json!(true);
            if let Some(text) = current["description"].as_str() {
                saved["description"] = json!(text.trim());
            }
            then.json_body(saved);
        });
        let args = [&["update", ID, "--active", "true"], REPO].concat();
        assert!(success(run(&server, &args)).contains("Active: true"));
        get.assert();
        put.assert();
    }
}

#[test]
fn accepted_writes_with_an_unreadable_body_advise_checking_the_hook() {
    let update = [&["update", ID][..], SETTINGS].concat();
    let create = [&["create"][..], SETTINGS].concat();
    for (args, status) in [(&create, 201), (&update, 200)] {
        for body in ["", "{\"uuid\":", "[]"] {
            let server = MockServer::start();
            let lookup = server.mock(|when, then| {
                when.method(GET).path(path(REPO_HOOKS));
                then.json_body(hook());
            });
            let write = server.mock(|_, then| {
                then.status(status).body(body);
            });
            let output = run(&server, &[args, REPO].concat());
            assert_write_error(&output, "text", status);
            let message = String::from_utf8(output.stderr).unwrap();
            assert!(message.contains("Check the webhook"), "{message}");
            lookup.assert_hits(usize::from(status == 200));
            write.assert();
        }
    }
}

#[test]
fn malformed_callback_hides_the_description() {
    let server = MockServer::start();
    let get = server.mock(|when, then| {
        when.method(GET).path(path(WORKSPACE_HOOKS));
        let mut body = hook();
        body["url"] = json!("https://[bad-host/opaque");
        body["description"] = json!("opaque");
        then.json_body(body);
    });
    assert_eq!(
        description_mismatches(&server, &["get", ID, "--workspace", "acme"], "[redacted]"),
        0
    );
    get.assert_hits(2);
}

#[test]
fn create_posts_only_the_four_settings_with_mixed_events_for_each_scope() {
    for (target, collection) in [(REPO, REPO_HOOKS), (WORKSPACE, WORKSPACE_HOOKS)] {
        let server = MockServer::start();
        let post = server.mock(|when, then| {
            when.method(POST)
                .path(collection)
                .header("authorization", "Bearer token-123")
                .header("content-type", "application/json")
                .matches(|r| query_is(r, &[]))
                .json_body(settings());
            then.status(201)
                .header("Location", "/unused")
                .json_body(hook());
        });
        let extra = server.mock(|_, then| {
            then.status(500);
        });
        let result = as_json(&server, &[&["create"], target, SETTINGS].concat());
        assert_eq!(result["uuid"], BRACED);
        assert_eq!(result["active"], false);
        assert_eq!(result["events"], settings()["events"]);
        post.assert();
        extra.assert_hits(0);
    }
}

#[test]
fn partial_update_preserves_the_active_state_and_credentialed_url_without_forwarding_secrets() {
    for active in [false, true] {
        let server = MockServer::start();
        let mut current = hook();
        current["active"] = json!(active);
        current["url"] =
            json!("https://hidden-user:hidden-pass@example.org/hidden-path?key=hidden-query");
        current["subject_type"] = json!("workspace");
        let get = server.mock(|when, then| {
            when.method(GET)
                .path(path(WORKSPACE_HOOKS))
                .matches(no_query_or_body);
            then.json_body(current.clone());
        });
        let put = server.mock(|when, then| {
        when.method(PUT).path(path(WORKSPACE_HOOKS)).matches(|r| query_is(r, &[]))
            .json_body(json!({"description":"Changed","url":current["url"],"active":active,"events":["repo:push","pullrequest:created"]}));
        current["description"] = json!("Changed");
        then.json_body(current);
    });
        let extra = server.mock(|_, then| {
            then.status(500);
        });
        let text = success(run(
            &server,
            &[
                "edit",
                ID,
                "--workspace",
                "acme",
                "--description",
                "Changed",
            ],
        ));
        assert!(
            text.contains("Changed") && text.contains(&format!("Active: {active}")),
            "{text}"
        );
        get.assert();
        put.assert();
        extra.assert_hits(0);
    }
}

#[test]
fn update_replaces_events_and_honors_explicit_false_or_all_supplied_fields() {
    let server = MockServer::start();
    let get = server.mock(|when, then| {
        when.method(GET).path(path(REPO_HOOKS));
        let mut previous = hook();
        previous["active"] = json!(true);
        previous["events"] = json!(["repo:fork"]);
        then.json_body(previous);
    });
    let put = server.mock(|when, then| {
        when.method(PUT)
            .path(path(REPO_HOOKS))
            .json_body(settings());
        let mut updated = hook();
        updated["events"] = json!(["pullrequest:created", "repo:push"]);
        then.json_body(updated);
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    let partial = &[
        "--active",
        "false",
        "--event",
        "repo:push",
        "--event",
        "pullrequest:created",
    ][..];
    for changes in [partial, SETTINGS] {
        let value = as_json(&server, &[&["update", BRACED], REPO, changes].concat());
        assert_eq!(value["active"], false);
        assert_eq!(value["secret_set"], true);
    }
    get.assert_hits(2);
    put.assert_hits(2);
    extra.assert_hits(0);
}

#[test]
fn update_sends_certificate_and_history_booleans_from_the_lookup_without_printing_them() {
    let shown = json!({
        "uuid": BRACED, "active": false, "description": "Builds",
        "events": ["repo:push", "pullrequest:created"], "secret_set": true
    });
    for (target, collection) in [(REPO, REPO_HOOKS), (WORKSPACE, WORKSPACE_HOOKS)] {
        for changes in [&["--active", "false"][..], SETTINGS] {
            for (current, sent) in [
                (
                    json!({"skip_cert_verification":true,"history_enabled":false}),
                    json!({"skip_cert_verification":true,"history_enabled":false}),
                ),
                (
                    json!({"skip_cert_verification":false,"history_enabled":true}),
                    json!({"skip_cert_verification":false,"history_enabled":true}),
                ),
                (
                    json!({"skip_cert_verification":true,"history_enabled":null}),
                    json!({"skip_cert_verification":true}),
                ),
                (
                    json!({"skip_cert_verification":"true","history_enabled":1}),
                    json!({}),
                ),
                (json!({}), json!({})),
            ] {
                let merge = |mut base: Value, fields: &Value| {
                    let fields = fields.as_object().unwrap().clone();
                    base.as_object_mut().unwrap().extend(fields);
                    base
                };
                let defaults = json!({"skip_cert_verification":false,"history_enabled":false});
                for saved in [
                    merge(hook(), &sent),
                    merge(merge(hook(), &defaults), &sent),
                    merge(hook(), &json!({"skip_cert_verification":null})),
                    hook(),
                ] {
                    let server = MockServer::start();
                    let get = server.mock(|when, then| {
                        when.method(GET)
                            .path(path(collection))
                            .matches(no_query_or_body);
                        then.json_body(merge(hook(), &current));
                    });
                    let put = server.mock(|when, then| {
                        when.method(PUT)
                            .path(path(collection))
                            .json_body(merge(settings(), &sent));
                        then.json_body(saved);
                    });
                    let args = [&["update", ID], target, changes].concat();
                    assert_eq!(as_json(&server, &args), shown);
                    get.assert();
                    put.assert();
                }
            }
        }
    }
}

#[test]
fn update_reports_a_certificate_or_history_setting_that_the_response_changes() {
    for changes in [&["--active", "false"][..], SETTINGS] {
        for field in ["skip_cert_verification", "history_enabled"] {
            for before in [true, false] {
                let server = MockServer::start();
                let get = server.mock(|when, then| {
                    when.method(GET).path(path(REPO_HOOKS));
                    let mut current = hook();
                    current[field] = json!(before);
                    then.json_body(current);
                });
                let put = server.mock(|when, then| {
                    when.method(PUT).path(path(REPO_HOOKS));
                    let mut saved = hook();
                    saved[field] = json!(!before);
                    then.json_body(saved);
                });
                let output = run(&server, &[&["update", ID], REPO, changes].concat());
                assert_write_error(&output, "text", 200);
                let message = String::from_utf8(output.stderr).unwrap();
                assert!(message.contains("unexpected webhook response"), "{message}");
                get.assert();
                put.assert();
            }
        }
    }
}

#[test]
fn reads_accept_any_certificate_or_history_value_without_printing_it() {
    let server = MockServer::start();
    let values = [
        json!(true),
        json!(false),
        Value::Null,
        json!("true"),
        json!([1]),
    ]
    .map(|value| {
        let mut item = hook();
        item["skip_cert_verification"] = value.clone();
        item["history_enabled"] = value;
        item
    });
    let list = server.mock(|when, then| {
        when.method(GET).path(REPO_HOOKS);
        then.json_body(json!({"values":values}));
    });
    let rows = as_json(&server, &[&["list"], REPO].concat());
    assert_eq!(rows.as_array().unwrap().len(), values.len());
    list.assert();
    for (item, row) in values.iter().zip(rows.as_array().unwrap()) {
        let server = MockServer::start();
        let get = server.mock(|when, then| {
            when.method(GET).path(path(REPO_HOOKS));
            then.json_body(item.clone());
        });
        let shown = as_json(&server, &[&["get", ID], REPO].concat());
        for value in [row, &shown] {
            assert_eq!(value["uuid"], BRACED);
            assert!(value.get("skip_cert_verification").is_none());
            assert!(value.get("history_enabled").is_none());
        }
        get.assert();
    }
}

#[test]
fn update_checks_the_result_including_existing_signing_key_state() {
    for (active, changes) in [(true, &["--active", "true"][..]), (false, SETTINGS)] {
        for (field, value) in [
            ("uuid", json!(OTHER)),
            ("active", json!(!active)),
            ("url", json!("https://example.org/hidden-other")),
            ("description", json!("Other")),
            ("events", json!(["repo:push"])),
            ("secret_set", json!(false)),
            ("error", json!({"message":"hidden-error"})),
        ] {
            let server = MockServer::start();
            let get = server.mock(|when, then| {
                when.method(GET).path(path(REPO_HOOKS));
                then.json_body(hook());
            });
            let put = server.mock(|when, then| {
                let mut body = settings();
                body["active"] = json!(active);
                when.method(PUT).path(path(REPO_HOOKS)).json_body(body);
                let mut response = hook();
                response["active"] = json!(active);
                response[field] = value;
                then.json_body(response);
            });
            let output = run(&server, &[&["update", ID], REPO, changes].concat());
            assert_write_error(&output, "text", 200);
            get.assert();
            put.assert();
        }
    }
}

#[test]
fn update_can_change_the_callback_and_enable_a_workspace_hook_without_visiting_the_url() {
    let server = MockServer::start();
    let collection = "/2.0/workspaces/%7B6cf341b0-3324-4cb6-9adc-d9f00db98a98%7D/hooks";
    let callback = server.url("/hidden-callback?signature=hidden-value");
    let lookup = server.mock(|when, then| {
        when.method(GET)
            .path(path(collection))
            .matches(no_query_or_body);
        then.json_body(hook());
    });
    let put = server.mock(|when, then| {
        let mut body = settings();
        body["active"] = json!(true);
        body["url"] = json!(callback);
        when.method(PUT)
            .path(path(collection))
            .json_body(body.clone());
        body["uuid"] = json!(ID);
        body["subject_type"] = json!("workspace");
        then.json_body(body);
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    let value = as_json(
        &server,
        &[
            "update",
            ID,
            "--workspace",
            OTHER,
            "--url",
            &callback,
            "--active",
            "true",
        ],
    );
    assert_eq!(value["active"], true);
    assert_eq!(value["events"], settings()["events"]);
    assert!(value.get("url").is_none());
    lookup.assert();
    put.assert();
    extra.assert_hits(0);
}

#[test]
fn delete_repeats_the_exact_workspace_or_repository_and_uuid() {
    for (target, collection, name) in [
        (REPO, REPO_HOOKS, "acme/widgets"),
        (WORKSPACE, WORKSPACE_HOOKS, "acme"),
    ] {
        let server = MockServer::start();
        let delete = server.mock(|when, then| {
            when.method(DELETE)
                .path(path(collection))
                .matches(no_query_or_body);
            then.status(204);
        });
        let confirm = format!("{name}/{ID}");
        for wrong in [ID, name, &format!("{name}/{OTHER}"), &format!("{confirm} ")] {
            let output = run(
                &server,
                &[&["delete", ID, "--confirm", wrong], target].concat(),
            );
            assert_eq!(output.status.code(), Some(1));
        }
        delete.assert_hits(0);
        let result = as_json(
            &server,
            &[&["delete", ID, "--confirm", &confirm], target].concat(),
        );
        assert_eq!(result["action"], "deleted");
        assert_eq!(result["ok"], true);
        assert_eq!(result["uuid"], ID);
        assert_eq!(result["workspace"], "acme");
        assert_eq!(result.get("repo").is_some(), target == REPO);
        delete.assert();
    }
}

#[test]
fn repeated_selectors_never_change_the_webhook_target_or_account() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    for args in [
        &["--workspace", "other", "create", "--workspace=acme"][..],
        &[
            "--repo",
            "other",
            "create",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
        ],
        &["--repository=other/tools", "create", "-Racme/widgets"],
        &[
            "--profile",
            "other",
            "create",
            "-R",
            "acme/widgets",
            "--profile",
            "default",
        ],
        &["create", "-R", " acme/widgets "],
        &["create", "-R", "acme/ widgets"],
    ] {
        let output = run(&server, &[args, SETTINGS].concat());
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty());
    }
    any.assert_hits(0);
}

#[test]
fn invalid_targets_ids_and_changes_fail_before_any_lookup_or_write() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    for args in [
        &["list"][..],
        &["list", "--repo", "widgets"],
        &["list", "--workspace", ""],
        &["list", "--workspace", "../acme"],
        &["list", "--workspace", "acme", "--repo", ""],
        &["list", "-R", "acme/.."],
        &["list", "-R", r"acme/..\target"],
        &["list", "-R", "acme/a%2Fb"],
        &["list", "-R", "acme/a?b"],
        &["get", "../other", "-R", "acme/widgets"],
        &["get", "{bad}", "--workspace", "acme"],
        &["update", ID, "--active", "true"],
        &["delete", ID, "--confirm", "other/inferred/id"],
    ] {
        let output = run(&server, &[args, &["--output", "json"]].concat());
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        let err: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(err["error"]["code"], "invalid_input", "{args:?}");
    }
    for flags in [
        &[][..],
        &["--url", "hidden-path"],
        &["--url", "ftp://example.org/hidden-path"],
        &["--url", "https:///hidden-host"],
        &["--url", "https:example.org/?next=https://hidden-host"],
        &["--url", "https://hidden-user:hidden-pass@example.org"],
        &["--url", "https://example.org/#hidden-fragment"],
        &["--url", "https://example.org/hidden path"],
        &["--description", "  "],
        &["--description", "bad\nlabel"],
        &["--event", ""],
        &["--event", "repo:unknown"],
        &["--event", "repo:push", "--event", "repo:push"],
        &["--event", "repo:push,pullrequest:created"],
        &["--event", "repo:push", "--event", "hidden-event"],
    ] {
        let output = run(&server, &[&["update", ID], WORKSPACE, flags].concat());
        assert_eq!(output.status.code(), Some(1), "{flags:?}");
        assert!(output.stdout.is_empty());
    }
    for args in [
        &["list", "-R", "acme/widgets", "--workspace", "acme"][..],
        &["list", "-R", "acme/widgets", "--repo", "widgets"],
        &[
            "create",
            "--workspace",
            "acme",
            "--url",
            URL,
            "--active",
            "false",
            "--description",
            "Builds",
        ],
        &[
            "create",
            "--workspace",
            "acme",
            "--url",
            URL,
            "--event",
            "repo:push",
            "--description",
            "Builds",
        ],
        &["update", ID, "--workspace", "acme", "--active", "yes"],
        &["delete", ID, "--workspace", "acme"],
    ] {
        let output = run(&server, args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty());
    }
    any.assert_hits(0);
}

#[test]
fn incomplete_conflicting_or_redirected_lookup_never_reaches_put() {
    for (status, field, value) in [
        (403, "error", json!({"message":"hidden-denied"})),
        (302, "url", json!(URL)),
        (201, "url", json!(URL)),
        (200, "uuid", json!(OTHER)),
        (200, "subject_type", json!("workspace")),
        (200, "active", json!("false")),
        (200, "url", Value::Null),
        (200, "events", json!([])),
        (200, "events", json!(["repo:push", false])),
        (200, "error", json!({"message":"hidden-error"})),
    ] {
        let server = MockServer::start();
        let lookup = server.mock(|when, then| {
            when.method(GET).path(path(REPO_HOOKS));
            let mut response = hook();
            response[field] = value;
            then.status(status)
                .header("Location", "/unused")
                .json_body(response);
        });
        let extra = server.mock(|_, then| {
            then.status(200).json_body(hook());
        });
        let mut updates = vec![&["--description", "Changed"][..]];
        // A full update has its own callback URL, so it does not need the stored one.
        if !(status == 200 && field == "url") {
            updates.push(SETTINGS);
        }
        for changes in &updates {
            let output = run(&server, &[&["update", ID], REPO, changes].concat());
            assert_eq!(output.status.code(), Some(1), "{status} {field}");
            assert!(output.stdout.is_empty());
        }
        lookup.assert_hits(updates.len());
        extra.assert_hits(0);
    }
}

#[test]
fn exact_status_required_without_redirects_retries_or_echoing_error_details() {
    let create = [&["create"][..], SETTINGS].concat();
    let update = [&["update", ID][..], SETTINGS].concat();
    let confirm = format!("acme/{ID}");
    let delete = &["delete", ID, "--confirm", &confirm][..];
    for (args, method, endpoint, statuses) in [
        (
            &["list"][..],
            "GET",
            WORKSPACE_HOOKS.to_string(),
            &[201, 302, 403][..],
        ),
        (&["get", ID], "GET", path(WORKSPACE_HOOKS), &[202, 307, 404]),
        (
            &create,
            "POST",
            WORKSPACE_HOOKS.to_string(),
            &[200, 303, 307, 403],
        ),
        (&update, "PUT", path(WORKSPACE_HOOKS), &[201, 302, 308, 403]),
        (
            delete,
            "DELETE",
            path(WORKSPACE_HOOKS),
            &[200, 202, 303, 403],
        ),
    ] {
        for &status in statuses {
            let server = MockServer::start();
            let request = server.mock(|when, then| {
                when.method(method).path(endpoint.clone());
                then.status(status)
                    .header("Location", "/hidden-redirect")
                    .json_body(json!({"error":{"message":"hidden-echo"}}));
            });
            let lookup = server.mock(|when, then| {
                when.method(GET).path(path(WORKSPACE_HOOKS));
                then.json_body(hook());
            });
            let extra = server.mock(|_, then| {
                then.status(204);
            });
            let output = run(&server, &[args, WORKSPACE, &["--output", "json"]].concat());
            assert_write_error(&output, "json", status);
            request.assert();
            lookup.assert_hits(usize::from(method == "PUT"));
            extra.assert_hits(0);
        }
    }
}

#[test]
fn invalid_or_cross_origin_next_page_never_exposes_partial_results() {
    let foreign = MockServer::start();
    let leak = foreign.mock(|_, then| {
        then.status(200);
    });
    for next in [foreign.url("/hidden-page"), "/next".into()] {
        let server = MockServer::start();
        let first = server.mock(|when, then| {
            when.method(GET).path(WORKSPACE_HOOKS);
            then.json_body(json!({"values":[hook()],"next":next}));
        });
        let later = server.mock(|when, then| {
            when.method(GET).path("/next");
            then.status(201).json_body(json!({"values":[]}));
        });
        let output = run(
            &server,
            &["list", "--workspace", "acme", "--all", "--output", "json"],
        );
        assert_eq!(output.status.code(), Some(1));
        let error: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(error.get("error").is_some());
        assert!(!error.to_string().contains(ID));
        first.assert();
        later.assert_hits(usize::from(next == "/next"));
    }
    leak.assert_hits(0);
}

#[test]
fn help_and_completions_show_webhook_commands_and_flags() {
    let text = |args: &[&str]| success(bb_command().args(args).output().unwrap());
    assert!(text(&["--help"]).contains("webhook"));
    for help in [text(&["webhook"]), text(&["webhook", "--help"])] {
        for action in ["list", "get", "create", "update", "delete"] {
            assert!(
                help.lines()
                    .any(|s| s.split_whitespace().next() == Some(action)),
                "{help}"
            );
        }
    }
    for action in ["list", "get", "create", "update", "delete"] {
        let help = text(&["webhook", action, "--help"]);
        for word in ["--workspace", "--repo ", "--repository", "--output"] {
            assert!(help.contains(word), "{help}");
        }
    }
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let script = text(&["completion", shell]).replace("-l ", "--");
        for word in [
            "webhook",
            "--url",
            "--description",
            "--event",
            "--active",
            "--confirm",
        ] {
            assert!(script.contains(word), "{shell} missing {word}");
        }
    }
}
