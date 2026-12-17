use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;

const TARBALL: &str = "omhl-x86_64-unknown-linux-musl.tar.gz";
const TARBALL_SHA256: &str = "omhl-x86_64-unknown-linux-musl.tar.gz.sha256";
const NO_PROJECT_DIR: (&str, &str) = ("CLAUDE_PROJECT_DIR", "");

fn hook_script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugin/hooks/omhl-hook.sh")
}

struct HookRun {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// Inicia `/bin/sh omhl-hook.sh <nome>` com o ambiente limpo e só o `PATH` dado.
fn spawn_hook(name: &str, path_dir: &Path, cwd: &Path, envs: &[(&str, &str)]) -> Child {
    spawn_script(&hook_script(), name, path_dir, cwd, envs)
}

fn spawn_script(
    script: &Path,
    name: &str,
    path_dir: &Path,
    cwd: &Path,
    envs: &[(&str, &str)],
) -> Child {
    Command::new("/bin/sh")
        .arg(script)
        .arg(name)
        .current_dir(cwd)
        .env_clear()
        .env("PATH", path_dir)
        .envs(envs.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the hook script runs")
}

fn collect(child: Child) -> HookRun {
    let output = child.wait_with_output().expect("the hook script finishes");

    HookRun {
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

fn run_hook(
    name: &str,
    path_dir: &Path,
    cwd: &Path,
    envs: &[(&str, &str)],
    stdin: &str,
) -> HookRun {
    let mut child = spawn_hook(name, path_dir, cwd, envs);
    // O script pode sair sem ler o stdin; o erro de pipe quebrado não importa.
    let _ = child
        .stdin
        .take()
        .expect("stdin is piped")
        .write_all(stdin.as_bytes());

    collect(child)
}

/// Pasta com um `omhl` falso executável como único programa do `PATH`.
fn fake_omhl(body: &str) -> TempDir {
    let bin = TempDir::new().expect("bin directory is created");
    let fake = bin.path().join("omhl");
    fs::write(&fake, format!("#!/bin/sh\n{body}")).expect("fake omhl is written");
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).expect("fake omhl is executable");

    bin
}

/// O falso devolve os argumentos e o stdin que recebeu.
const ECHO_INPUT: &str =
    "printf 'args:%s\\n' \"$*\"\nwhile IFS= read -r line; do printf 'in:%s\\n' \"$line\"; done\n";

fn run_with_fake_omhl(name: &str, body: &str, stdin: &str) -> HookRun {
    let bin = fake_omhl(body);

    run_hook(name, bin.path(), bin.path(), &[], stdin)
}

#[test]
fn it_should_pass_stdin_and_stdout_through_to_omhl_for_each_binary_hook() {
    for name in ["spec-lock", "agent-role", "session-start"] {
        let run = run_with_fake_omhl(
            name,
            &format!("{ECHO_INPUT}exit 0\n"),
            "{\"a\":1}\nsecond line\n",
        );

        assert_eq!(run.code, Some(0), "{name}");
        assert_eq!(
            run.stdout,
            format!("args:hook {name}\nin:{{\"a\":1}}\nin:second line\n"),
            "{name}"
        );
    }
}

#[test]
fn it_should_pass_stderr_through_to_omhl_for_each_binary_hook() {
    for name in ["spec-lock", "agent-role", "session-start"] {
        let run = run_with_fake_omhl(name, "echo 'err line' >&2\nexit 0\n", "");

        assert_eq!(run.code, Some(0), "{name}");
        assert_eq!(run.stderr, "err line\n", "{name}");
    }
}

#[test]
fn it_should_not_block_bash_when_omhl_does_not_know_the_hook_subcommand() {
    let run = run_with_fake_omhl("agent-role", "exit 2\n", "");

    assert_eq!(run.code, Some(1));
}

#[test]
fn it_should_block_the_edit_when_omhl_exits_with_two() {
    let run = run_with_fake_omhl("spec-lock", "exit 2\n", "");

    assert_eq!(run.code, Some(2));
}

#[test]
fn it_should_block_the_edit_when_omhl_exits_with_one() {
    let run = run_with_fake_omhl("spec-lock", "exit 1\n", "");

    assert_eq!(run.code, Some(2));
}

#[test]
fn it_should_return_the_exit_code_of_omhl_in_session_start() {
    let run = run_with_fake_omhl("session-start", "exit 7\n", "");

    assert_eq!(run.code, Some(7));
}

#[test]
fn it_should_let_the_json_denial_of_omhl_through_with_exit_zero() {
    let denial = r#"{"hookSpecificOutput":{"permissionDecision":"deny"}}"#;

    let run = run_with_fake_omhl("spec-lock", &format!("echo '{denial}'\nexit 0\n"), "");

    assert_eq!(run.code, Some(0));
    assert_eq!(run.stdout.trim_end(), denial);
}

#[test]
fn it_should_pass_stdin_and_stdout_through_to_omhl_for_the_subagent_start_hook() {
    let run = run_with_fake_omhl(
        "subagent-start",
        &format!("{ECHO_INPUT}exit 0\n"),
        "{\"a\":1}\nsecond line\n",
    );

    assert_eq!(run.code, Some(0));
    assert_eq!(
        run.stdout,
        "args:hook subagent-start\nin:{\"a\":1}\nin:second line\n"
    );
    assert!(run.stderr.is_empty(), "stderr stays empty");
}

#[test]
fn it_should_stay_silent_and_exit_zero_when_omhl_does_not_know_the_subagent_start_subcommand() {
    let run = run_with_fake_omhl(
        "subagent-start",
        "echo 'usage: omhl' >&2\necho junk\nexit 2\n",
        "",
    );

    assert_eq!(run.code, Some(0));
    assert!(run.stdout.is_empty(), "stdout stays empty");
    assert!(run.stderr.is_empty(), "stderr stays empty");
}

#[test]
fn it_should_stay_silent_and_exit_zero_for_the_subagent_start_hook_without_omhl() {
    let cwd = project(true);

    let run = run_without_omhl("subagent-start", cwd.path(), &[], "");

    assert_eq!(run.code, Some(0));
    assert!(run.stdout.is_empty(), "stdout stays empty");
    assert!(run.stderr.is_empty(), "stderr stays empty");
}

/// Pasta de projeto; com `marked` ela traz o `.omhl.toml`.
fn project(marked: bool) -> TempDir {
    let dir = TempDir::new().expect("project directory is created");
    if marked {
        fs::write(dir.path().join(".omhl.toml"), "").expect("the marker is written");
    }

    dir
}

/// Roda o hook sem `omhl` no `PATH`: o `PATH` aponta para uma pasta vazia.
fn run_without_omhl(name: &str, cwd: &Path, envs: &[(&str, &str)], stdin: &str) -> HookRun {
    let empty = TempDir::new().expect("empty path directory is created");

    run_hook(name, empty.path(), cwd, envs, stdin)
}

fn str_path(path: &Path) -> &str {
    path.to_str().expect("the path is UTF-8")
}

fn assert_denies_with_install_command(run: &HookRun) {
    let denial: Value = serde_json::from_str(&run.stdout).expect("stdout is one JSON object");
    let output = &denial["hookSpecificOutput"];

    assert_eq!(run.code, Some(0));
    assert_eq!(output["permissionDecision"], json!("deny"));
    assert!(
        output["permissionDecisionReason"]
            .as_str()
            .expect("the reason is a string")
            .contains(&format!("releases/latest/download/{TARBALL}"))
    );
}

fn assert_silent_exit_zero(run: &HookRun) {
    assert_eq!(run.code, Some(0));
    assert_eq!(run.stdout, "");
}

#[test]
fn it_should_deny_the_edit_in_a_marked_project_given_by_claude_project_dir() {
    let marked = project(true);
    let elsewhere = project(false);
    let envs = [("CLAUDE_PROJECT_DIR", str_path(marked.path()))];

    let run = run_without_omhl("spec-lock", elsewhere.path(), &envs, "{}\n");

    assert_denies_with_install_command(&run);
}

#[test]
fn it_should_deny_the_edit_in_a_marked_project_given_by_the_stdin_cwd() {
    let marked = project(true);
    let elsewhere = project(false);
    let stdin = format!(
        "{{\"hook_event_name\":\"PreToolUse\",\"cwd\":\"{}\"}}\n",
        marked.path().display()
    );

    let run = run_without_omhl("spec-lock", elsewhere.path(), &[NO_PROJECT_DIR], &stdin);

    assert_denies_with_install_command(&run);
}

#[test]
fn it_should_accept_a_last_stdin_line_without_a_line_break() {
    let marked = project(true);
    let elsewhere = project(false);
    let stdin = format!("{{\"cwd\":\"{}\"}}", marked.path().display());

    let run = run_without_omhl("spec-lock", elsewhere.path(), &[NO_PROJECT_DIR], &stdin);

    assert_denies_with_install_command(&run);
}

#[test]
fn it_should_deny_the_edit_in_a_marked_project_given_by_pwd() {
    let marked = project(true);

    let run = run_without_omhl("spec-lock", marked.path(), &[NO_PROJECT_DIR], "{}\n");

    assert_denies_with_install_command(&run);
}

#[test]
fn it_should_find_the_marker_in_an_ancestor_of_the_project_directory() {
    let marked = project(true);
    let nested = marked.path().join("crates/inner");
    fs::create_dir_all(&nested).expect("nested directory is created");
    let envs = [("CLAUDE_PROJECT_DIR", str_path(&nested))];

    let run = run_without_omhl("spec-lock", &nested, &envs, "{}\n");

    assert_denies_with_install_command(&run);
}

#[test]
fn it_should_let_the_edit_through_in_a_project_without_a_marker() {
    let unmarked = project(false);
    let envs = [("CLAUDE_PROJECT_DIR", str_path(unmarked.path()))];

    let run = run_without_omhl("spec-lock", unmarked.path(), &envs, "{}\n");

    assert_silent_exit_zero(&run);
}

#[test]
fn it_should_ignore_a_marker_found_only_under_an_omhl_directory() {
    let unmarked = project(false);
    let omhl_dir = unmarked.path().join(".omhl");
    fs::create_dir_all(&omhl_dir).expect(".omhl is created");
    fs::write(omhl_dir.join(".omhl.toml"), "").expect("the nested marker is written");

    for dir in [unmarked.path(), omhl_dir.as_path()] {
        let envs = [("CLAUDE_PROJECT_DIR", str_path(dir))];

        let run = run_without_omhl("spec-lock", dir, &envs, "{}\n");

        assert_silent_exit_zero(&run);
    }
}

#[test]
fn it_should_fall_back_to_pwd_when_the_stdin_cwd_is_not_a_plain_absolute_path() {
    let marked = project(true);
    let unmarked = project(false);
    let with_backslash = format!("{{\"cwd\":\"{}/sub\\\\x\"}}\n", marked.path().display());

    for stdin in [
        with_backslash.as_str(),
        "{\"cwd\": \"rel/path\"}\n",
        "{\"tool_name\":\"Edit\"}\n",
    ] {
        let run = run_without_omhl("spec-lock", unmarked.path(), &[NO_PROJECT_DIR], stdin);

        assert_silent_exit_zero(&run);
    }
}

#[test]
fn it_should_not_read_the_stdin_when_claude_project_dir_is_set() {
    let unmarked = project(false);
    let empty = TempDir::new().expect("empty path directory is created");
    let envs = [("CLAUDE_PROJECT_DIR", str_path(unmarked.path()))];
    let mut child = spawn_hook("spec-lock", empty.path(), unmarked.path(), &envs);
    let open_stdin = child.stdin.take().expect("stdin is piped");
    let deadline = Instant::now() + Duration::from_secs(5);

    while child.try_wait().expect("the child is polled").is_none() {
        if Instant::now() > deadline {
            child.kill().expect("the stuck child is killed");
            panic!("the hook script waits for the stdin");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(open_stdin);

    assert_silent_exit_zero(&collect(child));
}

#[test]
fn it_should_stay_silent_in_agent_role_and_session_start_without_omhl() {
    for name in ["agent-role", "session-start"] {
        for marked in [true, false] {
            let dir = project(marked);
            let envs = [("CLAUDE_PROJECT_DIR", str_path(dir.path()))];

            let run = run_without_omhl(name, dir.path(), &envs, "{}\n");

            assert_eq!(run.code, Some(0), "{name} marked={marked}");
            assert_eq!(run.stdout, "", "{name} marked={marked}");
            assert_eq!(run.stderr, "", "{name} marked={marked}");
        }
    }
}

fn dir_entries(path: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(path)
        .expect("the directory is readable")
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();

    names
}

#[test]
fn it_should_warn_that_omhl_is_missing_on_every_session_in_any_project() {
    for marked in [true, false] {
        let dir = project(marked);
        let home = TempDir::new().expect("home directory is created");
        let tmp = TempDir::new().expect("tmp directory is created");
        let envs = [
            ("CLAUDE_PROJECT_DIR", str_path(dir.path())),
            ("HOME", str_path(home.path())),
            ("TMPDIR", str_path(tmp.path())),
        ];
        let project_before = dir_entries(dir.path());

        let first = run_without_omhl("version-check", dir.path(), &envs, "{}\n");
        let second = run_without_omhl("version-check", dir.path(), &envs, "{}\n");

        let warning: Value =
            serde_json::from_str(&first.stdout).expect("stdout is one JSON object");
        let message = warning["systemMessage"]
            .as_str()
            .expect("systemMessage is a string");
        let context = warning["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .expect("additionalContext is a string");
        assert_eq!(first.code, Some(0), "marked={marked}");
        assert_eq!(message, context, "marked={marked}");
        assert_eq!(
            warning["hookSpecificOutput"]["hookEventName"],
            json!("SessionStart"),
            "marked={marked}"
        );
        for expected in [
            TARBALL,
            TARBALL_SHA256,
            "~/.local/bin",
            "Linux x86_64",
            "[ \"$(uname -sm)\" = \"Linux x86_64\" ]",
            "cargo build --release",
        ] {
            assert!(message.contains(expected), "marked={marked}: {expected}");
        }
        assert_eq!(second.stdout, first.stdout, "marked={marked}");
        assert!(dir_entries(home.path()).is_empty(), "marked={marked}");
        assert!(dir_entries(tmp.path()).is_empty(), "marked={marked}");
        assert_eq!(dir_entries(dir.path()), project_before, "marked={marked}");
    }
}

/// Roda `version-check` numa cópia do script com o mínimo dado, para não tocar o arquivo do repositório.
fn run_version_check(min: Option<&str>, fake_body: &str) -> HookRun {
    let plugin_dir = TempDir::new().expect("plugin directory is created");
    let script = plugin_dir.path().join("omhl-hook.sh");
    fs::copy(hook_script(), &script).expect("the hook script is copied");
    if let Some(min) = min {
        fs::write(plugin_dir.path().join("min-omhl-version"), min).expect("the minimum is written");
    }
    let bin = fake_omhl(fake_body);

    let mut child = spawn_script(&script, "version-check", bin.path(), bin.path(), &[]);
    drop(child.stdin.take());

    collect(child)
}

fn says(version: &str) -> String {
    format!("echo 'omhl {version}'\n")
}

fn assert_update_warning(run: &HookRun, found: &str, min: &str) {
    let warning: Value = serde_json::from_str(&run.stdout).expect("stdout is one JSON object");
    let message = warning["systemMessage"]
        .as_str()
        .expect("systemMessage is a string");
    let context = warning["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .expect("additionalContext is a string");
    assert_eq!(run.code, Some(0), "{found} < {min}");
    assert_eq!(message, context, "{found} < {min}");
    assert_eq!(
        warning["hookSpecificOutput"]["hookEventName"],
        json!("SessionStart")
    );
    for expected in [found, min, TARBALL, TARBALL_SHA256, "~/.local/bin"] {
        assert!(message.contains(expected), "{found} < {min}: {expected}");
    }
}

#[test]
fn it_should_warn_when_omhl_is_older_than_the_minimum() {
    let cases = [
        ("0.2.0", "0.1.0"),
        ("0.2.0", "0.1.9"),
        ("0.2.0", "0.1.10-dev"),
        ("0.2.1", "0.2.0"),
        ("1.0.0", "0.9.9"),
    ];

    for (min, found) in cases {
        let run = run_version_check(Some(min), &says(found));

        assert_update_warning(&run, found, min);
    }
}

#[test]
fn it_should_tell_the_person_and_the_agent_the_version_and_the_commit_of_an_experimental_omhl() {
    let run = run_version_check(Some("0.5.0"), &says("0.5.0-e+ee40e10"));

    let notice = "oh-my-hexflow experimental: omhl 0.5.0-e, develop commit ee40e10";
    let output: Value = serde_json::from_str(&run.stdout).expect("stdout is one JSON object");
    assert_eq!(
        output,
        json!({
            "systemMessage": notice,
            "hookSpecificOutput": {
                "hookEventName": "SessionStart",
                "additionalContext": notice,
            },
        })
    );
}

#[test]
fn it_should_stay_silent_when_omhl_is_as_new_as_the_minimum() {
    let cases = [
        ("0.2.0", "0.2.0"),
        ("0.2.0", "0.2.0-rc.1"),
        ("0.2.0", "0.10.0"),
        ("0.2.0", "1.0.0"),
        ("0.2.1", "0.2.1"),
    ];

    for (min, found) in cases {
        let run = run_version_check(Some(min), &says(found));

        assert_eq!(run.code, Some(0), "{found} >= {min}");
        assert_eq!(run.stdout, "", "{found} >= {min}");
    }
}

#[test]
fn it_should_stay_silent_when_the_version_or_the_minimum_cannot_be_read() {
    let cases = [
        (Some("0.2.0\n"), "exit 1\n"),
        (Some("0.2.0\n"), "echo banana\n"),
        (Some("0.2.0\n"), "echo 'omhl 0.1'\n"),
        (Some("0.2.0\n"), "echo 'omhl 0.x.0'\n"),
        (None, "echo 'omhl 0.1.0'\n"),
        (Some("abc\n"), "echo 'omhl 0.1.0'\n"),
    ];

    for (min, fake_body) in cases {
        let run = run_version_check(min, fake_body);

        assert_eq!(run.code, Some(0), "{min:?} {fake_body}");
        assert_eq!(run.stdout, "", "{min:?} {fake_body}");
    }
}

const NEW_HOOK_NAMES: [&str; 4] = [
    "branch-birth",
    "command-guard",
    "mcp-merge-guard",
    "mcp-write-warning",
];

#[test]
fn it_should_stay_silent_and_exit_zero_for_each_new_hook_without_omhl() {
    for name in NEW_HOOK_NAMES {
        for marked in [true, false] {
            let dir = project(marked);
            let envs = [("CLAUDE_PROJECT_DIR", str_path(dir.path()))];

            let run = run_without_omhl(name, dir.path(), &envs, "{}\n");

            assert_eq!(run.code, Some(0), "{name} marked={marked}");
            assert_eq!(run.stdout, "", "{name} marked={marked}");
            assert_eq!(run.stderr, "", "{name} marked={marked}");
        }
    }
}

// CA-007: o script com um `omhl` falso

#[test]
fn it_should_block_the_mcp_merge_when_omhl_fails() {
    let run = run_with_fake_omhl("mcp-merge-guard", "exit 1\n", "");

    assert_eq!(run.code, Some(2));
}

#[test]
fn it_should_show_the_stderr_of_omhl_when_the_mcp_merge_guard_fails() {
    let run = run_with_fake_omhl("mcp-merge-guard", "echo 'omhl broke' >&2\nexit 1\n", "");

    assert!(run.stderr.contains("omhl broke"), "stderr: {}", run.stderr);
}

#[test]
fn it_should_exit_one_without_blocking_for_the_other_new_hooks_when_omhl_fails() {
    for name in ["branch-birth", "command-guard", "mcp-write-warning"] {
        let run = run_with_fake_omhl(name, "exit 1\n", "");

        assert_eq!(run.code, Some(1), "{name}");
    }
}

/// Um `omhl` anterior ao int1: não conhece o subcomando e sai 2, como o clap.
const UNKNOWN_SUBCOMMAND: &str = "echo \"error: unrecognized subcommand 'x'\" >&2\nexit 2\n";

#[test]
fn it_should_block_the_mcp_merge_when_omhl_does_not_know_the_new_subcommand() {
    let run = run_with_fake_omhl("mcp-merge-guard", UNKNOWN_SUBCOMMAND, "");

    assert_eq!(run.code, Some(2));
}

#[test]
fn it_should_exit_one_without_blocking_for_the_other_new_hooks_when_omhl_does_not_know_the_subcommand()
 {
    for name in ["command-guard", "branch-birth", "mcp-write-warning"] {
        let run = run_with_fake_omhl(name, UNKNOWN_SUBCOMMAND, "");

        assert_eq!(run.code, Some(1), "{name}");
    }
}

#[test]
fn it_should_pass_stdin_and_stdout_through_to_omhl_for_each_new_hook() {
    for name in NEW_HOOK_NAMES {
        let run = run_with_fake_omhl(name, &format!("{ECHO_INPUT}exit 0\n"), "{\"a\":1}\n");

        assert_eq!(run.code, Some(0), "{name}");
        assert_eq!(
            run.stdout,
            format!("args:hook {name}\nin:{{\"a\":1}}\n"),
            "{name}"
        );
    }
}

#[test]
fn it_should_keep_the_exit_mappings_of_agent_role_and_spec_lock_when_omhl_fails() {
    let agent_role = run_with_fake_omhl("agent-role", "exit 1\n", "");
    let spec_lock = run_with_fake_omhl("spec-lock", "exit 1\n", "");

    assert_eq!((agent_role.code, spec_lock.code), (Some(1), Some(2)));
}

// CA-011 do merge-and-release-guards: o job de ci antes da release
