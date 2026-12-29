use super::*;

const SOURCE: &str = "repositories/acme/widgets/src";
const DOWNLOADS: &str = "repositories/acme/widgets/downloads";
const NO_COMMIT: &str =
    "Bitbucket accepted the upload but reported no commit. Check the branch history.\n";
const BINARY: &[u8] = b"\x00\xff\x80\r\nfile\x00\n";

fn has_exact_parts(request: &HttpMockRequest, parts: &[(&str, &[u8])]) -> bool {
    // An extra text field named "files" can delete a path in a source commit.
    let header = b"\r\nContent-Disposition:";
    let body = request.body.as_deref().unwrap_or_default();
    body.windows(header.len())
        .filter(|line| *line == header)
        .count()
        == parts.len()
        && parts
            .iter()
            .all(|(name, data)| has_form_part(request, name, data))
}

#[test]
fn source_commit_uses_literal_paths_and_separate_text_metadata() {
    let server = MockServer::start();
    let create = server.mock(|when, then| {
        when.method(POST)
            .path(format!("/2.0/{SOURCE}"))
            .header("authorization", "Bearer token-123")
            .matches(|req| {
                query_is(req, &[])
                    && has_exact_parts(
                        req,
                        &[
                            (r#"name="/dir/x"; filename="local.bin""#, BINARY),
                            (r#"name="message"; filename="note.txt""#, b"note"),
                            (r#"name="branch""#, b"feature/docs"),
                            (r#"name="message""#, b"  Update \"x\"\n\nMore.\n"),
                        ],
                    )
            });
        then.status(201)
            .header("content-type", "application/json")
            .header("location", "/created");
    });
    let extra = server.mock(|_, then| {
        then.status(500);
    });
    let temp = tempdir().unwrap();
    let local = temp.path().join("local.bin");
    let note = temp.path().join("note.txt");
    fs::write(&local, BINARY).unwrap();
    fs::write(&note, "note").unwrap();
    let output = run_api(
        &server,
        &[
            "--method",
            "post",
            SOURCE,
            "--file",
            &format!("/dir/x={}", local.display()),
            "--branch",
            "feature/docs",
            "--file",
            &format!("message={}", note.display()),
            "--message",
            "  Update \"x\"\n\nMore.\n",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty());
    assert_eq!(String::from_utf8_lossy(&output.stderr), NO_COMMIT);
    create.assert();
    extra.assert_hits(0);
}

#[test]
fn downloads_repeats_files_with_local_basenames_in_one_request() {
    let server = MockServer::start();
    let upload = server.mock(|when, then| {
        when.method(POST)
            .path(format!("/2.0/{DOWNLOADS}"))
            .header("authorization", "Bearer token-123")
            .matches(|req| {
                query_is(req, &[])
                    && has_exact_parts(
                        req,
                        &[
                            (r#"name="files"; filename="release 1.zip""#, BINARY),
                            (r#"name="files"; filename="empty.txt""#, b""),
                        ],
                    )
            });
        then.status(201);
    });
    let temp = tempdir().unwrap();
    let zip = temp.path().join("release 1.zip");
    let empty = temp.path().join("empty.txt");
    fs::write(&zip, BINARY).unwrap();
    fs::write(&empty, "").unwrap();
    let output = run_api(
        &server,
        &[
            &format!("/{DOWNLOADS}"),
            "--method",
            "POST",
            "--file",
            zip.to_str().unwrap(),
            "--file",
            empty.to_str().unwrap(),
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty() && output.stderr.is_empty());
    upload.assert();
}

#[test]
fn upload_keeps_api_query_and_response_handling_for_same_origin_urls() {
    let temp = tempdir().unwrap();
    let file = temp.path().join("data=v1");
    fs::write(&file, BINARY).unwrap();
    for (mime, body, expected) in [
        (
            "application/x+json",
            &b"{\"id\":1}"[..],
            &b"{\n  \"id\": 1\n}\n"[..],
        ),
        ("application/octet-stream", BINARY, BINARY),
    ] {
        let server = MockServer::start();
        let upload = server.mock(|when, then| {
            when.method(POST)
                .path(format!("/2.0/{SOURCE}"))
                .matches(|req| {
                    query_is(req, &[("fields", "id")])
                        && has_exact_parts(
                            req,
                            &[(r#"name="a b/100%"; filename="data=v1""#, BINARY)],
                        )
                });
            then.status(201).header("content-type", mime).body(body);
        });
        let output = run_api(
            &server,
            &[
                &server.url(format!("/2.0/{SOURCE}")),
                "--method",
                "POST",
                "--file",
                &format!("a b/100%={}", file.display()),
                "--fields",
                "id",
            ],
        );
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, expected);
        assert_eq!(String::from_utf8_lossy(&output.stderr), NO_COMMIT);
        upload.assert();
    }
}

fn assert_invalid(server: &MockServer, args: &[&str]) {
    let output = run_api(server, args);
    assert_eq!(output.status.code(), Some(1), "{args:?} {output:?}");
    assert!(output.stderr.is_empty(), "{args:?} {output:?}");
    let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(body["error"]["code"], "invalid_input", "{args:?} {body}");
}

#[test]
fn upload_rejects_invalid_inputs_and_preflights_every_file_before_http() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let temp = tempdir().unwrap();
    let valid = temp.path().join("data");
    fs::write(&valid, BINARY).unwrap();
    let valid = valid.to_str().unwrap();
    let missing = temp.path().join("missing");
    let source = format!("/dir/x={valid}");
    let other = format!("/dir/y={}", missing.display());
    let duplicate = format!("dir/x={valid}");
    for args in [
        &[DOWNLOADS, "--file", valid, "--input", "-"][..],
        &[DOWNLOADS, "--file", valid, "--input", ""],
        &[DOWNLOADS, "--file", valid, "--paginate"],
        &[DOWNLOADS, "--file", valid, "--branch", "main"],
        &[DOWNLOADS, "--file", valid, "--message", "text"],
        &[
            DOWNLOADS,
            "--file",
            valid,
            "--file",
            missing.to_str().unwrap(),
        ],
        &[DOWNLOADS, "--file", valid, "--file", valid],
        &[DOWNLOADS, "--file", temp.path().to_str().unwrap()],
        &[DOWNLOADS, "--file", "-"],
        &[SOURCE, "--file", &source, "--file", &other],
        &[SOURCE, "--file", &source, "--file", &duplicate],
        &[SOURCE, "--file", &source, "--branch", "../main"],
        &[SOURCE, "--file", &source, "--message", "  "],
        &[SOURCE, "--branch", "main"],
        &[SOURCE, "--message", "text"],
        &[SOURCE, "--file", valid],
        &[SOURCE, "--file", "/dir/x="],
        &["repositories/acme/widgets/pullrequests", "--file", valid],
        &["repositories/../widgets/downloads", "--file", valid],
        &["repositories/bad.id/widgets/downloads", "--file", valid],
        &["repositories/acme/bad~slug/downloads", "--file", valid],
        &[
            "repositories/acme/widgets/src?files=/remove",
            "--file",
            &source,
        ],
    ] {
        assert_invalid(&server, &[&["--method", "POST"][..], args].concat());
    }
    for remote in [
        "", "/", "//x", "dir/../x", "a\\b", "a\"b", "a\rb", "a\nb", "a\tb", "a\u{7f}b",
    ] {
        assert_invalid(
            &server,
            &[
                SOURCE,
                "--method",
                "POST",
                "--file",
                &format!("{remote}={valid}"),
            ],
        );
    }
    assert_invalid(&server, &[DOWNLOADS, "--file", valid]);
    assert_invalid(&server, &[DOWNLOADS, "--method", "PUT", "--file", valid]);
    assert_invalid(&server, &[DOWNLOADS, "--paginate", "--file", valid]);
    any.assert_hits(0);
}

#[test]
fn source_upload_reports_only_a_commit_from_a_usable_location() {
    let temp = tempdir().unwrap();
    let file = temp.path().join("data");
    fs::write(&file, BINARY).unwrap();
    let hash = "0123456789abcdef0123456789abcdef01234567";
    let commit = format!("/2.0/repositories/acme/widgets/commit/{hash}");
    let created = format!("Bitbucket created commit {hash}.\n");
    for (location, expected) in [
        (format!("{{base}}{commit}"), created.as_str()),
        (commit.clone(), &created),
        (format!("https://other.invalid{commit}"), NO_COMMIT),
        (format!("{{base}}{commit}/statuses"), NO_COMMIT),
        (
            "{base}/2.0/repositories/acme/widgets/commit/token-123".into(),
            NO_COMMIT,
        ),
        (
            format!("{{base}}/2.0/repositories/acme/widgets/src/{hash}"),
            NO_COMMIT,
        ),
        (String::new(), NO_COMMIT),
    ] {
        let server = MockServer::start();
        let location = location.replace("{base}", &server.base_url());
        server.mock(|when, then| {
            when.method(POST).path(format!("/2.0/{SOURCE}"));
            then.status(201).header("location", &location);
        });
        let pair = format!("a.md={}", file.display());
        let output = run_api(&server, &["--method", "POST", SOURCE, "--file", &pair]);
        assert!(output.status.success(), "{location} {output:?}");
        assert!(output.stdout.is_empty(), "{location}");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            expected,
            "{location}"
        );
    }
}

#[test]
fn source_upload_reports_the_commit_when_the_reply_body_is_unusable() {
    let temp = tempdir().unwrap();
    let file = temp.path().join("data");
    fs::write(&file, BINARY).unwrap();
    let hash = "0123456789abcdef0123456789abcdef01234567";
    for body in [
        "Content-Type: application/json\r\nContent-Length: 1\r\n\r\n{",
        "Content-Type: text/plain\r\nContent-Length: 100\r\n\r\npart",
    ] {
        let url = client_errors::answer_once(
            format!(
                "HTTP/1.1 201 Created\r\nLocation: /2.0/repositories/acme/widgets/commit/{hash}\r\nConnection: close\r\n{body}"
            )
            .leak()
            .as_bytes(),
        );
        let pair = format!("a.md={}", file.display());
        let output =
            client_errors::run_at(&url, &["api", "--method", "POST", SOURCE, "--file", &pair]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(&format!("Bitbucket created commit {hash}.\n")),
            "{output:?}"
        );
        assert!(!String::from_utf8_lossy(&output.stdout).contains("part"));
    }
}

#[test]
fn source_upload_rejects_paths_that_start_with_a_drive_letter() {
    let server = MockServer::start();
    let upload = server.mock(|when, then| {
        when.method(POST).path(format!("/2.0/{SOURCE}"));
        then.status(201);
    });
    let temp = tempdir().unwrap();
    let file = temp.path().join("data");
    fs::write(&file, BINARY).unwrap();
    let run = |remote: &str| {
        let pair = format!("{remote}={}", file.display());
        run_api(&server, &["--method", "POST", SOURCE, "--file", &pair])
    };
    for remote in ["C:/Program Files/Git/docs/a.md", "d:/a.md", "/C:/a.md"] {
        let output = run(remote);
        assert_eq!(output.status.code(), Some(1), "{remote} {output:?}");
        let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(body["error"]["code"], "invalid_input");
        let message = body["error"]["message"].as_str().unwrap();
        assert!(message.contains("without a leading slash"), "{message}");
    }
    upload.assert_hits(0);
    for remote in ["a:b", "docs/C:/a.md", "ab:/a.md"] {
        let output = run(remote);
        assert!(output.status.success(), "{remote} {output:?}");
    }
    upload.assert_hits(3);
}

#[cfg(unix)]
#[test]
fn upload_rejects_unsafe_filename_parameters_even_for_readable_files() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let temp = tempdir().unwrap();
    for name in ["a\"b", "a\\b", "a\r\nb", "a\tb"] {
        let file = temp.path().join(name);
        fs::write(&file, BINARY).unwrap();
        assert_invalid(
            &server,
            &[
                DOWNLOADS,
                "--method",
                "POST",
                "--file",
                file.to_str().unwrap(),
            ],
        );
        assert_invalid(
            &server,
            &[
                SOURCE,
                "--method",
                "POST",
                "--file",
                &format!("/x={}", file.display()),
            ],
        );
    }
    any.assert_hits(0);
}

#[test]
fn upload_rejects_embedded_credentials_and_query_values_without_echoing_them() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    let temp = tempdir().unwrap();
    let file = temp.path().join("data");
    fs::write(&file, BINARY).unwrap();
    let url = server.url(format!("/2.0/{DOWNLOADS}"));
    for endpoint in [
        url.replace("://", "://user:private-marker@"),
        format!("{url}?token=private-marker"),
        "repositories/acme/widgets?token=private-marker/downloads".into(),
    ] {
        let output = run_api(
            &server,
            &[
                &endpoint,
                "--method",
                "POST",
                "--file",
                file.to_str().unwrap(),
            ],
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stderr.is_empty());
        assert!(!String::from_utf8_lossy(&output.stdout).contains("private-marker"));
    }
    any.assert_hits(0);
}

#[test]
fn upload_requires_direct_201_without_replaying_or_sending_credentials_elsewhere() {
    let temp = tempdir().unwrap();
    let file = temp.path().join("data");
    fs::write(&file, BINARY).unwrap();
    let args = ["--method", "POST", "--file", file.to_str().unwrap()];
    let other = MockServer::start();
    let foreign = other.mock(|_, then| {
        then.status(201);
    });
    let url = other.url(format!("/2.0/{DOWNLOADS}"));
    let server = MockServer::start();
    assert_invalid(&server, &[&[url.as_str()][..], &args].concat());
    for status in [200, 202, 301, 302, 303, 307, 308, 403, 429] {
        let server = MockServer::start();
        let upload = server.mock(|when, then| {
            when.method(POST).path(format!("/2.0/{DOWNLOADS}"));
            then.status(status)
                .header("location", if status == 302 { &url } else { "/retry" })
                .body("token-123");
        });
        let extra = server.mock(|_, then| {
            then.status(201);
        });
        let output = run_api(&server, &[&[DOWNLOADS][..], &args].concat());
        assert_write_error(&output, "json", status);
        assert!(!String::from_utf8_lossy(&output.stdout).contains("token-123"));
        upload.assert();
        extra.assert_hits(0);
    }
    foreign.assert_hits(0);
}

#[test]
fn help_skill_and_shells_cover_api_uploads() {
    for args in [
        &["api", "--help"][..],
        &["skill"],
        &["completion", "bash"],
        &["completion", "zsh"],
        &["completion", "fish"],
        &["completion", "powershell"],
    ] {
        let output = bb_command().args(args).output().unwrap();
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout)
            .unwrap()
            .replace("-l ", "--");
        let flags = match args {
            ["completion", "fish"] => text
                .lines()
                .filter(|line| line.contains("__bb_repo_at api"))
                .collect::<Vec<_>>()
                .join(" "),
            ["completion", _] => text
                .lines()
                .find(|line| line.contains("--paginate") && line.contains("--method"))
                .expect("API options")
                .to_owned(),
            _ => text.clone(),
        };
        for flag in ["--file", "--branch", "--message", "--method"] {
            assert!(flags.contains(flag), "{args:?} missing {flag}");
        }
        if args[0] != "completion" {
            for example in [SOURCE, DOWNLOADS] {
                assert!(text.contains(example), "{args:?} missing {example}");
            }
        }
    }
}
