use super::*;
use serde_json::Value;
use std::process::Output;

const REPO: &str = "/2.0/repositories/acme/widgets";
const FORKS: &str = "/2.0/repositories/acme/widgets/forks";
const TARGET: &str = "acme/widgets";
const UUID: &str = "{aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee}";
const REPO_BY_UUID: &str = "/2.0/repositories/acme/%7Baaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee%7D";
const DELETE_ARGS: &[&str] = &["repo", "delete", "--confirm", TARGET];
const FORK_ARGS: &[&str] = &["repo", "fork", "create", "--name", "widgets-fork"];

fn with_origin(server: &MockServer, args: &[&str]) -> Output {
    let (temp, config) = report_config(server);
    bb_command()
        .current_dir(temp.path())
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "remote.origin.url")
        .env("GIT_CONFIG_VALUE_0", "git@bitbucket.org:acme/widgets.git")
        .env("BB_CONFIG_PATH", config)
        .args(args)
        .output()
        .unwrap()
}

fn success(output: Output) -> String {
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn as_json(server: &MockServer, args: &[&str]) -> Value {
    serde_json::from_str(&success(run_write(server, args, "json"))).unwrap()
}

fn no_query_or_body(request: &HttpMockRequest) -> bool {
    query_is(request, &[]) && request.body.as_deref().unwrap_or_default().is_empty()
}

#[test]
fn list_remains_workspace_only_and_get_accepts_inference_or_an_explicit_target() {
    let server = MockServer::start();
    let list = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme")
            .matches(no_query_or_body);
        then.json_body(json!({"values":[{"slug":"widgets","full_name":TARGET}]}));
    });
    let get = server.mock(|when, then| {
        when.method(GET).path(REPO).matches(no_query_or_body);
        then.json_body(
            json!({"full_name":TARGET,"is_private":true,"description":"Demo",
            "mainbranch":{"name":"main"},"links":{"html":{"href":"https://example.org/widgets"}}}),
        );
    });
    let selected = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/team/other")
            .query_param("fields", "name,uuid");
        then.json_body(json!({"name":"Other","uuid":"{id}"}));
    });
    let table = success(with_origin(&server, &["repo", "list"]));
    assert!(table.contains("SLUG") && table.contains(TARGET));
    let text = success(with_origin(&server, &["repo", "get"]));
    for field in [
        TARGET,
        "private",
        "Demo",
        "main",
        "https://example.org/widgets",
    ] {
        assert!(text.contains(field), "{text}");
    }
    let json = success(with_origin(
        &server,
        &[
            "-R",
            "team/other",
            "repo",
            "view",
            "--fields",
            "name,uuid",
            "--output",
            "json",
            "--json-fields",
            "name",
        ],
    ));
    assert_eq!(
        serde_json::from_str::<Value>(&json).unwrap(),
        json!({"name":"Other"})
    );
    list.assert();
    get.assert();
    selected.assert();
}

#[test]
fn create_posts_private_git_by_default_and_accepts_explicit_visibility() {
    let server = MockServer::start();
    let repo = json!({"full_name":TARGET,"is_private":true,"extra":"kept"});
    let private = server.mock(|when, then| {
        when.method(POST)
            .path(REPO)
            .header("authorization", "Bearer token-123")
            .header("content-type", "application/json")
            .matches(|r| query_is(r, &[]))
            .json_body(json!({"scm":"git","is_private":true}));
        then.status(200).json_body(repo.clone());
    });
    let public = server.mock(|when, then| {
        when.method(POST)
            .path("/2.0/repositories/team/other")
            .json_body(json!({"scm":"git","is_private":false,"description":" API ",
                              "project":{"key":"TEAM"}}));
        then.status(200)
            .json_body(json!({"full_name":"team/other","is_private":false}));
    });
    assert_eq!(as_json(&server, &["repo", "create"]), repo);
    assert_eq!(as_json(&server, &["repo", "create", "--private"]), repo);
    let text = success(with_origin(
        &server,
        &[
            "repo",
            "create",
            "--workspace",
            "team",
            "--repo",
            "other",
            "--public",
            "--description",
            " API ",
            "--project-key",
            "TEAM",
        ],
    ));
    assert!(
        text.contains("Created repository team/other") && text.contains("public"),
        "{text}"
    );
    private.assert_hits(2);
    public.assert();
}

#[test]
fn update_checks_the_target_then_sends_only_explicit_fields_and_reports_rename_location() {
    let server = MockServer::start();
    let check = server.mock(|when, then| {
        when.method(GET).path(REPO).matches(no_query_or_body);
        then.json_body(
            json!({"full_name":TARGET,"description":"old","is_private":false,
            "uuid":"{original}","project":{"key":"APP"}}),
        );
    });
    let clear = server.mock(|when, then| {
        when.method(PUT)
            .path(REPO)
            .header("if-match", "*")
            .matches(|r| query_is(r, &[]))
            .json_body(json!({"description":""}));
        then.status(200)
            .json_body(json!({"full_name":TARGET,"description":"","is_private":false}));
    });
    let location = "/2.0/repositories/acme/new-name";
    let rename = server.mock(|when, then| {
        when.method(PUT)
            .path(REPO)
            .header("if-match", "*")
            .json_body(json!({"name":"new-name","is_private":true}));
        then.status(200)
            .header("Location", location)
            .json_body(json!({"full_name":"acme/new-name","uuid":"{original}","is_private":true}));
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    assert_eq!(
        as_json(&server, &["repo", "edit", "--description", ""]),
        json!({"full_name":TARGET,"description":"","is_private":false})
    );
    let args = &["repo", "update", "--name", "new-name", "--private"];
    assert_eq!(
        as_json(&server, args),
        json!({"full_name":"acme/new-name","uuid":"{original}",
        "is_private":true,"location":location})
    );
    let text = success(run_write(&server, args, "text"));
    assert!(
        text.contains("Updated repository acme/new-name") && text.contains(location),
        "{text}"
    );
    check.assert_hits(3);
    clear.assert();
    rename.assert_hits(2);
    extra.assert_hits(0);
}

#[test]
fn update_never_puts_after_an_unconfirmed_or_redirected_lookup() {
    for (status, body) in [
        (403, json!({"error":{"message":"Permission denied"}})),
        (404, json!({})),
        (302, json!({})),
        (202, json!({"full_name":TARGET})),
        (200, json!({"full_name":"acme/other"})),
        (200, json!({"type":"error","full_name":TARGET})),
        (200, json!({})),
    ] {
        let server = MockServer::start();
        let lookup = server.mock(|when, then| {
            when.method(GET).path(REPO);
            then.status(status)
                .header("Location", "/redirect")
                .json_body(body);
        });
        let extra = server.mock(|_, then| {
            then.json_body(json!({"full_name":TARGET}));
        });
        let output = run_write(&server, &["repo", "update", "--public"], "json");
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(value["error"].is_object());
        lookup.assert();
        extra.assert_hits(0);
    }
}

#[test]
fn update_reports_an_unexpected_creation_without_retry_or_rollback() {
    let server = MockServer::start();
    let lookup = server.mock(|when, then| {
        when.method(GET).path(REPO);
        then.json_body(json!({"full_name":TARGET}));
    });
    let put = server.mock(|when, then| {
        when.method(PUT)
            .path(REPO)
            .header("if-match", "*")
            .json_body(json!({"is_private":false}));
        then.status(201)
            .header("Location", REPO)
            .json_body(json!({"full_name":TARGET}));
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    let output = run_write(&server, &["repo", "update", "--public"], "json");
    assert_write_error(&output, "json", 201);
    let message = String::from_utf8(output.stdout).unwrap();
    assert!(
        message.contains("created") && message.contains(REPO),
        "{message}"
    );
    lookup.assert();
    put.assert();
    extra.assert_hits(0);
}

#[test]
fn delete_requires_an_explicit_matching_target_even_inside_a_clone() {
    let server = MockServer::start();
    let lookup = server.mock(|when, then| {
        when.method(GET).path(REPO).matches(no_query_or_body);
        then.json_body(json!({"full_name":TARGET,"uuid":UUID}));
    });
    let delete = server.mock(|when, then| {
        when.method(DELETE)
            .path(REPO_BY_UUID)
            .matches(no_query_or_body);
        then.status(204);
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    for args in [
        DELETE_ARGS,
        &["repo", "delete", "--workspace", "acme", "--confirm", TARGET],
        &["repo", "delete", "--repo", "widgets", "--confirm", TARGET],
        &["repo", "delete", "-R", TARGET, "--confirm", "other/widgets"],
        &["repo", "delete", "-R", TARGET, "--confirm", "widgets"],
        &["repo", "delete", "-R", TARGET, "--confirm", "acme/widgets "],
    ] {
        let output = with_origin(&server, args);
        assert_eq!(output.status.code(), Some(1), "{args:?} {output:?}");
        assert!(output.stdout.is_empty());
    }
    lookup.assert_hits(0);
    delete.assert_hits(0);
    assert_eq!(
        as_json(&server, DELETE_ARGS),
        json!({"workspace":"acme","repo":"widgets","action":"deleted","ok":true})
    );
    assert_eq!(
        success(with_origin(
            &server,
            &[
                "repo",
                "delete",
                "--workspace",
                "acme",
                "--repo",
                "widgets",
                "--confirm",
                TARGET
            ]
        )),
        "Deleted repository acme/widgets\n"
    );
    lookup.assert_hits(2);
    delete.assert_hits(2);
    extra.assert_hits(0);
}

#[test]
fn delete_stops_when_the_name_does_not_identify_the_selected_repository() {
    // Bitbucket resolves "widgets.git" to "widgets", so a DELETE by name removes the wrong one.
    let alias = "acme/widgets.git";
    let by_alias = ["repo", "delete", "-R", alias, "--confirm", alias];
    for (args, path, status, body) in [
        (
            &by_alias[..],
            "/2.0/repositories/acme/widgets.git",
            200,
            json!({"full_name":TARGET,"uuid":UUID}),
        ),
        (DELETE_ARGS, REPO, 200, json!({"full_name":TARGET})),
        (
            DELETE_ARGS,
            REPO,
            200,
            json!({"full_name":TARGET,"uuid":"../other"}),
        ),
        (
            DELETE_ARGS,
            REPO,
            302,
            json!({"full_name":TARGET,"uuid":UUID}),
        ),
        (DELETE_ARGS, REPO, 404, json!({})),
    ] {
        let server = MockServer::start();
        let lookup = server.mock(|when, then| {
            when.method(GET).path(path);
            then.status(status)
                .header("Location", REPO_BY_UUID)
                .json_body(body);
        });
        let extra = server.mock(|_, then| {
            then.status(204);
        });
        let output = if args == DELETE_ARGS {
            run_write(&server, args, "json")
        } else {
            with_origin(&server, &[args, &["--output", "json"]].concat())
        };
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        lookup.assert();
        extra.assert_hits(0);
    }
}

#[test]
fn update_reports_a_visibility_change_that_was_not_requested() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path(REPO);
        then.json_body(json!({"full_name":TARGET,"is_private":true}));
    });
    let put = server.mock(|when, then| {
        when.method(PUT)
            .path(REPO)
            .json_body(json!({"description":"Demo"}));
        then.json_body(json!({"full_name":TARGET,"is_private":false}));
    });
    let output = run_write(
        &server,
        &["repo", "update", "--description", "Demo"],
        "json",
    );
    assert_write_error(&output, "json", 200);
    put.assert();
}

#[test]
fn fork_uses_the_parent_path_and_a_distinct_private_destination_in_the_same_workspace() {
    let server = MockServer::start();
    let location = "/2.0/repositories/acme/widgets-fork";
    let response =
        json!({"full_name":"acme/widgets-fork","parent":{"full_name":TARGET},"is_private":true});
    let fork = server.mock(|when, then| {
        when.method(POST)
            .path(FORKS)
            .matches(|r| query_is(r, &[]))
            .json_body(
                json!({"name":"widgets-fork","workspace":{"slug":"acme"},"is_private":true}),
            );
        then.status(201)
            .header("Location", location)
            .json_body(response.clone());
    });
    let public = server.mock(|when, then| {
        when.method(POST)
            .path(FORKS)
            .json_body(json!({"name":"widgets-fork","workspace":{"slug":"acme"},
            "is_private":false,"description":"Fork","project":{"key":"TEAM"}}));
        then.status(201)
            .json_body(json!({"full_name":"acme/widgets-fork","is_private":false}));
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    let mut expected = response;
    expected["location"] = json!(location);
    assert_eq!(as_json(&server, FORK_ARGS), expected);
    let text = success(with_origin(&server, FORK_ARGS));
    assert!(
        text.contains("Created fork acme/widgets-fork") && text.contains(location),
        "{text}"
    );
    let args = [
        FORK_ARGS,
        &["--public", "--description", "Fork", "--project-key", "TEAM"],
    ]
    .concat();
    assert_eq!(
        as_json(&server, &args),
        json!({"full_name":"acme/widgets-fork","is_private":false})
    );
    fork.assert_hits(2);
    public.assert();
    extra.assert_hits(0);
}

#[test]
fn fork_accepts_a_canonical_lowercase_parent_and_the_longest_cloud_slug() {
    let server = MockServer::start();
    let name = "x".repeat(62);
    let destination = format!("acme/{name}");
    let fork = server.mock(|when, then| {
        when.method(POST)
            .path("/2.0/repositories/acme/Widgets/forks")
            .json_body(json!({"name":name,"workspace":{"slug":"acme"},"is_private":true}));
        then.status(201)
            .json_body(json!({"full_name":destination,"parent":{"full_name":TARGET}}));
    });
    let output = with_origin(
        &server,
        &[
            "-R",
            "acme/Widgets",
            "repo",
            "fork",
            "create",
            "--name",
            &name,
            "--output",
            "json",
        ],
    );
    let value: Value = serde_json::from_str(&success(output)).unwrap();
    assert_eq!(value["full_name"], destination);
    fork.assert();
}

#[test]
fn fork_list_projects_across_opaque_pages_without_filtering_by_workspace() {
    let server = MockServer::start();
    let single = server.mock(|when, then| {
        when.method(GET).path(FORKS).matches(no_query_or_body);
        then.json_body(json!({"values":[{"slug":"one","full_name":"acme/one"}],"next":"/unused"}));
    });
    let first = server.mock(|when, then| {
        when.method(GET).path(FORKS).matches(|r| {
            query_is(
                r,
                &[
                    ("q", "is_private=true"),
                    ("sort", "-name"),
                    ("fields", "values.full_name,next"),
                    ("pagelen", "100"),
                ],
            )
        });
        then.json_body(
            json!({"values":[{"full_name":"acme/one"}],"next":"/more?cursor=a%2Fb%2B9"}),
        );
    });
    let last = server.mock(|when, then| {
        when.method(GET).path("/more").matches(|r| {
            query_is(
                r,
                &[("cursor", "a/b+9"), ("fields", "values.full_name,next")],
            )
        });
        then.json_body(json!({"values":[{"full_name":"old/work","extra":42}]}));
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    let table = success(run_write(&server, &["repo", "fork", "list"], "table"));
    assert!(
        table.contains("SLUG") && table.contains("acme/one"),
        "{table}"
    );
    assert_eq!(
        as_json(
            &server,
            &[
                "repo",
                "fork",
                "list",
                "--all",
                "--q",
                "is_private=true",
                "--sort=-name",
                "--fields",
                "values.full_name,next",
                "--json-fields",
                "full_name"
            ]
        ),
        json!([{"full_name":"acme/one"},{"full_name":"old/work"}])
    );
    single.assert();
    first.assert();
    last.assert();
    extra.assert_hits(0);
}

#[test]
fn invalid_names_selectors_and_changes_fail_before_http() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let long = "z".repeat(63);
    for args in [
        &["repo", "create"][..],
        &["repo", "create", "--workspace", "acme"],
        &["repo", "create", "--repo", "widgets"],
        &["repo", "create", "-R", "team.bad/widgets"],
        &["repo", "create", "-R", "acme/a--b"],
        &["repo", "create", "-R", "acme/a-"],
        &["repo", "create", "-R", "acme/.."],
        &["repo", "get", "-R", "acme/foo%2Fbar"],
        &["repo", "get", "--repo", r"..\other"],
        &["repo", "update"],
        &["repo", "update", "--project-key", "  "],
        &["repo", "update", "--name", "   "],
        &["repo", "update", "--name", &long],
        &["repo", "update", "--name", "a/b"],
        &["repo", "fork", "create", "--name", "Widgets"],
        &["repo", "fork", "create", "--name", "other/team"],
        &["repo", "fork", "create", "--name", ".."],
        &["repo", "fork", "create", "--name", "bad?name"],
        &["repo", "fork", "create", "--name", &long],
        &["repo", "fork", "list", "--all", "--fields", "values.slug"],
        &["repo", "delete", "-R", "acme/..", "--confirm", "acme/.."],
    ] {
        let output = with_origin(&server, &[args, &["--output", "json"]].concat());
        assert_eq!(output.status.code(), Some(1), "{args:?} {output:?}");
        assert!(output.stderr.is_empty());
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["error"]["code"], "invalid_input", "{args:?}");
    }
    for args in [
        &["repo", "get", "--output", "table"][..],
        &["repo", "create", "-R", TARGET, "--output", "table"],
        &["repo", "update", "--public", "--output", "xml"],
        &["repo", "fork", "list", "--output", "text"],
        &[
            "repo", "fork", "create", "--name", "copy", "--output", "table",
        ],
        &[
            "repo",
            "delete",
            "-R",
            TARGET,
            "--confirm",
            TARGET,
            "--output",
            "table",
        ],
    ] {
        let output = with_origin(&server, args);
        assert_eq!(output.status.code(), Some(1), "{args:?} {output:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("unsupported output"));
    }
    for args in [
        &["repo", "delete", "-R", TARGET][..],
        &["repo", "create", "--public", "--private"],
        &["repo", "update", "--public", "--private"],
        &["repo", "fork", "create"],
        &[
            "repo",
            "fork",
            "create",
            "--name",
            "test",
            "--public",
            "--private",
        ],
        &["repo", "list", "--repo", "widgets"],
        &["-R", TARGET, "repo", "list"],
        &["repo", "get", "--repo", "other", "-R", TARGET],
        &["repo", "fork", "list", "--workspace", "other", "-R", TARGET],
        &[
            "repo",
            "delete",
            "--repo",
            "other",
            "-R",
            TARGET,
            "--confirm",
            TARGET,
        ],
    ] {
        let output = with_origin(&server, args);
        assert_eq!(output.status.code(), Some(2), "{args:?} {output:?}");
        assert!(output.stdout.is_empty());
    }
    any.assert_hits(0);
}

#[test]
fn writes_check_the_original_status_and_never_follow_or_replay() {
    for status in [
        200, 201, 202, 204, 301, 302, 303, 307, 308, 403, 409, 412, 429, 500,
    ] {
        for (args, method, path, expected) in [
            (&["repo", "create"][..], POST, REPO, 200),
            (&["repo", "update", "--private"], PUT, REPO, 200),
            (DELETE_ARGS, DELETE, REPO_BY_UUID, 204),
            (FORK_ARGS, POST, FORKS, 201),
        ] {
            if status == expected {
                continue;
            }
            let server = MockServer::start();
            let lookup = server.mock(|when, then| {
                when.method(GET).path(REPO);
                then.json_body(json!({"full_name":TARGET,"uuid":UUID}));
            });
            let write = server.mock(|when, then| {
                when.method(method).path(path);
                then.status(status)
                    .header("Location", "/elsewhere")
                    .json_body(json!({"error":{"message":"Bearer token-123"}}));
            });
            let extra = server.mock(|_, then| {
                then.status(expected);
            });
            let mode = if status == 403 { "text" } else { "json" };
            let output = run_write(&server, args, mode);
            assert_write_error(&output, mode, status);
            let message = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
            assert!(!message.contains("token-123"));
            if status == 202 {
                assert!(
                    message.contains("accepted") && message.contains("unconfirmed"),
                    "{message}"
                );
            }
            lookup.assert_hits(usize::from(matches!(args[1], "update" | "delete")));
            write.assert();
            extra.assert_hits(0);
        }
    }
}

#[test]
fn malformed_or_conflicting_success_bodies_do_not_confirm_writes() {
    for (args, method, path, status, body) in [
        (&["repo", "create"][..], POST, REPO, 200, json!({})),
        (
            &["repo", "create"],
            POST,
            REPO,
            200,
            json!({"full_name":"acme/other"}),
        ),
        (
            &["repo", "create"],
            POST,
            REPO,
            200,
            json!({"full_name":TARGET,"is_private":false}),
        ),
        (
            &["repo", "update", "--public"],
            PUT,
            REPO,
            200,
            json!({"full_name":TARGET,"uuid":"{other}"}),
        ),
        (FORK_ARGS, POST, FORKS, 201, json!({"full_name":TARGET})),
        (
            FORK_ARGS,
            POST,
            FORKS,
            201,
            json!({"full_name":"other/widgets-fork"}),
        ),
        (
            FORK_ARGS,
            POST,
            FORKS,
            201,
            json!({"full_name":"acme/widgets-fork","parent":{"full_name":"a/b"}}),
        ),
        (
            FORK_ARGS,
            POST,
            FORKS,
            201,
            json!({"error":{"message":"denied"}}),
        ),
        (FORK_ARGS, POST, FORKS, 201, Value::Null),
    ] {
        let server = MockServer::start();
        let lookup = server.mock(|when, then| {
            when.method(GET).path(REPO);
            then.json_body(json!({"full_name":TARGET,"uuid":"{original}"}));
        });
        let write = server.mock(|when, then| {
            when.method(method).path(path);
            then.status(status).json_body(body);
        });
        let output = run_write(&server, args, "json");
        assert_write_error(&output, "json", status);
        lookup.assert_hits(usize::from(args[1] == "update"));
        write.assert();
    }
}

#[test]
fn location_is_never_fetched_and_does_not_disclose_credentials() {
    for location in [
        "https://private:pass@example.org/fork",
        "/fork?access_token=token-123",
        "javascript:alert(1)",
        "/fork?signature=private",
    ] {
        let server = MockServer::start();
        let fork = server.mock(|when, then| {
            when.method(POST).path(FORKS);
            then.status(201)
                .header("Location", location)
                .json_body(json!({"full_name":"acme/widgets-fork"}));
        });
        let extra = server.mock(|_, then| {
            then.status(500);
        });
        assert_eq!(
            as_json(&server, FORK_ARGS),
            json!({"full_name":"acme/widgets-fork"})
        );
        assert!(!success(run_write(&server, FORK_ARGS, "text")).contains("Location:"));
        fork.assert_hits(2);
        extra.assert_hits(0);
    }
}

#[test]
fn reads_reject_invalid_objects_and_bad_later_pages_without_partial_output() {
    for (status, body) in [
        (200, json!({"values":[null]})),
        (200, json!({"values":[{"type":"error"}]})),
        (201, json!({"values":[]})),
        (403, json!({"error":{"message":"Access denied"}})),
    ] {
        let server = MockServer::start();
        let first = server.mock(|when, then| {
            when.method(GET).path(FORKS);
            then.json_body(json!({"values":[{"full_name":"acme/one"}],"next":"/more"}));
        });
        let last = server.mock(|when, then| {
            when.method(GET).path("/more");
            then.status(status).json_body(body);
        });
        let output = run_write(&server, &["repo", "fork", "list", "--all"], "json");
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(value["error"].is_object());
        assert!(!String::from_utf8_lossy(&output.stdout).contains("acme/one"));
        first.assert();
        last.assert();
    }
    let server = MockServer::start();
    let get = server.mock(|when, then| {
        when.method(GET).path(REPO);
        then.json_body(json!({"full_name":"other/widgets"}));
    });
    let output = run_write(&server, &["repo", "get", "--fields", "full_name"], "json");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    get.assert();
}

#[test]
fn repository_help_and_completion_scripts_cover_forks_and_deletion() {
    let text = |args: &[&str]| success(bb_command().args(args).output().unwrap());
    for help in [text(&["repo"]), text(&["repo", "--help"])] {
        for word in ["list", "get", "create", "update", "delete", "fork"] {
            assert!(
                help.lines()
                    .any(|line| line.split_whitespace().next() == Some(word)),
                "{help}"
            );
        }
    }
    for help in [text(&["repo", "fork"]), text(&["repo", "fork", "--help"])] {
        assert!(help.contains("create") && help.contains("list"), "{help}");
    }
    assert!(text(&["repo", "delete", "--help"]).contains("--confirm <WORKSPACE/REPO>"));
    assert!(text(&["pr", "create", "--help"]).contains("--source-repo acme/widgets-fork"));
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let script = text(&["completion", shell]).replace("-l ", "--");
        let words = script
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .collect::<Vec<_>>();
        for word in [
            "fork",
            "--confirm",
            "--project-key",
            "--name",
            "--public",
            "--private",
        ] {
            assert!(words.contains(&word), "{shell} missing {word}");
        }
    }
}
