use super::*;

#[test]
fn altssh_infers_repository_from_url_and_scp_style_remotes() {
    for origin in [
        "ssh://git@altssh.bitbucket.org:443/acme/widgets.git",
        "git@altssh.bitbucket.org:acme/widgets.git",
    ] {
        let server = MockServer::start();
        let prs = server.mock(|when, then| {
            when.method(GET)
                .path("/2.0/repositories/acme/widgets/pullrequests");
            then.json_body(json!({"values":[]}));
        });
        let output = run_with_origin(&server, origin, &["pr", "list"]);
        assert!(output.status.success(), "{origin}: {output:?}");
        prs.assert();
    }
}

#[test]
fn altssh_infers_workspace_for_repo_list() {
    let server = MockServer::start();
    let repos = server.mock(|when, then| {
        when.method(GET).path("/2.0/repositories/acme");
        then.json_body(json!({"values":[]}));
    });
    let output = run_with_origin(
        &server,
        "ssh://git@altssh.bitbucket.org:443/acme/widgets.git",
        &["repo", "list"],
    );
    assert!(output.status.success(), "{output:?}");
    repos.assert();
}

#[test]
fn altssh_rejects_https_and_lookalike_hosts_before_any_request() {
    let server = MockServer::start();
    let any = server.mock(|_, then| {
        then.status(500);
    });
    for origin in [
        "https://altssh.bitbucket.org/acme/widgets.git",
        "git@altssh.bitbucket.org.example.com:acme/widgets.git",
    ] {
        let output = run_with_origin(&server, origin, &["pr", "list"]);
        assert_eq!(output.status.code(), Some(1), "{origin}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("--workspace is required"),
            "{origin}: {output:?}"
        );
    }
    any.assert_hits(0);
}

#[test]
fn keeps_a_git_suffix_that_belongs_to_the_repository_name() {
    let server = MockServer::start();
    let prs = server.mock(|when, then| {
        when.method(GET)
            .path("/2.0/repositories/acme/app.git/pullrequests");
        then.json_body(json!({"values":[]}));
    });
    let output = run_with_origin(
        &server,
        "git@bitbucket.org:acme/app.git.git",
        &["pr", "list"],
    );
    assert!(output.status.success(), "{output:?}");
    prs.assert();
}
