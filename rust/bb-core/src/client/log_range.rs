use super::{Client, expect_status};
use crate::error::CliError;
use reqwest::{Method, StatusCode, header};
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

    fn header_value(self) -> String {
        match self {
            Self::Inclusive(start, end) => format!("bytes={start}-{end}"),
            Self::From(start) => format!("bytes={start}-"),
            Self::Suffix(count) => format!("bytes=-{count}"),
        }
    }

    fn response_length(self, value: &str) -> Option<u64> {
        let (unit, value) = value.split_once(' ')?;
        if !unit.eq_ignore_ascii_case("bytes") {
            return None;
        }
        let (bounds, total) = value.split_once('/')?;
        let (first, last) = bounds.split_once('-')?;
        let (first, last) = (decimal(first)?, decimal(last)?);
        // Only a closed range can be verified without knowing where the log ends.
        let expected = if total == "*" {
            let Self::Inclusive(start, end) = self else {
                return None;
            };
            (start, end)
        } else {
            let size = decimal(total)?;
            let eof = size.checked_sub(1)?;
            match self {
                Self::Inclusive(start, end) => (start, end.min(eof)),
                Self::From(start) => (start, eof),
                Self::Suffix(count) => (size.saturating_sub(count), eof),
            }
        };
        if (first, last) != expected {
            return None;
        }
        last.checked_sub(first)?.checked_add(1)
    }
}

impl Client {
    pub(crate) fn pipeline_log(
        &self,
        path: &str,
        range: Option<LogRange>,
    ) -> Result<Vec<u8>, CliError> {
        let response = self.send(
            Method::GET,
            self.request_url(path, &[])?,
            None,
            true,
            range.map(LogRange::header_value).as_deref(),
        )?;
        let Some(range) = range else {
            return expect_status(response, StatusCode::OK)?
                .text()
                .map(String::into_bytes)
                .map_err(|_| CliError::Io("could not read pipeline log".into()));
        };

        let response = expect_status(response, StatusCode::PARTIAL_CONTENT)?;
        let invalid = || CliError::Api {
            status: 206,
            body: "expected a Content-Range and byte count matching --range".into(),
        };
        let headers = response.headers();
        let mut content_ranges = headers.get_all(header::CONTENT_RANGE).iter();
        let length = content_ranges
            .next()
            .and_then(|value| value.to_str().ok())
            .and_then(|value| range.response_length(value))
            .ok_or_else(invalid)?;
        if content_ranges.next().is_some() || response.content_length().is_some_and(|n| n != length)
        {
            return Err(invalid());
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
            .map_err(|_| invalid())?;
        if bytes.len() as u64 != length {
            return Err(invalid());
        }
        Ok(bytes)
    }
}
