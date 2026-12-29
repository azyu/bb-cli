use super::{
    Client, ErrorDetails, REQUEST_TIMEOUT, expect_status, redirect_target, response_error,
    transport_message,
};
use crate::error::CliError;
use reqwest::blocking::Response;
use reqwest::{Method, StatusCode, Url, header};
use std::io::Read;

#[derive(Clone, Copy)]
pub(crate) enum LogRange {
    Inclusive(u64, u64),
    From(u64),
    Suffix(u64),
}

fn decimal(s: &str) -> Option<u64> {
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

impl LogRange {
    pub(crate) fn parse(input: &str) -> Result<Self, CliError> {
        let invalid = || {
            CliError::InvalidInput(
                "--range requires one byte range: START-END, START- or -COUNT (COUNT must be positive)".into(),
            )
        };
        let (start, end) = input.split_once('-').ok_or_else(invalid)?;
        if start.is_empty() {
            return decimal(end)
                .filter(|n| *n > 0)
                .map(Self::Suffix)
                .ok_or_else(invalid);
        }
        let start = decimal(start).ok_or_else(invalid)?;
        if end.is_empty() {
            return Ok(Self::From(start));
        }
        let end = decimal(end).ok_or_else(invalid)?;
        if end < start {
            return Err(invalid());
        }
        Ok(Self::Inclusive(start, end))
    }
}

/// Returns the body length and, if known, the log size when `value` answers `bytes=start-end`.
fn content_range(value: &str, start: u64, end: Option<u64>) -> Option<(u64, Option<u64>)> {
    let (unit, value) = value.split_once(' ')?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return None;
    }
    let (bounds, total) = value.split_once('/')?;
    let (first, last) = bounds.split_once('-')?;
    let (first, last) = (decimal(first)?, decimal(last)?);
    // Only a closed range can be verified without knowing where the log ends.
    let (expected, size) = if total == "*" {
        (end?, None)
    } else {
        let size = decimal(total)?;
        let eof = size.checked_sub(1)?;
        (end.map_or(eof, |end| end.min(eof)), Some(size))
    };
    if (first, last) != (start, expected) {
        return None;
    }
    Some((last.checked_sub(first)?.checked_add(1)?, size))
}

fn invalid_range() -> CliError {
    CliError::Api {
        status: 206,
        body: "expected a Content-Range and byte count matching --range".into(),
    }
}

impl Client {
    pub(crate) fn pipeline_log(
        &self,
        path: &str,
        range: Option<LogRange>,
    ) -> Result<Vec<u8>, CliError> {
        let url = self.request_url(path, &[])?;
        match range {
            None => {
                let mut bytes = Vec::new();
                expect_status(self.get_log(url, None)?, StatusCode::OK)?
                    .read_to_end(&mut bytes)
                    .map_err(|_| CliError::Io("could not read pipeline log".into()))?;
                Ok(bytes)
            }
            Some(LogRange::Inclusive(start, end)) => Ok(self.log_part(url, start, Some(end))?.0),
            Some(LogRange::From(start)) => Ok(self.log_part(url, start, None)?.0),
            // Until a log is archived, Bitbucket answers HTTP 503 to a suffix range
            // but accepts absolute ranges.
            Some(LogRange::Suffix(count)) => {
                let (_, size) = self.log_part(url.clone(), 0, Some(0))?;
                let size = size.ok_or_else(invalid_range)?;
                let start = size.saturating_sub(count);
                let (bytes, _) = self.log_part(url, start, Some(size - 1))?;
                if bytes.len() as u64 != size - start {
                    return Err(invalid_range());
                }
                Ok(bytes)
            }
        }
    }

    fn log_part(
        &self,
        url: Url,
        start: u64,
        end: Option<u64>,
    ) -> Result<(Vec<u8>, Option<u64>), CliError> {
        let range = match end {
            Some(end) => format!("bytes={start}-{end}"),
            None => format!("bytes={start}-"),
        };
        let response = expect_status(
            self.get_log(url, Some(&range))?,
            StatusCode::PARTIAL_CONTENT,
        )?;
        let headers = response.headers();
        let mut content_ranges = headers.get_all(header::CONTENT_RANGE).iter();
        let (length, size) = content_ranges
            .next()
            .and_then(|value| value.to_str().ok())
            .and_then(|value| content_range(value, start, end))
            .ok_or_else(invalid_range)?;
        if content_ranges.next().is_some() || response.content_length().is_some_and(|n| n != length)
        {
            return Err(invalid_range());
        }
        let encoded = headers
            .get_all(header::CONTENT_ENCODING)
            .iter()
            .any(|v| !v.as_bytes().eq_ignore_ascii_case(b"identity"));
        let multipart = headers.get_all(header::CONTENT_TYPE).iter().any(|v| {
            v.as_bytes()
                .split(|b| *b == b';')
                .next()
                .is_some_and(|mime| {
                    mime.trim_ascii()
                        .eq_ignore_ascii_case(b"multipart/byteranges")
                })
        });
        if encoded || multipart {
            return Err(CliError::Api {
                status: 206,
                body: "expected one unencoded byte range".into(),
            });
        }
        // Limit chunked responses too. One extra byte detects an overlong body.
        let mut bytes = Vec::new();
        response
            .take(length.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|_| invalid_range())?;
        if bytes.len() as u64 != length {
            return Err(invalid_range());
        }
        Ok((bytes, size))
    }

    /// Archived logs live in external storage behind a signed URL. Only this request may leave
    /// the configured origin. It carries no credentials, and its errors never show the URL.
    fn get_log(&self, mut url: Url, range: Option<&str>) -> Result<Response, CliError> {
        for _ in 0..=10 {
            let external = url.origin() != self.base_url.origin();
            let mut request = if external {
                self.http.get(url)
            } else {
                self.authenticated_request(Method::GET, url)?
            };
            if let Some(range) = range {
                request = request
                    .header(header::RANGE, range)
                    .header(header::ACCEPT_ENCODING, "identity");
            }
            let response = request.send().map_err(|error| {
                let message = transport_message(error, REQUEST_TIMEOUT);
                CliError::Api {
                    status: 0,
                    body: if external {
                        format!("log storage: {message}")
                    } else {
                        message
                    },
                }
            })?;
            let status = response.status();
            if status.is_success() {
                return Ok(response);
            }
            if external {
                let reason = status.canonical_reason().unwrap_or("unexpected response");
                return Err(CliError::Api {
                    status: status.as_u16(),
                    body: format!("log storage: {reason}"),
                });
            }
            let Some(next) = redirect_target(&response) else {
                return Err(response_error(response, &self.token, ErrorDetails::Show));
            };
            if next.origin() != self.base_url.origin() && !self.is_storage_url(&next) {
                return Err(CliError::Api {
                    status: status.as_u16(),
                    body: "expected an HTTPS log storage URL without embedded credentials".into(),
                });
            }
            url = next;
        }
        Err(CliError::Api {
            status: 0,
            body: "too many redirects".into(),
        })
    }

    fn is_storage_url(&self, url: &Url) -> bool {
        (url.scheme() == "https" || url.scheme() == self.base_url.scheme())
            && url.username().is_empty()
            && url.password().is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Profile;

    #[test]
    fn log_storage_never_downgrades_https() {
        let client = |base_url: &str| {
            Client::from_profile(&Profile {
                base_url: base_url.into(),
                token: "token".into(),
                ..Profile::default()
            })
            .unwrap()
        };
        let http = Url::parse("http://storage.example/log").unwrap();
        let https = Url::parse("https://storage.example/log").unwrap();
        let api = client("https://api.example/2.0");
        assert!(api.is_storage_url(&https) && !api.is_storage_url(&http));
        let api = client("http://127.0.0.1/2.0");
        assert!(api.is_storage_url(&https) && api.is_storage_url(&http));
    }
}
