use super::*;
use serde_json::Value;
use std::process::Output;

const ACCOUNT: &str = "557058:ba8948b2-49da-43a9-9e8b-e7249b8e324a";
const UUID: &str = "{d301aafa-d676-4ee0-88be-962be7417567}";
const REPO: &[&str] = &["-R", "acme/widgets"];
const PROJECT: &[&str] = &["--workspace", "acme", "--key", "APP"];
const REPO_GROUP: &str = "/2.0/repositories/acme/widgets/permissions-config/groups/devs";
const PROJECT_GROUP: &str = "/2.0/workspaces/acme/projects/APP/permissions-config/groups/devs";
const PROJECT_USER: &str = "/2.0/workspaces/acme/projects/APP/permissions-config/users/oldname";
const REPO_USER: &str = "/2.0/repositories/acme/widgets/permissions-config/users/oldname";

fn run(server: &MockServer, args: &[&str]) -> Output {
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
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{output:?}"
    );
    String::from_utf8(output.stdout).unwrap()
}

fn json_result(server: &MockServer, args: &[&str]) -> Value {
    let out = run(server, &[args, &["--output", "json"]].concat());
    serde_json::from_str(&success(out)).unwrap()
}

fn empty_request(request: &HttpMockRequest) -> bool {
    query_is(request, &[]) && request.body.as_deref().unwrap_or_default().is_empty()
}

#[test]
fn each_scope_and_principal_uses_its_own_collection_and_direct_grant() {
    for (scope, target, base, resource, field, name) in [
        (
            "repo",
            REPO,
            "repositories/acme/widgets",
            "repository",
            "repo",
            "widgets",
        ),
        (
            "project",
            PROJECT,
            "workspaces/acme/projects/APP",
            "project",
            "key",
            "APP",
        ),
    ] {
        for (kind, id, identity, level) in [
            (
                "user",
                ACCOUNT,
                json!({"account_id":ACCOUNT,"uuid":UUID}),
                if scope == "project" {
                    "create-repo"
                } else {
                    "write"
                },
            ),
            (
                "group",
                "devs",
                json!({"slug":"devs"}),
                if scope == "project" { "admin" } else { "read" },
            ),
        ] {
            let server = MockServer::start();
            let path = format!("/2.0/{base}/permissions-config/{kind}s");
            let item = format!("{path}/{id}");
            let flag = format!("--{kind}");
            let confirm = format!("{scope}/acme/{name}/{kind}/{id}");
            let grant = json!({"type":format!("{resource}_{kind}_permission"),kind:identity,"permission":level});
            let mut response = grant.clone();
            response["links"] = json!({"self":{"href":"https://example.org/?token=token-123"}});
            response[kind]["email"] = json!("private@example.org");
            response[kind]["username"] = json!("legacy.name");
            response[kind]["display_name"] = json!("token-123");
            let list = server.mock(|when, then| {
                when.method(GET).path(&path).matches(empty_request);
                then.json_body(json!({"values":[response],"next":"/unused"}));
            });
            let get = server.mock(|when, then| {
                when.method(GET).path(&item).matches(empty_request);
                then.json_body(response.clone());
            });
            let put = server.mock(|when, then| {
                when.method(PUT)
                    .path(&item)
                    .header("authorization", "Bearer token-123")
                    .header("content-type", "application/json")
                    .matches(|r| query_is(r, &[]))
                    .json_body(json!({"permission":level}));
                then.json_body(response.clone());
            });
            let delete = server.mock(|when, then| {
                when.method(DELETE).path(&item).matches(empty_request);
                then.status(204);
            });
            let extra = server.mock(|_, then| {
                then.status(500);
            });
            let call = |args: &[&str]| {
                json_result(
                    &server,
                    &[&[scope, "permission"][..], args, target].concat(),
                )
            };
            assert_eq!(call(&["list", &format!("{flag}s")]), json!([grant]));
            assert_eq!(call(&["get", &flag, id]), grant);
            assert_eq!(call(&["set", &flag, id, "--permission", level]), grant);
            assert_eq!(
                call(&["remove", &flag, id, "--confirm", &confirm]),
                json!({"workspace":"acme",field:name,kind:id,"ok":true,"action":"removed"})
            );
            list.assert();
            get.assert();
            put.assert();
            delete.assert();
            extra.assert_hits(0);
        }
    }
}

#[test]
fn pagination_follows_the_opaque_link_and_renders_only_direct_grants() {
    let server = MockServer::start();
    let first = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/workspaces/acme/projects/DEV_2.A~/permissions-config/users")
            .matches(|r| query_is(r, &[("pagelen", "100")]));
        then.json_body(json!({
            "values":[{"user":{"account_id":ACCOUNT, "display_name":"token-123"}, "permission":"create-repo"}],
            "next":"?cursor=abc%2F%2B42"
        }));
    });
    let next = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/workspaces/acme/projects/DEV_2.A~/permissions-config/users")
            .matches(|r| query_is(r, &[("cursor", "abc/+42")]));
        then.json_body(json!({"values":[{"user":{"uuid":UUID},"permission":"write"}]}));
    });
    let out = success(run(
        &server,
        &[
            "project",
            "--workspace",
            "acme",
            "permission",
            "list",
            "--users",
            "--all",
            "--key",
            "DEV_2.A~",
        ],
    ));
    for expected in [
        "USER",
        "DIRECT_PERMISSION",
        ACCOUNT,
        "create-repo",
        UUID,
        "write",
    ] {
        assert!(out.contains(expected), "{out}");
    }
    assert!(!out.contains("token-123"));
    first.assert();
    next.assert();
}

#[test]
fn users_accept_braced_uuids_and_opaque_account_ids_and_get_can_return_none() {
    let server = MockServer::start();
    let uuid = "%7Bd301aafa-d676-4ee0-88be-962be7417567%7D";
    let repo = server.mock(|when, then| {
        when.method(GET)
            .path(format!(
                "/2.0/repositories/{uuid}/{uuid}/permissions-config/users/{uuid}"
            ))
            .matches(empty_request);
        then.json_body(json!({"user":{"uuid":UUID,"account_id":ACCOUNT},"permission":"none"}));
    });
    let project = server.mock(|when, then| {
        when.method(GET).path(PROJECT_USER).matches(empty_request);
        then.json_body(json!({"user":{"account_id":"oldname","uuid":UUID},"permission":"read"}));
    });
    let absent = server.mock(|when, then| {
        when.method(GET).path(PROJECT_GROUP);
        then.json_body(json!({"permission":"none"}));
    });
    let text = success(run(
        &server,
        &[
            "repo",
            "permission",
            "get",
            "--workspace",
            UUID,
            "--repo",
            UUID,
            "--user",
            UUID,
        ],
    ));
    assert!(
        text.contains("Direct permission") && text.contains("none") && text.contains(UUID),
        "{text}"
    );
    assert_eq!(
        json_result(
            &server,
            &[
                &["project", "permission", "get", "--user", "oldname"][..],
                PROJECT
            ]
            .concat()
        ),
        json!({"user":{"account_id":"oldname","uuid":UUID},"permission":"read"})
    );
    repo.assert();
    project.assert();
    assert_eq!(
        json_result(
            &server,
            &[
                &["project", "permission", "get", "--group", "devs"][..],
                PROJECT
            ]
            .concat()
        ),
        json!({"permission":"none"})
    );
    absent.assert();
}

fn project_user_args<'a>(action: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
    [
        &["project", "permission", action, "--user", "oldname"][..],
        PROJECT,
        extra,
    ]
    .concat()
}

#[test]
fn project_get_requires_the_selected_stable_field_unless_none_omits_the_user() {
    for user in [
        json!({"account_id":ACCOUNT,"uuid":UUID}),
        json!({"account_id":"OldName","username":"oldname"}),
        json!({"uuid":UUID,"username":"oldname"}),
        json!({"username":"oldname","nickname":"oldname","display_name":"oldname"}),
    ] {
        let server = MockServer::start();
        let get = server.mock(|when, then| {
            when.method(GET).path(PROJECT_USER);
            then.json_body(json!({"user":user,"permission":"read"}));
        });
        let message = json_failure(&server, &project_user_args("get", &[]));
        assert!(message.contains("UUID"), "{message}");
        get.assert();
    }
    let server = MockServer::start();
    let get = server.mock(|when, then| {
        when.method(GET).path(PROJECT_USER);
        then.json_body(json!({"permission":"none"}));
    });
    assert_eq!(
        json_result(&server, &project_user_args("get", &[])),
        json!({"permission":"none"})
    );
    get.assert();
}

#[test]
fn writes_check_the_exact_account_id_before_changing_an_opaque_grant() {
    for (scope, action, current, args) in [
        ("project", "set", "none", &["--permission", "write"][..]),
        (
            "project",
            "remove",
            "read",
            &["--confirm", "project/acme/APP/user/oldname"],
        ),
        ("repo", "set", "none", &["--permission", "write"]),
        (
            "repo",
            "remove",
            "read",
            &["--confirm", "repo/acme/widgets/user/oldname"],
        ),
    ] {
        let (target, path) = match scope {
            "project" => (PROJECT, PROJECT_USER),
            _ => (REPO, REPO_USER),
        };
        let server = MockServer::start();
        let user = json!({"account_id":"oldname","uuid":UUID});
        let get = server.mock(|when, then| {
            when.method(GET).path(path).matches(empty_request);
            then.json_body(json!({"permission":current,"user":user}));
        });
        let write = server.mock(|when, then| {
            if action == "set" {
                when.method(PUT)
                    .path(path)
                    .matches(|r| query_is(r, &[]))
                    .json_body(json!({"permission":"write"}));
                then.json_body(json!({"permission":"write","user":user}));
            } else {
                when.method(DELETE).path(path).matches(empty_request);
                then.status(204);
            }
        });
        let extra = server.mock(|_, then| {
            then.status(500);
        });
        let selector = [scope, "permission", action, "--user", "oldname"];
        let result = json_result(&server, &[&selector, target, args].concat());
        if action == "set" {
            assert_eq!(result, json!({"permission":"write","user":user}));
        } else {
            assert_eq!(result["user"], "oldname");
            assert_eq!(result["ok"], true);
        }
        get.assert();
        write.assert();
        extra.assert_hits(0);
    }
}

#[test]
fn repository_writes_never_follow_a_username_to_another_account() {
    for (status, body) in [
        (
            200,
            json!({"permission":"admin","user":{"account_id":ACCOUNT,"uuid":UUID,"nickname":"oldname"}}),
        ),
        (200, json!({"permission":"none"})),
        (403, json!({})),
        (404, json!({})),
    ] {
        let server = MockServer::start();
        let get = server.mock(|when, then| {
            when.method(GET).path(REPO_USER).matches(empty_request);
            then.status(status).json_body(body.clone());
        });
        let extra = server.mock(|_, then| {
            then.status(500);
        });
        for (action, args) in [
            ("set", &["--permission", "read"][..]),
            ("remove", &["--confirm", "repo/acme/widgets/user/oldname"]),
        ] {
            let selector = ["repo", "permission", action, "--user", "oldname"];
            let message = json_failure(&server, &[&selector, REPO, args].concat());
            assert!(message.contains("UUID"), "{message}");
            assert_eq!(
                status == 403,
                message.contains("read:repository:bitbucket"),
                "{message}"
            );
            assert_eq!(
                status == 404,
                message.contains("Check that the repository exists"),
                "{message}"
            );
        }
        get.assert_hits(2);
        extra.assert_hits(0);
    }
}

#[test]
fn account_checks_keep_the_reason_when_a_uuid_would_not_help() {
    for (status, reason) in [
        (401, "Unauthorized"),
        (429, "Wait 30 seconds"),
        (500, "Internal Server Error"),
    ] {
        let server = MockServer::start();
        let get = server.mock(|when, then| {
            when.method(GET).path(PROJECT_USER);
            then.status(status).header("Retry-After", "30");
        });
        let message = json_failure(
            &server,
            &project_user_args("set", &["--permission", "read"]),
        );
        assert!(
            message.contains(reason) && !message.contains("UUID"),
            "{message}"
        );
        get.assert();
    }
}

#[test]
fn unverified_project_users_never_trigger_a_write_or_follow_a_redirect() {
    let matching = json!({"account_id":"oldname","uuid":UUID});
    for (status, body) in [
        (403, json!({"error":{"message":"hidden"}})),
        (404, json!({"error":{"message":"hidden"}})),
        (302, json!({})),
        (202, json!({"permission":"read","user":matching})),
        (200, Value::Null),
        (200, json!({"permission":"none"})),
        (200, json!({"permission":"read","user":{"uuid":UUID}})),
        (
            200,
            json!({"permission":"read","user":{"account_id":ACCOUNT,"uuid":UUID}}),
        ),
        (
            200,
            json!({"permission":"read","user":{"account_id":"OldName","username":"oldname"}}),
        ),
        (
            200,
            json!({"permission":"read","user":{"account_id":"oldname","uuid":"bad"}}),
        ),
        (
            200,
            json!({"permission":"read","user":{"account_id":"oldname","type":"group"}}),
        ),
        (
            200,
            json!({"permission":"read","user":{"account_id":"oldname","error":{}}}),
        ),
        (200, json!({"permission":"unexpected","user":matching})),
        (
            200,
            json!({"permission":"read","user":matching,"group":{"slug":"oldname"}}),
        ),
        (
            200,
            json!({"permission":"read","user":matching,"project":{"key":"OTHER"}}),
        ),
        (
            200,
            json!({"permission":"read","user":matching,"project":{"workspace":"other"}}),
        ),
        (
            200,
            json!({"permission":"read","user":matching,"project":{"key":"APP","workspace":{"slug":"other"}}}),
        ),
        (
            200,
            json!({"permission":"read","user":matching,"type":"repository_user_permission"}),
        ),
        (
            200,
            json!({"permission":"read","user":matching,"error":{"message":"hidden"}}),
        ),
    ] {
        let server = MockServer::start();
        let get = server.mock(|when, then| {
            when.method(GET).path(PROJECT_USER).matches(empty_request);
            let then = then
                .status(status)
                .header("Location", "/redirect?token=token-123");
            if body.is_null() {
                then.body("hidden invalid JSON");
            } else {
                then.json_body(body.clone());
            }
        });
        let extra = server.mock(|_, then| {
            then.status(500);
        });
        for (action, args) in [
            ("set", &["--permission", "read"][..]),
            ("remove", &["--confirm", "project/acme/APP/user/oldname"]),
        ] {
            let message = json_failure(&server, &project_user_args(action, args));
            assert!(message.contains("UUID"), "{message}");
            if status != 200 {
                assert!(message.contains(&status.to_string()), "{message}");
            }
            if status == 403 {
                assert!(
                    message.contains("read:project:bitbucket")
                        && !message.contains(":permission:bitbucket")
                );
            }
        }
        get.assert_hits(2);
        extra.assert_hits(0);
    }
}

#[test]
fn verified_project_user_still_requires_a_matching_put_response_without_retry() {
    let server = MockServer::start();
    let get = server.mock(|when, then| {
        when.method(GET).path(PROJECT_USER);
        then.json_body(json!({"permission":"write","user":{"account_id":"oldname"}}));
    });
    let put = server.mock(|when, then| {
        when.method(PUT).path(PROJECT_USER);
        then.json_body(
            json!({"permission":"read","user":{"account_id":ACCOUNT,"username":"oldname"}}),
        );
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    let message = json_failure(
        &server,
        &project_user_args("set", &["--permission", "read"]),
    );
    assert!(message.contains("unconfirmed"), "{message}");
    get.assert();
    put.assert();
    extra.assert_hits(0);
}

#[test]
fn repository_get_rejects_missing_mismatched_and_case_folded_account_ids() {
    for (id, user) in [
        (
            ACCOUNT,
            json!({"account_id":ACCOUNT.to_uppercase(),"uuid":UUID}),
        ),
        (ACCOUNT, json!({"uuid":UUID})),
        (UUID, json!({"account_id":ACCOUNT})),
        (
            UUID,
            json!({"uuid":"{aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee}","account_id":ACCOUNT}),
        ),
    ] {
        let server = MockServer::start();
        let get = server.mock(|when, then| {
            when.method(GET);
            then.json_body(json!({"permission":"read","user":user}));
        });
        json_failure(
            &server,
            &[
                "repo",
                "permission",
                "get",
                "-R",
                "acme/widgets",
                "--user",
                id,
            ],
        );
        get.assert();
    }
}

#[test]
fn unambiguous_user_writes_skip_lookups_and_match_uuid_case_insensitively() {
    for (scope, target, name, id, path, user) in [
        (
            "project",
            PROJECT,
            "APP",
            UUID,
            "/2.0/workspaces/acme/projects/APP/permissions-config/users/%7Bd301aafa-d676-4ee0-88be-962be7417567%7D",
            json!({"uuid":UUID.to_ascii_uppercase(),"account_id":ACCOUNT}),
        ),
        (
            "repo",
            REPO,
            "widgets",
            ACCOUNT,
            "/2.0/repositories/acme/widgets/permissions-config/users/557058:ba8948b2-49da-43a9-9e8b-e7249b8e324a",
            json!({"account_id":ACCOUNT,"uuid":UUID}),
        ),
    ] {
        let server = MockServer::start();
        let put = server.mock(|when, then| {
            when.method(PUT)
                .path(path)
                .json_body(json!({"permission":"read"}));
            then.json_body(json!({"permission":"read","user":user}));
        });
        let delete = server.mock(|when, then| {
            when.method(DELETE).path(path).matches(empty_request);
            then.status(204);
        });
        let extra = server.mock(|_, then| {
            then.status(500);
        });
        let confirm = format!("{scope}/acme/{name}/user/{id}");
        let call = |action: &str, args: &[&str]| {
            json_result(
                &server,
                &[
                    &[scope, "permission", action, "--user", id][..],
                    target,
                    args,
                ]
                .concat(),
            )
        };
        assert_eq!(call("set", &["--permission", "read"])["user"], user);
        assert_eq!(call("remove", &["--confirm", &confirm])["ok"], true);
        put.assert();
        delete.assert();
        extra.assert_hits(0);
    }
}

#[test]
fn a_group_uuid_without_braces_is_a_slug_in_any_case() {
    const GROUP: &str = "d301aafa-d676-4ee0-88be-962be7417567";
    for id in [GROUP.to_string(), GROUP.to_ascii_uppercase()] {
        let server = MockServer::start();
        let put = server.mock(|when, then| {
            when.method(PUT).path(format!(
                "/2.0/repositories/acme/widgets/permissions-config/groups/{id}"
            ));
            then.json_body(json!({"group":{"slug":GROUP},"permission":"read"}));
        });
        let selector = ["repo", "permission", "set", "--group", &id];
        let args = [&selector, REPO, &["--permission", "read"]].concat();
        assert_eq!(
            json_result(&server, &args),
            json!({"group":{"slug":GROUP},"permission":"read"})
        );
        put.assert();
    }
}

#[test]
fn group_writes_report_the_target_and_leave_inheritance_unresolved() {
    let server = MockServer::start();
    let put = server.mock(|when, then| {
        when.method(PUT)
            .path(REPO_GROUP)
            .json_body(json!({"permission":"admin"}));
        then.json_body(json!({"group":{"slug":"devs"},"permission":"admin"}));
    });
    let delete = server.mock(|when, then| {
        when.method(DELETE).path(REPO_GROUP).matches(empty_request);
        then.status(204);
    });
    let result = success(run(
        &server,
        &[
            "-R",
            "acme/widgets",
            "repo",
            "permission",
            "set",
            "--group",
            "devs",
            "--permission",
            "admin",
        ],
    ));
    assert!(
        result.contains("Direct permission") && result.contains("admin"),
        "{result}"
    );
    let result = success(run(
        &server,
        &[
            "repo",
            "permission",
            "remove",
            "--group",
            "devs",
            "--workspace",
            "acme",
            "--repo",
            "widgets",
            "--confirm",
            "repo/acme/widgets/group/devs",
        ],
    ));
    assert!(
        result.contains("repo/acme/widgets/group/devs")
            && result.contains("Inherited access may remain"),
        "{result}"
    );
    put.assert();
    delete.assert();
}

fn json_failure(server: &MockServer, args: &[&str]) -> String {
    let output = run(server, &[args, &["--output", "json"]].concat());
    assert_eq!(output.status.code(), Some(1), "{args:?} {output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(value.get("ok").is_none());
    let message = value["error"]["message"].as_str().unwrap().to_owned();
    assert!(
        !message.contains("token-123") && !message.contains("hidden"),
        "{message}"
    );
    message
}

#[test]
fn target_principal_level_and_confirmation_are_checked_before_http_even_in_a_clone() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    for command in [
        "repo permission list --groups",
        "repo permission get --workspace acme --user aa123",
        "repo permission set --repo widgets --group devs --permission admin",
        "project permission list --key APP --users",
        "project permission get --workspace acme --key .. --group devs",
        "project permission list --workspace {bad} --key APP --users",
        "repo permission get -R acme/.. --group devs",
        "repo permission set -R acme/widgets --user aa123 --permission create-repo",
        "repo permission set -R acme/widgets --group devs --permission none",
        "project permission set --workspace acme --key APP --group devs --permission none",
        "project permission set --workspace acme --key APP --user aa123 --permission owner",
        "project permission remove --workspace acme --key APP --user oldname --confirm other",
        "project permission get --workspace acme --key APP --user old.name",
        "project permission set --workspace acme --key APP --user first_last --permission read",
        "project permission remove --workspace acme --key APP --user old.name --confirm project/acme/APP/user/old.name",
        "repo permission remove --group devs --confirm repo/acme/widgets/group/devs",
        "project permission remove --key APP --group devs --confirm project/acme/APP/group/devs",
    ] {
        json_failure(
            &server,
            &command.split_ascii_whitespace().collect::<Vec<_>>(),
        );
    }
    for id in [
        "",
        ".",
        "..",
        "bad/slug",
        r"..\other",
        "a?b",
        "a#b",
        "a%2Fb",
        " devs",
        "devs ",
        "{bad}",
        "a@b",
        "bad\nid",
    ] {
        for flag in ["--user", "--group"] {
            let args = [
                "repo",
                "permission",
                "set",
                "-R",
                "acme/widgets",
                flag,
                id,
                "--permission",
                "read",
            ];
            json_failure(&server, &args);
        }
    }
    for (flag, id) in [
        ("--group", "acme:devs"),
        ("--user", "old.name"),
        ("--user", &"x".repeat(129)),
    ] {
        json_failure(
            &server,
            &["repo", "permission", "get", "-R", "acme/widgets", flag, id],
        );
    }
    for confirm in [
        "devs",
        "project/acme/widgets/group/devs",
        "repo/acme/widgets/user/devs",
        "repo/acme/widgets/group/DevS",
        "repo/acme/other/group/devs",
        "repo/acme/widgets/group/devs ",
    ] {
        json_failure(
            &server,
            &[
                "repo",
                "permission",
                "remove",
                "-R",
                "acme/widgets",
                "--group",
                "devs",
                "--confirm",
                confirm,
            ],
        );
    }
    for command in [
        "repo permission list -R acme/widgets",
        "repo permission list --users --groups -R acme/widgets",
        "repo permission list --users --q x -R acme/widgets",
        "repo permission get --user aa123 --group devs -R acme/widgets",
        "repo permission get -R acme/widgets",
        "repo permission get --group devs --workspace other -R acme/widgets",
        "repo permission remove --user aa123 -R acme/widgets",
        "repo permission set --user aa123 -R acme/widgets",
        "project permission list --groups --workspace acme",
        "project permission list --groups --key APP -R acme/widgets",
        "project permission get --key APP --user aa123 --repo widgets",
    ] {
        let out = run(
            &server,
            &command.split_ascii_whitespace().collect::<Vec<_>>(),
        );
        assert_eq!(out.status.code(), Some(2), "{command} {out:?}");
        assert!(out.stdout.is_empty());
    }
    any.assert_hits(0);
}

#[test]
fn ambiguous_global_selectors_never_choose_a_write_target() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    for command in [
        "-R other/widgets repo permission set -R acme/widgets",
        "--repository=other/widgets repo permission set -Racme/widgets",
        "project --workspace other permission set --workspace=acme --key A",
        "--profile other repo permission set -R acme/widgets --profile default",
    ] {
        let mut args = command.split_ascii_whitespace().collect::<Vec<_>>();
        args.extend(["--group", "devs", "--permission", "read"]);
        let output = run(&server, &args);
        assert_eq!(output.status.code(), Some(2), "{args:?} {output:?}");
        assert!(output.stdout.is_empty());
    }
    for value in [" acme/widgets", "acme/ widgets", "acme/widgets "] {
        let output = run(
            &server,
            &[
                "repo",
                "permission",
                "set",
                "-R",
                value,
                "--group",
                "devs",
                "--permission",
                "read",
            ],
        );
        assert!(!output.status.success());
    }
    any.assert_hits(0);
}

#[test]
fn status_errors_keep_the_reason_and_correct_scopes_without_echoing_credentials() {
    for (action, method, args, status, expected) in [
        ("get", GET, &[][..], 401, "Unauthorized"),
        ("get", GET, &[], 403, "read:repository:bitbucket"),
        ("get", GET, &[], 404, "Not Found"),
        (
            "set",
            PUT,
            &["--permission", "read"],
            402,
            "Payment Required",
        ),
        (
            "set",
            PUT,
            &["--permission", "write"],
            403,
            "write:permission:bitbucket",
        ),
        (
            "remove",
            DELETE,
            &["--confirm", "repo/acme/widgets/group/devs"],
            403,
            "delete:permission:bitbucket",
        ),
        (
            "remove",
            DELETE,
            &["--confirm", "repo/acme/widgets/group/devs"],
            404,
            "Not Found",
        ),
    ] {
        let server = MockServer::start();
        let request = server.mock(|when, then| {
            when.method(method).path(REPO_GROUP);
            then.status(status)
                .json_body(json!({"error":{"message":"Bearer token-123 hidden"}}));
        });
        let message = json_failure(
            &server,
            &[
                &["repo", "permission", action, "--group", "devs"][..],
                args,
                REPO,
            ]
            .concat(),
        );
        assert!(
            message.contains(&status.to_string()) && message.contains(expected),
            "{message}"
        );
        if status == 403 {
            assert!(!message.contains("expired"));
            if action != "get" {
                assert!(message.contains("admin:repository:bitbucket"));
            }
        }
        request.assert();
    }
}

#[test]
fn project_errors_report_the_matching_scopes_and_reject_conflicting_projects() {
    for (status, body, expected) in [
        (
            403,
            json!({"message":"Basic token-123 hidden"}),
            "admin:project:bitbucket",
        ),
        (
            200,
            json!({"group":{"slug":"devs"},"permission":"create-repo","project":{"key":"OTHER"}}),
            "unconfirmed",
        ),
        (
            200,
            json!({"group":{"slug":"devs"},"permission":"create-repo","project":{"key":"APP","workspace":{"slug":"other"}}}),
            "unconfirmed",
        ),
    ] {
        let server = MockServer::start();
        let request = server.mock(|when, then| {
            when.method(PUT)
                .path(PROJECT_GROUP)
                .json_body(json!({"permission":"create-repo"}));
            then.status(status).json_body(body.clone());
        });
        let message = json_failure(
            &server,
            &[
                &[
                    "project",
                    "permission",
                    "set",
                    "--group",
                    "devs",
                    "--permission",
                    "create-repo",
                ][..],
                PROJECT,
            ]
            .concat(),
        );
        assert!(message.contains(expected), "{message}");
        if status == 403 {
            assert!(message.contains("write:permission:bitbucket") && !message.contains("expired"));
        }
        request.assert();
    }
}

#[test]
fn redirects_and_unexpected_statuses_do_not_replay_or_confirm_a_write() {
    for (method, args, status) in [
        (PUT, &["set", "--permission", "read"][..], 201),
        (PUT, &["set", "--permission", "read"], 303),
        (PUT, &["set", "--permission", "read"], 307),
        (
            DELETE,
            &["remove", "--confirm", "repo/acme/widgets/group/devs"],
            200,
        ),
        (
            DELETE,
            &["remove", "--confirm", "repo/acme/widgets/group/devs"],
            202,
        ),
        (
            DELETE,
            &["remove", "--confirm", "repo/acme/widgets/group/devs"],
            303,
        ),
        (
            DELETE,
            &["remove", "--confirm", "repo/acme/widgets/group/devs"],
            308,
        ),
    ] {
        let server = MockServer::start();
        let write = server.mock(|when, then| {
            when.method(method).path(REPO_GROUP);
            then.status(status)
                .header("Location", "/hidden?auth=token-123")
                .json_body(json!({"group":{"slug":"devs"},"permission":"read"}));
        });
        let redirected = server.mock(|_, then| {
            then.status(204);
        });
        let message = json_failure(
            &server,
            &[
                &["repo", "permission"][..],
                args,
                &["--group", "devs"],
                REPO,
            ]
            .concat(),
        );
        assert!(message.contains(&status.to_string()), "{message}");
        write.assert();
        redirected.assert_hits(0);
    }
}

#[test]
fn malformed_or_conflicting_responses_do_not_confirm_a_grant() {
    for body in [
        json!({}),
        json!({"group":{"slug":"devs"},"permission":"none"}),
        json!({"group":{"slug":"devs"},"permission":"admin"}),
        json!({"group":{"slug":"other"},"permission":"read"}),
        json!({"user":{"account_id":ACCOUNT},"permission":"read"}),
        json!({"group":{"slug":"devs"},"permission":"read","type":"project_group_permission"}),
        json!({"group":{"slug":"devs"},"permission":"read","repository":{"full_name":"other/widgets"}}),
        json!({"group":{"slug":"devs"},"permission":"read","repository":{"full_name":"acme/other"}}),
        json!({"group":{"slug":"devs"},"permission":"read","repository":{"slug":"other"}}),
        json!([]),
        Value::Null,
        json!({"group":{"slug":"devs"},"permission":"read","project":{"key":"APP"}}),
        json!({"group":{"slug":"devs"},"permission":"read","error":{"message":"token-123"}}),
    ] {
        let server = MockServer::start();
        let put = server.mock(|when, then| {
            when.method(PUT).path(REPO_GROUP);
            if body.is_null() {
                then.status(200);
            } else {
                then.json_body(body.clone());
            }
        });
        let message = json_failure(
            &server,
            &[
                "repo",
                "permission",
                "set",
                "--group",
                "devs",
                "--permission",
                "read",
                "-R",
                "acme/widgets",
            ],
        );
        assert!(message.contains("unconfirmed"), "{body}: {message}");
        put.assert();
    }
}

#[test]
fn invalid_later_pages_and_cross_origin_reads_leave_no_partial_output() {
    let other = MockServer::start();
    let leaked = other.mock(|_, then| {
        then.status(200);
    });
    let foreign = format!("{}/hidden?auth=token-123", other.base_url());
    for (status, body) in [
        (200, json!({"values":{}})),
        (
            200,
            json!({"values":[{"group":{"slug":"token-123"},"permission":"admin"}]}),
        ),
        (
            200,
            json!({"values":[{"group":{"slug":"devs"},"permission":"create-repo"}]}),
        ),
        (200, json!({"values":[],"next":foreign})),
        (302, json!({})),
        (202, json!({"values":[]})),
    ] {
        let server = MockServer::start();
        let first = server.mock(|when, then| {
            when.method(GET)
                .path("/2.0/repositories/acme/widgets/permissions-config/groups");
            then.json_body(
                json!({"values":[{"group":{"slug":"first"},"permission":"read"}],"next":"/more"}),
            );
        });
        let next = server.mock(|when, then| {
            when.method(GET).path("/more");
            then.status(status)
                .header("Location", &foreign)
                .json_body(body.clone());
        });
        let out = run(
            &server,
            &[
                "repo",
                "permission",
                "list",
                "--groups",
                "--all",
                "-R",
                "acme/widgets",
            ],
        );
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(out.stdout.is_empty());
        let message = String::from_utf8(out.stderr).unwrap();
        assert!(
            !message.contains("token-123") && !message.contains("hidden"),
            "{message}"
        );
        first.assert();
        next.assert();
    }
    leaked.assert_hits(0);
}

#[test]
fn help_and_shell_scripts_expose_only_the_matching_permission_selectors() {
    let server = MockServer::start();
    for scope in ["repo", "project"] {
        for args in [&[scope][..], &[scope, "--help"]] {
            assert!(success(run(&server, args)).contains("permission"));
        }
        for args in [&[scope, "permission"][..], &[scope, "permission", "--help"]] {
            let help = success(run(&server, args));
            assert!(!help.contains("accept a username"), "{help}");
            let read = match scope {
                "repo" => "read:repository:bitbucket",
                _ => "read:project:bitbucket",
            };
            assert!(help.contains(read), "{help}");
            for word in ["list", "get", "set", "remove"] {
                assert!(
                    help.lines()
                        .any(|line| line.split_whitespace().next() == Some(word)),
                    "{help}"
                );
            }
        }
        for action in ["list", "get", "set", "remove"] {
            let help = success(run(&server, &[scope, "permission", action, "--help"]));
            assert!(
                help.contains("--workspace") && help.contains("--output"),
                "{help}"
            );
            assert_eq!(help.contains("--repository"), scope == "repo", "{help}");
            assert_eq!(help.contains("--key"), scope == "project", "{help}");
            assert_eq!(help.contains("--all"), action == "list", "{help}");
            assert_eq!(help.contains("--permission"), action == "set", "{help}");
            assert_eq!(help.contains("--confirm"), action == "remove", "{help}");
            if action != "list" {
                assert!(
                    help.contains("account ID") && help.contains("user UUID"),
                    "{help}"
                );
            }
            if matches!(action, "set" | "remove") {
                for (name, read) in [
                    ("repo", "read:repository:bitbucket"),
                    ("project", "read:project:bitbucket"),
                ] {
                    assert_eq!(help.contains(read), scope == name, "{help}");
                }
            }
            for selector in if action == "list" {
                ["--users", "--groups"]
            } else {
                ["--user ", "--group "]
            } {
                assert!(help.contains(selector), "{help}");
            }
        }
    }
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let script = success(run(&server, &["completion", shell])).replace("-l ", "--");
        let words = script
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .collect::<Vec<_>>();
        for word in [
            "permission",
            "--users",
            "--groups",
            "--user",
            "--group",
            "--permission",
            "--confirm",
            "create-repo",
        ] {
            assert!(words.contains(&word), "{shell} missing {word}");
        }
    }
}
