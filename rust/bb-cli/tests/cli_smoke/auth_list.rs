use super::*;

fn list(profiles: serde_json::Value, args: &[&str]) -> String {
    let dir = tempdir().unwrap();
    let file = dir.path().join("config.json");
    let config = json!({"current": "work", "profiles": profiles});
    fs::write(&file, config.to_string()).unwrap();
    let output = bb_command()
        .env("BB_CONFIG_PATH", &file)
        .args(["auth", "list"])
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn redacts_unsafe_values_in_both_formats() {
    let safe_url = "https://mock.invalid/2.0";
    let credential_url = safe_url.replace("://", "://user:canary-secret@");
    for (name, username, base_url, expected) in [
        (
            "work",
            "dev",
            credential_url.as_str(),
            ["work", "dev", "[redacted]"],
        ),
        (
            "work",
            "dev",
            "https://mock.invalid/2.0?key=canary-secret",
            ["work", "dev", "[redacted]"],
        ),
        (
            "work",
            "dev",
            "https://mock.invalid/2.0#canary-secret",
            ["work", "dev", "[redacted]"],
        ),
        (
            "work",
            "dev",
            "https://mock.invalid/canary-token",
            ["work", "dev", "[redacted]"],
        ),
        (
            "work",
            "dev-canary-token",
            safe_url,
            ["work", "[redacted]", safe_url],
        ),
        (
            "work",
            "dev\u{1b}[2Jcanary",
            safe_url,
            ["work", "[redacted]", safe_url],
        ),
        (
            "canary-token",
            "dev",
            safe_url,
            ["[redacted]", "dev", safe_url],
        ),
        (
            "bot\ncanary",
            "dev",
            safe_url,
            ["[redacted]", "dev", safe_url],
        ),
    ] {
        let profiles = json!({
            name: {"base_url": base_url, "username": username, "token": " canary-token "}
        });
        let [name_out, user_out, url_out] = expected;

        let table = list(profiles.clone(), &[]);
        let marker = if name == "work" { "*" } else { " " };
        assert_eq!(
            table,
            format!("{marker} {name_out}  basic ({user_out})  {url_out}\n")
        );

        let text = list(profiles, &["--output", "json"]);
        assert!(!text.contains("canary"), "{text}");
        let rows: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            rows,
            json!([{
                "name": name_out,
                "active": name == "work",
                "auth": "basic",
                "username": user_out,
                "base_url": url_out,
            }])
        );
    }
}

#[test]
fn keeps_the_active_marker_and_every_row_when_names_are_redacted() {
    let profiles = json!({
        "work": {"token": "work"},
        "bot-canary": {"token": "canary"},
        "plain": {"token": ""},
    });
    let url = "https://api.bitbucket.org/2.0";
    assert_eq!(
        list(profiles, &[]),
        format!(
            "  [redacted]  bearer token  {url}\n  plain       bearer token  {url}\n* [redacted]  bearer token  {url}\n"
        )
    );
}

#[test]
fn shows_the_default_url_for_a_blank_base_url() {
    for base_url in ["", "  "] {
        let profiles = json!({"work": {"base_url": base_url, "token": "canary"}});
        assert_eq!(
            list(profiles, &[]),
            "* work  bearer token  https://api.bitbucket.org/2.0\n"
        );
    }
}
