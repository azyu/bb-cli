use super::*;
use serde_json::Value;

const STEP: &str = "/2.0/repositories/acme/widgets/pipelines/%7Bpipe-1%7D/steps/%7Bstep-2%7D";
const TARGET: &[&str] = &["{pipe-1}", "--step", "{step-2}"];

fn run(server: &MockServer, args: &[&str]) -> std::process::Output {
    let (_temp, config) = report_config(server);
    bb_command()
        .args(["-R", "acme/widgets", "pipeline", "log"])
        .args(args)
        .env("BB_CONFIG_PATH", config)
        .output()
        .unwrap()
}

fn without_range_header(req: &HttpMockRequest) -> bool {
    !req.headers
        .iter()
        .flatten()
        .any(|(name, _)| name.eq_ignore_ascii_case("range"))
}

fn without_range(req: &HttpMockRequest) -> bool {
    query_is(req, &[]) && without_range_header(req)
}

#[test]
fn whole_logs_keep_the_default_json_shape_and_select_a_container_only_on_request() {
    let server = MockServer::start();
    let default = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{STEP}/log"))
            .matches(without_range);
        then.body("build\r\n");
    });
    let service = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{STEP}/logs/%7Bservice-3%7D"))
            .matches(without_range);
        then.status(307).header("location", "/stored");
    });
    let stored = server.mock(|when, then| {
        when.method(GET).path("/stored").matches(without_range);
        then.body("service\n");
    });
    let output = run(&server, &[TARGET, &["--output=json"]].concat());
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap(),
        json!({"pipeline_uuid":"{pipe-1}", "step_uuid":"{step-2}", "log":"build\r\n"})
    );
    let output = run(
        &server,
        &[
            "--uuid",
            "pipe-1",
            "--step",
            "step-2",
            "--log-uuid",
            "service-3",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"service\n");
    default.assert();
    service.assert();
    stored.assert();
}

#[test]
fn build_lookup_skips_range_and_same_origin_redirect_preserves_it() {
    let server = MockServer::start();
    let lookup = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{PIPELINES_PATH}/17"))
            .matches(without_range);
        then.json_body(json!({"uuid":"{pipe-1}", "build_number":17}));
    });
    let log = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{STEP}/logs/%7Bservice-3%7D"))
            .header("authorization", "Bearer token-123")
            .header("accept-encoding", "identity")
            .header("range", "bytes=5-8")
            .matches(|req| {
                query_is(req, &[]) && req.body.as_deref().unwrap_or_default().is_empty()
            });
        then.status(307).header("location", "/archive?part=1");
    });
    let archive = server.mock(|when, then| {
        when.method(GET)
            .path("/archive")
            .matches(|req| query_is(req, &[("part", "1")]))
            .header("authorization", "Bearer token-123")
            .header("accept-encoding", "identity")
            .header("range", "bytes=5-8");
        then.status(206)
            .header("content-range", "bytes 5-8/9")
            .body("끝\n");
    });
    let output = run(
        &server,
        &[
            "17",
            "--step",
            "{step-2}",
            "--log-uuid",
            "%7Bservice-3%7D",
            "--range=5-8",
            "--output=json",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap(),
        json!({"pipeline_uuid":"{pipe-1}", "step_uuid":"{step-2}", "log_uuid":"{service-3}", "log":"끝\n"})
    );
    lookup.assert();
    log.assert();
    archive.assert();
}

#[test]
fn range_preserves_split_utf8_bytes_and_rejects_lossy_json() {
    let server = MockServer::start();
    let bytes = &"가나".as_bytes()[1..4];
    let log = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{STEP}/log"))
            .header("range", "bytes=1-3");
        then.status(206)
            .header("content-range", "bytes 1-3/6")
            .body(bytes);
    });
    let args = [TARGET, &["--range", "1-3"]].concat();
    let output = run(&server, &args);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, bytes);
    let output = run(&server, &[args.as_slice(), &["--output=json"]].concat());
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(json["error"]["message"].as_str().unwrap().contains("UTF-8"));
    assert!(json.get("log").is_none());
    log.assert_hits(2);
}

#[test]
fn inclusive_ranges_clip_at_eof_and_support_open_ends() {
    let server = MockServer::start();
    for (range, content_range, body) in [
        ("0-0", "bytes 0-0/*", "a"),
        ("2-99", "bytes 2-3/4", "cd"),
        ("1-", "bytes 1-3/4", "bcd"),
    ] {
        let log = server.mock(|when, then| {
            when.method(GET)
                .path(format!("{STEP}/log"))
                .header("range", format!("bytes={range}"));
            then.status(206)
                .header("content-range", content_range)
                .body(body);
        });
        let output = run(&server, &[TARGET, &["--range", range]].concat());
        assert!(output.status.success(), "{range}: {output:?}");
        assert_eq!(output.stdout, body.as_bytes());
        log.assert();
    }
}

#[test]
fn suffix_ranges_read_the_log_size_and_request_an_absolute_range() {
    for (suffix, range, body) in [("-4", "2-5", "cdef"), ("-9", "0-5", "abcdef")] {
        let server = MockServer::start();
        let size = server.mock(|when, then| {
            when.method(GET)
                .path(format!("{STEP}/log"))
                .header("range", "bytes=0-0");
            then.status(206)
                .header("content-range", "bytes 0-0/6")
                .body("a");
        });
        // A running step can add output between the two requests.
        let log = server.mock(|when, then| {
            when.method(GET)
                .path(format!("{STEP}/log"))
                .header("range", format!("bytes={range}"));
            then.status(206)
                .header("content-range", format!("bytes {range}/8"))
                .body(body);
        });
        let output = run(&server, &[TARGET, &["--range", suffix]].concat());
        assert!(output.status.success(), "{suffix}: {output:?}");
        assert_eq!(output.stdout, body.as_bytes());
        size.assert();
        log.assert();
    }
}

#[test]
fn suffix_ranges_reject_a_log_that_shrinks_after_the_size_lookup() {
    let server = MockServer::start();
    for (range, content_range, body) in [
        ("bytes=0-0", "bytes 0-0/6", "a"),
        ("bytes=2-5", "bytes 2-3/4", "cd"),
    ] {
        server.mock(|when, then| {
            when.method(GET)
                .path(format!("{STEP}/log"))
                .header("range", range);
            then.status(206)
                .header("content-range", content_range)
                .body(body);
        });
    }
    let output = run(&server, &[TARGET, &["--range=-4"]].concat());
    assert_write_error(&output, "text", 206);
}

#[test]
fn suffix_ranges_need_a_known_log_size() {
    for (status, content_range) in [(206, "bytes 0-0/*"), (416, "bytes */0"), (200, "")] {
        let server = MockServer::start();
        let size = server.mock(|when, then| {
            when.method(GET)
                .path(format!("{STEP}/log"))
                .header("range", "bytes=0-0");
            then.status(status)
                .header("content-range", content_range)
                .body("a");
        });
        let output = run(&server, &[TARGET, &["--range=-4"]].concat());
        assert_write_error(&output, "text", status);
        size.assert();
    }
}

#[test]
fn rejects_ignored_unsatisfiable_and_missing_log_responses_without_printing_log_data() {
    for status in [200, 204, 404, 416] {
        let server = MockServer::start();
        let log = server.mock(|when, then| {
            when.method(GET)
                .path(format!("{STEP}/logs/%7Bstep-2%7D"))
                .header("range", "bytes=10-12");
            then.status(status)
                .header("content-type", "application/octet-stream")
                .body("unrestricted log");
        });
        for mode in ["text", "json"] {
            let args = [
                "--log-uuid",
                "{step-2}",
                "--range",
                "10-12",
                "--output",
                mode,
            ];
            let output = run(&server, &[TARGET, &args].concat());
            assert_write_error(&output, mode, status);
            let diagnostic = if mode == "text" {
                output.stderr
            } else {
                output.stdout
            };
            let message = String::from_utf8(diagnostic).unwrap();
            assert!(!message.contains("unrestricted log"));
            if status == 200 {
                assert!(message.contains("206 Partial Content"), "{message}");
            }
        }
        log.assert_hits(2);
    }
}

#[test]
fn rejects_ignored_or_oversized_ranges_without_waiting_for_the_rest_of_the_body() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    for (status, response) in [
        (200, "HTTP/1.1 200 OK\r\nContent-Length: 1000000000\r\n\r\n"),
        (
            206,
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 1-3/9\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nabcd\r\n",
        ),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let temp = tempdir().unwrap();
        let config = temp.path().join("config.json");
        write_config(
            &config,
            &format!("http://{}/2.0", listener.local_addr().unwrap()),
        );
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut lines = BufReader::new(&socket).lines();
            assert!(lines.any(|line| line.unwrap().is_empty()));
            socket.write_all(response.as_bytes()).unwrap();
            // Keep the response incomplete until the client exits.
            socket
        });
        let output = AssertCommand::from_std(bb_command())
            .args(["-R", "acme/widgets", "pipeline", "log"])
            .args(TARGET)
            .args(["--range", "1-3"])
            .env("BB_CONFIG_PATH", config)
            .timeout(Duration::from_secs(15))
            .output()
            .unwrap();
        assert_write_error(&output, "text", status);
        drop(server.join().unwrap());
    }
}

#[test]
fn rejects_missing_mismatched_and_incomplete_partial_content() {
    for (range, header, body) in [
        ("2-4", None, "abc"),
        ("2-4", Some("items 2-4/8"), "abc"),
        ("2-4", Some("bytes */8"), "abc"),
        ("2-4", Some("bytes 2-4/4"), "abc"),
        ("2-4", Some("bytes 1-3/8"), "abc"),
        ("2-4", Some("bytes 2-3/8"), "ab"),
        ("2-4", Some("bytes 2-5/8"), "abcd"),
        ("2-4", Some("bytes 2-4/8"), "ab"),
        ("2-4", Some("bytes 2-4/8"), "abcd"),
        ("2-", Some("bytes 2-4/8"), "abc"),
    ] {
        let server = MockServer::start();
        let log = server.mock(|when, then| {
            when.method(GET)
                .path(format!("{STEP}/log"))
                .header("range", format!("bytes={range}"));
            let response = then.status(206).body(body);
            if let Some(value) = header {
                response.header("content-range", value);
            }
        });
        let output = run(&server, &[TARGET, &["--range", range]].concat());
        assert_write_error(&output, "text", 206);
        log.assert();
    }
}

#[test]
fn rejects_encoded_or_multipart_responses_to_a_single_range() {
    for (name, value) in [
        ("content-encoding", "gzip"),
        ("content-type", "multipart/byteranges; boundary=abc"),
    ] {
        let server = MockServer::start();
        let log = server.mock(|when, then| {
            when.method(GET)
                .path(format!("{STEP}/log"))
                .header("range", "bytes=1-3");
            then.status(206)
                .header("content-range", "bytes 1-3/9")
                .header(name, value)
                .body("abc");
        });
        let output = run(&server, &[TARGET, &["--range", "1-3"]].concat());
        assert_write_error(&output, "text", 206);
        log.assert();
    }
}

// The storage receives the range but no credentials.
fn anonymous(req: &HttpMockRequest) -> bool {
    !req.headers.iter().flatten().any(|(name, value)| {
        ["authorization", "cookie", "referer"].contains(&name.to_ascii_lowercase().as_str())
            || value.contains("token-123")
    })
}

#[test]
fn archived_logs_are_read_from_external_storage_without_credentials() {
    let server = MockServer::start();
    let storage = MockServer::start();
    let api = server.mock(|when, then| {
        when.method(GET)
            .path(format!("{STEP}/log"))
            .header("authorization", "Bearer token-123");
        then.status(307)
            .header("location", storage.url("/log?signature=private-marker"));
    });
    let log = b"\xff build\r\n";
    let whole = storage.mock(|when, then| {
        when.method(GET)
            .path("/log")
            .query_param("signature", "private-marker")
            .matches(without_range_header)
            .matches(anonymous);
        then.body(log);
    });
    let part = storage.mock(|when, then| {
        when.method(GET)
            .path("/log")
            .query_param("signature", "private-marker")
            .header("range", "bytes=2-6")
            .header("accept-encoding", "identity")
            .matches(anonymous);
        then.status(206)
            .header("content-range", "bytes 2-6/9")
            .body("build");
    });
    let output = run(&server, TARGET);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, log);
    let output = run(&server, &[TARGET, &["--output=json"]].concat());
    assert!(output.status.success(), "{output:?}");
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["log"], "\u{fffd} build\r\n");
    let output = run(&server, &[TARGET, &["--range", "2-6"]].concat());
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"build");
    api.assert_hits(3);
    whole.assert_hits(2);
    part.assert();
}

#[test]
fn storage_failures_and_further_redirects_hide_the_signed_url() {
    for status in [307, 403, 404, 416, 500] {
        let server = MockServer::start();
        let storage = MockServer::start();
        let back = server.mock(|when, then| {
            when.path("/2.0/user");
            then.body("unrestricted log");
        });
        server.mock(|when, then| {
            when.method(GET).path(format!("{STEP}/log"));
            then.status(307)
                .header("location", storage.url("/log?signature=private-marker"));
        });
        let log = storage.mock(|when, then| {
            when.method(GET).path("/log");
            then.status(status)
                .header("content-type", "text/plain")
                .header("location", server.url("/2.0/user"))
                .body("private detail");
        });
        for options in [&[][..], &["--range", "0-3"]] {
            let output = run(&server, &[TARGET, options].concat());
            assert_write_error(&output, "text", status);
            let message = String::from_utf8(output.stderr).unwrap();
            assert!(message.contains("log storage"), "{message}");
            for hidden in ["private", "token-123", "127.0.0.1", "localhost"] {
                assert!(!message.contains(hidden), "{message}");
            }
        }
        log.assert_hits(2);
        back.assert_hits(0);
    }
}

#[test]
fn an_unreachable_storage_hides_the_signed_url() {
    let server = MockServer::start();
    // The listener is dropped at once, so nothing accepts a connection on its port.
    let closed = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    server.mock(|when, then| {
        when.method(GET).path(format!("{STEP}/log"));
        then.status(307).header(
            "location",
            format!("http://{closed}/log?signature=private-marker"),
        );
    });
    let output = run(&server, TARGET);
    assert_write_error(&output, "text", 0);
    let message = String::from_utf8(output.stderr).unwrap();
    assert!(message.contains("log storage"), "{message}");
    assert!(!message.contains("private-marker"), "{message}");
    assert!(!message.contains("127.0.0.1"), "{message}");
}

#[test]
fn rejects_a_truncated_whole_log_without_printing_it() {
    use std::io::{BufRead, BufReader, Write};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let temp = tempdir().unwrap();
    let config = temp.path().join("config.json");
    write_config(
        &config,
        &format!("http://{}/2.0", listener.local_addr().unwrap()),
    );
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut lines = BufReader::new(&socket).lines();
        assert!(lines.any(|line| line.unwrap().is_empty()));
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\npartial log")
            .unwrap();
    });
    let output = bb_command()
        .args(["-R", "acme/widgets", "pipeline", "log"])
        .args(TARGET)
        .env("BB_CONFIG_PATH", config)
        .output()
        .unwrap();
    server.join().unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("could not read pipeline log"));
}

#[test]
fn rejects_log_redirects_with_embedded_credentials_or_an_unsupported_scheme() {
    for location in [
        "http://user:private-marker@{storage}/log",
        "ftp://{storage}/private-marker",
    ] {
        let server = MockServer::start();
        let storage = MockServer::start();
        let any = storage.mock(|_, then| {
            then.status(200);
        });
        let location = location.replace("{storage}", &storage.address().to_string());
        server.mock(|when, then| {
            when.method(GET).path(format!("{STEP}/log"));
            then.status(307).header("location", location);
        });
        let output = run(&server, TARGET);
        assert_write_error(&output, "text", 307);
        let message = String::from_utf8(output.stderr).unwrap();
        assert!(!message.contains("private-marker"), "{message}");
        any.assert_hits(0);
    }
}

#[test]
fn whole_logs_require_http_200() {
    for status in [202, 204, 206] {
        let server = MockServer::start();
        let log = server.mock(|when, then| {
            when.method(GET).path(format!("{STEP}/log"));
            then.status(status).body("partial");
        });
        let output = run(&server, TARGET);
        assert_write_error(&output, "text", status);
        log.assert();
    }
}

#[test]
fn rejects_invalid_ranges_and_log_identifiers_before_resolving_builds() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    for (flag, values) in [
        (
            "--range",
            &[
                "",
                "0",
                "-",
                "-0",
                "3-1",
                "1-2,4-5",
                "1--2",
                " 1-2",
                "0-+3",
                "1-2\r\nX: y",
                "18446744073709551616-",
            ][..],
        ),
        (
            "--log-uuid",
            &[
                "", "{}", "{broken", "%7Bbad", "a/b", r"..\x", "x%2Fy", "a?b",
            ],
        ),
    ] {
        for value in values {
            let output = run(
                &server,
                &["17", "--step", "step-2", flag, value, "--output=json"],
            );
            assert_eq!(output.status.code(), Some(1), "{flag} {value}: {output:?}");
            let json: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(json["error"]["code"], "invalid_input");
            assert!(json["error"]["message"].as_str().unwrap().contains(flag));
        }
    }
    let duplicate = run(
        &server,
        &["17", "--step", "step-2", "--range", "0-2", "--range", "3-5"],
    );
    assert_eq!(duplicate.status.code(), Some(2));
    any.assert_hits(0);
}

#[test]
fn help_skill_and_shells_expose_log_selectors() {
    let text = |args: &[&str]| {
        let output = bb_command().args(args).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    for page in [text(&["pipeline", "log", "--help"]), text(&["skill"])] {
        for flag in ["--log-uuid", "--range", "--step", "--build", "--uuid"] {
            assert!(page.contains(flag), "missing {flag}");
        }
    }
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let script = text(&["completion", shell]);
        assert!(
            script
                .lines()
                .any(|line| line.contains("log-uuid") && line.contains("range")),
            "{shell}"
        );
    }
}
