use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use reqwest::blocking::multipart::Part;
use serde_json::Value;

use crate::client::Client;
use crate::config::{self, Profile};
use crate::error::CliError;
use crate::render;
use crate::{ListOutput, WriteOutput};

pub(super) const DIFFSTAT_JSON_FIELDS: &[&str] = &[
    "lines_added",
    "lines_removed",
    "new",
    "old",
    "status",
    "type",
];

pub(super) const STATUS_JSON_FIELDS: &[&str] = &[
    "created_on",
    "description",
    "key",
    "links",
    "name",
    "refname",
    "state",
    "type",
    "updated_on",
    "url",
    "uuid",
];

pub(super) fn client_from_profile(profile_name: Option<&str>) -> Result<Client, CliError> {
    let profile = profile_from_config(profile_name)?;
    Client::from_profile(&profile)
}

pub(super) fn profile_from_config(profile_name: Option<&str>) -> Result<Profile, CliError> {
    let config = config::load()?;
    let (profile, _) =
        crate::credentials::resolve(&config, profile_name, &crate::credentials::Keychain)?;
    if profile.token.trim().is_empty() {
        return Err(CliError::Config(
            "profile has no token configured".to_string(),
        ));
    }
    Ok(profile)
}
pub(super) fn parse_list_output(value: &str) -> Result<ListOutput, CliError> {
    match value.trim().to_lowercase().as_str() {
        "table" => Ok(ListOutput::Table),
        "json" => Ok(ListOutput::Json),
        other => Err(CliError::UnsupportedOutput(format!(
            "unsupported output format: {other}"
        ))),
    }
}

pub(super) fn parse_write_output(value: &str) -> Result<WriteOutput, CliError> {
    match value.trim().to_lowercase().as_str() {
        "text" => Ok(WriteOutput::Text),
        "json" => Ok(WriteOutput::Json),
        other => Err(CliError::UnsupportedOutput(format!(
            "unsupported output format: {other}"
        ))),
    }
}

pub(super) fn parse_json_fields(
    value: Option<&str>,
    output_is_json: bool,
    command: &str,
    allowed: &[&str],
) -> Result<Option<Vec<String>>, CliError> {
    let Some(value) = value else {
        return Ok(None);
    };
    if !output_is_json {
        return Err(CliError::InvalidInput(
            "--json-fields requires --output json".to_string(),
        ));
    }

    let mut parsed = Vec::new();
    for field in value.split(',').map(str::trim) {
        if field.is_empty() {
            return Err(CliError::InvalidInput(
                "--json-fields requires a comma-separated field list".to_string(),
            ));
        }
        if !allowed.contains(&field) {
            return Err(CliError::InvalidInput(format!(
                "unknown --json-fields value for {command}: {field} (allowed: {})",
                allowed.join(", ")
            )));
        }
        if !parsed.iter().any(|existing| existing == field) {
            parsed.push(field.to_string());
        }
    }

    if parsed.is_empty() {
        return Err(CliError::InvalidInput(
            "--json-fields requires a comma-separated field list".to_string(),
        ));
    }

    Ok(Some(parsed))
}

pub(super) fn print_json_object<O: Write>(
    stdout: &mut O,
    value: &Value,
    fields: Option<&[String]>,
) -> Result<(), CliError> {
    if let Some(fields) = fields {
        return render::print_json(stdout, &render::project_json_object(value, fields));
    }
    render::print_json(stdout, value)
}

pub(super) fn print_json_list<O: Write>(
    stdout: &mut O,
    values: &[Value],
    fields: Option<&[String]>,
) -> Result<(), CliError> {
    if let Some(fields) = fields {
        return render::print_json(stdout, &render::project_json_list(values, fields));
    }
    render::print_json(stdout, values)
}
pub(super) fn collect_query<const N: usize>(
    pairs: [(&str, Option<&str>); N],
) -> Vec<(String, String)> {
    pairs
        .into_iter()
        .filter_map(|(key, value)| {
            optional_trimmed(value).map(|value| (key.to_string(), value.to_string()))
        })
        .collect()
}

pub(super) fn required_string<'a>(
    message: &str,
    value: Option<&'a str>,
) -> Result<&'a str, CliError> {
    optional_trimmed(value).ok_or_else(|| CliError::InvalidInput(message.to_string()))
}

pub(super) fn optional_trimmed(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

pub(super) fn bare_uuid(value: &str) -> Option<&str> {
    let uuid = value
        .strip_prefix('{')
        .and_then(|inner| inner.strip_suffix('}'))
        .unwrap_or(value);
    (uuid.split('-').map(str::len).eq([8, 4, 4, 4, 12])
        && uuid.bytes().all(|ch| ch.is_ascii_hexdigit() || ch == b'-'))
    .then_some(uuid)
}

pub(super) fn braced_uuid(value: &str) -> bool {
    value.starts_with('{') && bare_uuid(value).is_some()
}

pub(super) fn account_id(value: &str) -> bool {
    (1..=128).contains(&value.len())
        && value.bytes().any(|b| b.is_ascii_alphanumeric())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b':'))
}

pub(super) fn validate_workspace(workspace: &str) -> Result<(), CliError> {
    if !crate::context::valid_workspace_id(workspace) && !braced_uuid(workspace) {
        return Err(CliError::InvalidInput(
            "expected a workspace ID or brace-wrapped UUID".into(),
        ));
    }
    Ok(())
}

pub(super) fn review_id(name: &str, value: Option<&str>) -> Result<u64, CliError> {
    let value = required_string(&format!("{name} is required"), value)?;
    value
        .parse::<u64>()
        .ok()
        .filter(|id| *id > 0 && value.bytes().all(|b| b.is_ascii_digit()))
        .ok_or_else(|| CliError::InvalidInput(format!("{name} must be a positive integer")))
}

pub(super) fn is_relative_file_path(path: &str) -> bool {
    !path.contains('\\')
        && !path.chars().any(char::is_control)
        && !path.split('/').any(|part| matches!(part, "" | "." | ".."))
}

pub(super) fn upload_name(path: &Path) -> Result<&str, CliError> {
    path.file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| CliError::InvalidInput("--file requires a UTF-8 file name".into()))
}

pub(super) fn upload_part(path: &Path) -> Result<Part, CliError> {
    if !path.is_file() {
        return Err(CliError::InvalidInput(format!(
            "--file must reference a regular file: {}",
            path.display()
        )));
    }
    let unreadable = |error: std::io::Error| {
        CliError::Io(format!("cannot open --file {}: {error}", path.display()))
    };
    let file = File::open(path).map_err(unreadable)?;
    let size = file.metadata().map_err(unreadable)?.len();
    // Content-Length is sent first. Bytes appended later would cut off the parts that follow.
    let part =
        Part::reader_with_length(file.take(size), size).file_name(upload_name(path)?.to_owned());
    part.mime_str(mime_guess::from_path(path).first_or_octet_stream().as_ref())
        .map_err(|error| CliError::Internal(error.to_string()))
}

pub(super) fn set_optional_string(target: &mut Value, key: &str, value: Option<&str>) {
    if let Some(value) = optional_trimmed(value) {
        target[key] = Value::String(value.to_string());
    }
}
