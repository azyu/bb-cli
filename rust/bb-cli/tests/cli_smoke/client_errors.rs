use super::*;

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
