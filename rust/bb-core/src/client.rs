use std::io::{Read, Seek, SeekFrom, Write};
use std::time::Duration;

use reqwest::blocking::{Client as HttpClient, RequestBuilder, Response, multipart::Form};
use reqwest::{Method, StatusCode, Url, header};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::config::Profile;
use crate::error::CliError;

mod log_range;
pub(crate) use log_range::LogRange;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(60 * 60);
const HIDDEN_MESSAGE: &str =
    ". The CLI hid the server message because it can contain sensitive data";
const UNCONFIRMED_WRITE: &str = ". The write may have completed. Check the result before retrying";

#[derive(Debug, Deserialize)]
struct ListPage {
    values: Vec<Value>,
    #[serde(default)]
    next: Option<String>,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ApiResponse {
    Json(Value),
    Raw,
}

pub(crate) enum MergeResponse {
    Completed(Value),
    Pending(Option<String>),
}

enum RequestBody {
    Json(Value),
    UpdateIfExists(Value),
    SensitiveJson(Value),
    EnvironmentChange(Value),
    Yaml(Vec<u8>),
    Multipart(Form),
}

/// The parts of a server error that a message can include.
#[derive(Clone, Copy, PartialEq)]
enum ErrorDetails {
    Show,
    CodeOnly,
    Hide,
}

pub struct Client {
    base_url: Url,
    token: String,
    username: String,
    http: HttpClient,
    sensitive: bool,
}

pub(crate) fn parse_base_url(value: &str) -> Result<Url, CliError> {
    Url::parse(value)
        .ok()
        .filter(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.username().is_empty()
                && url.password().is_none()
        })
        .ok_or_else(|| {
            CliError::Config("expected an HTTP(S) base URL without embedded credentials".into())
        })
}

impl Client {
    pub fn from_profile(profile: &Profile) -> Result<Self, CliError> {
        if profile.token.trim().is_empty() {
            return Err(CliError::Config(
                "profile has no token configured".to_string(),
            ));
        }

        let mut base_url = parse_base_url(&profile.base_url)?;
        if !base_url.path().ends_with('/') {
            base_url.set_path(&format!("{}/", base_url.path()));
        }
        Ok(Self {
            base_url,
            token: profile.token.clone(),
            username: profile.username.trim().to_string(),
            sensitive: false,
            http: HttpClient::builder()
                .user_agent("bb-cli/dev")
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .timeout(REQUEST_TIMEOUT)
                .build()
                .map_err(|error| CliError::Internal(error.to_string()))?,
        })
    }

    /// Apply the same restrictions to every page, including requests without a body.
    pub(crate) fn without_redirects_or_error_details(mut self) -> Self {
        self.sensitive = true;
        self
    }

    pub(crate) fn verify_user(&self) -> Result<(), CliError> {
        // Only the original /user response can confirm access. Never echo server details.
        let network_error = |error: reqwest::Error| {
            if error.is_builder() {
                return CliError::Config(
                    "the saved token contains characters that cannot be sent. Run bb auth login again."
                        .into(),
                );
            }
            CliError::Io(
                "GET /user failed: network error. Check the API URL and connection.".into(),
            )
        };
        let response = self
            .authenticated_request(Method::GET, self.request_url("/user", &[])?)?
            .header(header::ACCEPT, "application/json")
            .send()
            .map_err(network_error)?;
        let status = response.status();
        if status != StatusCode::OK {
            let mut error = response_error(response, &self.token, ErrorDetails::Hide);
            if let CliError::Api { body, .. } = &mut error {
                body.push_str(match status {
                    StatusCode::UNAUTHORIZED => ". GET /user: authentication rejected. Check the saved credentials. This endpoint does not accept repository, project or workspace access tokens, even if they work on their own resource.",
                    StatusCode::FORBIDDEN => ". GET /user: check the token type and scope (read:user:bitbucket for API tokens, account for OAuth). Resource tokens may lack access.",
                    _ => ". GET /user requires a direct 200 OK.",
                });
            }
            return Err(error);
        }
        let invalid = || CliError::Api {
            status: 200,
            body: "GET /user: expected a JSON account object".into(),
        };
        if let Some(mime) = response.headers().get(header::CONTENT_TYPE)
            && !mime.to_str().is_ok_and(is_json_content_type)
        {
            return Err(invalid());
        }
        let bytes = response.bytes().map_err(network_error)?;
        let user: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if !matches!(
            user["type"].as_str(),
            Some("user" | "account" | "app_user" | "team")
        ) || user.get("error").is_some()
        {
            return Err(invalid());
        }
        Ok(())
    }

    pub fn get_page(
        &self,
        path: &str,
        query: &[(String, String)],
    ) -> Result<(Vec<Value>, Option<u64>), CliError> {
        let (page, _) = self.request_page(self.request_url(path, query)?, None)?;
        Ok((page.values, page.size))
    }

    fn request_page(
        &self,
        url: Url,
        expected: Option<StatusCode>,
    ) -> Result<(ListPage, Url), CliError> {
        let response = self.send_url(Method::GET, url, None)?;
        let response = match expected {
            Some(status) => expect_status(response, status)?,
            None => response,
        };
        let page_url = response.url().clone();
        let bytes = response.bytes().map_err(|error| {
            body_timeout(&error, REQUEST_TIMEOUT)
                .unwrap_or_else(|| CliError::Internal("could not read page".to_string()))
        })?;
        let invalid_page =
            || CliError::Internal("expected a JSON object with a values array".to_string());
        // Serde also accepts positional arrays for structs.
        if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
            return Err(invalid_page());
        }
        let page = serde_json::from_slice(&bytes).map_err(|_| invalid_page())?;
        Ok((page, page_url))
    }

    pub(crate) fn list_values(
        &self,
        path: &str,
        query: &[(String, String)],
        all: bool,
        limit: Option<usize>,
    ) -> Result<Vec<Value>, CliError> {
        let expected = Some(StatusCode::OK);
        if all || limit.is_some() {
            self.get_values(path, query, limit, expected, |_| true, |_, _| Ok(()))
        } else {
            let (page, _) = self.request_page(self.request_url(path, query)?, expected)?;
            Ok(page.values)
        }
    }

    pub(crate) fn ref_url(&self, collection: &str, name: &str) -> Result<Url, CliError> {
        let mut url = self.request_url(collection, &[])?;
        // A slash in a ref name belongs to the name, even for a hierarchical branch.
        url.path_segments_mut().expect("HTTP(S) URL").push(name);
        Ok(url)
    }

    pub fn get_all_values(
        &self,
        path: &str,
        query: &[(String, String)],
    ) -> Result<Vec<Value>, CliError> {
        self.get_matching_values(path, query, None, |_| true)
    }

    pub fn get_all_values_with_progress<F>(
        &self,
        path: &str,
        query: &[(String, String)],
        progress: F,
    ) -> Result<Vec<Value>, CliError>
    where
        F: FnMut(usize, Option<u64>) -> Result<(), CliError>,
    {
        self.get_values(path, query, None, None, |_| true, progress)
    }

    pub(crate) fn get_matching_values(
        &self,
        path: &str,
        query: &[(String, String)],
        limit: Option<usize>,
        matches: impl Fn(&Value) -> bool,
    ) -> Result<Vec<Value>, CliError> {
        self.get_values(path, query, limit, None, matches, |_, _| Ok(()))
    }

    pub fn get_values_up_to(
        &self,
        path: &str,
        query: &[(String, String)],
        limit: usize,
    ) -> Result<Vec<Value>, CliError> {
        self.get_matching_values(path, query, Some(limit), |_| true)
    }

    fn is_pr_list_or_activity(&self, url: &Url) -> bool {
        let Some(path) = url.path().strip_prefix(self.base_url.path()) else {
            return false;
        };
        let segments: Vec<_> = path.split_terminator('/').collect();
        if segments.contains(&"") {
            return false;
        }
        match segments.as_slice() {
            ["repositories", _, _, "pullrequests"]
            | ["repositories", _, _, "pullrequests", "activity"]
            | ["workspaces", _, "pullrequests", _] => true,
            ["repositories", _, _, "pullrequests", id, "activity"] => id.parse::<u64>().is_ok(),
            _ => false,
        }
    }

    fn get_values<F>(
        &self,
        path: &str,
        query: &[(String, String)],
        limit: Option<usize>,
        expected: Option<StatusCode>,
        matches: impl Fn(&Value) -> bool,
        mut progress: F,
    ) -> Result<Vec<Value>, CliError>
    where
        F: FnMut(usize, Option<u64>) -> Result<(), CliError>,
    {
        let mut url = self.request_url(path, query)?;
        for (_, fields) in url.query_pairs().filter(|(key, _)| key == "fields") {
            let mut selectors = fields.split(',');
            if !selectors.clone().any(|s| s == "next")
                || selectors.any(|s| s.trim_start().starts_with('-'))
            {
                return Err(CliError::InvalidInput(
                    "pagination requires fields to include next without exclusions (e.g. --fields values.id,next). In an endpoint query, also remove spaces around selectors".to_string(),
                ));
            }
        }
        if !url.query_pairs().any(|(key, _)| key == "pagelen") {
            // Cloud rejects larger pages for PR lists and activity but accepts 100 for comments.
            let max = if self.is_pr_list_or_activity(&url) {
                50
            } else {
                100
            };
            let page_len = limit.unwrap_or(max).clamp(10, max);
            url.query_pairs_mut()
                .append_pair("pagelen", &page_len.to_string());
        }
        let mut values = Vec::with_capacity(limit.unwrap_or(100).min(100));

        while limit.is_none_or(|limit| values.len() < limit) {
            let (page, page_url) = self.request_page(url, expected)?;
            let remaining = limit
                .map(|limit| limit.saturating_sub(values.len()))
                .unwrap_or(usize::MAX);
            let total = page.size;
            values.extend(page.values.into_iter().filter(&matches).take(remaining));
            progress(values.len(), total)?;
            if limit == Some(values.len()) {
                break;
            }
            let Some(next) = page.next.filter(|next| !next.is_empty()) else {
                break;
            };
            url = page_url
                .join(&next)
                .map_err(|_| CliError::Internal("invalid pagination link".to_string()))?;
            repair_next_link(&mut url, &page_url);
        }

        Ok(values)
    }

    pub fn request_value(
        &self,
        method: Method,
        path: &str,
        query: &[(String, String)],
        body: Option<Value>,
    ) -> Result<Value, CliError> {
        self.request_json(method, path, query, body)
    }

    pub(crate) fn request_object(
        &self,
        method: Method,
        path: &str,
        query: &[(String, String)],
        body: Option<Value>,
        expected: StatusCode,
    ) -> Result<Value, CliError> {
        // A redirect target cannot confirm the outcome of a write.
        let follow_redirects = matches!(method, Method::GET | Method::HEAD);
        let response = self.send_url_with_redirects(
            method,
            self.request_url(path, query)?,
            body.map(RequestBody::Json),
            follow_redirects,
        )?;
        let value: Value = decode_json(expect_status(response, expected)?)?;
        if !value.is_object() {
            return Err(CliError::Internal("expected a JSON object".into()));
        }
        Ok(value)
    }

    pub fn request_api<W: Write>(
        &self,
        method: Method,
        path: &str,
        query: &[(String, String)],
        body: Option<Value>,
        raw_out: &mut W,
    ) -> Result<ApiResponse, CliError> {
        let response = self.send_request(method, path, query, body.map(RequestBody::Json))?;
        Self::api_response(response, raw_out, REQUEST_TIMEOUT)
    }

    pub(crate) fn repository_upload_url(
        &self,
        endpoint: &str,
        query: &[(String, String)],
    ) -> Result<Url, CliError> {
        // Validate the original path before URL parsing can resolve dot segments or backslashes.
        let path = endpoint
            .strip_prefix(self.base_url.as_str())
            .or_else(|| endpoint.strip_prefix('/'))
            .unwrap_or(endpoint);
        let segments: Vec<_> = path.split('/').collect();
        if !matches!(segments.as_slice(), ["repositories", workspace, repo, "src" | "downloads"]
            if crate::context::valid_workspace_id(workspace) && crate::context::valid_repo_slug(repo))
        {
            return Err(CliError::InvalidInput(
                "--file requires repositories/<workspace>/<repo>/src or /downloads under the configured API base URL. Omit queries and fragments".into(),
            ));
        }
        self.request_url(path, query)
    }

    /// Returns `Location` even if the body is unusable, because HTTP 201 confirms the upload.
    pub(crate) fn post_repository_upload(
        &self,
        url: Url,
        form: Form,
        raw_out: &mut impl Write,
    ) -> Result<(Result<ApiResponse, CliError>, Option<String>), CliError> {
        let response = self.send_url_with_redirects(
            Method::POST,
            url,
            Some(RequestBody::Multipart(form)),
            false,
        )?;
        let response = expect_status(response, StatusCode::CREATED)?;
        let location = self.safe_location(&response);
        Ok((
            Self::api_response(response, raw_out, UPLOAD_TIMEOUT),
            location,
        ))
    }

    fn api_response(
        response: Response,
        raw_out: &mut impl Write,
        limit: Duration,
    ) -> Result<ApiResponse, CliError> {
        let is_json = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(is_json_content_type);

        if !is_json {
            copy_raw(response, raw_out, limit)?;
            return Ok(ApiResponse::Raw);
        }

        let bytes = response.bytes().map_err(|error| {
            body_timeout(&error, limit)
                .unwrap_or_else(|| CliError::Internal(format!("decode response: {error}")))
        })?;
        if bytes.is_empty() {
            return Ok(ApiResponse::Raw);
        }
        let value = serde_json::from_slice(&bytes)
            .map_err(|error| CliError::Internal(format!("decode response: {error}")))?;
        Ok(ApiResponse::Json(value))
    }

    pub(crate) fn get_file<W: Write>(
        &self,
        directory: &str,
        path: &str,
        stdout: &mut W,
    ) -> Result<(), CliError> {
        let mut url = self.request_url(directory, &[])?;
        url.path_segments_mut()
            .expect("HTTP(S) URL")
            .extend(path.split('/'));
        copy_raw(
            self.send_url(Method::GET, url, None)?,
            stdout,
            REQUEST_TIMEOUT,
        )
    }

    pub(crate) fn get_raw(
        &self,
        path: &str,
        query: &[(String, String)],
        stdout: &mut impl Write,
    ) -> Result<(), CliError> {
        let response = self.send_request(Method::GET, path, query, None)?;
        copy_raw(
            expect_status(response, StatusCode::OK)?,
            stdout,
            REQUEST_TIMEOUT,
        )
    }

    pub fn request_text(
        &self,
        method: Method,
        path: &str,
        query: &[(String, String)],
    ) -> Result<String, CliError> {
        let response = self.send_request(method, path, query, None)?;
        response
            .text()
            .map_err(|error| CliError::Internal(format!("decode response: {error}")))
    }

    pub fn request_no_content(
        &self,
        method: Method,
        path: &str,
        query: &[(String, String)],
    ) -> Result<(), CliError> {
        let response =
            self.send_url_with_redirects(method, self.request_url(path, query)?, None, false)?;
        expect_status(response, StatusCode::NO_CONTENT)?;
        Ok(())
    }

    pub(crate) fn delete_without_redirects(
        &self,
        path: &str,
        expected: StatusCode,
    ) -> Result<(), CliError> {
        let response = self.send_url_with_redirects(
            Method::DELETE,
            self.request_url(path, &[])?,
            None,
            false,
        )?;
        expect_status(response, expected)?;
        Ok(())
    }

    pub(crate) fn submit_environment_change(
        &self,
        path: &str,
        body: Value,
    ) -> Result<(), CliError> {
        let response = self.send_url_with_redirects(
            Method::POST,
            self.request_url(path, &[])?,
            Some(RequestBody::EnvironmentChange(body)),
            false,
        )?;
        expect_status(response, StatusCode::ACCEPTED)?;
        Ok(())
    }

    pub(crate) fn post_annotations(&self, path: &str, body: Value) -> Result<Vec<Value>, CliError> {
        let response = self.send_url_with_redirects(
            Method::POST,
            self.request_url(path, &[])?,
            Some(RequestBody::Json(body)),
            false,
        )?;
        decode_json(expect_status(response, StatusCode::OK)?)
    }

    pub(crate) fn get_for_update(&self, path: &str) -> Result<Value, CliError> {
        // A redirected lookup cannot establish that the original PUT target still exists.
        let response =
            self.send_url_with_redirects(Method::GET, self.request_url(path, &[])?, None, false)?;
        decode_json(expect_status(response, StatusCode::OK)?)
    }

    pub(crate) fn write_resource(
        &self,
        resource: &str,
        method: Method,
        path: &str,
        body: Value,
        expected: StatusCode,
    ) -> Result<(Value, Option<String>), CliError> {
        let update = method == Method::PUT;
        let payload = if update {
            RequestBody::UpdateIfExists(body)
        } else {
            RequestBody::Json(body)
        };
        let response = self.send_url_with_redirects(
            method,
            self.request_url(path, &[])?,
            Some(payload),
            false,
        )?;
        let location = self
            .safe_location(&response)
            .filter(|url| !url.contains(['?', '#']));
        if update && response.status() == StatusCode::CREATED {
            let mut body = format!(
                "Bitbucket created a {resource} instead of updating it. Check the {resource} before retrying"
            );
            if let Some(location) = location {
                body.push_str(&format!(". Location: {location}"));
            }
            return Err(CliError::Api { status: 201, body });
        }
        let value = expect_status(response, expected)?
            .json()
            .map_err(|_| CliError::Api {
                status: expected.as_u16(),
                body: format!(
                    "could not read the {resource}. Check the {resource} before retrying"
                ),
            })?;
        Ok((value, location))
    }

    fn safe_location(&self, response: &Response) -> Option<String> {
        response_location(response).filter(|location| {
            !location.contains(&self.token)
                && response.url().join(location).is_ok_and(|url| {
                    matches!(url.scheme(), "http" | "https")
                        && url.username().is_empty()
                        && url.password().is_none()
                })
        })
    }

    pub(crate) fn write_commit_comment(
        &self,
        method: Method,
        path: &str,
        body: Value,
    ) -> Result<(StatusCode, Option<Value>, Option<String>), CliError> {
        let update = method == Method::PUT;
        let response = self.send_url_with_redirects(
            method,
            self.request_url(path, &[])?,
            Some(RequestBody::Json(body)),
            false,
        )?;
        // Cloud documents a 201 with Location and no response schema for both POST and PUT.
        // The live PUT returns 200 with the comment (checked 2026-12-27).
        let status = response.status();
        let response = if update && status == StatusCode::OK {
            response
        } else {
            expect_status(response, StatusCode::CREATED)?
        };
        let location = self.safe_location(&response);
        let invalid = || CliError::Api {
            status: status.as_u16(),
            body: "could not read the comment. Check the commit before retrying".into(),
        };
        let bytes = response.bytes().map_err(|_| invalid())?;
        let comment = if bytes.is_empty() && status == StatusCode::CREATED {
            None
        } else {
            Some(serde_json::from_slice(&bytes).map_err(|_| invalid())?)
        };
        Ok((status, comment, location))
    }

    pub(crate) fn run_pipeline(&self, path: &str, body: Value) -> Result<Value, CliError> {
        let variables = body.get("variables").is_some();
        let payload = if variables {
            RequestBody::SensitiveJson(body)
        } else {
            RequestBody::Json(body)
        };
        let response = self
            .send_request(Method::POST, path, &[], Some(payload))
            .map_err(|mut error| {
                if variables
                    && let CliError::Api {
                        status: 400 | 404,
                        body,
                    } = &mut error
                {
                    body.push_str(". Check the custom pipeline name, ref and commit");
                }
                error
            })?;
        Self::created_pipeline(response)
    }

    pub(crate) fn run_yaml_pipeline(
        &self,
        path: &str,
        query: &[(String, String)],
        yaml: Vec<u8>,
    ) -> Result<Value, CliError> {
        let response = self.send_url_with_redirects(
            Method::POST,
            self.request_url(path, query)?,
            Some(RequestBody::Yaml(yaml)),
            false,
        )?;
        Self::created_pipeline(response)
    }

    fn created_pipeline(response: Response) -> Result<Value, CliError> {
        let status = response.status();
        let unconfirmed = || CliError::Api {
            status: status.as_u16(),
            body: "expected 201 Created with a pipeline UUID. Check the run before retrying".into(),
        };
        if status != StatusCode::CREATED {
            return Err(unconfirmed());
        }
        let pipeline: Value = response.json().map_err(|_| unconfirmed())?;
        if pipeline["uuid"]
            .as_str()
            .is_none_or(|uuid| uuid.trim().is_empty())
        {
            return Err(unconfirmed());
        }
        Ok(pipeline)
    }

    pub(crate) fn start_pipeline_step(&self, path: &str) -> Result<Option<String>, CliError> {
        let response =
            self.send_url_with_redirects(Method::POST, self.request_url(path, &[])?, None, false)?;
        let response = expect_status(response, StatusCode::ACCEPTED)?;
        Ok(self.safe_location(&response))
    }

    pub(crate) fn merge_pull_request(
        &self,
        path: &str,
        body: Value,
    ) -> Result<MergeResponse, CliError> {
        let response = self.send_request(Method::POST, path, &[], Some(RequestBody::Json(body)))?;
        match response.status() {
            reqwest::StatusCode::OK => {
                response
                    .json()
                    .map(MergeResponse::Completed)
                    .map_err(|_| CliError::Api {
                        status: 200,
                        body: "expected a merged pull request".into(),
                    })
            }
            reqwest::StatusCode::ACCEPTED => {
                Ok(MergeResponse::Pending(self.safe_location(&response)))
            }
            status => Err(CliError::Api {
                status: status.as_u16(),
                body: "expected 200 OK or 202 Accepted".to_string(),
            }),
        }
    }

    pub(crate) fn merge_task_status(&self, path: &str) -> Result<Value, CliError> {
        let response =
            self.send_url_with_redirects(Method::GET, self.request_url(path, &[])?, None, false)?;
        let task: Value = expect_status(response, StatusCode::OK)?
            .json()
            .map_err(|_| CliError::Api {
                status: 200,
                body: "expected a merge task status".into(),
            })?;
        if task["type"] == "error" || task.get("error").is_some() {
            let details = error_details(&task, &self.token, ErrorDetails::Show);
            let body = format!("merge task failed{details}");
            return Err(CliError::Api { status: 200, body });
        }
        Ok(task)
    }

    pub fn request_json<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        query: &[(String, String)],
        body: Option<Value>,
    ) -> Result<T, CliError> {
        let response = self.send_request(method, path, query, body.map(RequestBody::Json))?;
        decode_json(response)
    }

    pub(crate) fn request_multipart(
        &self,
        method: Method,
        path: &str,
        form: Form,
    ) -> Result<Value, CliError> {
        let response = self.send_request(method, path, &[], Some(RequestBody::Multipart(form)))?;
        decode_json(response)
    }

    fn send_request(
        &self,
        method: Method,
        path: &str,
        query: &[(String, String)],
        body: Option<RequestBody>,
    ) -> Result<Response, CliError> {
        self.send_url(method, self.request_url(path, query)?, body)
    }

    fn request_url(&self, path: &str, query: &[(String, String)]) -> Result<Url, CliError> {
        // Wrapper paths start with "/" but remain relative to the API prefix.
        let path = path
            .strip_prefix('/')
            .filter(|p| !p.starts_with('/'))
            .unwrap_or(path);
        let mut url = self
            .base_url
            .join(path)
            .map_err(|error| CliError::InvalidInput(error.to_string()))?;
        if !query.is_empty() {
            let mut pairs = url.query_pairs_mut();
            for (key, value) in query {
                if key == "fields" {
                    // Cloud ignores a selector that has a space around it.
                    let selectors: Vec<_> = value.split(',').map(str::trim).collect();
                    pairs.append_pair(key, &selectors.join(","));
                } else {
                    pairs.append_pair(key, value);
                }
            }
        }
        Ok(url)
    }

    fn send_url(
        &self,
        method: Method,
        url: Url,
        body: Option<RequestBody>,
    ) -> Result<Response, CliError> {
        self.send_url_with_redirects(method, url, body, true)
    }

    fn authenticated_request(&self, method: Method, url: Url) -> Result<RequestBuilder, CliError> {
        if url.origin() != self.base_url.origin()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(CliError::InvalidInput(
                "API URL must use the configured origin without embedded credentials".to_string(),
            ));
        }
        let request = self.http.request(method, url);
        Ok(if self.username.is_empty() {
            request.bearer_auth(&self.token)
        } else {
            request.basic_auth(&self.username, Some(&self.token))
        })
    }

    fn send_url_with_redirects(
        &self,
        mut method: Method,
        mut url: Url,
        mut body: Option<RequestBody>,
        follow_redirects: bool,
    ) -> Result<Response, CliError> {
        let upload = matches!(body, Some(RequestBody::Multipart(_)));
        let write = is_write(&method, &url);
        // Even a short error message can echo values from a sensitive request.
        let details = match body {
            _ if self.sensitive => ErrorDetails::Hide,
            Some(RequestBody::SensitiveJson(_) | RequestBody::Yaml(_)) => ErrorDetails::Hide,
            Some(RequestBody::EnvironmentChange(_)) => ErrorDetails::CodeOnly,
            _ => ErrorDetails::Show,
        };
        for _ in 0..=10 {
            let request = self.authenticated_request(method.clone(), url)?;
            let request = match body.take() {
                Some(
                    RequestBody::Json(payload)
                    | RequestBody::SensitiveJson(payload)
                    | RequestBody::EnvironmentChange(payload),
                ) => request.json(&payload),
                Some(RequestBody::UpdateIfExists(payload)) => {
                    request.header(header::IF_MATCH, "*").json(&payload)
                }
                Some(RequestBody::Yaml(bytes)) => request
                    .header(header::CONTENT_TYPE, "application/yaml")
                    .body(bytes),
                Some(RequestBody::Multipart(form)) => request.multipart(form),
                None => request,
            };
            let request = if upload {
                with_upload_timeout(request)
            } else {
                request
            };
            let response = request.send().map_err(|error| {
                let sent = !error.is_builder() && !error.is_connect();
                let limit = if upload { UPLOAD_TIMEOUT } else { REQUEST_TIMEOUT };
                let mut body = transport_message(error, limit);
                if sent && upload {
                    body.push_str(". The upload is not confirmed. The connection may have failed, or the server may have rejected it, for example because of its size, or completed it. Check the result before retrying");
                } else if sent && write {
                    body.push_str(UNCONFIRMED_WRITE);
                }
                CliError::Api { status: 0, body }
            })?;
            let status = response.status();
            if status.is_success() {
                return Ok(response);
            }
            // Follow redirects only when the next request is a read.
            match status {
                StatusCode::SEE_OTHER if method != Method::HEAD => method = Method::GET,
                StatusCode::MOVED_PERMANENTLY | StatusCode::FOUND if method == Method::POST => {
                    method = Method::GET
                }
                _ => {}
            }
            if follow_redirects
                && !self.sensitive
                && matches!(method, Method::GET | Method::HEAD)
                && let Some(next) = redirect_target(&response)
            {
                url = next;
                continue;
            }
            let mut error = response_error(response, &self.token, details);
            if write && let CliError::Api { status: 504, body } = &mut error {
                body.push_str(UNCONFIRMED_WRITE);
            }
            return Err(error);
        }
        Err(CliError::Api {
            status: 0,
            body: "too many redirects".to_string(),
        })
    }
}

/// The `next` links of some lists omit the `fields` parameter of the previous page.
/// The links for commit reports and annotations also use `/commits/{sha}/reports`,
/// which returns HTTP 404. Both collections exist only under `/commit/{sha}/reports`.
fn repair_next_link(url: &mut Url, previous: &Url) {
    repair_report_path(url);
    // The path can differ from the previous one, because links use UUIDs for the repository.
    if !url.query_pairs().any(|(key, _)| key == "fields")
        && let Some((_, fields)) = previous.query_pairs().find(|(key, _)| key == "fields")
    {
        url.query_pairs_mut().append_pair("fields", &fields);
    }
}

fn repair_report_path(url: &mut Url) {
    let mut parts: Vec<&str> = url.path().split('/').collect();
    let index = match parts.as_slice() {
        [head @ .., "commits", sha, "reports"]
        | [head @ .., "commits", sha, "reports", _, "annotations"]
            if sha.len() == 40 =>
        {
            head.len()
        }
        _ => return,
    };
    parts[index] = "commit";
    let path = parts.join("/");
    url.set_path(&path);
}

fn is_write(method: &Method, url: &Url) -> bool {
    // Bitbucket code search reads with POST.
    let search = method == Method::POST
        && url.path_segments().is_some_and(|parts| {
            matches!(
                parts.collect::<Vec<_>>().as_slice(),
                [.., "workspaces", _, "codesearch"]
            )
        });
    !method.is_safe() && !search
}

fn timeout_message(limit: Duration) -> String {
    format!("request timed out (limit: {} seconds)", limit.as_secs())
}

/// The error for a response body that stops before the request limit.
fn body_timeout(error: &reqwest::Error, limit: Duration) -> Option<CliError> {
    error.is_timeout().then(|| CliError::Api {
        status: 0,
        body: timeout_message(limit),
    })
}

fn transport_message(error: reqwest::Error, limit: Duration) -> String {
    if error.is_timeout() {
        timeout_message(limit)
    } else {
        error.without_url().to_string()
    }
}

fn expect_status(response: Response, expected: StatusCode) -> Result<Response, CliError> {
    if response.status() != expected {
        return Err(CliError::Api {
            status: response.status().as_u16(),
            body: format!("expected {expected}"),
        });
    }
    Ok(response)
}

fn with_upload_timeout(request: RequestBuilder) -> RequestBuilder {
    // The client default covers the whole upload and the reply.
    request.timeout(UPLOAD_TIMEOUT)
}

fn redirect_target(response: &Response) -> Option<Url> {
    if !matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
        return None;
    }
    let location = response.headers().get(header::LOCATION)?.to_str().ok()?;
    response.url().join(location).ok()
}

fn response_location(response: &Response) -> Option<String> {
    response
        .headers()
        .get(header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .filter(|url| !url.trim().is_empty())
        .map(str::to_owned)
}

fn decode_json<T: DeserializeOwned>(response: Response) -> Result<T, CliError> {
    response
        .json()
        .map_err(|error| CliError::Internal(format!("decode response: {error}")))
}

fn copy_raw(mut source: impl Read, out: &mut impl Write, limit: Duration) -> Result<(), CliError> {
    // A failed download must leave stdout untouched, including when it carries a JSON error.
    let mut spool = tempfile::tempfile()?;
    std::io::copy(&mut source, &mut spool).map_err(|error| {
        error
            .get_ref()
            .and_then(|source| source.downcast_ref())
            .and_then(|error| body_timeout(error, limit))
            .unwrap_or_else(|| error.into())
    })?;
    spool.seek(SeekFrom::Start(0))?;
    std::io::copy(&mut spool, out)?;
    Ok(())
}

fn response_error(response: Response, token: &str, details: ErrorDetails) -> CliError {
    let status = response.status();
    let mut body = status
        .canonical_reason()
        .unwrap_or("unexpected HTTP response")
        .to_string();
    if status == StatusCode::TOO_MANY_REQUESTS {
        let delay = response
            .headers()
            .get(header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .filter(|value| !value.contains(token.trim()))
            .and_then(|value| value.parse::<u64>().ok());
        if let Some(seconds) = delay {
            body.push_str(&format!(". Wait {seconds} seconds before retrying"));
        } else {
            body.push_str(". Try again later");
        }
        body.push_str(". Check write status before retrying");
    } else {
        let mime = response
            .headers()
            .get(header::CONTENT_TYPE)
            .map_or("", |value| value.to_str().unwrap_or("invalid"))
            .split(';')
            .next()
            .unwrap_or_default()
            .trim();
        let json = is_json_content_type(mime);
        if json || mime.is_empty() || mime.eq_ignore_ascii_case("text/plain") {
            body.push_str(&error_summary(response, token, json, details));
        }
    }
    CliError::Api {
        status: status.as_u16(),
        body,
    }
}

fn error_summary(
    response: impl Read,
    token: &str,
    expect_json: bool,
    details: ErrorDetails,
) -> String {
    const MAX_BYTES: u64 = 4096;
    let mut bytes = Vec::new();
    if response
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return String::new();
    }
    if bytes.len() as u64 > MAX_BYTES {
        return HIDDEN_MESSAGE.into();
    }

    let body = std::str::from_utf8(&bytes).unwrap_or_default().trim();
    if expect_json || body.starts_with('{') {
        serde_json::from_str(body)
            .map(|value| error_details(&value, token, details))
            .unwrap_or_default()
    } else {
        message_details(body, token, details)
    }
}

fn error_details(value: &Value, token: &str, details: ErrorDetails) -> String {
    let code = value
        .pointer("/error/code")
        .and_then(Value::as_str)
        .filter(|code| details != ErrorDetails::Hide && safe_code(code, token))
        .map(|code| format!(" ({code})"))
        .unwrap_or_default();
    let message = value
        .pointer("/error/message")
        .or_else(|| value.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    code + &message_details(message.trim(), token, details)
}

fn message_details(message: &str, token: &str, details: ErrorDetails) -> String {
    if message.is_empty() {
        return String::new();
    }
    match safe_message(message, token) {
        Some(message) if details == ErrorDetails::Show => format!(": {message}"),
        _ => HIDDEN_MESSAGE.into(),
    }
}

fn safe_code(code: &str, token: &str) -> bool {
    (1..=64).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        && !code.contains(&token.trim().to_ascii_uppercase())
}

fn safe_message(message: &str, token: &str) -> Option<String> {
    // Servers can echo authorization headers, signed URLs or request data in a message.
    // Keep only short prose and drop the entire message when it may contain a secret.
    let lower = message.to_ascii_lowercase();
    if message.is_empty()
        || message.len() > 240
        || message.contains(token)
        || !message
            .chars()
            .all(|c| c.is_alphanumeric() || " .,:;!()'-".contains(c))
        || message
            .split_whitespace()
            .any(|word| word.chars().count() > 32)
        || [
            "authorization",
            "bearer",
            "basic ",
            "token",
            "password",
            "secret",
            "cookie",
            "credential",
            "api key",
            "api-key",
            "apikey",
        ]
        .iter()
        .any(|key| lower.contains(key))
    {
        return None;
    }
    Some(message.to_string())
}

fn is_json_content_type(header: &str) -> bool {
    let mime = header.split(';').next().unwrap_or_default().trim();
    let Some((_, subtype)) = mime.split_once('/') else {
        return false;
    };
    subtype.eq_ignore_ascii_case("json")
        || subtype
            .rsplit_once('+')
            .is_some_and(|(_, suffix)| suffix.eq_ignore_ascii_case("json"))
}

#[cfg(test)]
mod tests {
    use httpmock::Method::GET;
    use httpmock::MockServer;
    use serde_json::json;

    use super::*;

    #[test]
    fn failed_file_download_leaves_stdout_untouched() {
        struct InterruptedDownload;
        impl Read for InterruptedDownload {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("connection lost"))
            }
        }

        let mut stdout = Vec::new();
        let source = b"first chunk".as_slice().chain(InterruptedDownload);
        assert!(copy_raw(source, &mut stdout, REQUEST_TIMEOUT).is_err());
        assert!(stdout.is_empty());
    }

    #[test]
    fn error_summary_caps_reads_even_for_streamed_bodies() {
        let mut source = std::io::Cursor::new("界".repeat(5000));
        assert_eq!(
            error_summary(&mut source, "test-token", false, ErrorDetails::Show),
            HIDDEN_MESSAGE
        );
        assert_eq!(source.position(), 4097);
        assert_eq!(
            error_summary(
                &b"Permission denied"[..],
                "test-token",
                false,
                ErrorDetails::Show
            ),
            ": Permission denied"
        );
    }

    #[test]
    fn get_all_values_follows_next_link() {
        let server = MockServer::start();
        let page2 = server.mock(|when, then| {
            when.method(GET).path("/page2");
            then.json_body(json!({"values":[{"slug":"two"}]}));
        });
        let page1 = server.mock(|when, then| {
            when.method(GET).path("/repositories/acme");
            then.json_body(json!({
                "values":[{"slug":"one"}],
                "next": format!("{}/page2", server.base_url())
            }));
        });

        let client = Client::from_profile(&Profile {
            base_url: server.base_url(),
            token: "token".to_string(),
            keychain_id: None,
            username: String::new(),
        })
        .unwrap();

        let values = client.get_all_values("/repositories/acme", &[]).unwrap();
        assert_eq!(values.len(), 2);
        page1.assert();
        page2.assert();
    }

    #[test]
    fn get_all_values_reports_each_completed_page() {
        let server = MockServer::start();
        let page2 = server.mock(|when, then| {
            when.method(GET).path("/page2");
            then.json_body(json!({"values":[{"slug":"two"}],"size":2}));
        });
        let page1 = server.mock(|when, then| {
            when.method(GET).path("/repositories/acme");
            then.json_body(json!({
                "values":[{"slug":"one"}],
                "size":2,
                "next": format!("{}/page2", server.base_url())
            }));
        });
        let client = Client::from_profile(&Profile {
            base_url: server.base_url(),
            token: "token".to_string(),
            keychain_id: None,
            username: String::new(),
        })
        .unwrap();
        let mut updates = Vec::new();

        let values = client
            .get_all_values_with_progress("/repositories/acme", &[], |fetched, total| {
                updates.push((fetched, total));
                Ok(())
            })
            .unwrap();

        assert_eq!(values.len(), 2);
        assert_eq!(updates, vec![(1, Some(2)), (2, Some(2))]);
        page1.assert();
        page2.assert();
    }

    #[test]
    fn get_values_up_to_uses_bitbucket_page_bounds_and_stops_at_limit() {
        let server = MockServer::start();
        let page2 = server.mock(|when, then| {
            when.method(GET).path("/page2");
            then.json_body(json!({"values":[{"slug":"three"}]}));
        });
        let page1 = server.mock(|when, then| {
            when.method(GET)
                .path("/repositories/acme")
                .query_param("pagelen", "10");
            then.json_body(json!({
                "values":[{"slug":"one"},{"slug":"two"}],
                "next": format!("{}/page2", server.base_url())
            }));
        });

        let client = Client::from_profile(&Profile {
            base_url: server.base_url(),
            token: "token".to_string(),
            keychain_id: None,
            username: String::new(),
        })
        .unwrap();

        let values = client
            .get_values_up_to("/repositories/acme", &[], 1)
            .unwrap();
        assert_eq!(values, vec![json!({"slug":"one"})]);
        page1.assert();
        assert_eq!(page2.hits(), 0);
    }

    #[test]
    fn get_values_up_to_follows_next_and_caps_first_page_at_bitbucket_maximum() {
        let server = MockServer::start();
        let first_values = (0..100).map(|id| json!({"id": id})).collect::<Vec<_>>();
        let second_values = (100..110).map(|id| json!({"id": id})).collect::<Vec<_>>();
        let page2 = server.mock(|when, then| {
            when.method(GET).path("/page2");
            then.json_body(json!({"values": second_values}));
        });
        let page1 = server.mock(|when, then| {
            when.method(GET)
                .path("/repositories/acme")
                .query_param("pagelen", "100");
            then.json_body(json!({
                "values": first_values,
                "next": format!("{}/page2", server.base_url())
            }));
        });

        let client = Client::from_profile(&Profile {
            base_url: server.base_url(),
            token: "token".to_string(),
            keychain_id: None,
            username: String::new(),
        })
        .unwrap();

        let values = client
            .get_values_up_to("/repositories/acme", &[], 105)
            .unwrap();
        assert_eq!(values.len(), 105);
        assert_eq!(values.last(), Some(&json!({"id": 104})));
        page1.assert();
        page2.assert();
    }

    #[test]
    fn request_text_reads_plain_text_response() {
        let server = MockServer::start();
        let diff = server.mock(|when, then| {
            when.method(GET).path("/diff");
            then.body("diff --git a/file b/file\n");
        });

        let client = Client::from_profile(&Profile {
            base_url: server.base_url(),
            token: "token".to_string(),
            keychain_id: None,
            username: String::new(),
        })
        .unwrap();

        let body = client.request_text(Method::GET, "/diff", &[]).unwrap();
        assert_eq!(body, "diff --git a/file b/file\n");
        diff.assert();
    }

    fn api_client(server: &MockServer) -> Client {
        Client::from_profile(&Profile {
            base_url: server.base_url(),
            token: "token".to_string(),
            keychain_id: None,
            username: String::new(),
        })
        .unwrap()
    }

    #[test]
    fn multipart_request_sets_a_boundary_and_keeps_authentication() {
        let server = MockServer::start();
        let upload = server.mock(|when, then| {
            when.method(httpmock::Method::POST)
                .path("/snippets/acme")
                .header("authorization", "Bearer token")
                .matches(|req| {
                    req.headers.iter().flatten().any(|(key, value)| {
                        key.eq_ignore_ascii_case("content-type")
                            && value.starts_with("multipart/form-data; boundary=")
                    })
                })
                .body_contains("name=\"file\"; filename=\"notes.txt\"\r\n\r\nhello\r\n");
            then.status(201).json_body(json!({"id":"B4"}));
        });
        let form = Form::new().part(
            "file",
            reqwest::blocking::multipart::Part::text("hello").file_name("notes.txt"),
        );
        let value = api_client(&server)
            .request_multipart(Method::POST, "/snippets/acme", form)
            .unwrap();
        assert_eq!(value, json!({"id":"B4"}));
        upload.assert();
    }

    #[test]
    fn uploads_are_not_limited_to_the_default_thirty_seconds() {
        let request = HttpClient::new().post("https://example.org/downloads");
        let request = with_upload_timeout(request).build().unwrap();
        assert_eq!(request.timeout(), Some(&Duration::from_secs(3600)));
    }

    #[test]
    fn timeouts_are_named_and_only_a_write_may_have_completed() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let client = Client {
            http: HttpClient::builder()
                .timeout(Duration::from_millis(100))
                .build()
                .unwrap(),
            ..Client::from_profile(&Profile {
                base_url: format!("http://{}", listener.local_addr().unwrap()),
                token: "token".into(),
                ..Profile::default()
            })
            .unwrap()
        };
        for (method, write) in [(Method::GET, false), (Method::PUT, true)] {
            let error = client
                .request_value(method, "/items", &[], None)
                .unwrap_err()
                .message();
            assert!(
                error.contains("status 0: request timed out (limit: 30 seconds)"),
                "{error}"
            );
            assert_eq!(error.contains(UNCONFIRMED_WRITE), write, "{error}");
        }
        let error = client.pipeline_log("/log", None).err().unwrap().message();
        assert!(error.contains("timed out"), "{error}");
    }

    #[test]
    fn a_stalled_body_names_the_timeout() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            (0..2)
                .map(|_| {
                    let (mut stream, _) = listener.accept().unwrap();
                    let _ = stream.read(&mut [0; 1024]).unwrap();
                    stream
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{")
                        .unwrap();
                    stream
                })
                .collect::<Vec<_>>()
        });
        let client = Client {
            http: HttpClient::builder()
                .timeout(Duration::from_millis(500))
                .build()
                .unwrap(),
            ..Client::from_profile(&Profile {
                base_url: url,
                token: "token".into(),
                ..Profile::default()
            })
            .unwrap()
        };
        let mut stdout = Vec::new();
        for error in [
            client.get_page("/items", &[]).unwrap_err(),
            client.get_raw("/diff", &[], &mut stdout).unwrap_err(),
        ] {
            let message = error.message();
            assert!(
                message.contains("request timed out (limit: 30 seconds)"),
                "{message}"
            );
        }
        assert!(stdout.is_empty());
        drop(server.join().unwrap());
    }

    #[test]
    fn a_stalled_upload_reply_names_the_upload_limit() {
        for mime in ["text/plain", "application/json"] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let _ = stream.read(&mut [0; 1024]).unwrap();
                write!(
                    stream,
                    "HTTP/1.1 201 Created\r\nContent-Type: {mime}\r\nContent-Length: 100\r\n\r\n{{"
                )
                .unwrap();
                stream
            });
            let response = HttpClient::builder()
                .timeout(Duration::from_millis(500))
                .build()
                .unwrap()
                .post(url)
                .send()
                .unwrap();
            let mut stdout = Vec::new();
            let message = Client::api_response(response, &mut stdout, UPLOAD_TIMEOUT)
                .err()
                .unwrap()
                .message();
            assert!(
                message.contains("request timed out (limit: 3600 seconds)"),
                "{mime}: {message}"
            );
            assert!(stdout.is_empty());
            drop(server.join().unwrap());
        }
    }

    #[test]
    fn only_the_workspace_code_search_is_a_read_with_post() {
        for (method, path, write) in [
            (Method::POST, "/2.0/workspaces/acme/codesearch", false),
            (Method::POST, "/2.0/repositories/acme/codesearch", true),
            (Method::DELETE, "/2.0/repositories/acme/codesearch", true),
            (Method::OPTIONS, "/2.0/user", false),
        ] {
            let url = Url::parse("https://example.invalid")
                .unwrap()
                .join(path)
                .unwrap();
            assert_eq!(is_write(&method, &url), write, "{method} {path}");
        }
    }

    #[test]
    fn json_request_preserves_content_type_query_and_body() {
        let server = MockServer::start();
        let body = json!({"title":"Notes", "is_private":false});
        let update = server.mock(|when, then| {
            when.method(httpmock::Method::PUT)
                .path("/snippets/acme/B4")
                .query_param("fields", "id")
                .header("content-type", "application/json")
                .json_body(body.clone());
            then.json_body(json!({"id":"B4"}));
        });
        let value = api_client(&server)
            .request_value(
                Method::PUT,
                "/snippets/acme/B4",
                &[("fields".into(), "id".into())],
                Some(body),
            )
            .unwrap();
        assert_eq!(value, json!({"id":"B4"}));
        update.assert();
    }

    #[test]
    fn request_api_returns_raw_body_for_plain_text_response() {
        let server = MockServer::start();
        let log = server.mock(|when, then| {
            when.method(GET).path("/log");
            then.header("content-type", "text/plain")
                .body("+ npm test\nfailed\n");
        });
        let client = api_client(&server);
        let mut sink: Vec<u8> = Vec::new();

        let response = client
            .request_api(Method::GET, "/log", &[], None, &mut sink)
            .expect("plain text response should succeed");

        assert_eq!(response, ApiResponse::Raw);
        assert_eq!(sink, b"+ npm test\nfailed\n");
        log.assert();
    }

    #[test]
    fn request_api_returns_raw_body_for_non_utf8_response() {
        let server = MockServer::start();
        let bytes: &[u8] = b"\x89PNG\r\n\x1a\n\xff\xfe";
        let avatar = server.mock(|when, then| {
            when.method(GET).path("/avatar");
            then.header("content-type", "image/png").body(bytes);
        });
        let client = api_client(&server);
        let mut sink: Vec<u8> = Vec::new();

        let response = client
            .request_api(Method::GET, "/avatar", &[], None, &mut sink)
            .expect("binary response should succeed");

        assert_eq!(response, ApiResponse::Raw);
        assert_eq!(sink, bytes);
        avatar.assert();
    }

    #[test]
    fn request_api_parses_json_content_type_with_parameters() {
        let server = MockServer::start();
        let repo = server.mock(|when, then| {
            when.method(GET).path("/repo");
            then.header("content-type", "application/json; charset=utf-8")
                .json_body(json!({"slug": "widgets"}));
        });
        let client = api_client(&server);
        let mut sink: Vec<u8> = Vec::new();

        let response = client
            .request_api(Method::GET, "/repo", &[], None, &mut sink)
            .expect("json response should succeed");

        assert_eq!(response, ApiResponse::Json(json!({"slug": "widgets"})));
        assert!(sink.is_empty());
        repo.assert();
    }

    #[test]
    fn request_api_parses_json_suffixed_content_type() {
        let server = MockServer::start();
        let repo = server.mock(|when, then| {
            when.method(GET).path("/repo");
            then.header("content-type", "application/hal+json")
                .json_body(json!({"slug": "widgets"}));
        });
        let client = api_client(&server);
        let mut sink: Vec<u8> = Vec::new();

        let response = client
            .request_api(Method::GET, "/repo", &[], None, &mut sink)
            .expect("hal+json response should succeed");

        assert_eq!(response, ApiResponse::Json(json!({"slug": "widgets"})));
        assert!(sink.is_empty());
        repo.assert();
    }

    #[test]
    fn request_api_returns_raw_body_for_ndjson_content_type() {
        let server = MockServer::start();
        let stream = server.mock(|when, then| {
            when.method(GET).path("/stream");
            then.header("content-type", "application/x-ndjson")
                .body("{\"id\":1}\n{\"id\":2}\n");
        });
        let client = api_client(&server);
        let mut sink: Vec<u8> = Vec::new();

        let response = client
            .request_api(Method::GET, "/stream", &[], None, &mut sink)
            .expect("ndjson response should succeed");

        assert_eq!(response, ApiResponse::Raw);
        assert_eq!(sink, b"{\"id\":1}\n{\"id\":2}\n");
        stream.assert();
    }

    #[test]
    fn request_api_returns_raw_body_when_content_type_is_missing() {
        let server = MockServer::start();
        let untyped = server.mock(|when, then| {
            when.method(GET).path("/untyped");
            then.body("{\"slug\":\"widgets\"}");
        });
        let client = api_client(&server);
        let mut sink: Vec<u8> = Vec::new();

        let response = client
            .request_api(Method::GET, "/untyped", &[], None, &mut sink)
            .expect("untyped response should succeed");

        assert_eq!(response, ApiResponse::Raw);
        assert_eq!(sink, b"{\"slug\":\"widgets\"}");
        untyped.assert();
    }

    #[test]
    fn request_api_returns_empty_raw_body_for_empty_json_response() {
        let server = MockServer::start();
        let empty = server.mock(|when, then| {
            when.method(GET).path("/empty");
            then.header("content-type", "application/json").body("");
        });
        let client = api_client(&server);
        let mut sink: Vec<u8> = Vec::new();

        let response = client
            .request_api(Method::GET, "/empty", &[], None, &mut sink)
            .expect("empty response should succeed");

        assert_eq!(response, ApiResponse::Raw);
        assert!(sink.is_empty());
        empty.assert();
    }

    #[test]
    fn request_api_rejects_malformed_json_body() {
        let server = MockServer::start();
        let broken = server.mock(|when, then| {
            when.method(GET).path("/broken");
            then.header("content-type", "application/json")
                .body("{not-json");
        });
        let client = api_client(&server);
        let mut sink: Vec<u8> = Vec::new();

        let error = client
            .request_api(Method::GET, "/broken", &[], None, &mut sink)
            .expect_err("malformed json should fail");

        assert_eq!(error.code(), "internal_error");
        assert!(
            error.message().starts_with("decode response"),
            "unexpected message: {}",
            error.message()
        );
        assert!(sink.is_empty());
        broken.assert();
    }

    #[test]
    fn request_no_content_requires_204_and_rejects_redirects() {
        let server = MockServer::start();
        let ok_204 = server.mock(|when, then| {
            when.method(httpmock::Method::POST).path("/stop");
            then.status(204);
        });
        let login_page = server.mock(|when, then| {
            when.method(GET).path("/login");
            then.status(204);
        });
        let redirect = server.mock(|when, then| {
            when.method(httpmock::Method::POST).path("/stop-redirect");
            then.status(302)
                .header("location", format!("{}/login", server.base_url()));
        });
        let client = api_client(&server);

        client
            .request_no_content(Method::POST, "/stop", &[])
            .expect("204 should succeed");
        let err = client
            .request_no_content(Method::POST, "/stop-redirect", &[])
            .expect_err("a redirect must fail");
        assert_eq!(err.code(), "api_error");
        ok_204.assert();
        redirect.assert();
        login_page.assert_hits(0);
    }
}
