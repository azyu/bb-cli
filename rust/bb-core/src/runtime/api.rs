use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use reqwest::blocking::multipart::Form;
use reqwest::{Method, Url};
use serde_json::Value;

use crate::ApiRequest;
use crate::client::ApiResponse;
use crate::error::CliError;
use crate::render;

use super::refs::valid_ref_name;
use super::support::{
    client_from_profile, collect_query, is_relative_file_path, optional_trimmed, upload_name,
    upload_part,
};

pub(super) fn handle_api<R: Read, O: Write>(
    request: &ApiRequest,
    stdin: &mut R,
    stdout: &mut O,
    stderr: &mut impl Write,
) -> Result<(), CliError> {
    validate_api_request_options(request)?;
    let endpoint = request
        .endpoint
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| CliError::InvalidInput("usage: bb api [flags] <endpoint>".to_string()))?;
    let client = client_from_profile(request.profile.as_deref())?;
    let query = collect_query([
        ("q", request.q.as_deref()),
        ("sort", request.sort.as_deref()),
        ("fields", request.fields.as_deref()),
    ]);

    if request.paginate {
        let values = client.get_all_values(endpoint, &query)?;
        return render::print_json(stdout, &values);
    }

    let mut notice = None;
    let response = if request.files.is_empty() {
        let method = request.method.trim().to_uppercase();
        let body = read_api_input_body_from(request.input.as_deref(), stdin)?;
        client.request_api(
            Method::from_bytes(method.as_bytes())
                .map_err(|error| CliError::InvalidInput(format!("invalid HTTP method: {error}")))?,
            endpoint,
            &query,
            body,
            stdout,
        )?
    } else {
        let url = client.repository_upload_url(endpoint, &query)?;
        let source = url.path().ends_with("/src");
        let form = upload_form(request, source)?;
        let (response, location) = client.post_repository_upload(url.clone(), form, stdout)?;
        if source {
            notice = Some(match location.and_then(|value| commit_hash(&url, &value)) {
                Some(hash) => format!("Bitbucket created commit {hash}."),
                None => "Bitbucket accepted the upload but reported no commit. Check the branch history.".into(),
            });
        }
        response
    };
    if let ApiResponse::Json(value) = response {
        render::print_json(stdout, &value)?;
    }
    if let Some(notice) = notice {
        // The commit exists. A closed stderr must not turn the upload into a failure.
        let _ = writeln!(stderr, "{notice}");
    }
    Ok(())
}

fn commit_hash(upload: &Url, location: &str) -> Option<String> {
    let url = upload.join(location).ok()?;
    let segments: Vec<_> = url.path_segments()?.collect();
    match segments.as_slice() {
        [.., "repositories", _, _, "commit", hash]
            if url.origin() == upload.origin()
                && hash.len() == 40
                && hash.bytes().all(|byte| byte.is_ascii_hexdigit()) =>
        {
            Some((*hash).to_owned())
        }
        _ => None,
    }
}

fn upload_form(request: &ApiRequest, source: bool) -> Result<Form, CliError> {
    if !source && (request.branch.is_some() || request.message.is_some()) {
        return Err(CliError::InvalidInput(
            "--branch and --message are only valid for /src uploads".into(),
        ));
    }
    // Bitbucket needs a literal name="/dir/file". reqwest otherwise sends name* for slashes.
    let mut form = Form::new().percent_encode_noop();
    if let Some(branch) = &request.branch {
        if !valid_ref_name(branch) || branch.starts_with('-') || branch == "HEAD" {
            return Err(CliError::InvalidInput(
                "--branch requires a short Git branch name".into(),
            ));
        }
        form = form.text("branch", branch.clone());
    }
    if let Some(message) = &request.message {
        if message.trim().is_empty() {
            return Err(CliError::InvalidInput("--message must not be blank".into()));
        }
        form = form.text("message", message.clone());
    }

    let mut destinations = HashSet::new();
    for file in &request.files {
        let (field, local) = if source {
            file.split_once('=')
                .ok_or_else(|| CliError::InvalidInput("/src requires --file REMOTE=LOCAL".into()))?
        } else {
            ("files", file.as_str())
        };
        if local.is_empty() || local == "-" {
            return Err(CliError::InvalidInput(
                "--file requires a local file path".into(),
            ));
        }
        let path = Path::new(local);
        let name = upload_name(path)?;
        let destination = if source {
            field.strip_prefix('/').unwrap_or(field)
        } else {
            name
        };
        if source
            && matches!(destination.as_bytes(), [drive, b':', b'/', ..] if drive.is_ascii_alphabetic())
        {
            return Err(CliError::InvalidInput(
                "the repository path starts with a Windows drive letter. Git Bash rewrites paths that start with '/'. Use a path without a leading slash".into(),
            ));
        }
        if [name, destination]
            .iter()
            .any(|part| !is_relative_file_path(part) || part.contains('"'))
        {
            return Err(CliError::InvalidInput(
                "invalid upload path or file name. Avoid empty, '.' or '..' segments, double quotes, backslashes and control characters".into(),
            ));
        }
        if !destinations.insert(destination) {
            return Err(CliError::InvalidInput(format!(
                "duplicate upload destination: {destination}"
            )));
        }
        form = form.part(field.to_owned(), upload_part(path)?);
    }
    Ok(form)
}

pub(super) fn read_api_input_body_from<R: Read>(
    input: Option<&str>,
    stdin: &mut R,
) -> Result<Option<Value>, CliError> {
    let Some(input) = optional_trimmed(input) else {
        return Ok(None);
    };

    let raw = if input == "-" {
        let mut raw = String::new();
        stdin.read_to_string(&mut raw)?;
        raw
    } else {
        fs::read_to_string(input).map_err(|error| CliError::Io(format!("read --input: {error}")))?
    };

    let body = serde_json::from_str(&raw)
        .map_err(|error| CliError::InvalidInput(format!("invalid JSON body: {error}")))?;
    Ok(Some(body))
}

fn validate_api_request_options(request: &ApiRequest) -> Result<(), CliError> {
    if request.files.is_empty() {
        if request.branch.is_some() || request.message.is_some() {
            return Err(CliError::InvalidInput(
                "--branch and --message require --file".into(),
            ));
        }
    } else {
        if request.input.is_some() || request.paginate {
            return Err(CliError::InvalidInput(
                "--file cannot be combined with --input or --paginate".into(),
            ));
        }
        if !request.method.trim().eq_ignore_ascii_case("POST") {
            return Err(CliError::InvalidInput(
                "--file requires --method POST".into(),
            ));
        }
    }
    if request.paginate && optional_trimmed(request.input.as_deref()).is_some() {
        return Err(CliError::InvalidInput(
            "--paginate cannot be combined with --input".to_string(),
        ));
    }
    if request.paginate && !request.method.trim().eq_ignore_ascii_case("GET") {
        return Err(CliError::InvalidInput(
            "--paginate requires GET; remove --paginate for other methods".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use serde_json::json;

    use super::*;

    #[test]
    fn read_api_input_body_from_stdin_parses_json() {
        let mut stdin = Cursor::new(b"{\"content\":{\"raw\":\"stdin body\"}}\n");

        let body =
            read_api_input_body_from(Some("-"), &mut stdin).expect("stdin body should parse");

        assert_eq!(
            body,
            Some(json!({
                "content": {
                    "raw": "stdin body"
                }
            }))
        );
    }

    #[test]
    fn validate_api_request_options_rejects_paginate_with_input() {
        let request = ApiRequest {
            method: "POST".to_string(),
            input: Some("body.json".to_string()),
            files: vec![],
            branch: None,
            message: None,
            paginate: true,
            profile: None,
            q: None,
            sort: None,
            fields: None,
            endpoint: Some("repositories/acme/widgets/pullrequests/42/comments".to_string()),
        };

        let error = validate_api_request_options(&request).expect_err("request should be rejected");

        assert_eq!(error.code(), "invalid_input");
        assert_eq!(
            error.message(),
            "--paginate cannot be combined with --input"
        );
    }

    #[test]
    fn a_file_that_changes_size_during_an_upload_never_damages_the_other_parts() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("app.log");
        let sums = dir.path().join("sums.txt");
        fs::write(&sums, "checksums").unwrap();
        let request = ApiRequest {
            method: "POST".into(),
            input: None,
            files: vec![log.display().to_string(), sums.display().to_string()],
            branch: None,
            message: None,
            paginate: false,
            profile: None,
            q: None,
            sort: None,
            fields: None,
            endpoint: None,
        };
        for (content, sent) in [("at open, then more", true), ("at", false)] {
            let server = httpmock::MockServer::start();
            let upload = server.mock(|when, then| {
                when.method(httpmock::Method::POST)
                    .body_contains("\r\n\r\nat open\r\n--")
                    .body_contains("filename=\"sums.txt\"")
                    .body_contains("\r\n\r\nchecksums\r\n--");
                then.status(201);
            });
            fs::write(&log, "at open").unwrap();
            let form = upload_form(&request, false).unwrap();
            fs::write(&log, content).unwrap();
            let client = crate::client::Client::from_profile(&crate::config::Profile {
                base_url: server.base_url(),
                token: "token".into(),
                keychain_id: None,
                username: String::new(),
            })
            .unwrap();
            let result = client.request_multipart(Method::POST, "/downloads", form);
            assert_eq!(upload.hits(), usize::from(sent));
            if !sent {
                let error = result.unwrap_err().to_string();
                assert!(error.contains("not confirmed"), "{error}");
            }
        }
    }
}
