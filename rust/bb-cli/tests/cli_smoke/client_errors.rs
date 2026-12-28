use super::*;

use std::process::Output;

fn text(output: &Output) -> String {
    String::from_utf8([output.stdout.as_slice(), &output.stderr].concat()).unwrap()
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
