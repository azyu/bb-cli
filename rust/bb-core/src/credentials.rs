use crate::config::{Config, Profile};
use crate::{AuthLoginRequest, CliError};

pub(crate) trait Store {
    fn read(&self, account: &str) -> Result<Option<String>, CliError>;
    fn replace(&self, account: &str, token: Option<&str>) -> Result<(), CliError>;
}

pub(crate) struct Keychain;

fn unavailable() -> CliError {
    CliError::Config("macOS Keychain unavailable. Check Keychain access and try again.".into())
}

#[cfg(target_os = "macos")]
const SERVICE: &str = "io.github.azyu.bb-cli";

#[cfg(target_os = "macos")]
impl Store for Keychain {
    fn read(&self, account: &str) -> Result<Option<String>, CliError> {
        use security_framework::passwords::{PasswordOptions, generic_password};

        match generic_password(PasswordOptions::new_generic_password(SERVICE, account)) {
            Ok(bytes) => String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| unavailable()),
            Err(error) if error.code() == security_framework_sys::base::errSecItemNotFound => {
                Ok(None)
            }
            Err(_) => Err(unavailable()),
        }
    }

    fn replace(&self, account: &str, token: Option<&str>) -> Result<(), CliError> {
        use security_framework::passwords::{delete_generic_password, set_generic_password};
        match token {
            Some(token) => set_generic_password(SERVICE, account, token.as_bytes()),
            None => delete_generic_password(SERVICE, account),
        }
        .map_err(|_| unavailable())
    }
}

#[cfg(not(target_os = "macos"))]
impl Store for Keychain {
    fn read(&self, _: &str) -> Result<Option<String>, CliError> {
        Err(unavailable())
    }

    fn replace(&self, _: &str, _: Option<&str>) -> Result<(), CliError> {
        Err(unavailable())
    }
}

fn account(id: &str, name: &str, profile: &Profile) -> String {
    // A copied reference must not authorize a different profile or API origin.
    serde_json::json!([id, name, profile.base_url]).to_string()
}

pub(crate) fn resolve(
    config: &Config,
    name: Option<&str>,
    store: &dyn Store,
) -> Result<(Profile, String), CliError> {
    let (mut profile, name) = config.active_profile(name)?;
    if let Some(id) = &profile.keychain_id {
        profile.token = store
            .read(&account(id, &name, &profile))?
            .filter(|token| !token.trim().is_empty())
            .ok_or_else(|| {
                CliError::Config(
                    "Keychain token missing. Run bb auth login --keychain for this profile.".into(),
                )
            })?;
    }
    Ok((profile, name))
}

fn persist_change(
    store: &dyn Store,
    account: &str,
    token: Option<&str>,
    save: impl FnOnce() -> Result<(), CliError>,
) -> Result<(), CliError> {
    let previous = store.read(account)?;
    if previous.is_none() && token.is_none() {
        return save();
    }
    store.replace(account, token)?;
    if let Err(error) = save() {
        store.replace(account, previous.as_deref()).map_err(|_| {
            CliError::Config(
                "config save and Keychain rollback failed. Check the profile before retrying."
                    .into(),
            )
        })?;
        return Err(error);
    }
    Ok(())
}

pub(crate) fn login(
    mut config: Config,
    request: &AuthLoginRequest,
    username: &str,
    token: &str,
    store: &dyn Store,
    save: impl FnOnce(&Config) -> Result<(), CliError>,
) -> Result<bool, CliError> {
    let name = match request.profile.trim() {
        "" => "default",
        name => name,
    };
    let existing = config.profiles.get(name);
    let stored_id = existing.and_then(|p| p.keychain_id.as_ref());
    if stored_id.is_none() && !request.keychain {
        config.set_profile_with_auth(name, username, token, request.base_url.as_deref());
        save(&config)?;
        return Ok(false);
    }
    let old_url = existing.map(|profile| profile.base_url.as_str());
    let url = request
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(old_url);
    let id = if let Some(id) = stored_id {
        if url != old_url {
            return Err(CliError::InvalidInput(
                "log out before changing a Keychain profile's base URL".into(),
            ));
        }
        id.clone()
    } else {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes)
            .map_err(|_| CliError::Config("could not generate Keychain identifier".into()))?;
        format!("{:032x}", u128::from_be_bytes(bytes))
    };
    let url = url.map(str::to_owned);
    config.set_profile_with_auth(name, username, "", url.as_deref());
    let profile = config
        .profiles
        .get_mut(name)
        .expect("profile just inserted");
    let key = account(&id, name, profile);
    profile.keychain_id = Some(id);
    persist_change(store, &key, Some(token), || save(&config))?;
    Ok(true)
}

pub(crate) fn logout(
    mut config: Config,
    name: Option<&str>,
    store: &dyn Store,
    save: impl FnOnce(&Config) -> Result<(), CliError>,
) -> Result<(String, String), CliError> {
    let (profile, name) = config.active_profile(name)?;
    config.remove_profile(Some(&name));
    if let Some(id) = &profile.keychain_id {
        persist_change(store, &account(id, &name, &profile), None, || save(&config))?;
    } else {
        save(&config)?;
    }
    Ok((name, config.current))
}
