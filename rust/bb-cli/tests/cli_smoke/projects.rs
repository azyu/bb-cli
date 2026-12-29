use super::*;
use serde_json::Value;
use std::process::Output;

const PROJECTS: &str = "/2.0/workspaces/acme/projects";
const PROJECT: &str = "/2.0/workspaces/acme/projects/APP";
const CREATE: &[&str] = &["create", "--key", "APP", "--name", "Apps"];
const DELETE_APP: &[&str] = &[
    "delete",
    "APP",
    "--workspace",
    "acme",
    "--confirm",
    "acme/APP",
];

fn run(server: &MockServer, args: &[&str]) -> Output {
    let (temp, config) = report_config(server);
    bb_command()
        .current_dir(temp.path())
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "remote.origin.url")
        .env("GIT_CONFIG_VALUE_0", "git@bitbucket.org:acme/widgets.git")
        .env("BB_CONFIG_PATH", config)
        .arg("project")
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

fn as_json(server: &MockServer, args: &[&str]) -> Value {
    let output = run(server, &[args, &["--output", "json"]].concat());
    serde_json::from_str(&success(output)).unwrap()
}

fn no_query_or_body(request: &HttpMockRequest) -> bool {
    query_is(request, &[]) && request.body.as_deref().unwrap_or_default().is_empty()
}

#[test]
fn list_infers_only_the_workspace_and_follows_opaque_next_on_request() {
    let server = MockServer::start();
    let first = server.mock(|when, then| {
        when.method(GET).path(PROJECTS).matches(no_query_or_body);
        then.json_body(
            json!({"values":[{"key":"APP","name":"Apps","is_private":true}],
            "next":"/unused"}),
        );
    });
    let paged = server.mock(|when, then| {
        when.method(GET)
            .path(PROJECTS)
            .matches(|r| query_is(r, &[("fields", "values.key,next"), ("pagelen", "100")]));
        then.json_body(json!({"values":[{"key":"APP"}],"next":"/more?cursor=x%2Fy%2B1"}));
    });
    let next = server.mock(|when, then| {
        when.method(GET)
            .path("/more")
            .matches(|r| query_is(r, &[("cursor", "x/y+1"), ("fields", "values.key,next")]));
        then.json_body(json!({"values":[{"key":"WEB","extra":42}]}));
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    let table = success(run(&server, &["list"]));
    for field in ["KEY", "NAME", "VISIBILITY", "APP", "Apps", "private"] {
        assert!(table.contains(field), "{table}");
    }
    assert_eq!(
        as_json(
            &server,
            &[
                "list",
                "--all",
                "--fields",
                "values.key,next",
                "--json-fields",
                "key"
            ]
        ),
        json!([{"key":"APP"},{"key":"WEB"}])
    );
    first.assert();
    paged.assert();
    next.assert();
    extra.assert_hits(0);
}

#[test]
fn get_uses_the_exact_project_key_and_accepts_an_explicit_workspace() {
    let server = MockServer::start();
    let get = server.mock(|when, then| {
        when.method(GET).path("/2.0/workspaces/team/projects/App_2-X").matches(no_query_or_body);
        then.json_body(json!({"type":"project","key":"App_2-X","name":"Apps",
            "description":"Tools","is_private":false,"links":{"html":{"href":"https://example.org/apps"}}}));
    });
    let partial = server.mock(|when, then| {
        when.method(GET)
            .path(PROJECT)
            .matches(|r| query_is(r, &[("fields", "name,uuid")]));
        then.json_body(json!({"name":"Apps","uuid":"{id}"}));
    });
    let text = success(run(&server, &["--workspace", "team", "get", "App_2-X"]));
    for field in [
        "team/App_2-X",
        "Apps",
        "Tools",
        "public",
        "https://example.org/apps",
    ] {
        assert!(text.contains(field), "{text}");
    }
    assert_eq!(
        as_json(
            &server,
            &[
                "view",
                "APP",
                "--fields",
                "name,uuid",
                "--json-fields",
                "name"
            ]
        ),
        json!({"name":"Apps"})
    );
    get.assert();
    partial.assert();
}

#[test]
fn workspace_uuid_overrides_a_non_bitbucket_origin() {
    let server = MockServer::start();
    let uuid = "{aaaaaaaa-2222-4444-8888-aaaaaaaaaaaa}";
    let project = json!({"key":"A.B~C","workspace":{"slug":"acme","uuid":uuid},"extra":42});
    let get = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/workspaces/%7Baaaaaaaa-2222-4444-8888-aaaaaaaaaaaa%7D/projects/A.B~C")
            .matches(no_query_or_body);
        then.json_body(project.clone());
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    let (temp, config) = report_config(&server);
    let mut command = bb_command();
    command
        .current_dir(temp.path())
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "remote.origin.url")
        .env("GIT_CONFIG_VALUE_0", "git@github.com:acme/widgets.git")
        .env("BB_CONFIG_PATH", config)
        .args([
            "--profile",
            "default",
            "project",
            "get",
            "A.B~C",
            "--output",
            "json",
        ]);
    let missing = command.output().unwrap();
    assert_eq!(missing.status.code(), Some(1));
    let error: Value = serde_json::from_slice(&missing.stdout).unwrap();
    assert_eq!(error["error"]["code"], "invalid_input");
    let output = command.args(["--workspace", uuid]).output().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&success(output)).unwrap(),
        project
    );
    get.assert();
    extra.assert_hits(0);
}

#[test]
fn create_sends_a_private_project_by_default_and_preserves_the_response() {
    let server = MockServer::start();
    let project = json!({"type":"project","key":"APP","name":"Apps","is_private":true,"extra":42});
    let private = server.mock(|when, then| {
        when.method(POST)
            .path(PROJECTS)
            .header("authorization", "Bearer token-123")
            .header("content-type", "application/json")
            .matches(|r| query_is(r, &[]))
            .json_body(json!({"key":"APP","name":"Apps","is_private":true}));
        then.status(201)
            .header("Location", PROJECT)
            .json_body(project.clone());
    });
    let public = server.mock(|when, then| {
        when.method(POST)
            .path("/2.0/workspaces/team/projects")
            .json_body(
                json!({"key":"APP","name":"Apps","description":" Web apps ","is_private":false}),
            );
        then.status(201)
            .json_body(json!({"key":"APP","name":"Apps","is_private":false}));
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    assert_eq!(as_json(&server, CREATE), project);
    assert_eq!(
        as_json(&server, &[CREATE, &["--private"]].concat()),
        project
    );
    let text = success(run(
        &server,
        &[
            CREATE,
            &[
                "--workspace",
                "team",
                "--description",
                " Web apps ",
                "--public",
            ],
        ]
        .concat(),
    ));
    assert!(
        text.contains("Created project team/APP") && text.contains("public"),
        "{text}"
    );
    private.assert_hits(2);
    public.assert();
    extra.assert_hits(0);
}

#[test]
fn update_checks_the_selected_key_and_sends_only_requested_fields() {
    let server = MockServer::start();
    let lookup = server.mock(|when, then| {
        when.method(GET).path(PROJECT).matches(no_query_or_body);
        then.json_body(
            json!({"key":"APP","uuid":"{id}","name":"Apps","description":"Old","is_private":false}),
        );
    });
    let clear = server.mock(|when, then| {
        when.method(PUT)
            .path(PROJECT)
            .header("if-match", "*")
            .matches(|r| query_is(r, &[]))
            .json_body(json!({"description":""}));
        then.json_body(json!({"key":"APP","name":"Apps","description":"","is_private":false}));
    });
    let change = server.mock(|when, then| {
        when.method(PUT)
            .path(PROJECT)
            .header("if-match", "*")
            .json_body(json!({"name":"New apps","is_private":true}));
        then.json_body(json!({"key":"APP","uuid":"{id}","name":"New apps","is_private":true}));
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    assert_eq!(
        as_json(&server, &["edit", "APP", "--description", ""]),
        json!({"key":"APP","name":"Apps","description":"","is_private":false})
    );
    let text = success(run(
        &server,
        &["update", "APP", "--name", "New apps", "--private"],
    ));
    assert!(
        text.contains("Updated project acme/APP")
            && text.contains("New apps")
            && text.contains("private"),
        "{text}"
    );
    lookup.assert_hits(2);
    clear.assert();
    change.assert();
    extra.assert_hits(0);
}

#[test]
fn saved_changes_succeed_when_the_response_normalizes_text() {
    for (args, reply) in [
        (
            &["update", "APP", "--description", ""][..],
            json!({"name":"Apps","description":null,"is_private":false}),
        ),
        (
            &["update", "APP", "--description", " Web apps\n"],
            json!({"name":"Apps","description":"Web apps","is_private":false}),
        ),
        (
            &["update", "APP", "--name", " Apps "],
            json!({"name":"Apps","description":"Old","is_private":false}),
        ),
    ] {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(GET).path(PROJECT);
            then.json_body(
                json!({"key":"APP","name":"Apps","description":"Old","is_private":false}),
            );
        });
        let put = server.mock(|when, then| {
            when.method(PUT).path(PROJECT);
            let mut project = reply.clone();
            project["key"] = json!("APP");
            then.json_body(project);
        });
        let output = run(&server, args);
        assert!(output.status.success(), "{args:?}: {output:?}");
        put.assert();
    }
}

#[test]
fn update_never_puts_after_a_failed_redirected_or_conflicting_lookup() {
    for (status, body) in [
        (403, json!({"error":{"message":"Permission denied"}})),
        (404, json!({})),
        (302, json!({})),
        (202, json!({"key":"APP"})),
        (200, json!({"key":"OTHER"})),
        (200, json!({"key":"APP","workspace":{"slug":"other"}})),
        (200, json!({"key":"APP","uuid":""})),
        (200, json!({"key":"APP","type":"repository"})),
        (200, json!({"key":"APP","error":{}})),
        (200, json!({})),
    ] {
        let server = MockServer::start();
        let lookup = server.mock(|when, then| {
            when.method(GET).path(PROJECT);
            then.status(status)
                .header("Location", "/redirect")
                .json_body(body);
        });
        let extra = server.mock(|_, then| {
            then.json_body(json!({"key":"APP"}));
        });
        let output = run(&server, &["update", "APP", "--public", "--output", "json"]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(value["error"].is_object());
        lookup.assert();
        extra.assert_hits(0);
    }
}

#[test]
fn put_201_reports_creation_without_retry_or_rollback() {
    let server = MockServer::start();
    let lookup = server.mock(|when, then| {
        when.method(GET).path(PROJECT);
        then.json_body(json!({"key":"APP"}));
    });
    let put = server.mock(|when, then| {
        when.method(PUT)
            .path(PROJECT)
            .header("if-match", "*")
            .json_body(json!({"name":"Apps"}));
        then.status(201)
            .header("Location", "/private?signature=hidden")
            .json_body(json!({"key":"APP"}));
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    let output = run(
        &server,
        &["update", "APP", "--name", "Apps", "--output", "json"],
    );
    assert_write_error(&output, "json", 201);
    let message = String::from_utf8(output.stdout).unwrap();
    assert!(
        message.contains("created a project") && !message.contains("hidden"),
        "{message}"
    );
    lookup.assert();
    put.assert();
    extra.assert_hits(0);
}

#[test]
fn delete_requires_an_explicit_workspace_and_exact_confirmation_even_in_a_clone() {
    let server = MockServer::start();
    let delete = server.mock(|when, then| {
        when.method(DELETE).path(PROJECT).matches(no_query_or_body);
        then.status(204);
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    for args in [
        &["delete", "APP", "--confirm", "acme/APP"][..],
        &["delete", "APP", "--workspace", "acme", "--confirm", "APP"],
        &[
            "delete",
            "APP",
            "--workspace",
            " acme ",
            "--confirm",
            "acme/APP",
        ],
        &[
            "delete",
            "APP",
            "--workspace",
            "acme",
            "--confirm",
            "team/APP",
        ],
        &[
            "delete",
            "APP",
            "--workspace",
            "acme",
            "--confirm",
            "acme/app",
        ],
        &[
            "delete",
            "APP",
            "--workspace",
            "acme",
            "--confirm",
            "acme/APP ",
        ],
    ] {
        let output = run(&server, args);
        assert_eq!(output.status.code(), Some(1), "{args:?} {output:?}");
        assert!(output.stdout.is_empty());
    }
    delete.assert_hits(0);
    assert_eq!(
        as_json(&server, DELETE_APP),
        json!({"workspace":"acme","key":"APP","action":"deleted","ok":true})
    );
    assert_eq!(
        success(run(&server, DELETE_APP)),
        "Deleted project acme/APP\n"
    );
    delete.assert_hits(2);
    extra.assert_hits(0);
}

#[test]
fn invalid_keys_targets_changes_and_output_never_reach_http() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    for key in [
        "",
        ".",
        "..",
        "A B",
        " APP",
        "APP ",
        "a/b",
        r"..\other",
        "a%2Fb",
        "a#b",
        "a?b",
    ] {
        let confirm = format!("acme/{key}");
        for args in [
            &["get", key][..],
            &["create", "--key", key, "--name", "Apps"],
            &["update", key, "--public"],
            &["delete", key, "--workspace", "acme", "--confirm", &confirm],
        ] {
            let output = run(&server, &[args, &["--output", "json"]].concat());
            assert_eq!(output.status.code(), Some(1), "{args:?} {output:?}");
            let value: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(value["error"]["code"], "invalid_input");
            assert!(output.stderr.is_empty());
        }
    }
    for args in [
        &["list", "--workspace", "../team"][..],
        &["list", "--workspace", "{not-a-uuid}"],
        &["list", "--all", "--fields", "values.key"],
        &["list", "--output", "text"],
        &["get", "APP", "--json-fields", "key"],
        &["get", "APP", "--output", "json", "--json-fields", "slug"],
        &["create", "--key", "APP", "--name", "  "],
        &["update", "APP"],
        &["update", "APP", "--name", ""],
        &["update", "APP", "--public", "--output", "table"],
    ] {
        let output = run(&server, args);
        assert_eq!(output.status.code(), Some(1), "{args:?} {output:?}");
    }
    for args in [
        &["get"][..],
        &["list", "-R", "acme/widgets"],
        &["get", "APP", "--repo", "widgets"],
        &["create", "--name", "Apps"],
        &["create", "--key", "APP"],
        &[
            "create",
            "--key",
            "APP",
            "--name",
            "Apps",
            "--public",
            "--private",
        ],
        &["update", "APP", "--public", "--private"],
        &["delete", "APP", "--workspace", "acme"],
        &["delete", "--workspace", "acme", "--confirm", "acme/APP"],
    ] {
        let output = run(&server, args);
        assert_eq!(output.status.code(), Some(2), "{args:?} {output:?}");
        assert!(output.stdout.is_empty());
    }
    any.assert_hits(0);
}

#[test]
fn writes_reject_duplicate_inaccessible_nonempty_and_unconfirmed_results() {
    let update = &["update", "APP", "--public"][..];
    for (args, method, path, status, body) in [
        (
            CREATE,
            POST,
            PROJECTS,
            400,
            json!({"error":{"message":"Project key already exists"}}),
        ),
        (CREATE, POST, PROJECTS, 403, json!({})),
        (CREATE, POST, PROJECTS, 200, json!({"key":"APP"})),
        (CREATE, POST, PROJECTS, 303, json!({})),
        (CREATE, POST, PROJECTS, 201, json!({"key":"OTHER"})),
        (
            CREATE,
            POST,
            PROJECTS,
            201,
            json!({"key":"APP","name":"Other project"}),
        ),
        (
            CREATE,
            POST,
            PROJECTS,
            201,
            json!({"key":"APP","is_private":false}),
        ),
        (CREATE, POST, PROJECTS, 201, json!({"key":"APP","error":{}})),
        (CREATE, POST, PROJECTS, 201, Value::Null),
        (
            update,
            PUT,
            PROJECT,
            200,
            json!({"key":"APP","uuid":"{other}"}),
        ),
        (
            update,
            PUT,
            PROJECT,
            200,
            json!({"key":"APP","is_private":true}),
        ),
        (update, PUT, PROJECT, 200, json!({})),
        (
            &["update", "APP", "--description", "Hello"],
            PUT,
            PROJECT,
            200,
            json!({"key":"APP","is_private":false,"description":"Hello"}),
        ),
        (update, PUT, PROJECT, 202, json!({"key":"APP"})),
        (update, PUT, PROJECT, 307, json!({})),
        (
            DELETE_APP,
            DELETE,
            PROJECT,
            403,
            json!({"error":{"message":"Project still contains repositories"}}),
        ),
        (DELETE_APP, DELETE, PROJECT, 404, json!({})),
        (DELETE_APP, DELETE, PROJECT, 200, json!({"ok":true})),
        (DELETE_APP, DELETE, PROJECT, 202, json!({})),
        (DELETE_APP, DELETE, PROJECT, 303, json!({})),
    ] {
        let server = MockServer::start();
        let lookup = server.mock(|when, then| {
            when.method(GET).path(PROJECT);
            then.json_body(json!({"key":"APP","uuid":"{id}","is_private":true}));
        });
        let write = server.mock(|when, then| {
            when.method(method).path(path);
            then.status(status)
                .header("Location", "/redirect")
                .json_body(body);
        });
        let extra = server.mock(|_, then| {
            then.status(204);
        });
        let output = run(&server, &[args, &["--output", "json"]].concat());
        assert_write_error(&output, "json", status);
        let message = String::from_utf8(output.stdout).unwrap();
        if status == 400 {
            assert!(message.contains("already exists"), "{message}");
        }
        if status == 403 && args == DELETE_APP {
            assert!(message.contains("still contains repositories"), "{message}");
        }
        lookup.assert_hits(usize::from(args[0] == "update"));
        write.assert();
        extra.assert_hits(0);
    }
}

#[test]
fn failed_reads_and_invalid_later_pages_leave_no_partial_output() {
    for (status, body) in [
        (200, json!({"values":[null]})),
        (200, json!({"values":[{"type":"repository","key":"APP"}]})),
        (200, json!({"values":[{}]})),
        (201, json!({"values":[]})),
        (403, json!({"error":{"message":"Access denied"}})),
    ] {
        let server = MockServer::start();
        let first = server.mock(|when, then| {
            when.method(GET).path(PROJECTS);
            then.json_body(json!({"values":[{"key":"FIRST"}],"next":"/more"}));
        });
        let last = server.mock(|when, then| {
            when.method(GET).path("/more");
            then.status(status).json_body(body);
        });
        let output = run(&server, &["list", "--all", "--output", "json"]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(value["error"].is_object() && !value.to_string().contains("FIRST"));
        first.assert();
        last.assert();
    }
    for (status, body) in [
        (200, json!({"key":"OTHER"})),
        (202, json!({"key":"APP"})),
        (401, json!({"error":{"message":"Bearer token-123"}})),
        (404, json!({"error":{"message":"Missing project"}})),
    ] {
        let server = MockServer::start();
        let get = server.mock(|when, then| {
            when.method(GET).path(PROJECT);
            then.status(status).json_body(body);
        });
        let output = run(&server, &["get", "APP", "--fields", "key"]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&output.stderr).contains("token-123"));
        get.assert();
    }
}

#[test]
fn project_help_and_completions_include_selection_and_write_options() {
    let text = |args: &[&str]| success(bb_command().args(args).output().unwrap());
    assert!(
        text(&["--help"])
            .lines()
            .any(|l| l.split_whitespace().next() == Some("project"))
    );
    for help in [text(&["project"]), text(&["project", "--help"])] {
        for word in ["list", "get", "create", "update", "delete"] {
            assert!(
                help.lines()
                    .any(|line| line.split_whitespace().next() == Some(word)),
                "{help}"
            );
        }
    }
    for action in ["list", "get", "create", "update", "delete"] {
        let help = text(&["project", action, "--help"]);
        assert!(
            help.contains("--workspace") && !help.contains("--repository"),
            "{help}"
        );
    }
    assert!(text(&["project", "create", "--help"]).contains("--key <KEY>"));
    assert!(text(&["project", "delete", "--help"]).contains("--confirm <WORKSPACE/KEY>"));
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let script = text(&["completion", shell]).replace("-l ", "--");
        let words = script
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .collect::<Vec<_>>();
        for word in [
            "project",
            "--key",
            "--name",
            "--description",
            "--public",
            "--private",
            "--confirm",
        ] {
            assert!(words.contains(&word), "{shell} missing {word}");
        }
    }
}
