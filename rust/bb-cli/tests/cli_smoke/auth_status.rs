use super::*;
use serde_json::Value;
use std::process::Output;

const VERIFY: &[&str] = &["auth", "status", "--verify"];

fn run(config: &Value, args: &[&str]) -> Output {
    let dir = tempdir().unwrap();
    let file = dir.path().join("config.json");
    let saved = config.to_string();
    fs::write(&file, &saved).unwrap();
    let output = bb_command()
        .env_clear()
        .env("BB_CONFIG_PATH", &file)
        .env("BITBUCKET_TOKEN", "env-marker")
        .env("BITBUCKET_USERNAME", "env-user-marker")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(fs::read_to_string(file).unwrap(), saved);
    for stream in [&output.stdout, &output.stderr] {
        let text = String::from_utf8_lossy(stream);
        assert!(!text.contains("marker"), "sensitive data in command output");
        assert!(!text.contains("ZGV2QGV4YW1wbGUuY29tOmJhc2ljLW1hcmtlcg=="));
    }
    output
}

fn config(base_url: &str) -> Value {
    json!({"current":"bot","profiles":{"bot":{"base_url":base_url,"token":"bot-marker"}}})
}

fn failure(output: Output) -> String {
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn default_reports_local_configuration_without_http() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let url = format!("{}/2.0", server.base_url());
    let mut saved = config(&url);
    for (token, expected) in [("bot-marker", "configured"), ("", "not configured")] {
        saved["profiles"]["bot"]["token"] = json!(token);
        let output = run(&saved, &["auth", "status"]);
        assert!(output.status.success());
        assert!(output.stderr.is_empty());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!(
                "Profile: bot\nBase URL: {url}\nToken storage: plaintext config file\nAuth: bearer token\nToken: {expected}\n"
            )
        );
    }
    any.assert_hits(0);
}

#[test]
fn verifies_only_the_selected_profile_at_its_own_api_prefix() {
    let bot = MockServer::start();
    let work = MockServer::start();
    let bearer = bot.mock(|when, then| {
        when.method(GET)
            .path("/2.0/user")
            .header("accept", "application/json")
            .header("authorization", "Bearer bot-marker")
            .matches(|r| query_is(r, &[]) && r.body.as_ref().is_none_or(Vec::is_empty));
        then.json_body(json!({"type":"account","display_name":"private-marker"}));
    });
    let basic = work.mock(|when, then| {
        when.method(GET)
            .path("/proxy/2.0/user")
            .header(
                "authorization",
                "Basic ZGV2QGV4YW1wbGUuY29tOmJhc2ljLW1hcmtlcg==",
            )
            .matches(|r| query_is(r, &[]) && r.body.as_ref().is_none_or(Vec::is_empty));
        then.header("content-type", "application/json; charset=utf-8")
            .json_body(
                json!({"type":"user","account_id":"basic-marker","nickname":"private-marker"}),
            );
    });
    let mut saved = config(&format!(
        "{}/2.0?key=query-marker#fragment-marker",
        bot.base_url()
    ));
    saved["profiles"]["work"] = json!({
        "base_url":format!("{}/proxy/2.0/",work.base_url()),
        "username":"dev@example.com","token":"basic-marker"
    });
    for (args, name) in [
        (VERIFY, "bot"),
        (&["--profile", "work", "auth", "status", "--verify"], "work"),
        (&["auth", "status", "--verify", "--profile", "work"], "work"),
    ] {
        let output = run(&saved, args);
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty());
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains(&format!("Profile: {name}")));
        assert!(text.contains("GET /user") && text.contains("verified"));
        assert!(!text.contains("dev@example.com"));
    }
    bearer.assert();
    basic.assert_hits(2);
}

#[test]
fn missing_credentials_fail_before_http() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let mut saved = config(&server.base_url());
    let missing = run(
        &saved,
        &["auth", "status", "--profile", "unknown", "--verify"],
    );
    assert!(failure(missing).contains("not found"));
    saved["profiles"]["bot"]["token"] = json!("   ");
    assert!(failure(run(&saved, VERIFY)).contains("no token"));
    saved["current"] = json!("");
    assert!(failure(run(&saved, VERIFY)).contains("not logged in"));
    any.assert_hits(0);
}

#[test]
fn a_token_that_cannot_be_sent_is_not_a_network_error() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let mut saved = config(&server.base_url());
    saved["profiles"]["bot"]["token"] = json!("bot-marker\n");
    let error = failure(run(&saved, VERIFY));
    assert!(error.contains("saved token"), "{error}");
    assert!(!error.contains("network"), "{error}");
    any.assert_hits(0);
}

#[test]
fn requires_a_direct_200_with_a_current_user_or_account() {
    for (status, body) in [
        (200, ""),
        (200, "<html>private-marker</html>"),
        (200, "{malformed-marker"),
        (200, "[]"),
        (200, "{}"),
        (200, r#"{"type":"repository","uuid":"private-marker"}"#),
        (
            200,
            r#"{"type":"error","error":{"message":"private-marker"}}"#,
        ),
        (
            200,
            r#"{"type":"user","error":{"message":"private-marker"}}"#,
        ),
        (201, r#"{"type":"user"}"#),
        (202, r#"{"type":"account"}"#),
        (204, ""),
    ] {
        let server = MockServer::start();
        let user = server.mock(|when, then| {
            when.method(GET).path("/user");
            then.status(status).body(body);
        });
        let error = failure(run(&config(&server.base_url()), VERIFY));
        assert!(
            error.contains("GET /user") && error.contains(&status.to_string()),
            "{error}"
        );
        user.assert();
    }
}

#[test]
fn accepts_every_documented_account_type() {
    for kind in ["user", "app_user", "team"] {
        let server = MockServer::start();
        let user = server.mock(|when, then| {
            when.method(GET).path("/user");
            then.json_body(json!({"type":kind,"display_name":"private-marker"}));
        });
        let output = run(&config(&server.base_url()), VERIFY);
        assert!(output.status.success(), "{kind}: {output:?}");
        user.assert();
    }
}

#[test]
fn distinguishes_rejected_authentication_from_scope_and_other_failures() {
    for (status, reason) in [
        (401, "authentication rejected"),
        (403, "read:user:bitbucket"),
        (429, "Too Many Requests"),
        (500, "Internal Server Error"),
    ] {
        let server = MockServer::start();
        let user = server.mock(|when, then| {
            when.method(GET).path("/user");
            then.status(status)
                .header("www-authenticate", "Bearer challenge-marker")
                .header("retry-after", "private-marker")
                .json_body(json!({"error":{"message":"private-marker","detail":"bot-marker"}}));
        });
        let error = failure(run(&config(&server.base_url()), VERIFY));
        assert!(
            error.contains("GET /user") && error.contains(&status.to_string()),
            "{error}"
        );
        assert!(error.contains(reason), "{error}");
        assert!(!error.contains("expired"));
        if status == 401 {
            assert!(error.contains("repository, project or workspace access tokens"));
        }
        if status == 403 {
            assert!(error.contains("token type"));
        }
        user.assert();
    }
}

#[test]
fn rate_limit_delays_never_echo_the_selected_token() {
    let token = "654832997";
    for (delay, expected) in [("120", "Wait 120 seconds"), (token, "Try again later")] {
        let server = MockServer::start();
        let user = server.mock(|when, then| {
            when.method(GET).path("/user");
            then.status(429).header("retry-after", delay);
        });
        let mut saved = config(&server.base_url());
        saved["profiles"]["bot"]["token"] = json!(token);
        let error = failure(run(&saved, VERIFY));
        assert!(!error.contains(token));
        assert!(error.contains("429") && error.contains(expected));
        user.assert();
    }
}

#[test]
fn never_follows_an_identity_redirect() {
    let server = MockServer::start();
    let other = MockServer::start();
    let local = server.mock(|when, then| {
        when.path("/login");
        then.json_body(json!({"type":"user"}));
    });
    let foreign = other.mock(|_, then| {
        then.json_body(json!({"type":"user"}));
    });
    for target in ["/login".to_string(), format!("{}/login", other.base_url())] {
        let mut user = server.mock(|when, then| {
            when.method(GET).path("/user");
            then.status(302)
                .header("location", format!("{target}?code=redirect-marker"));
        });
        assert!(failure(run(&config(&server.base_url()), VERIFY)).contains("302"));
        user.assert();
        user.delete();
    }
    local.assert_hits(0);
    foreign.assert_hits(0);
}

#[test]
fn rejects_an_html_response_even_if_its_body_looks_like_a_user() {
    let server = MockServer::start();
    let html = server.mock(|when, then| {
        when.method(GET).path("/user");
        then.header("content-type", "text/html")
            .json_body(json!({"type":"user"}));
    });
    assert!(failure(run(&config(&server.base_url()), VERIFY)).contains("GET /user"));
    html.assert();
}

#[test]
fn hides_the_selected_token_even_when_repeated_in_status_fields() {
    let server = MockServer::start();
    let user = server.mock(|when, then| {
        when.method(GET).path("/user");
        then.json_body(json!({"type":"user"}));
    });
    let mut saved = json!({"current":"bot-marker","profiles":{"bot-marker":{
        "base_url":format!("{}/bot-marker",server.base_url()),
        "username":"bot-marker","token":"bot-marker"
    }}});
    let local = run(&saved, &["auth", "status"]);
    assert!(local.status.success());
    assert!(
        String::from_utf8(local.stdout)
            .unwrap()
            .contains("[redacted]")
    );
    user.assert_hits(0);
    saved["profiles"]["bot-marker"]["base_url"] = json!(server.base_url());
    assert!(run(&saved, VERIFY).status.success());
    user.assert();
}

#[test]
fn malformed_config_never_echoes_its_contents() {
    let saved = json!({"profiles":{"bot":"credential-marker"}});
    for args in [&["auth", "status"][..], VERIFY] {
        let error = failure(run(&saved, args));
        assert!(error.contains("decode config") && error.contains("line"));
    }
}

#[test]
fn does_not_expose_credentials_in_urls_or_transport_errors() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let url = server.base_url().replace("://", "://user:password-marker@");
    assert!(run(&config(&url), &["auth", "status"]).status.success());
    assert!(failure(run(&config(&url), VERIFY)).contains("base URL"));
    any.assert_hits(0);
    let url = format!(
        "{}/2.0?token=query-marker#fragment-marker",
        server.base_url()
    );
    assert!(run(&config(&url), &["auth", "status"]).status.success());
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/private-marker", listener.local_addr().unwrap());
    drop(listener);
    let error = failure(run(&config(&url), VERIFY));
    assert!(
        error.contains("GET /user") && error.contains("network"),
        "{error}"
    );
}

#[test]
fn help_skill_and_completions_explain_verification() {
    let stdout = |args: &[&str]| {
        let output = bb_command().args(args).output().unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap()
    };
    for args in [&["auth"][..], &["auth", "--help"], &["skill"]] {
        assert!(stdout(args).contains("--verify"), "{args:?}");
    }
    let help = stdout(&["auth", "status", "--help"]);
    for word in [
        "offline",
        "--verify",
        "GET /user",
        "read:user:bitbucket",
        "--profile",
    ] {
        assert!(help.contains(word), "{help}");
    }
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let script = stdout(&["completion", shell]);
        assert!(
            script.contains(if shell == "fish" {
                "-l verify"
            } else {
                "--verify"
            }),
            "{shell}"
        );
    }
}
