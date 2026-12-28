use std::io::{BufRead, Write};

use crate::client::{Client, parse_base_url};
use crate::config;
use crate::credentials::{self, Keychain};
use crate::error::CliError;
use crate::render;
use crate::{
    AuthListRequest, AuthLoginRequest, AuthRequest, AuthStatusRequest, AuthSwitchRequest,
    ListOutput,
};

use super::STDIN_TOKEN_SENTINEL;
use super::support::parse_list_output;
use serde_json::{Value, json};

pub(super) fn handle_auth<R: BufRead, O: Write>(
    request: &AuthRequest,
    stdin: &mut R,
    stdout: &mut O,
) -> Result<(), CliError> {
    match request {
        AuthRequest::Help => write!(stdout, "{}", render::auth_usage()).map_err(CliError::from),
        AuthRequest::Login(request) => handle_auth_login(request, stdin, stdout),
        AuthRequest::Status(request) => handle_auth_status(request, stdout),
        AuthRequest::Logout(request) => handle_auth_logout(request, stdout),
        AuthRequest::Switch(request) => handle_auth_switch(request, stdout),
        AuthRequest::List(request) => handle_auth_list(request, stdout),
    }
}

fn handle_auth_switch<O: Write>(
    request: &AuthSwitchRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let mut config = config::load()?;
    let switched = config.switch_profile(&request.profile)?;
    config::save(&config)?;

    writeln!(stdout, "active profile: {switched:?}")?;
    Ok(())
}

fn handle_auth_list<O: Write>(request: &AuthListRequest, stdout: &mut O) -> Result<(), CliError> {
    let output = parse_list_output(&request.output)?;
    let config = config::load()?;
    if config.profiles.is_empty() {
        return Err(CliError::NotLoggedIn);
    }

    let rows: Vec<_> = config
        .profiles
        .iter()
        .map(|(name, profile)| {
            let token = profile.token.trim();
            let username = profile.username.trim();
            let base_url = if profile.base_url.trim().is_empty() {
                config::DEFAULT_BASE_URL
            } else {
                &profile.base_url
            };
            let mode = if username.is_empty() {
                "bearer"
            } else {
                "basic"
            };
            (
                status_field(name, token),
                status_field(username, token),
                status_base_url(base_url, token),
                *name == config.current,
                mode,
            )
        })
        .collect();

    match output {
        ListOutput::Json => {
            let values: Vec<Value> = rows
                .iter()
                .map(|(name, username, base_url, active, mode)| {
                    json!({
                        "name": name,
                        "active": active,
                        "auth": mode,
                        "username": username,
                        "base_url": base_url,
                    })
                })
                .collect();
            render::print_json(stdout, &values)
        }
        ListOutput::Table => {
            let labels: Vec<String> = rows
                .iter()
                .map(|(_, username, _, _, mode)| {
                    if *mode == "bearer" {
                        "bearer token".to_string()
                    } else {
                        format!("basic ({username})")
                    }
                })
                .collect();
            let name_width = rows.iter().map(|(name, ..)| name.len()).max().unwrap_or(0);
            let auth_width = labels.iter().map(String::len).max().unwrap_or(0);

            for ((name, _, base_url, active, _), auth) in rows.iter().zip(&labels) {
                let marker = if *active { "*" } else { " " };
                writeln!(
                    stdout,
                    "{marker} {name:name_width$}  {auth:auth_width$}  {base_url}"
                )?;
            }
            Ok(())
        }
    }
}

fn handle_auth_login<R: BufRead, O: Write>(
    request: &AuthLoginRequest,
    stdin: &mut R,
    stdout: &mut O,
) -> Result<(), CliError> {
    let token = resolve_login_token(request, stdin)?;
    let username = request
        .username
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            std::env::var("BITBUCKET_USERNAME")
                .ok()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        })
        .unwrap_or_default();

    let keychain = credentials::login(
        config::load()?,
        request,
        &username,
        &token,
        &Keychain,
        config::save,
    )?;

    writeln!(stdout, "authenticated profile {:?}", request.profile)?;
    writeln!(stdout, "Token storage: {}", storage_label(keychain))?;
    if username.is_empty() {
        writeln!(stdout, "auth mode: bearer token")?;
    } else {
        writeln!(stdout, "auth mode: basic ({username})")?;
    }
    Ok(())
}

fn storage_label(keychain: bool) -> &'static str {
    if keychain {
        "macOS Keychain"
    } else {
        "plaintext config file"
    }
}

fn handle_auth_status<O: Write>(
    request: &AuthStatusRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let config = config::load()?;
    write_status(
        &config,
        request.profile.as_deref(),
        request.verify,
        &Keychain,
        stdout,
    )
}

fn status_field<'a>(value: &'a str, token: &str) -> &'a str {
    if (!token.is_empty() && value.contains(token)) || value.chars().any(char::is_control) {
        "[redacted]"
    } else {
        value
    }
}

fn status_base_url<'a>(value: &'a str, token: &str) -> &'a str {
    if parse_base_url(value).is_ok_and(|url| url.query().is_none() && url.fragment().is_none()) {
        status_field(value, token)
    } else {
        "[redacted]"
    }
}

fn write_status(
    config: &config::Config,
    selected: Option<&str>,
    verify: bool,
    store: &dyn credentials::Store,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let (profile, name) = credentials::resolve(config, selected, store)?;
    let token = profile.token.trim();
    let name = status_field(&name, token);
    if verify {
        Client::from_profile(&profile)?.verify_user()?;
        writeln!(stdout, "Profile: {name}")?;
        writeln!(
            stdout,
            "GET /user: authentication verified (HTTP 200). Repository access was not checked."
        )?;
        return Ok(());
    }

    let base_url = status_base_url(&profile.base_url, token);
    writeln!(stdout, "Profile: {name}")?;
    writeln!(stdout, "Base URL: {base_url}")?;
    writeln!(
        stdout,
        "Token storage: {}",
        storage_label(profile.keychain_id.is_some())
    )?;
    if profile.username.trim().is_empty() {
        writeln!(stdout, "Auth: bearer token")?;
    } else {
        writeln!(
            stdout,
            "Auth: basic ({})",
            status_field(profile.username.trim(), token)
        )?;
    }
    if token.is_empty() {
        writeln!(stdout, "Token: not configured")?;
    } else {
        writeln!(stdout, "Token: configured")?;
    }
    Ok(())
}

fn handle_auth_logout<O: Write>(
    request: &crate::AuthLogoutRequest,
    stdout: &mut O,
) -> Result<(), CliError> {
    let (removed, current) = credentials::logout(
        config::load()?,
        request.profile.as_deref(),
        &Keychain,
        config::save,
    )?;
    writeln!(stdout, "logged out profile {:?}", removed)?;
    if !current.trim().is_empty() {
        writeln!(stdout, "active profile: {:?}", current)?;
    }
    Ok(())
}
fn resolve_login_token<R: BufRead>(
    request: &AuthLoginRequest,
    stdin: &mut R,
) -> Result<String, CliError> {
    let token = request
        .token
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());

    if let Some(token) = token {
        if token == STDIN_TOKEN_SENTINEL {
            return read_token_from_stdin(stdin);
        }
        return Ok(token.to_string());
    }
    if request.with_token {
        return read_token_from_stdin(stdin);
    }
    if let Ok(token) = std::env::var("BITBUCKET_TOKEN") {
        let trimmed = token.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
    }
    Err(CliError::InvalidInput(
        "token is required: use --token <value>, --with-token, or BITBUCKET_TOKEN".to_string(),
    ))
}

fn read_token_from_stdin<R: BufRead>(stdin: &mut R) -> Result<String, CliError> {
    let mut buffer = String::new();
    let bytes = stdin.read_line(&mut buffer)?;
    if bytes == 0 {
        return Err(CliError::InvalidInput(
            "no token provided on stdin".to_string(),
        ));
    }
    let token = buffer.trim().to_string();
    if token.is_empty() {
        return Err(CliError::InvalidInput(
            "no token provided on stdin".to_string(),
        ));
    }
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use std::cell::RefCell;
    use std::collections::HashMap;

    #[derive(Default)]
    struct FakeStore {
        entries: RefCell<HashMap<String, String>>,
        fail_read: bool,
        fail_write: bool,
    }

    impl credentials::Store for FakeStore {
        fn read(&self, account: &str) -> Result<Option<String>, CliError> {
            if self.fail_read {
                return Err(CliError::Config("Keychain unavailable".into()));
            }
            Ok(self.entries.borrow().get(account).cloned())
        }

        fn replace(&self, account: &str, token: Option<&str>) -> Result<(), CliError> {
            if self.fail_write {
                return Err(CliError::Config("Keychain denied write".into()));
            }
            let mut entries = self.entries.borrow_mut();
            if let Some(token) = token {
                entries.insert(account.into(), token.into());
            } else {
                entries.remove(account);
            }
            Ok(())
        }
    }

    fn login_request(name: &str, keychain: bool) -> AuthLoginRequest {
        AuthLoginRequest {
            profile: name.into(),
            token: None,
            username: None,
            with_token: true,
            keychain,
            base_url: None,
        }
    }

    fn login(
        config: &mut Config,
        store: &FakeStore,
        name: &str,
        token: &str,
        keychain: bool,
    ) -> Result<bool, CliError> {
        credentials::login(
            config.clone(),
            &login_request(name, keychain),
            "",
            token,
            store,
            |updated| {
                *config = serde_json::from_slice(&serde_json::to_vec(updated)?)?;
                Ok(())
            },
        )
    }

    #[test]
    fn auth_storage_migrates_only_selected_profile_and_keeps_tokens_private() {
        let store = FakeStore::default();
        let mut config = Config::default();
        config.set_profile_with_auth("work", "", "old-marker", Some("https://mock.invalid"));
        config.set_profile_with_auth("ci", "", "file-marker", None);
        assert!(login(&mut config, &store, "work", "work-marker", true).unwrap());
        assert!(login(&mut config, &store, "other", "other-marker", true).unwrap());
        assert_eq!(config.profiles["ci"].token, "file-marker");
        assert_eq!(config.profiles["work"].base_url, "https://mock.invalid");
        let saved = serde_json::to_value(&config).unwrap();
        for name in ["work", "other"] {
            assert!(saved["profiles"][name].get("token").is_none());
        }
        config.switch_profile("work").unwrap();
        assert_eq!(
            credentials::resolve(&config, None, &store).unwrap().0.token,
            "work-marker"
        );
        assert_eq!(
            credentials::resolve(&config, Some("other"), &store)
                .unwrap()
                .0
                .token,
            "other-marker"
        );
        let mut output = Vec::new();
        write_status(&config, None, false, &store, &mut output).unwrap();
        let output = String::from_utf8(output).unwrap();
        assert!(output.contains("macOS Keychain"));
        assert!(!output.contains("marker"));
        assert!(login(&mut config, &store, "work", "rotated-marker", false).unwrap());
        assert!(config.profiles["work"].token.is_empty());
        assert_eq!(
            credentials::resolve(&config, None, &store).unwrap().0.token,
            "rotated-marker"
        );
        assert_eq!(store.entries.borrow().len(), 2);
        let (removed, current) = credentials::logout(config.clone(), None, &store, |updated| {
            config = updated.clone();
            Ok(())
        })
        .unwrap();
        assert_eq!((removed.as_str(), current.as_str()), ("work", "ci"));
        assert_eq!(store.entries.borrow().len(), 1);
        assert_eq!(
            credentials::resolve(&config, Some("other"), &store)
                .unwrap()
                .0
                .token,
            "other-marker"
        );
    }

    #[test]
    fn auth_storage_isolates_same_name_and_rejects_rebound_references() {
        let store = FakeStore::default();
        let mut a = Config::default();
        let mut b = Config::default();
        login(&mut a, &store, "work", "first", true).unwrap();
        login(&mut b, &store, "work", "second", true).unwrap();
        assert_eq!(
            credentials::resolve(&a, None, &store).unwrap().0.token,
            "first"
        );
        assert_eq!(
            credentials::resolve(&b, None, &store).unwrap().0.token,
            "second"
        );
        a.profiles.insert("copy".into(), a.profiles["work"].clone());
        assert!(credentials::resolve(&a, Some("copy"), &store).is_err());
        a.profiles.get_mut("work").unwrap().base_url = "https://other.invalid".into();
        assert!(credentials::resolve(&a, None, &store).is_err());
    }

    #[test]
    fn auth_storage_failure_never_falls_back_to_plaintext() {
        let mut store = FakeStore::default();
        let mut config = Config::default();
        login(&mut config, &store, "work", "secure-marker", true).unwrap();
        let saved = serde_json::to_string(&config).unwrap();
        for read_failure in [true, false] {
            store.fail_read = read_failure;
            store.fail_write = !read_failure;
            let error =
                login(&mut config, &store, "work", "replacement-marker", false).unwrap_err();
            assert!(!error.message().contains("marker"));
            assert!(login(&mut config, &store, "new", "new-marker", true).is_err());
            assert!(
                credentials::logout(config.clone(), None, &store, |_| panic!("must not save"))
                    .is_err()
            );
            assert_eq!(serde_json::to_string(&config).unwrap(), saved);
            assert_eq!(store.entries.borrow().len(), 1);
        }
        store.entries.borrow_mut().clear();
        let mut output = Vec::new();
        assert!(write_status(&config, None, false, &store, &mut output).is_err());
        assert!(output.is_empty());
    }

    #[test]
    fn auth_status_verify_resolves_only_the_selected_keychain_token_before_http() {
        let server = httpmock::MockServer::start();
        let user = server.mock(|when, then| {
            when.method(httpmock::Method::GET)
                .path("/2.0/user")
                .header("authorization", "Bearer work-marker");
            then.json_body(json!({"type":"user"}));
        });
        let any = server.mock(|_, then| {
            then.status(500);
        });
        let mut store = FakeStore::default();
        let mut config = Config::default();
        config.set_profile_with_auth(
            "work",
            "",
            "old",
            Some(&format!("{}/2.0", server.base_url())),
        );
        login(&mut config, &store, "work", "work-marker", true).unwrap();
        config.set_profile_with_auth("ci", "", "file-marker", Some(&server.base_url()));
        let mut output = Vec::new();
        write_status(&config, Some("work"), true, &store, &mut output).unwrap();
        assert!(!String::from_utf8(output).unwrap().contains("marker"));
        store.entries.borrow_mut().clear();
        config.profiles.get_mut("work").unwrap().token = "fallback-marker".into();
        for fail_read in [false, true] {
            store.fail_read = fail_read;
            let mut output = Vec::new();
            let error = write_status(&config, Some("work"), true, &store, &mut output).unwrap_err();
            assert!(error.message().contains("Keychain"));
            assert!(output.is_empty());
        }
        user.assert();
        any.assert_hits(0);
    }

    #[test]
    fn auth_storage_rolls_back_if_config_save_fails() {
        let store = FakeStore::default();
        let mut config = Config::default();
        let fail = |_: &Config| Err(CliError::Config("write failed".into()));
        let request = login_request("work", true);
        assert!(credentials::login(config.clone(), &request, "", "new", &store, fail).is_err());
        assert!(store.entries.borrow().is_empty());
        login(&mut config, &store, "work", "old", true).unwrap();
        assert!(credentials::login(config.clone(), &request, "", "new", &store, fail).is_err());
        assert!(credentials::logout(config.clone(), None, &store, fail).is_err());
        assert_eq!(
            credentials::resolve(&config, None, &store).unwrap().0.token,
            "old"
        );
    }

    #[test]
    fn auth_storage_sends_only_the_selected_credential_to_its_origin() {
        let server = httpmock::MockServer::start();
        let endpoint = server.mock(|when, then| {
            when.method(httpmock::Method::GET)
                .path("/2.0/user")
                .header("authorization", "Bearer work-marker");
            then.json_body(serde_json::json!({"ok":true}));
        });
        let store = FakeStore::default();
        let mut config = Config::default();
        config.set_profile_with_auth(
            "work",
            "",
            "old",
            Some(&format!("{}/2.0", server.base_url())),
        );
        login(&mut config, &store, "work", "work-marker", true).unwrap();
        login(&mut config, &store, "other", "other-marker", true).unwrap();
        let (profile, _) = credentials::resolve(&config, Some("work"), &store).unwrap();
        let client = crate::client::Client::from_profile(&profile).unwrap();
        client
            .request_value(reqwest::Method::GET, "/user", &[], None)
            .unwrap();
        endpoint.assert();
        assert!(!serde_json::to_string(&config).unwrap().contains("marker"));

        let mut request = login_request("work", true);
        request.base_url = Some("https://other.invalid".into());
        let error = credentials::login(config, &request, "", "replaced-marker", &store, |_| {
            panic!("must not change a Keychain profile's origin")
        })
        .unwrap_err();
        assert_eq!(error.code(), "invalid_input");
        assert!(!error.message().contains("marker"));
    }

    #[test]
    fn auth_storage_missing_entry_allows_logout_but_never_a_plaintext_fallback() {
        let store = FakeStore::default();
        let mut config = Config::default();
        login(&mut config, &store, "work", "work-marker", true).unwrap();
        store.entries.borrow_mut().clear();
        config.profiles.get_mut("work").unwrap().token = "unsafe-fallback".into();
        assert!(credentials::resolve(&config, None, &store).is_err());
        let (removed, current) = credentials::logout(config, None, &store, |updated| {
            assert!(updated.profiles.is_empty());
            Ok(())
        })
        .unwrap();
        assert_eq!(removed, "work");
        assert!(current.is_empty());
    }
}
