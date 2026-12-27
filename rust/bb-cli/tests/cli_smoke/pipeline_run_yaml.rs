use super::*;
use serde_json::Value;
use std::path::Path;
use std::process::Output;

const UUID: &str = "{12345678-1234-1234-1234-1234567890ab}";
const YAML: &str = "\u{feff}pipelines:\r\n  default:\r\n    - step:\r\n        script:\r\n          - echo quiet-canary  \r\n";

fn from_stdin(config: &Path, args: &[&str], input: impl Into<Vec<u8>>) -> Output {
    AssertCommand::from_std(bb_command())
        .args(["pipeline", "run", "-R", "acme/widgets", "--yaml", "-"])
        .args(args)
        .env("BB_CONFIG_PATH", config)
        .write_stdin(input)
        .timeout(Duration::from_secs(30))
        .output()
        .unwrap()
}

#[test]
fn file_preserves_crlf_and_sends_only_the_encoded_branch_target() {
    const BRANCH: &str = "topic/한글+%2F&target_branch_to_create=other#1";
    let server = MockServer::start();
    let post = server.mock(|when, then| {
        when.method(POST)
            .path(PIPELINES_PATH)
            .header("authorization", "Bearer token-123")
            .header("content-type", "application/yaml")
            .matches(|req| {
                req.body.as_deref() == Some(YAML.as_bytes())
                    && query_is(
                        req,
                        &[
                            ("target.type", "pipeline_ref_target"),
                            ("target.ref_type", "branch"),
                            ("target.ref_name", BRANCH),
                        ],
                    )
            });
        then.status(201)
            .header("location", "/must-not-follow")
            .json_body(json!({
                "type":"pipeline", "uuid":UUID, "build_number":9, "state":{"name":"PARSING"},
                "target":{"ref_name":BRANCH}, "links":{"html":{"href":"quiet-canary"}}
            }));
    });
    let other = server.mock(|_, then| {
        then.status(500);
    });
    let temp = tempdir().unwrap();
    let file = temp.path().join("build plan.yaml");
    fs::write(&file, YAML).unwrap();
    let output = run_write(
        &server,
        &[
            "pipeline",
            "run",
            "--branch",
            BRANCH,
            "--yaml",
            file.to_str().unwrap(),
        ],
        "text",
    );
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("Triggered pipeline {UUID}\nState: PARSING\nBuild: 9\n")
    );
    post.assert();
    other.assert_hits(0);
}

#[test]
fn stdin_preserves_custom_pattern_and_bytes_without_a_final_newline() {
    const PATTERN: &str = " deploy + #1 & branch/* ";
    const CUSTOM: &str = "pipelines:\n  custom:\n    ' deploy + #1 & branch/* ':\n      - step:\n          script:\n            - echo quiet-canary";
    let server = MockServer::start();
    let post = server.mock(|when, then| {
        when.method(POST)
            .path(PIPELINES_PATH)
            .header("content-type", "application/yaml")
            .matches(|req| {
                req.body.as_deref() == Some(CUSTOM.as_bytes())
                    && query_is(
                        req,
                        &[
                            ("target.type", "pipeline_ref_target"),
                            ("target.ref_type", "branch"),
                            ("target.ref_name", "main"),
                            ("target.selector.type", "custom"),
                            ("target.selector.pattern", PATTERN),
                        ],
                    )
            });
        then.status(201).json_body(json!({
            "uuid":UUID, "build_number":12, "state":{"name":"IN_PROGRESS","detail":"quiet-canary"},
            "variables":[{"value":"quiet-canary"}], "configuration_sources":[{"uri":CUSTOM}]
        }));
    });
    let (_temp, config) = report_config(&server);
    let output = from_stdin(
        &config,
        &["--branch", "main", "--custom", PATTERN, "--output", "json"],
        CUSTOM,
    );
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap(),
        json!({"uuid":UUID,"build_number":12,"state":{"name":"IN_PROGRESS"}})
    );
    post.assert();
}

#[test]
fn rejects_conflicting_targets_and_input_sources_before_http() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let (_temp, config) = report_config(&server);
    for args in [
        &[][..],
        &["--tag", "v1"],
        &["--branch", "main", "--commit", "ce5b743"],
        &["--branch", "main", "--yaml", "other.yml"],
        &["--branch", "main", "--custom", "build", "--variables", "-"],
        &[
            "--branch",
            "main",
            "--custom",
            "build",
            "--variables",
            "vars.json",
        ],
        &PR_RUN[2..],
    ] {
        let output = from_stdin(&config, args, YAML);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("--yaml"));
    }
    any.assert_hits(0);
}

#[test]
fn rejects_blank_targets_and_empty_or_unreadable_yaml_locally() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let (temp, config) = report_config(&server);
    for (branch, pattern, input, flag) in [
        (" ", "build", YAML, "--branch"),
        ("\u{2003}", "build", YAML, "--branch"),
        ("refs/heads/main", "build", YAML, "--branch"),
        ("HEAD", "build", YAML, "--branch"),
        ("main", "\t", YAML, "--custom"),
        ("main", "build", "", "--yaml"),
        ("main", "build", " \t\r\n", "--yaml"),
        ("main", "build", "\u{feff} \r\n", "--yaml"),
    ] {
        let output = from_stdin(
            &config,
            &["--branch", branch, "--custom", pattern, "--output", "json"],
            input,
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stderr.is_empty());
        let body: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(body["error"]["code"], "invalid_input");
        assert!(body["error"]["message"].as_str().unwrap().contains(flag));
    }
    let file = temp.path().join("absent.yml");
    for (input, code) in [
        (None, "io_error"),
        (Some(""), "invalid_input"),
        (Some(" \r\n"), "invalid_input"),
    ] {
        if let Some(input) = input {
            fs::write(&file, input).unwrap();
        }
        let output = run_write(
            &server,
            &[
                "pipeline",
                "run",
                "--branch",
                "main",
                "--yaml",
                file.to_str().unwrap(),
            ],
            "json",
        );
        assert_eq!(output.status.code(), Some(1));
        let error = serde_json::from_slice::<Value>(&output.stdout).unwrap();
        assert_eq!(error["error"]["code"], code);
        assert!(
            error["error"]["message"]
                .as_str()
                .unwrap()
                .contains("--yaml")
        );
    }
    any.assert_hits(0);
}

fn file_and_stdin(server: &MockServer, bytes: &[u8]) -> [Output; 2] {
    let (temp, config) = report_config(server);
    let file = temp.path().join("pipeline.yml");
    fs::write(&file, bytes).unwrap();
    let args = ["--branch", "main", "--output", "json"];
    let file_output = bb_command()
        .args(["pipeline", "run", "-R", "acme/widgets", "--yaml"])
        .arg(file)
        .args(args)
        .env("BB_CONFIG_PATH", &config)
        .output()
        .unwrap();
    [file_output, from_stdin(&config, &args, bytes)]
}

#[test]
fn rejects_blank_utf16_and_utf32_before_http() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    for text in [
        "\u{feff}",
        "\u{feff} \r\n\t",
        "\u{feff}\u{2003}",
        " \r\n\t",
        "\t",
    ] {
        let encodings: [Vec<u8>; 4] = [
            text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
            text.encode_utf16().flat_map(u16::to_be_bytes).collect(),
            text.chars()
                .flat_map(|c| (c as u32).to_le_bytes())
                .collect(),
            text.chars()
                .flat_map(|c| (c as u32).to_be_bytes())
                .collect(),
        ];
        for bytes in encodings {
            for output in file_and_stdin(&server, &bytes) {
                assert_eq!(output.status.code(), Some(1), "{bytes:x?}");
                assert!(output.stderr.is_empty());
                let body: Value = serde_json::from_slice(&output.stdout).unwrap();
                assert_eq!(body["error"]["code"], "invalid_input", "{bytes:x?}");
                assert!(
                    body["error"]["message"]
                        .as_str()
                        .unwrap()
                        .contains("--yaml")
                );
            }
        }
    }
    any.assert_hits(0);
}

#[test]
fn preserves_nonblank_utf16_and_utf32_bytes() {
    // U+0920 has only whitespace bytes in UTF-16. Reversing its byte order yields U+2009.
    const UTF16_LE: &[u8] = b"\xff\xfe\x20\x09";
    const UTF16_BE: &[u8] = b"\xfe\xff\x09\x20\0\r\0\n";
    const UTF32_LE: &[u8] = b"\xff\xfe\0\0\x20\x09\0\0\r\0\0\0";
    const UTF32_BE: &[u8] = b"\0\0\xfe\xff\0\0\x09\x20\0\0\0\n";

    fn check(bytes: &[u8], matches: fn(&HttpMockRequest) -> bool) {
        let server = MockServer::start();
        let post = server.mock(|when, then| {
            when.method(POST)
                .path(PIPELINES_PATH)
                .header("content-type", "application/yaml")
                .matches(matches);
            then.status(201).json_body(json!({"uuid": UUID}));
        });
        for output in file_and_stdin(&server, bytes) {
            assert!(output.status.success(), "{bytes:x?}: {output:?}");
        }
        post.assert_hits(2);
    }

    check(UTF16_LE, |req| req.body.as_deref() == Some(UTF16_LE));
    check(UTF16_BE, |req| req.body.as_deref() == Some(UTF16_BE));
    check(UTF32_LE, |req| req.body.as_deref() == Some(UTF32_LE));
    check(UTF32_BE, |req| req.body.as_deref() == Some(UTF32_BE));
}

fn assert_no_echo(output: &Output) {
    for stream in [&output.stdout, &output.stderr] {
        let text = String::from_utf8_lossy(stream);
        for marker in [
            "quiet-canary",
            "branch-marker",
            "pattern-marker",
            "target.",
            "token-123",
        ] {
            assert!(!text.contains(marker), "{text}");
        }
    }
}

#[test]
fn requires_a_direct_created_pipeline_and_never_follows_redirects_or_retries() {
    for status in [200, 202, 204, 301, 302, 303, 307, 308, 400, 403, 429, 503] {
        let server = MockServer::start();
        let post = server.mock(|when, then| {
            when.method(POST).path(PIPELINES_PATH);
            let body = if status < 300 {
                json!({"type":"pipeline", "uuid":UUID})
            } else {
                json!({"error":{"message":"Invalid quiet-canary."}})
            };
            then.status(status)
                .header("location", "/redirect?target.ref_name=branch-marker")
                .header("retry-after", "17")
                .json_body(body);
        });
        let other = server.mock(|_, then| {
            then.status(201).json_body(json!({"uuid":UUID}));
        });
        let (_temp, config) = report_config(&server);
        for mode in ["json", "text"] {
            let output = from_stdin(
                &config,
                &[
                    "--branch",
                    "branch-marker",
                    "--custom",
                    "pattern-marker",
                    "--output",
                    mode,
                ],
                YAML,
            );
            assert_write_error(&output, mode, status);
            assert_no_echo(&output);
            if status == 429 {
                let message = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
                assert!(message.contains("17 seconds"));
                assert!(message.contains("Check write status"));
            }
        }
        post.assert_hits(2);
        other.assert_hits(0);
    }
}

#[test]
fn rejects_malformed_or_echoed_created_responses() {
    for body in [
        String::new(),
        YAML.to_string(),
        json!([{"uuid":UUID}]).to_string(),
        json!({"uuid":"{quiet-canary}"}).to_string(),
        json!({"type":"repository","uuid":UUID}).to_string(),
        json!({"error":{"message":"quiet-canary"},"uuid":UUID}).to_string(),
        json!({"build_number":9}).to_string(),
    ] {
        let server = MockServer::start();
        let post = server.mock(|when, then| {
            when.method(POST).path(PIPELINES_PATH);
            then.status(201).body(body);
        });
        let (_temp, config) = report_config(&server);
        let output = from_stdin(&config, &["--branch", "main", "--output", "json"], YAML);
        assert_write_error(&output, "json", 201);
        assert_no_echo(&output);
        post.assert();
    }
}

#[test]
fn transport_errors_omit_the_request_url_and_query() {
    let temp = tempdir().unwrap();
    let config = temp.path().join("config.json");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    write_config(
        &config,
        &format!("http://{}/2.0", listener.local_addr().unwrap()),
    );
    drop(listener);
    let output = from_stdin(
        &config,
        &[
            "--branch",
            "branch-marker",
            "--custom",
            "pattern-marker",
            "--output",
            "json",
        ],
        YAML,
    );
    assert_write_error(&output, "json", 0);
    assert_no_echo(&output);
    assert!(!String::from_utf8_lossy(&output.stdout).contains("127.0.0.1"));
}
