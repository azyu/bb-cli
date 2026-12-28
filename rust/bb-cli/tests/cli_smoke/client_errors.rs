use super::*;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener};
use std::process::Output;

const UNCONFIRMED: &str = "The write may have completed";

fn text(output: &Output) -> String {
    String::from_utf8([output.stdout.as_slice(), &output.stderr].concat()).unwrap()
}

/// Answers one request with raw bytes after its headers, then closes the connection.
fn answer_once(answer: &'static [u8]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/2.0", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(&stream);
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap() > 2 {
            line.clear();
        }
        if !answer.is_empty() {
            (&stream).write_all(answer).unwrap();
            stream.shutdown(Shutdown::Write).unwrap();
            // Unread request bytes would reset the connection and discard the answer.
            let _ = std::io::copy(&mut reader.take(64 << 20), &mut std::io::sink());
        }
    });
    url
}

fn run_at(url: &str, args: &[&str]) -> Output {
    let temp = tempdir().unwrap();
    let config = temp.path().join("config.json");
    write_config(&config, url);
    bb_command()
        .args(args)
        .env("BB_CONFIG_PATH", config)
        .output()
        .unwrap()
}

#[test]
fn later_pages_keep_fields_when_the_next_link_omits_them() {
    type Matcher = fn(&HttpMockRequest) -> bool;
    const FIELDS: &str = "values.id,next";
    let cases: [(&str, &[&str], &str, Matcher, Matcher); 4] = [
        (
            "items",
            &["--fields", FIELDS],
            "",
            |r| {
                query_is(
                    r,
                    &[("q", "a+b"), ("page", "2"), ("fields", "values.id,next")],
                )
            },
            |r| query_is(r, &[("page", "3"), ("fields", "values.id,next")]),
        ),
        (
            "items/?fields=values.id,next",
            &[],
            "",
            |r| {
                query_is(
                    r,
                    &[("q", "a+b"), ("page", "2"), ("fields", "values.id,next")],
                )
            },
            |r| query_is(r, &[("page", "3"), ("fields", "values.id,next")]),
        ),
        (
            "items",
            &["--fields", FIELDS],
            "&fields=next,values.id",
            |r| {
                query_is(
                    r,
                    &[("q", "a+b"), ("page", "2"), ("fields", "next,values.id")],
                )
            },
            |r| query_is(r, &[("page", "3"), ("fields", "next,values.id")]),
        ),
        (
            "items",
            &[],
            "",
            |r| query_is(r, &[("q", "a+b"), ("page", "2")]),
            |r| query_is(r, &[("page", "3")]),
        ),
    ];
    for (endpoint, flags, link_fields, second_query, third_query) in cases {
        let server = MockServer::start();
        let third = server.mock(|when, then| {
            when.path("/2.0/items").matches(third_query);
            then.json_body(json!({"values":[3]}));
        });
        let second = server.mock(|when, then| {
            when.path("/2.0/items").matches(second_query);
            then.json_body(json!({"values":[2], "next":"?page=3"}));
        });
        let first = server.mock(|when, then| {
            when.query_param("pagelen", "100");
            then.json_body(json!({
                "values":[1],
                "next":server.url(format!("/2.0/items?q=a%2Bb&page=2{link_fields}"))
            }));
        });
        let output = run_api(&server, &[&[endpoint, "--paginate"][..], flags].concat());
        assert!(output.status.success(), "{endpoint} {flags:?}: {output:?}");
        assert_eq!(
            serde_json::from_slice::<Vec<u64>>(&output.stdout).unwrap(),
            [1, 2, 3]
        );
        first.assert();
        second.assert();
        third.assert();
    }
}

#[test]
fn only_writes_without_an_answer_say_that_they_may_have_completed() {
    const FORK: &[&str] = &["repo", "fork", "create", "-R", "acme/widgets"];
    const SEARCH: &[&str] = &["search", "code", "x", "--workspace", "acme"];
    let cases: [(&[&str], bool); 6] = [
        (&["api", "items", "--method", "POST"], true),
        (&["api", "items", "--method", "DELETE"], true),
        (&[FORK, &["--name", "copy"]].concat(), true),
        (&["api", "items"], false),
        (&["api", "items", "--paginate"], false),
        (SEARCH, false),
    ];
    for (args, write) in cases {
        for (status, answer) in [
            (0, &b""[..]),
            (
                504,
                b"HTTP/1.1 504 Gateway Timeout\r\nContent-Length: 0\r\n\r\n",
            ),
            (
                502,
                b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n",
            ),
        ] {
            let url = answer_once(answer);
            let output = run_at(&url, args);
            let message = text(&output);
            assert_eq!(output.status.code(), Some(1), "{args:?}: {message}");
            assert!(message.contains(&format!("status {status}")), "{message}");
            assert_eq!(
                message.contains(UNCONFIRMED),
                write && status != 502,
                "{args:?}: {message}"
            );
        }
    }
}

#[test]
fn a_write_that_never_connected_does_not_say_that_it_may_have_completed() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/2.0", listener.local_addr().unwrap());
    drop(listener);
    let temp = tempdir().unwrap();
    let file = temp.path().join("data");
    fs::write(&file, "data").unwrap();
    let downloads = "repositories/acme/widgets/downloads";
    for args in [
        &["api", "items", "--method", "POST"][..],
        &[
            "api",
            downloads,
            "--method",
            "POST",
            "--file",
            file.to_str().unwrap(),
        ],
    ] {
        let output = run_at(&url, args);
        assert_write_error(&output, "json", 0);
        let message = text(&output);
        assert!(!message.contains("completed"), "{message}");
    }
}

#[test]
fn an_upload_that_the_server_cuts_off_mentions_the_size() {
    let temp = tempdir().unwrap();
    let file = temp.path().join("large");
    fs::write(&file, vec![b'x'; 8 << 20]).unwrap();
    let output = run_at(
        &answer_once(b""),
        &[
            "api",
            "repositories/acme/widgets/downloads",
            "--method",
            "POST",
            "--file",
            file.to_str().unwrap(),
        ],
    );
    assert_write_error(&output, "json", 0);
    let message = text(&output);
    assert!(
        message.contains("not confirmed") && message.contains("because of its size"),
        "{message}"
    );
}

#[test]
fn truncated_comparison_downloads_leave_stdout_empty() {
    for command in ["diff", "patch"] {
        let url =
            answer_once(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\ndiff --git a/x b/x\n");
        let output = run_at(&url, &["commit", command, "abc1234", "-R", "acme/widgets"]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        assert!(!output.stderr.is_empty());
    }
}

#[test]
fn accepted_writes_omit_an_unsafe_location() {
    let step = "/2.0/repositories/acme/widgets/pipelines/%7Bpipe-1%7D/steps/%7Bstep-2%7D/start";
    let unsafe_url = "https://example.invalid/tasks/1".replace("://", "://user:marker@");
    for location in [
        unsafe_url.as_str(),
        "/tasks/1?access=token-123",
        "file:///marker",
    ] {
        let server = MockServer::start();
        for path in [MERGE_PATH, step] {
            server.mock(|when, then| {
                when.method(POST).path(path);
                then.status(202).header("location", location);
            });
        }
        for (args, field) in [
            (&["pr", "merge", "42"][..], "status_url"),
            (
                &[
                    "pipeline", "step", "start", "--uuid", "{pipe-1}", "--step", "{step-2}",
                ],
                "location",
            ),
        ] {
            let output = run_write(&server, args, "json");
            assert!(output.status.success(), "{output:?}");
            let body: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(body.get(field), Some(&json!(null)), "{body}");
            let output = run_write(&server, args, "text");
            assert!(output.status.success());
            let message = text(&output);
            assert!(!message.contains("marker") && !message.contains("token-123"));
            assert!(!message.contains("tasks/1"), "{message}");
        }
    }
}

#[test]
fn snippet_delete_rejects_redirects() {
    let server = MockServer::start();
    let delete = server.mock(|when, then| {
        when.method(DELETE).path("/2.0/snippets/acme/B4");
        then.status(303).header("location", "/done");
    });
    let done = server.mock(|when, then| {
        when.path("/done");
        then.status(204);
    });
    let output = run_at(
        &server.url("/2.0"),
        &["snippet", "delete", "B4", "--workspace", "acme"],
    );
    assert_write_error(&output, "text", 303);
    delete.assert();
    done.assert_hits(0);
}
