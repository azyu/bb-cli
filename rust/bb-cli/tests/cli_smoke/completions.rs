//! Loads each completion script in its shell and presses Tab at the end of a line.
//! A shell that is not installed is skipped with a message on stderr.

use super::*;
use std::collections::BTreeSet;
use std::io::{ErrorKind, Write};
use std::process::Stdio;

const SHELLS: [&str; 4] = ["bash", "zsh", "fish", "powershell"];

// Readline splits the line, so COMP_WORDS has the form that this bash version really produces.
const BASH_SETUP: &str = r#"
bb() { :; }
_record() {
  COMPREPLY=()
  _bb_complete "$@"
  { echo @@; printf '%s\n' "${COMPREPLY[@]}"; } >>"$OUT"
  COMPREPLY=()
}
complete -F _record bb
"#;

const ZSH_SETUP: &str = r#"
autoload -Uz compinit
compinit -D -u
zstyle ':completion:*' completer _complete
setopt no_auto_list no_auto_menu
source $DIR/script
functions[_bb_script]=$functions[_bb]
compadd() {
  local -a __matches
  builtin compadd -O __matches "$@"
  print -rl -- $__matches >>$OUT
  builtin compadd "$@"
}
_bb() { print @@ >>$OUT; _bb_script "$@"; print done >>$DIR/done }
print ready >>$DIR/done
"#;

// ZLE needs a terminal. Ctrl-U clears each line, so no completed command runs.
const ZSH_DRIVER: &str = r#"
zmodload zsh/zpty zsh/zselect
await() {
  local chunk
  repeat 3000; do
    zpty -r -t shell chunk
    [[ -e $DIR/done && "$(<$DIR/done)" == *$1 ]] && return
    zselect -t 1
  done
  print -u2 "timed out waiting for $1"
  exit 1
}
zpty shell zsh -f -i
zpty -w shell 'source "$DIR/setup"'
await ready
while IFS= read -r line; do
  rm -f $DIR/done
  zpty -w -n shell $'\C-u'"$line"$'\t'
  await done
done
zpty -d shell
"#;

const FISH_DRIVER: &str = r#"
source $DIR/script
while read -l line
    echo @@
    complete -C "$line" | string replace -r '\t.*' ''
end
exit 0
"#;

const POWERSHELL_DRIVER: &str = r#"
. ([scriptblock]::Create((Get-Content -Raw "$env:DIR/script")))
foreach ($line in [Console]::In.ReadToEnd().TrimEnd("`n") -split "`n") {
  '@@'
  [System.Management.Automation.CommandCompletion]::CompleteInput($line, $line.Length, $null).CompletionMatches |
    ForEach-Object { $_.CompletionText }
}
"#;

fn stdout(args: &[&str]) -> String {
    let output = bb_command().args(args).output().unwrap();
    assert!(output.status.success(), "{args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// Returns the candidates for each line, or `None` when the shell is not installed.
fn complete(shell: &str, lines: &[String]) -> Option<Vec<BTreeSet<String>>> {
    // TMPDIR can contain spaces.
    let dir = tempfile::Builder::new()
        .prefix("bb completion ")
        .tempdir()
        .unwrap();
    let work = dir.path().join("work");
    fs::create_dir(&work).unwrap();
    fs::write(work.join("body.json"), "{}").unwrap();
    let record = dir.path().join("record");
    let script = stdout(&["completion", shell]);
    fs::write(dir.path().join("script"), &script).unwrap();

    let mut input = lines.join("\n") + "\n";
    let mut command = match shell {
        "bash" => {
            fs::write(dir.path().join("setup"), script + BASH_SETUP).unwrap();
            // Ctrl-U clears the line, so no completed command runs.
            input = format!(
                "source \"$DIR/setup\"\n{}exit 0\n",
                lines
                    .iter()
                    .map(|line| format!("{line}\t\u{15}"))
                    .collect::<String>()
            );
            let mut command = Command::new("bash");
            command.args(["--noprofile", "--norc", "-i"]);
            command
        }
        "zsh" => {
            fs::write(dir.path().join("setup"), ZSH_SETUP).unwrap();
            let mut command = Command::new("zsh");
            command.args(["-f", "-c", ZSH_DRIVER]);
            command
        }
        "fish" => {
            let mut command = Command::new("fish");
            command.args(["--no-config", "-c", FISH_DRIVER]);
            command
        }
        _ => {
            let mut command = Command::new("pwsh");
            command.args(["-NoProfile", "-NonInteractive", "-Command"]);
            command.arg(POWERSHELL_DRIVER);
            command
        }
    };
    command
        .current_dir(&work)
        .env("DIR", dir.path())
        .env("OUT", &record)
        .env("HOME", dir.path())
        .env("XDG_CONFIG_HOME", dir.path())
        .env("XDG_DATA_HOME", dir.path())
        .env("XDG_CACHE_HOME", dir.path())
        .env("INPUTRC", "/dev/null")
        .env("TERM", "dumb")
        .env("NO_COLOR", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            eprintln!("skipped {shell} completion: the shell is not installed");
            return None;
        }
        Err(error) => panic!("{shell}: {error}"),
    };
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{shell}: {output:?}");
    let records = match shell {
        "bash" | "zsh" => fs::read_to_string(&record)
            .unwrap_or_else(|error| panic!("{shell} recorded nothing: {error}, {output:?}")),
        _ => String::from_utf8(output.stdout).unwrap(),
    };
    let candidates: Vec<BTreeSet<String>> = records
        .split("@@")
        .skip(1)
        .zip(lines)
        .map(|(block, line)| {
            // Fish adds fuzzy matches, such as `--fields` for `--id`.
            let prefix = match shell {
                "fish" => line.rsplit(' ').next().unwrap(),
                _ => "",
            };
            block
                .lines()
                .map(|word| word.trim().trim_start_matches("./").trim_end_matches('='))
                .filter(|word| !word.is_empty() && word.starts_with(prefix))
                .map(str::to_owned)
                .collect()
        })
        .collect();
    assert_eq!(
        records.matches("@@").count(),
        lines.len(),
        "{shell}: {records}"
    );
    Some(candidates)
}

/// Checks the exact candidates for every line in each installed shell.
fn assert_completions(cases: &[(String, BTreeSet<String>)]) {
    let lines: Vec<String> = cases.iter().map(|(line, _)| line.clone()).collect();
    let mut failures = Vec::new();
    for shell in SHELLS {
        let Some(actual) = complete(shell, &lines) else {
            continue;
        };
        for ((line, expected), actual) in cases.iter().zip(actual) {
            if &actual != expected {
                failures.push(format!(
                    "{shell}: {line:?}\n  expected {expected:?}\n  actual   {actual:?}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn case(line: &str, expected: &str) -> (String, BTreeSet<String>) {
    (
        line.to_owned(),
        expected.split_whitespace().map(str::to_owned).collect(),
    )
}

/// Expects the long options that `--help` lists, without the global `--version`.
fn options_case(command: &str) -> (String, BTreeSet<String>) {
    let mut args: Vec<&str> = command.split_whitespace().skip(1).collect();
    args.push("--help");
    let help = stdout(&args);
    let options = help
        .split_once("Options:")
        .unwrap()
        .1
        .lines()
        .filter_map(|line| {
            let line = line.trim_start();
            let long = match line.split_once(", ") {
                Some((short, long)) if short.len() == 2 => long,
                _ => line,
            };
            long.split_whitespace()
                .next()
                .filter(|word| word.starts_with("--") && *word != "--version")
        })
        .map(str::to_owned)
        .collect();
    (format!("{command} --"), options)
}

#[test]
fn commit_report_completions_match_the_help_of_each_command() {
    let mut cases = vec![
        case("bb commit report ", "list get put delete annotation"),
        case("bb commit report g", "get"),
        case("bb commit report get --co", "--commit"),
        case("bb commit report put --in", "--input"),
        case("bb commit report put --input ", "body.json"),
        case("bb commit report list --id", ""),
        case("bb commit report get --in", ""),
        case("bb commit report get --al", ""),
        case("bb commit report get --an", ""),
        case("bb commit report delete --fi", ""),
        case("bb commit report --repo widgets get --co", "--commit"),
        case("bb commit report annotation ", "list get put bulk delete"),
        case("bb commit report annotation get --an", "--annotation-id"),
        case("bb commit report annotation put --input ", "body.json"),
        case("bb commit list --output ", "table json"),
        case("bb commit get --output ", "text json"),
        case("bb commit diff --topic ", "true false"),
        case("bb commit status ", "list get view create update edit"),
    ];
    for (command, output) in [
        ("bb commit report list", "table json"),
        ("bb commit report get", "text json"),
        ("bb commit report put", "text json"),
        ("bb commit report delete", "text json"),
        ("bb commit report annotation list", "table json"),
        ("bb commit report annotation get", "text json"),
        ("bb commit report annotation put", "text json"),
        ("bb commit report annotation bulk", "text json"),
        ("bb commit report annotation delete", "text json"),
        ("bb commit comment list", "table json"),
        ("bb commit comment get", "text json"),
    ] {
        cases.push(options_case(command));
        cases.push(case(&format!("{command} --output "), output));
    }
    for command in ["bb commit list", "bb commit get", "bb commit diffstat"] {
        cases.push(options_case(command));
    }
    assert_completions(&cases);
}

#[test]
fn ref_completions_match_the_help_of_each_command() {
    let mut cases = vec![
        case("bb branch li", "list"),
        case("bb tag cr", "create"),
        case("bb tag create --me", "--message"),
        case("bb branch create --me", ""),
        case("bb branch list --ta", ""),
        case("bb branch delete --al", ""),
    ];
    for kind in ["branch", "tag"] {
        for (action, output) in [
            ("list", "table json"),
            ("get", "text json"),
            ("view", "text json"),
            ("create", "text json"),
            ("delete", "text json"),
        ] {
            let command = format!("bb {kind} {action}");
            cases.push(options_case(&command));
            cases.push(case(&format!("{command} --output "), output));
        }
    }
    assert_completions(&cases);
}

#[test]
fn runner_completions_match_the_help_of_each_command() {
    let mut cases = vec![
        case("bb pipeline runner create --cr", "--credentials-file"),
        case("bb pipeline runner create --credentials-file ", "body.json"),
        case("bb pipeline runner update --cr", ""),
    ];
    for action in ["list", "get", "create", "update", "delete"] {
        cases.push(options_case(&format!("bb pipeline runner {action}")));
    }
    assert_completions(&cases);
}

#[test]
fn key_completions_match_the_help_of_each_command() {
    let mut cases = vec![
        case("bb ssh-key ", "list get view add update edit delete"),
        case("bb ssh-key update --la", "--label"),
        options_case("bb ssh-key update"),
    ];
    for command in ["bb repo deploy-key", "bb project deploy-key"] {
        cases.push(case(&format!("{command} "), "list get view add delete"));
        cases.push(case(&format!("{command} up"), ""));
        cases.push(case(&format!("{command} ed"), ""));
        cases.push(case(&format!("{command} update --co"), ""));
        cases.push(case(&format!("{command} update --la"), ""));
    }
    for command in ["bb ssh-key", "bb repo deploy-key", "bb project deploy-key"] {
        for action in ["list", "get", "add", "delete"] {
            cases.push(options_case(&format!("{command} {action}")));
        }
    }
    assert_completions(&cases);
}

#[test]
fn global_options_before_the_action_accept_an_equals_sign() {
    let mut cases = Vec::new();
    for kind in ["branch", "tag"] {
        for option in [
            "--repo widgets",
            "--repo=widgets",
            "--repository=acme/widgets",
        ] {
            let (_, options) = options_case(&format!("bb {kind} list"));
            cases.push((format!("bb {kind} {option} list --"), options));
            cases.push(case(
                &format!("bb {kind} {option} list --output "),
                "table json",
            ));
            cases.push(case(&format!("bb {kind} {option} cr"), "create"));
        }
    }
    cases.extend([
        case("bb --profile=work tag create --me", "--message"),
        case(
            "bb branch --workspace=acme --repo=widgets list --al",
            "--all",
        ),
        case("bb commit --repo=widgets report get --co", "--commit"),
        case("bb commit report --repo=widgets put --in", "--input"),
        case("bb repo --workspace=acme list --so", "--sort"),
        case("bb webhook --repo=widgets create --ur", "--url"),
        case("bb pipeline --repo=widgets run --cu", "--custom"),
    ]);
    assert_completions(&cases);
}
