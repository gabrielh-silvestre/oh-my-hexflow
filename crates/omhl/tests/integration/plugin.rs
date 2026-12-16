use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;

fn plugin_file(relative: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugin")
        .join(relative);
    let text = fs::read_to_string(&path).expect("the plugin file is readable");

    serde_json::from_str(&text).expect("the plugin file is valid JSON")
}

#[test]
fn it_should_declare_the_plugin_name_and_the_cargo_version() {
    let manifest = plugin_file(".claude-plugin/plugin.json");

    assert_eq!(manifest["name"], json!("oh-my-hexflow"));
    assert_eq!(manifest["version"], json!(env!("CARGO_PKG_VERSION")));
}

fn marketplace_entry() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.claude-plugin/marketplace.json");
    let text = fs::read_to_string(&path).expect("the marketplace file is readable");
    let marketplace: Value = serde_json::from_str(&text).expect("the marketplace is valid JSON");

    marketplace["plugins"][0].clone()
}

#[test]
fn it_should_name_the_marketplace_entry_after_the_plugin_manifest() {
    let manifest = plugin_file(".claude-plugin/plugin.json");

    assert_eq!(marketplace_entry()["name"], manifest["name"]);
}

#[test]
fn it_should_point_the_marketplace_entry_source_to_the_plugin_directory() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = marketplace_entry()["source"]
        .as_str()
        .expect("the source is a path string")
        .to_owned();

    assert_eq!(
        root.join(source).canonicalize().unwrap(),
        root.join("plugin").canonicalize().unwrap()
    );
}

#[test]
fn it_should_omit_the_marketplace_entry_version_or_repeat_the_plugin_manifest_one() {
    let manifest = plugin_file(".claude-plugin/plugin.json");
    let entry = marketplace_entry();

    assert!(entry.get("version").is_none() || entry["version"] == manifest["version"]);
}

const PLUGIN_ROOT_ARG: &str = "${CLAUDE_PLUGIN_ROOT}/hooks/omhl-hook.sh";
const TARBALL: &str = "omhl-x86_64-unknown-linux-musl.tar.gz";
const TARBALL_SHA256: &str = "omhl-x86_64-unknown-linux-musl.tar.gz.sha256";
const HOOK_NAMES: [&str; 5] = [
    "spec-lock",
    "agent-role",
    "session-start",
    "version-check",
    "subagent-start",
];
const NO_PROJECT_DIR: (&str, &str) = ("CLAUDE_PROJECT_DIR", "");

/// A entrada de hook (de qualquer evento) cujo segundo argumento é o nome do hook.
fn entry_for<'a>(hooks: &'a Value, name: &str) -> &'a Value {
    hooks["hooks"]
        .as_object()
        .expect("hooks is an object")
        .values()
        .flat_map(|groups| groups.as_array().expect("an event is a list"))
        .flat_map(|group| group["hooks"].as_array().expect("a group has hooks"))
        .find(|entry| entry["args"][1] == json!(name))
        .unwrap_or_else(|| panic!("no hook entry for {name}"))
}

fn event_group<'a>(hooks: &'a Value, event: &str, matcher: &str) -> &'a Value {
    hooks["hooks"][event]
        .as_array()
        .and_then(|groups| {
            groups
                .iter()
                .find(|group| group["matcher"] == json!(matcher))
        })
        .unwrap_or_else(|| panic!("{event} has no group for {matcher}"))
}

#[test]
fn it_should_wire_the_five_hooks_in_exec_form_through_the_hook_script() {
    let hooks = plugin_file("hooks/hooks.json");

    for name in HOOK_NAMES {
        let entry = entry_for(&hooks, name);

        assert_eq!(entry["command"], json!("sh"), "{name}");
        assert_eq!(entry["args"], json!([PLUGIN_ROOT_ARG, name]), "{name}");
    }
}

#[test]
fn it_should_not_chain_any_hook_command_with_a_shell_operator() {
    let hooks = plugin_file("hooks/hooks.json");

    for name in HOOK_NAMES {
        let command = entry_for(&hooks, name)["command"].as_str().unwrap();

        assert!(!command.contains("||"), "{name}: {command}");
    }
}

#[test]
fn it_should_run_the_version_check_beside_the_session_start_hook_on_every_session_event() {
    let hooks = plugin_file("hooks/hooks.json");

    let group = event_group(&hooks, "SessionStart", "startup|resume|clear|compact|fork");

    assert_eq!(group["hooks"][0]["args"][1], json!("session-start"));
    assert_eq!(group["hooks"][0]["timeout"], json!(15));
    assert_eq!(group["hooks"][1]["args"][1], json!("version-check"));
    assert_eq!(group["hooks"][1]["timeout"], json!(5));
}

#[test]
fn it_should_keep_the_pre_tool_use_matchers_and_timeouts() {
    let hooks = plugin_file("hooks/hooks.json");

    let spec_lock = event_group(&hooks, "PreToolUse", "Edit|Write|MultiEdit");
    let agent_role = event_group(&hooks, "PreToolUse", "Bash|Monitor|Agent|Task");

    assert_eq!(spec_lock["hooks"][0]["timeout"], json!(10));
    assert_eq!(agent_role["hooks"][0]["timeout"], json!(10));
}

#[test]
fn it_should_ship_the_hook_script_the_hooks_point_to() {
    assert!(hook_script().is_file());
}

#[test]
fn it_should_wire_the_agent_role_hook_beside_the_spec_lock_hook_and_the_three_new_pre_tool_use_hooks()
 {
    let hooks = plugin_file("hooks/hooks.json");

    let matchers: Vec<&Value> = hooks["hooks"]["PreToolUse"]
        .as_array()
        .expect("PreToolUse is a list")
        .iter()
        .map(|entry| &entry["matcher"])
        .collect();

    assert_eq!(
        matchers,
        [
            &json!("Edit|Write|MultiEdit"),
            &json!("Bash|Monitor|Agent|Task"),
            &json!("Bash"),
            &json!(MERGE_MATCHER),
            &json!(WRITE_MATCHER),
        ]
    );
}

#[test]
fn it_should_wire_the_subagent_start_hook_for_the_plugin_agents_with_a_ten_second_timeout() {
    let hooks = plugin_file("hooks/hooks.json");

    let group = event_group(&hooks, "SubagentStart", "^oh-my-hexflow:");

    assert_eq!(group["hooks"][0]["type"], json!("command"));
    assert_eq!(group["hooks"][0]["command"], json!("sh"));
    assert_eq!(group["hooks"][0]["args"][1], json!("subagent-start"));
    assert_eq!(group["hooks"][0]["timeout"], json!(10));
}

fn is_wrapped_hook(entry: &Value) -> bool {
    entry.get("command").and_then(Value::as_str) == Some("sh")
        && entry
            .get("args")
            .and_then(Value::as_array)
            .and_then(|args| args.first())
            .and_then(Value::as_str)
            == Some(PLUGIN_ROOT_ARG)
}

fn violation_message(event: &str, group: usize, entry_index: usize, entry: &Value) -> String {
    let compact = serde_json::to_string(entry).expect("entry serializes");

    format!(
        "hook {event}[{group}].hooks[{entry_index}] does not run through omhl-hook.sh: {compact}. Every plugin hook runs as sh {PLUGIN_ROOT_ARG} <name>, because omhl-hook.sh exits cleanly when omhl is absent and a direct omhl call would fail the hook."
    )
}

fn with_planted_pre_tool_use_entry(entry: &Value) -> (Value, usize) {
    let mut hooks = plugin_file("hooks/hooks.json");
    let pre_tool_use = hooks["hooks"]["PreToolUse"]
        .as_array_mut()
        .expect("PreToolUse is a list");
    let group_index = pre_tool_use.len();
    pre_tool_use.push(json!({ "matcher": "Bash", "hooks": [entry] }));

    (hooks, group_index)
}

fn wrapper_violations(hooks: &Value) -> Vec<String> {
    let mut violations = Vec::new();
    let events = hooks["hooks"].as_object().expect("hooks is an object");

    for (event, groups) in events {
        let groups = groups.as_array().expect("an event is a list");
        for (g, group) in groups.iter().enumerate() {
            let entries = group["hooks"].as_array().expect("a group has hooks");
            for (h, entry) in entries.iter().enumerate() {
                if !is_wrapped_hook(entry) {
                    violations.push(violation_message(event, g, h, entry));
                }
            }
        }
    }

    violations
}

#[test]
fn it_should_run_every_shipped_hook_entry_through_the_sh_wrapper() {
    let hooks = plugin_file("hooks/hooks.json");

    let violations = wrapper_violations(&hooks);

    assert_eq!(violations, Vec::<String>::new());
}

#[test]
fn it_should_refuse_a_planted_hook_entry_that_calls_omhl_directly() {
    let planted_entry = json!({
        "type": "command",
        "command": "omhl",
        "args": ["hook", "planted"],
        "timeout": 5
    });
    let (hooks, group_index) = with_planted_pre_tool_use_entry(&planted_entry);
    let expected = violation_message("PreToolUse", group_index, 0, &planted_entry);

    let violations = wrapper_violations(&hooks);

    assert_eq!(violations, vec![expected]);
}

#[test]
fn it_should_refuse_a_planted_sh_entry_that_skips_the_wrapper() {
    let planted_entry = json!({
        "type": "command",
        "command": "sh",
        "args": ["-c", "omhl hook planted"]
    });
    let (hooks, group_index) = with_planted_pre_tool_use_entry(&planted_entry);
    let expected = violation_message("PreToolUse", group_index, 0, &planted_entry);

    let violations = wrapper_violations(&hooks);

    assert_eq!(violations, vec![expected]);
}

#[test]
fn it_should_declare_an_optional_text_language_option() {
    let manifest = plugin_file(".claude-plugin/plugin.json");

    let option = &manifest["userConfig"]["language"];

    assert_eq!(option["type"], json!("string"));
    assert!(
        option["title"]
            .as_str()
            .is_some_and(|title| !title.is_empty())
    );
    assert!(
        option["description"]
            .as_str()
            .is_some_and(|text| !text.is_empty())
    );
    assert!(
        option
            .get("required")
            .is_none_or(|required| required == &json!(false))
    );
}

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

/// Aceita só uma linha `X.Y.Z` que não passe da versão do Cargo.
fn min_version_is_valid(content: &str, cargo_version: &str) -> bool {
    let parse = |text: &str| -> Option<[u64; 3]> {
        let parts: Vec<&str> = text.split('.').collect();
        let [major, minor, patch] = parts[..] else {
            return None;
        };
        let digits = |part: &str| {
            part.bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| part.parse().ok())
                .flatten()
        };
        Some([digits(major)?, digits(minor)?, digits(patch)?])
    };
    let line = content.strip_suffix('\n').unwrap_or(content);

    match (parse(line), parse(cargo_version)) {
        (Some(min), Some(cargo)) => min <= cargo,
        _ => false,
    }
}

#[test]
fn it_should_declare_the_minimum_as_one_line_equal_to_zero_five_zero_within_the_cargo_version() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugin/hooks/min-omhl-version");
    let content = fs::read_to_string(path).expect("the minimum is readable");

    assert_eq!(content, "0.5.0\n");
    assert!(min_version_is_valid(&content, env!("CARGO_PKG_VERSION")));
}

#[test]
fn it_should_keep_the_minimum_equal_to_the_workspace_version() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugin/hooks/min-omhl-version");
    let content = fs::read_to_string(path).expect("the minimum is readable");

    assert_eq!(content, format!("{}\n", env!("CARGO_PKG_VERSION")));
}

#[test]
fn it_should_refuse_a_minimum_above_the_cargo_version_and_malformed_files() {
    assert!(!min_version_is_valid("0.1.1\n", "0.1.0"));
    assert!(min_version_is_valid("0.1.0\n", "0.1.0"));
    assert!(min_version_is_valid("0.0.9\n", "0.1.0"));
    assert!(!min_version_is_valid("0.2\n", "0.2.0"));
    assert!(!min_version_is_valid("0.1.0\n0.1.0\n", "0.2.0"));
}

#[test]
fn it_should_keep_the_git_budget_of_the_spec_lock_plus_two_seconds_under_the_hook_timeout() {
    let hooks = plugin_file("hooks/hooks.json");
    let timeout = entry_for(&hooks, "spec-lock")["timeout"]
        .as_u64()
        .expect("the timeout is a number");

    let budget = omhl::ports::git::SPEC_LOCK_GIT_BUDGET + Duration::from_secs(2);

    assert!(budget < Duration::from_secs(timeout), "budget {budget:?}");
}

#[test]
fn it_should_not_start_the_mcp_server() {
    let mcp_json = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugin/.mcp.json");

    let manifest = plugin_file(".claude-plugin/plugin.json");

    assert!(!mcp_json.exists());
    assert!(manifest.get("mcpServers").is_none());
}

fn repo_text(relative: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative);

    fs::read_to_string(&path).unwrap_or_else(|_| panic!("{relative} is readable"))
}

fn position(text: &str, needle: &str) -> usize {
    text.find(needle)
        .unwrap_or_else(|| panic!("`{needle}` is missing"))
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Lines of one workflow job, from the id line through the step block.
fn workflow_job<'a>(workflow: &'a str, job_id: &str) -> &'a str {
    let marker = format!("\n  {job_id}:");
    let after_marker = position(workflow, &marker) + marker.len();
    let rest = &workflow[after_marker..];
    let end = rest
        .match_indices("\n  ")
        .find_map(|(idx, _)| {
            let line = rest[idx + 3..].lines().next().unwrap_or("");
            if line.ends_with(':')
                && !line.contains(' ')
                && line
                    .chars()
                    .filter(|c| *c != ':')
                    .all(|c| c.is_ascii_alphanumeric() || c == '-')
            {
                Some(idx)
            } else {
                None
            }
        })
        .unwrap_or(rest.len());
    &rest[..end]
}

fn workflow_job_ids(workflow: &str) -> Vec<&str> {
    let jobs_start = position(workflow, "\njobs:\n") + "\njobs:\n".len();
    workflow[jobs_start..]
        .lines()
        .filter_map(|line| {
            if !line.starts_with("  ") || line.starts_with("    ") {
                return None;
            }
            let id = line.trim().strip_suffix(':')?;
            (!id.is_empty()).then_some(id)
        })
        .collect()
}

fn job_has_directive(job_body: &str, key: &str) -> bool {
    let prefix = format!("    {key}:");
    job_body
        .lines()
        .any(|line| line == prefix || line.starts_with(&format!("{prefix} ")))
}

struct BashRun {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn run_bash_script(script: &str, args: &[&str], cwd: &Path, path_dir: Option<&Path>) -> BashRun {
    run_bash_script_with_env(script, args, cwd, path_dir, &[])
}

fn run_bash_script_with_env(
    script: &str,
    args: &[&str],
    cwd: &Path,
    path_dir: Option<&Path>,
    extra_env: &[(&str, &str)],
) -> BashRun {
    let mut command = Command::new("bash");
    command
        .arg(repo_root().join(script))
        .args(args)
        .current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = path_dir {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let merged = format!("{}:{}", dir.display(), path.to_string_lossy());
        command.env("PATH", merged);
    }
    for (key, value) in extra_env {
        command.env(key, value);
    }
    let output = command.output().expect("the script runs");
    BashRun {
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

fn write_executable(path: &Path, body: &str) {
    fs::write(
        path,
        format!("#!/usr/bin/env bash\nset -euo pipefail\n{body}"),
    )
    .expect("script body is written");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("script is executable");
}

fn workspace_cargo_toml(version: &str) -> String {
    format!("[workspace.package]\nversion = \"{version}\"\n")
}

fn write_cargo_version(work: &Path, version: &str) {
    fs::write(work.join("Cargo.toml"), workspace_cargo_toml(version)).expect("cargo.toml");
}

fn write_ls_remote(work: &Path, exit_code: &str, output: Option<&str>) {
    fs::write(work.join("git-ls-remote.ec"), exit_code).expect("ls-remote ec");
    if let Some(out) = output {
        fs::write(work.join("git-ls-remote.out"), out).expect("ls-remote out");
    }
}

fn gh_slurp_pages(pages: &[&str]) -> String {
    let inner: Vec<String> = pages.iter().map(|page| format!("[{page}]")).collect();
    format!("[{}]", inner.join(","))
}

fn write_gh_releases_slurp(work: &Path, json: &str) {
    fs::write(work.join("gh-releases.json"), json).expect("releases json");
}

fn combined_output(run: &BashRun) -> String {
    format!("{}{}", run.stdout, run.stderr)
}

const GH_LIST_RELEASES_LOG: &str = "api --paginate --slurp repos/owner/repo/releases\n";

const RELEASES_JSON_UNREADABLE_RELEASE_STATE: &str =
    "::error::release state unknown, releases JSON cannot be read\n";

fn run_coverage_proof(list_body: &str, log_body: &str, allow_empty: bool) -> BashRun {
    let work = TempDir::new().expect("work dir");
    let list = work.path().join("list.txt");
    let log = work.path().join("log.txt");
    fs::write(&list, list_body).expect("list");
    fs::write(&log, log_body).expect("log");
    let log_path = log.to_str().expect("log path");
    let list_path = list.to_str().expect("list path");
    if allow_empty {
        run_bash_script(
            ".github/scripts/coverage-proof.sh",
            &["--allow-empty", log_path, list_path],
            work.path(),
            None,
        )
    } else {
        run_bash_script(
            ".github/scripts/coverage-proof.sh",
            &[log_path, list_path],
            work.path(),
            None,
        )
    }
}

fn release_state_dirs(version: &str) -> (TempDir, TempDir) {
    let work = TempDir::new().expect("work dir");
    let bin = TempDir::new().expect("bin dir");
    write_cargo_version(work.path(), version);
    (work, bin)
}

fn install_fake_git(bin_dir: &Path, work: &Path, rev_parse_sha: &str) {
    let log = work.join("git.log");
    let rev_out = work.join("git-rev-parse.out");
    fs::write(&rev_out, rev_parse_sha).expect("rev-parse output");
    let body = format!(
        r#"
log="{}"
rev_out="{}"
ls_ec="{}"
ls_out="{}"
printf '%s\n' "$@" >> "$log"
if [[ "${{1:-}}" == "rev-parse" ]]; then
  cat "$rev_out"
  exit 0
fi
if [[ "${{1:-}}" == "ls-remote" ]]; then
  [[ -f "$ls_out" ]] && cat "$ls_out"
  exit "$(tr -d '[:space:]' < "$ls_ec")"
fi
echo "unexpected git invocation: $*" >&2
exit 1
"#,
        log.display(),
        rev_out.display(),
        work.join("git-ls-remote.ec").display(),
        work.join("git-ls-remote.out").display(),
    );
    write_executable(&bin_dir.join("git"), &body);
}

fn install_fake_gh(bin_dir: &Path, work: &Path) {
    let log = work.join("gh.log");
    let body = format!(
        r#"
log="{}"
releases="{}"
fail_list="{}"
fail_delete="{}"
echo "$*" >> "$log"
if [[ "$1" == "api" && "$2" == "-X" && "$3" == "DELETE" ]]; then
  [[ -f "$fail_delete" ]] && exit 1
  exit 0
fi
if [[ "$1" == "api" ]]; then
  [[ -f "$fail_list" ]] && exit 1
  if [[ -f "$releases" ]]; then
    cat "$releases"
    exit 0
  fi
  exit 1
fi
exit 1
"#,
        log.display(),
        work.join("gh-releases.json").display(),
        work.join("gh-list-fail").display(),
        work.join("gh-delete-fail").display(),
    );
    write_executable(&bin_dir.join("gh"), &body);
}

fn tool_log(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn run_release_state(work: &Path, bin: &Path) -> (BashRun, PathBuf) {
    let output = work.join("github_output");
    let run = run_bash_script_with_env(
        ".github/scripts/release-state.sh",
        &[],
        work,
        Some(bin),
        &[
            ("GITHUB_REPOSITORY", "owner/repo"),
            (
                "GITHUB_OUTPUT",
                output
                    .to_str()
                    .expect("the github output path is valid utf-8"),
            ),
        ],
    );
    (run, output)
}

fn run_remove_draft_releases(work: &Path, bin: &Path, tag: &str) -> BashRun {
    run_bash_script_with_env(
        ".github/scripts/remove-draft-releases.sh",
        &[tag],
        work,
        Some(bin),
        &[("GITHUB_REPOSITORY", "owner/repo")],
    )
}

const HEAD_SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER_SHA: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn fake_cargo(body: &str) -> TempDir {
    let bin = TempDir::new().expect("bin directory is created");
    let fake = bin.path().join("cargo");
    fs::write(&fake, format!("#!/bin/sh\n{body}")).expect("fake cargo is written");
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755))
        .expect("fake cargo is executable");
    bin
}

fn fake_cargo_with_metadata(packages: &Value) -> TempDir {
    let json_body =
        serde_json::to_string(&json!({ "packages": packages })).expect("metadata json serializes");
    let body = format!("cat <<'CARGO_METADATA_EOF'\n{json_body}\nCARGO_METADATA_EOF\n");
    fake_cargo(&body)
}

#[test]
fn it_should_name_both_release_files_in_the_workflow_the_readme_and_the_hook() {
    let sources = [
        repo_text(".github/workflows/release.yml"),
        repo_text("README.md"),
        repo_text("plugin/hooks/omhl-hook.sh"),
    ];

    for text in &sources {
        assert!(text.contains(TARBALL_SHA256), "missing {TARBALL_SHA256}");
        assert!(text.contains(TARBALL), "missing {TARBALL}");
    }
}

#[test]
fn it_should_build_the_release_as_a_cold_locked_musl_binary_within_thirty_minutes() {
    let workflow = repo_text(".github/workflows/release.yml");
    let release_job = workflow_job(&workflow, "release");
    let timeout: u32 = release_job
        .lines()
        .find_map(|line| line.trim().strip_prefix("timeout-minutes:"))
        .expect("the job has a timeout")
        .trim()
        .parse()
        .expect("the timeout is a number");

    assert!(release_job.contains("x86_64-unknown-linux-musl"));
    assert!(release_job.contains("musl-tools"));
    assert!(release_job.contains("--locked"));
    assert!(timeout >= 30, "timeout {timeout}");
    assert!(!release_job.contains("rust-cache"));
}

#[test]
fn it_should_reject_a_non_semver_workspace_version_before_querying_the_remote_tag() {
    let script = repo_text(".github/scripts/release-state.sh");

    assert!(position(&script, "^[0-9]+\\.[0-9]+\\.[0-9]+$") < position(&script, "git ls-remote"));
}

#[test]
fn it_should_create_the_release_once_after_the_checks_with_both_files_and_no_upload() {
    let workflow = repo_text(".github/workflows/release.yml");
    let create = position(&workflow, "gh release create");
    let create_run = {
        let slice = &workflow[create..];
        let end = slice.find("\n      - name:").unwrap_or(slice.len());
        &slice[..end]
    };

    assert_eq!(workflow.matches("gh release create").count(), 1);
    assert!(!workflow.contains("gh release upload"));
    assert!(position(&workflow, "statically linked") < create);
    assert!(position(&workflow, "--version") < create);
    assert!(position(&workflow, "tar -czf") < create);
    assert!(position(&workflow, "sha256sum") < create);
    assert!(create_run.contains(TARBALL));
    assert!(create_run.contains(TARBALL_SHA256));
    assert!(create_run.contains("--verify-tag"));
}

/// O texto de `heading` até o próximo título de qualquer nível.
fn section<'a>(text: &'a str, heading: &str) -> &'a str {
    let start = position(text, heading) + heading.len();
    let rest = &text[start..];
    let end = rest.find("\n#").unwrap_or(rest.len());

    &rest[..end]
}

#[test]
fn it_should_list_each_requirement_under_its_own_readme_heading() {
    let readme = repo_text("README.md");
    let expected: [(&str, &[&str]); 3] = [
        ("### Obrigatório", &["2.31", "POSIX", "XDG_DATA_HOME"]),
        ("### Só para compilar do fonte", &["rust-toolchain.toml"]),
        ("### Opcional", &["Worktrunk", "GitHub"]),
    ];

    for (heading, terms) in expected {
        let list = section(&readme, heading);

        for term in terms {
            assert!(list.contains(term), "`{term}` is missing under {heading}");
        }
    }
}

#[test]
fn it_should_show_the_release_files_before_the_source_build_in_the_readme_install_section() {
    let readme = repo_text("README.md");
    let install = section(&readme, "## Instalação");
    let build = position(install, "cargo build --release");

    assert!(position(install, TARBALL) < build);
    assert!(position(install, TARBALL_SHA256) < build);
}

#[test]
fn it_should_not_say_that_a_missing_omhl_blocks_every_write() {
    let texts = [
        (
            "docs/directives-flow.md",
            "o `omhl` ausente do `PATH`, o pânico e a saída `1` bloqueiam toda escrita",
        ),
        (
            "crates/omhl/src/adapters/hook.rs",
            "bloqueia com o `omhl` ausente ou falho",
        ),
        (
            "crates/omhl/src/adapters/cli.rs",
            "bloqueia com o `omhl` ausente ou falho",
        ),
    ];

    for (file, old_phrase) in texts {
        let text = repo_text(file);

        assert!(!text.contains(old_phrase), "{file} keeps the old phrase");
        // Ancorado na descrição do script, porque `exit 0` pode já existir em outro ponto do arquivo.
        assert!(
            text.lines()
                .any(|line| line.contains("omhl-hook.sh") && line.contains("exit 0")),
            "{file} lacks exit 0 in the description of the branch without the binary"
        );
    }
}

#[test]
fn it_should_not_track_any_omc_path_under_the_plugin_directory() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new("git")
        .args(["ls-files", "plugin"])
        .current_dir(&root)
        .output()
        .expect("git ls-files runs");
    let listing = String::from_utf8(output.stdout).expect("the listing is UTF-8");

    let found = listing
        .lines()
        .find(|path| path.split('/').any(|part| part == ".omc"));

    assert_eq!(found, None, "tracked .omc path under plugin/");
}

// CA-006: as cinco entradas novas de hooks.json (CMP-006, EMD-019, EMD-049)

const MERGE_MATCHER: &str = "^mcp__.+__merge_pull_request$";
const WRITE_MATCHER: &str = "^mcp__.+__(push_files|create_or_update_file|delete_file)$";
const NEW_HOOKS: [(&str, &str, &str); 5] = [
    ("PostToolUse", "Bash", "branch-birth"),
    ("PostToolUseFailure", "Bash", "branch-birth"),
    ("PreToolUse", "Bash", "command-guard"),
    ("PreToolUse", MERGE_MATCHER, "mcp-merge-guard"),
    ("PreToolUse", WRITE_MATCHER, "mcp-write-warning"),
];
const NEW_HOOK_NAMES: [&str; 4] = [
    "branch-birth",
    "command-guard",
    "mcp-merge-guard",
    "mcp-write-warning",
];

fn group_entry<'a>(hooks: &'a Value, event: &str, matcher: &str, name: &str) -> &'a Value {
    hooks["hooks"][event]
        .as_array()
        .unwrap_or_else(|| panic!("{event} is a list"))
        .iter()
        .filter(|group| group["matcher"] == json!(matcher))
        .flat_map(|group| group["hooks"].as_array().expect("a group has hooks"))
        .find(|entry| entry["args"][1] == json!(name))
        .unwrap_or_else(|| panic!("{event} {matcher} has no entry for {name}"))
}

fn matcher_regex(matcher: &str) -> regex::Regex {
    regex::Regex::new(matcher).expect("the matcher is a valid regex")
}

#[test]
fn it_should_wire_each_new_hook_under_its_event_and_matcher_in_exec_form() {
    let hooks = plugin_file("hooks/hooks.json");

    for (event, matcher, name) in NEW_HOOKS {
        let entry = group_entry(&hooks, event, matcher, name);

        let mut expected = json!({
            "type": "command",
            "command": "sh",
            "args": [PLUGIN_ROOT_ARG, name],
            "timeout": 10,
        });
        // Só a guarda do merge falha fechada quando o hook estoura o prazo ou não sobe.
        if name == "mcp-merge-guard" {
            expected["onFailure"] = json!("block");
        }

        assert_eq!(entry, &expected, "{event} {name}");
    }
}

#[test]
fn it_should_keep_the_entries_of_today_beside_the_new_ones() {
    let hooks = plugin_file("hooks/hooks.json");

    for name in HOOK_NAMES {
        let entry = entry_for(&hooks, name);

        assert_eq!(entry["args"], json!([PLUGIN_ROOT_ARG, name]), "{name}");
    }
}

#[test]
fn it_should_match_the_merge_tool_of_any_mcp_server_name() {
    let matcher = matcher_regex(MERGE_MATCHER);

    assert!(matcher.is_match("mcp__github-official__merge_pull_request"));
    assert!(matcher.is_match("mcp__plugin_x_github__merge_pull_request"));
}

#[test]
fn it_should_not_match_a_merge_comment_or_a_listing_with_the_merge_matcher() {
    let matcher = matcher_regex(MERGE_MATCHER);

    assert!(!matcher.is_match("mcp__github__merge_pull_request_comment"));
    assert!(!matcher.is_match("mcp__x__list_pull_requests"));
}

#[test]
fn it_should_match_the_three_write_tools_of_any_mcp_server_name() {
    let matcher = matcher_regex(WRITE_MATCHER);

    for tool in ["push_files", "create_or_update_file", "delete_file"] {
        assert!(
            matcher.is_match(&format!("mcp__plugin_x_github__{tool}")),
            "{tool}"
        );
        assert!(
            matcher.is_match(&format!("mcp__github-official__{tool}")),
            "{tool}"
        );
    }
}

#[test]
fn it_should_not_match_a_merge_comment_or_a_listing_with_the_write_matcher() {
    let matcher = matcher_regex(WRITE_MATCHER);

    assert!(!matcher.is_match("mcp__github__merge_pull_request_comment"));
    assert!(!matcher.is_match("mcp__x__list_pull_requests"));
}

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

#[test]
fn it_should_give_the_release_workflow_a_job_with_a_timeout_above_thirty_minutes() {
    let workflow = repo_text(".github/workflows/release.yml");

    let timeouts: Vec<u32> = workflow
        .lines()
        .filter_map(|line| line.trim().strip_prefix("timeout-minutes:"))
        .filter_map(|value| value.trim().parse().ok())
        .collect();

    assert!(timeouts.iter().any(|&minutes| minutes > 30), "{timeouts:?}");
}

#[test]
fn it_should_make_the_release_job_need_another_job() {
    let workflow = repo_text(".github/workflows/release.yml");

    let release_job = &workflow[position(&workflow, "\n  release:") + 1..];
    let job_body = release_job
        .lines()
        .skip(1)
        .take_while(|line| line.is_empty() || line.starts_with("   "));

    assert!(
        job_body
            .into_iter()
            .any(|line| line.trim().starts_with("needs:"))
    );
}

#[test]
fn it_should_grant_actions_read_next_to_contents_write() {
    let workflow = repo_text(".github/workflows/release.yml");

    assert!(workflow.contains("contents: write"));
    assert!(workflow.contains("actions: read"));
}

#[test]
fn it_should_let_both_publications_through_only_with_a_green_ci_run_of_the_commit() {
    let run_with = |status: &str, conclusion: &str| {
        format!(
            "case \"$*\" in *'--event push --commit {HEAD_SHA}'*) echo '[{{\"createdAt\":\"1\",\"status\":\"{status}\",\"conclusion\":\"{conclusion}\"}}]' ;; *) exit 1 ;; esac\n"
        )
    };
    let cases = [
        (run_with("completed", "success"), Some(0)),
        (run_with("completed", "failure"), Some(1)),
        (run_with("completed", "cancelled"), Some(1)),
        ("echo '{}'\n".to_owned(), Some(1)),
        ("exit 1\n".to_owned(), Some(1)),
    ];
    for name in ["release.yml", "experimental.yml"] {
        let workflow = repo_text(&format!(".github/workflows/{name}"));
        assert!(
            workflow_job(&workflow, "ci-gate").contains("wait-for-ci.sh"),
            "{name}"
        );
    }

    for (gh, expected) in cases {
        let work = TempDir::new().expect("the work directory is created");
        write_executable(&work.path().join("gh"), &format!("#!/bin/sh\n{gh}"));

        let run = run_bash_script_with_env(
            ".github/scripts/wait-for-ci.sh",
            &[],
            work.path(),
            Some(work.path()),
            &[
                ("GITHUB_REPOSITORY", "owner/repo"),
                ("COMMIT_SHA", HEAD_SHA),
            ],
        );

        assert_eq!(run.code, expected, "{gh}");
    }
}

#[test]
fn it_should_run_the_release_workflow_on_main_without_a_tag_trigger() {
    let workflow = repo_text(".github/workflows/release.yml");
    let on_block = &workflow[..position(&workflow, "\npermissions:")];

    assert!(on_block.contains("branches: [main]"));
    assert_eq!(on_block.matches("tags:").count(), 0);
}

#[test]
fn it_should_create_the_tag_after_the_package_is_hashed_and_publish_last() {
    let workflow = repo_text(".github/workflows/release.yml");
    let release_job = workflow_job(&workflow, "release");

    let sha = position(release_job, "sha256sum");
    let tag_ref = position(release_job, "git/refs");
    let publish = position(release_job, "gh release create");

    assert!(sha < tag_ref);
    assert!(tag_ref < publish);
    assert_eq!(
        release_job[publish..].matches("gh release create").count(),
        1
    );
}

#[test]
fn it_should_remove_draft_releases_for_the_tag_before_creating_it() {
    let workflow = repo_text(".github/workflows/release.yml");
    let release_job = workflow_job(&workflow, "release");

    let remove_step = position(release_job, "Remove draft releases for this tag");
    let script_call = position(release_job, "remove-draft-releases.sh \"$RELEASE_TAG\"");
    let tag_ref = position(release_job, "git/refs");

    assert!(remove_step < script_call);
    assert!(script_call < tag_ref);
}

#[test]
fn it_should_serialize_release_runs_without_cancelling_one_in_progress() {
    let workflow = repo_text(".github/workflows/release.yml");
    let concurrency =
        &workflow[position(&workflow, "\nconcurrency:")..position(&workflow, "\njobs:")];

    assert!(concurrency.contains("group: release"));
    assert!(concurrency.contains("cancel-in-progress: false"));
}

#[test]
fn it_should_keep_release_job_names_disjoint_from_ci_job_names() {
    let ci = repo_text(".github/workflows/ci.yml");
    let release = repo_text(".github/workflows/release.yml");
    let ci_ids = workflow_job_ids(&ci);

    for id in &ci_ids {
        let marker = format!("\n  {id}:");
        assert!(!release.contains(&marker), "job id {id}");
        assert!(!release.contains(&format!("name: {id}")), "job name {id}");
    }
}

#[test]
fn it_should_split_ci_into_the_six_check_type_jobs_with_matching_names() {
    let workflow = repo_text(".github/workflows/ci.yml");
    let expected = ["style", "compile", "unit", "integration", "e2e", "doctest"];

    assert_eq!(workflow_job_ids(&workflow), expected);
    for id in expected {
        let job = workflow_job(&workflow, id);
        let name = job
            .lines()
            .find_map(|line| line.strip_prefix("    name: "))
            .expect("job name");
        assert_eq!(name, id);
    }
}

#[test]
fn it_should_avoid_job_level_conditions_on_every_ci_job() {
    let workflow = repo_text(".github/workflows/ci.yml");

    for id in workflow_job_ids(&workflow) {
        let job = workflow_job(&workflow, id);
        assert!(!job_has_directive(job, "if"), "{id}");
    }
}

#[test]
fn it_should_run_every_ci_job_without_needs() {
    let workflow = repo_text(".github/workflows/ci.yml");

    for id in workflow_job_ids(&workflow) {
        let job = workflow_job(&workflow, id);
        assert!(!job_has_directive(job, "needs"), "{id}");
    }
}

#[test]
fn it_should_run_every_ci_job_without_a_matrix() {
    let workflow = repo_text(".github/workflows/ci.yml");

    for id in workflow_job_ids(&workflow) {
        let job = workflow_job(&workflow, id);
        assert!(!job_has_directive(job, "strategy"), "{id}");
        assert!(!job.contains("matrix:"), "{id}");
    }
}

#[test]
fn it_should_leave_pull_request_unfiltered_in_ci_triggers() {
    let workflow = repo_text(".github/workflows/ci.yml");
    let on_start = position(&workflow, "\non:\n");
    let push_start = position(&workflow, "\n  push:\n");
    let pull_block = &workflow[on_start..push_start];

    assert_eq!(pull_block.matches("branches:").count(), 0);
    assert_eq!(pull_block.matches("paths:").count(), 0);
}

#[test]
fn it_should_cancel_in_progress_ci_runs_only_for_pull_requests() {
    let workflow = repo_text(".github/workflows/ci.yml");
    let before_jobs = &workflow[..position(&workflow, "\njobs:\n")];

    assert_eq!(before_jobs.matches("\nconcurrency:\n").count(), 1);
    assert!(before_jobs.contains("group: ci-${{ github.ref }}"));
    assert!(before_jobs.contains("cancel-in-progress: ${{ github.event_name == 'pull_request' }}"));
}

#[test]
fn it_should_prove_coverage_on_unit_integration_e2e_and_doctest_jobs() {
    let workflow = repo_text(".github/workflows/ci.yml");
    let proof = ".github/scripts/coverage-proof.sh";

    for id in ["unit", "integration", "e2e", "doctest"] {
        let job = workflow_job(&workflow, id);
        assert!(job.contains(proof), "{id}");
    }
    let doctest = workflow_job(&workflow, "doctest");
    assert!(doctest.contains("coverage-proof.sh --allow-empty"));
    for id in ["unit", "integration", "e2e"] {
        let job = workflow_job(&workflow, id);
        assert!(!job.contains("--allow-empty"), "{id}");
    }
}

#[test]
fn it_should_keep_the_test_lib_shm_step_on_the_unit_job() {
    let workflow = repo_text(".github/workflows/ci.yml");
    let unit = workflow_job(&workflow, "unit");

    assert!(unit.contains("name: test-lib-shm"));
}

#[test]
fn it_should_guard_unselected_test_targets_on_the_compile_job() {
    let workflow = repo_text(".github/workflows/ci.yml");
    let compile = workflow_job(&workflow, "compile");

    assert!(compile.contains(".github/scripts/unselected-test-targets.sh"));
}

#[test]
fn it_should_accept_coverage_proof_when_every_listed_test_passed() {
    let run = run_coverage_proof(
        "crate::a: test\ncrate::b: test\n",
        "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n",
        false,
    );

    assert_eq!(run.code, Some(0));
}

#[test]
fn it_should_reject_coverage_proof_when_a_test_was_ignored() {
    let run = run_coverage_proof(
        "crate::a: test\n",
        "test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s\n",
        false,
    );

    assert_eq!(run.code, Some(1));
}

#[test]
fn it_should_reject_coverage_proof_when_a_test_failed() {
    let run = run_coverage_proof(
        "crate::a: test\n",
        "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n",
        false,
    );

    assert_eq!(run.code, Some(1));
}

#[test]
fn it_should_reject_coverage_proof_when_listed_and_passed_counts_differ() {
    let run = run_coverage_proof(
        "crate::a: test\ncrate::b: test\n",
        "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n",
        false,
    );

    assert_eq!(run.code, Some(1));
}

#[test]
fn it_should_reject_coverage_proof_when_nothing_is_listed() {
    let run = run_coverage_proof(
        "",
        "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n",
        false,
    );

    assert_eq!(run.code, Some(1));
}

#[test]
fn it_should_allow_empty_coverage_proof_when_nothing_is_listed() {
    let run = run_coverage_proof(
        "",
        "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n",
        true,
    );

    assert_eq!(run.code, Some(0));
}

#[test]
fn it_should_reject_coverage_proof_when_the_log_file_is_missing() {
    let work = TempDir::new().expect("work dir");
    let list = work.path().join("list.txt");
    fs::write(&list, "crate::a: test\n").expect("list");

    let run = run_bash_script(
        ".github/scripts/coverage-proof.sh",
        &["/no/such/log.txt", list.to_str().expect("list path")],
        work.path(),
        None,
    );

    assert_eq!(run.code, Some(1));
}

#[test]
fn it_should_accept_only_ci_covered_test_targets_from_cargo_metadata() {
    let packages = json!([
        {
            "name": "hexlog",
            "targets": [
                { "name": "hexlog", "kind": ["lib"], "test": true },
                { "name": "hexlog", "kind": ["bin"], "test": true },
                { "name": "integration", "kind": ["test"], "test": true }
            ]
        },
        {
            "name": "omhl",
            "targets": [
                { "name": "omhl", "kind": ["lib"], "test": true },
                { "name": "e2e", "kind": ["test"], "test": true }
            ]
        }
    ]);
    let bin = fake_cargo_with_metadata(&packages);
    let work = TempDir::new().expect("work dir");

    let run = run_bash_script(
        ".github/scripts/unselected-test-targets.sh",
        &[],
        work.path(),
        Some(bin.path()),
    );

    assert_eq!(run.code, Some(0));
}

#[test]
fn it_should_name_an_unselected_test_target_when_metadata_lists_one() {
    let packages = json!([{
        "name": "other",
        "targets": [{ "name": "orphan", "kind": ["test"], "test": true }]
    }]);
    let bin = fake_cargo_with_metadata(&packages);
    let work = TempDir::new().expect("work dir");

    let run = run_bash_script(
        ".github/scripts/unselected-test-targets.sh",
        &[],
        work.path(),
        Some(bin.path()),
    );

    let combined = format!("{}{}", run.stdout, run.stderr);
    assert_eq!(run.code, Some(1));
    assert_eq!(
        combined,
        "::error::unselected test target not covered by ci jobs: other orphan test\n"
    );
}

#[test]
fn it_should_reject_an_e2e_test_target_outside_the_omhl_package() {
    let packages = json!([{
        "name": "hexlog",
        "targets": [{ "name": "e2e", "kind": ["test"], "test": true }]
    }]);
    let bin = fake_cargo_with_metadata(&packages);
    let work = TempDir::new().expect("work dir");

    let run = run_bash_script(
        ".github/scripts/unselected-test-targets.sh",
        &[],
        work.path(),
        Some(bin.path()),
    );

    assert_eq!(run.code, Some(1));
}

#[test]
fn it_should_exit_one_when_cargo_metadata_fails() {
    let bin = fake_cargo("echo metadata failed >&2\nexit 1\n");
    let work = TempDir::new().expect("work dir");

    let run = run_bash_script(
        ".github/scripts/unselected-test-targets.sh",
        &[],
        work.path(),
        Some(bin.path()),
    );

    assert_eq!(run.code, Some(1));
}

#[test]
fn it_should_not_install_zsh_on_the_unit_job() {
    let workflow = repo_text(".github/workflows/ci.yml");
    let unit = workflow_job(&workflow, "unit");

    assert_eq!(unit.matches("install -y zsh").count(), 0);
}

#[test]
fn it_should_install_zsh_on_the_e2e_job() {
    let workflow = repo_text(".github/workflows/ci.yml");
    let e2e = workflow_job(&workflow, "e2e");

    assert_eq!(e2e.matches("install -y zsh").count(), 1);
}

#[test]
fn it_should_choose_publish_when_the_remote_tag_is_missing() {
    let (work, bin) = release_state_dirs("1.0.0");
    write_ls_remote(work.path(), "2", None);
    install_fake_git(bin.path(), work.path(), HEAD_SHA);
    install_fake_gh(bin.path(), work.path());

    let (run, output_path) = run_release_state(work.path(), bin.path());

    assert_eq!(run.code, Some(0));
    assert_eq!(tool_log(&work.path().join("gh.log")), "");
    assert_eq!(
        fs::read_to_string(&output_path).expect("github output"),
        format!("action=publish\nversion=1.0.0\ntag=v1.0.0\ncommit={HEAD_SHA}\n")
    );
}

#[test]
fn it_should_choose_none_when_a_published_release_already_has_the_tag() {
    let (work, bin) = release_state_dirs("1.0.0");
    write_ls_remote(
        work.path(),
        "0",
        Some(&format!("{HEAD_SHA} refs/tags/v1.0.0\n")),
    );
    write_gh_releases_slurp(
        work.path(),
        &gh_slurp_pages(&[r#"{"id":1,"tag_name":"v1.0.0","draft":false}"#]),
    );
    install_fake_git(bin.path(), work.path(), HEAD_SHA);
    install_fake_gh(bin.path(), work.path());

    let (run, output_path) = run_release_state(work.path(), bin.path());

    assert_eq!(run.code, Some(0));
    assert_eq!(
        fs::read_to_string(&output_path).expect("github output"),
        format!("action=none\nversion=1.0.0\ntag=v1.0.0\ncommit={HEAD_SHA}\n")
    );
}

#[test]
fn it_should_choose_resume_when_the_tag_matches_this_commit_and_only_a_draft_exists() {
    let (work, bin) = release_state_dirs("1.0.0");
    write_ls_remote(
        work.path(),
        "0",
        Some(&format!("{HEAD_SHA} refs/tags/v1.0.0\n")),
    );
    write_gh_releases_slurp(
        work.path(),
        &gh_slurp_pages(&[r#"{"id":1,"tag_name":"v1.0.0","draft":true}"#]),
    );
    install_fake_git(bin.path(), work.path(), HEAD_SHA);
    install_fake_gh(bin.path(), work.path());

    let (run, output_path) = run_release_state(work.path(), bin.path());

    assert_eq!(run.code, Some(0));
    assert_eq!(
        fs::read_to_string(&output_path).expect("github output"),
        format!("action=resume\nversion=1.0.0\ntag=v1.0.0\ncommit={HEAD_SHA}\n")
    );
}

#[test]
fn it_should_fail_when_the_remote_tag_points_at_another_commit_without_a_published_release() {
    let (work, bin) = release_state_dirs("1.0.0");
    write_ls_remote(
        work.path(),
        "0",
        Some(&format!("{OTHER_SHA} refs/tags/v1.0.0\n")),
    );
    write_gh_releases_slurp(
        work.path(),
        &gh_slurp_pages(&[r#"{"id":1,"tag_name":"v1.0.0","draft":true}"#]),
    );
    install_fake_git(bin.path(), work.path(), HEAD_SHA);
    install_fake_gh(bin.path(), work.path());

    let (run, output_path) = run_release_state(work.path(), bin.path());

    assert_eq!(run.code, Some(1));
    assert_eq!(
        combined_output(&run),
        format!("::error::tag v1.0.0 points to {OTHER_SHA}, this commit is {HEAD_SHA}\n")
    );
    assert_eq!(fs::read_to_string(&output_path).unwrap_or_default(), "");
}

#[test]
fn it_should_resolve_an_annotated_tag_to_the_peeled_commit_for_resume() {
    let (work, bin) = release_state_dirs("1.0.0");
    write_ls_remote(
        work.path(),
        "0",
        Some(&format!(
            "cccccccccccccccccccccccccccccccccccccccc refs/tags/v1.0.0\n{HEAD_SHA} refs/tags/v1.0.0^{{}}\n"
        )),
    );
    write_gh_releases_slurp(
        work.path(),
        &gh_slurp_pages(&[r#"{"id":1,"tag_name":"v1.0.0","draft":true}"#]),
    );
    install_fake_git(bin.path(), work.path(), HEAD_SHA);
    install_fake_gh(bin.path(), work.path());

    let (run, output_path) = run_release_state(work.path(), bin.path());

    assert_eq!(run.code, Some(0));
    assert_eq!(
        fs::read_to_string(&output_path).expect("github output"),
        format!("action=resume\nversion=1.0.0\ntag=v1.0.0\ncommit={HEAD_SHA}\n")
    );
}

#[test]
fn it_should_fail_when_the_workspace_version_is_not_plain_semver() {
    let (work, bin) = release_state_dirs("1.2.3-rc1");
    install_fake_git(bin.path(), work.path(), HEAD_SHA);
    install_fake_gh(bin.path(), work.path());

    let (run, output_path) = run_release_state(work.path(), bin.path());

    assert_eq!(run.code, Some(1));
    assert_eq!(
        combined_output(&run),
        "::error::Cargo.toml workspace version is not semver: 1.2.3-rc1\n"
    );
    assert_eq!(tool_log(&work.path().join("git.log")), "");
    assert_eq!(tool_log(&work.path().join("gh.log")), "");
    assert_eq!(fs::read_to_string(&output_path).unwrap_or_default(), "");
}

#[test]
fn it_should_fail_when_ls_remote_exits_with_an_unexpected_code() {
    let (work, bin) = release_state_dirs("1.0.0");
    write_ls_remote(work.path(), "1", None);
    install_fake_git(bin.path(), work.path(), HEAD_SHA);
    install_fake_gh(bin.path(), work.path());

    let (run, output_path) = run_release_state(work.path(), bin.path());

    assert_eq!(run.code, Some(1));
    assert_eq!(
        combined_output(&run),
        "::error::tag state unknown, git ls-remote exited 1\n"
    );
    assert_eq!(tool_log(&work.path().join("gh.log")), "");
    assert_eq!(fs::read_to_string(&output_path).unwrap_or_default(), "");
}

#[test]
fn it_should_fail_when_listing_releases_fails_for_an_existing_tag() {
    let (work, bin) = release_state_dirs("1.0.0");
    write_ls_remote(
        work.path(),
        "0",
        Some(&format!("{HEAD_SHA} refs/tags/v1.0.0\n")),
    );
    fs::write(work.path().join("gh-list-fail"), "").expect("gh list fails");
    install_fake_git(bin.path(), work.path(), HEAD_SHA);
    install_fake_gh(bin.path(), work.path());

    let (run, output_path) = run_release_state(work.path(), bin.path());

    assert_eq!(run.code, Some(1));
    assert_eq!(
        combined_output(&run),
        "::error::release state unknown, gh api releases failed\n"
    );
    assert_eq!(fs::read_to_string(&output_path).unwrap_or_default(), "");
}

#[test]
fn it_should_fail_when_the_releases_response_is_not_a_json_array() {
    let (work, bin) = release_state_dirs("1.0.0");
    write_ls_remote(
        work.path(),
        "0",
        Some(&format!("{HEAD_SHA} refs/tags/v1.0.0\n")),
    );
    write_gh_releases_slurp(work.path(), "null");
    install_fake_git(bin.path(), work.path(), HEAD_SHA);
    install_fake_gh(bin.path(), work.path());

    let (run, output_path) = run_release_state(work.path(), bin.path());

    assert_eq!(run.code, Some(1));
    assert_eq!(
        combined_output(&run),
        RELEASES_JSON_UNREADABLE_RELEASE_STATE
    );
    assert_eq!(fs::read_to_string(&output_path).unwrap_or_default(), "");
}

#[test]
fn it_should_fail_when_the_releases_response_is_a_flat_list_instead_of_pages() {
    let (work, bin) = release_state_dirs("1.0.0");
    write_ls_remote(
        work.path(),
        "0",
        Some(&format!("{HEAD_SHA} refs/tags/v1.0.0\n")),
    );
    write_gh_releases_slurp(
        work.path(),
        r#"[{"id":1,"tag_name":"v1.0.0","draft":true}]"#,
    );
    install_fake_git(bin.path(), work.path(), HEAD_SHA);
    install_fake_gh(bin.path(), work.path());

    let (run, output_path) = run_release_state(work.path(), bin.path());

    assert_eq!(run.code, Some(1));
    assert_eq!(
        combined_output(&run),
        RELEASES_JSON_UNREADABLE_RELEASE_STATE
    );
    assert_eq!(fs::read_to_string(&output_path).unwrap_or_default(), "");
}

#[test]
fn it_should_fail_when_a_listed_release_omits_the_draft_field() {
    let (work, bin) = release_state_dirs("1.0.0");
    write_ls_remote(
        work.path(),
        "0",
        Some(&format!("{HEAD_SHA} refs/tags/v1.0.0\n")),
    );
    write_gh_releases_slurp(
        work.path(),
        &gh_slurp_pages(&[r#"{"id":1,"tag_name":"v1.0.0"}"#]),
    );
    install_fake_git(bin.path(), work.path(), HEAD_SHA);
    install_fake_gh(bin.path(), work.path());

    let (run, output_path) = run_release_state(work.path(), bin.path());

    assert_eq!(run.code, Some(1));
    assert_eq!(
        combined_output(&run),
        RELEASES_JSON_UNREADABLE_RELEASE_STATE
    );
    assert_eq!(fs::read_to_string(&output_path).unwrap_or_default(), "");
}

#[test]
fn it_should_choose_none_when_the_published_release_is_on_a_later_releases_page() {
    let (work, bin) = release_state_dirs("1.0.0");
    write_ls_remote(
        work.path(),
        "0",
        Some(&format!("{HEAD_SHA} refs/tags/v1.0.0\n")),
    );
    write_gh_releases_slurp(
        work.path(),
        &gh_slurp_pages(&[
            r#"{"id":1,"tag_name":"v0.9.0","draft":false}"#,
            r#"{"id":2,"tag_name":"v1.0.0","draft":false}"#,
        ]),
    );
    install_fake_git(bin.path(), work.path(), HEAD_SHA);
    install_fake_gh(bin.path(), work.path());

    let (run, output_path) = run_release_state(work.path(), bin.path());

    assert_eq!(run.code, Some(0));
    assert_eq!(
        fs::read_to_string(&output_path).expect("github output"),
        format!("action=none\nversion=1.0.0\ntag=v1.0.0\ncommit={HEAD_SHA}\n")
    );
}

#[test]
fn it_should_delete_only_draft_releases_matching_the_tag() {
    let work = TempDir::new().expect("work dir");
    let bin = TempDir::new().expect("bin dir");
    write_gh_releases_slurp(
        work.path(),
        &gh_slurp_pages(&[concat!(
            r#"{"id":42,"tag_name":"v1.0.0","draft":true},"#,
            r#"{"id":99,"tag_name":"v1.0.0","draft":false},"#,
            r#"{"id":7,"tag_name":"v2.0.0","draft":true}"#,
        )]),
    );
    install_fake_gh(bin.path(), work.path());

    let run = run_remove_draft_releases(work.path(), bin.path(), "v1.0.0");

    assert_eq!(run.code, Some(0));
    assert_eq!(
        tool_log(&work.path().join("gh.log")),
        format!("{GH_LIST_RELEASES_LOG}api -X DELETE repos/owner/repo/releases/42\n")
    );
}

#[test]
fn it_should_skip_deletes_when_no_draft_matches_the_tag() {
    let work = TempDir::new().expect("work dir");
    let bin = TempDir::new().expect("bin dir");
    write_gh_releases_slurp(
        work.path(),
        &gh_slurp_pages(&[r#"{"id":99,"tag_name":"v1.0.0","draft":false}"#]),
    );
    install_fake_gh(bin.path(), work.path());

    let run = run_remove_draft_releases(work.path(), bin.path(), "v1.0.0");

    assert_eq!(run.code, Some(0));
    assert_eq!(tool_log(&work.path().join("gh.log")), GH_LIST_RELEASES_LOG);
}

#[test]
fn it_should_fail_when_listing_releases_fails_before_draft_removal() {
    let work = TempDir::new().expect("work dir");
    let bin = TempDir::new().expect("bin dir");
    fs::write(work.path().join("gh-list-fail"), "").expect("gh list fails");
    install_fake_gh(bin.path(), work.path());

    let run = run_remove_draft_releases(work.path(), bin.path(), "v1.0.0");

    assert_eq!(run.code, Some(1));
    assert_eq!(
        combined_output(&run),
        "::error::cannot list releases to remove drafts\n"
    );
    let gh_log = tool_log(&work.path().join("gh.log"));
    assert_eq!(gh_log, GH_LIST_RELEASES_LOG);
    assert_eq!(gh_log.matches("DELETE").count(), 0);
}

#[test]
fn it_should_fail_when_draft_removal_cannot_parse_the_releases_json() {
    let work = TempDir::new().expect("work dir");
    let bin = TempDir::new().expect("bin dir");
    write_gh_releases_slurp(work.path(), "null");
    install_fake_gh(bin.path(), work.path());

    let run = run_remove_draft_releases(work.path(), bin.path(), "v1.0.0");

    assert_eq!(run.code, Some(1));
    assert_eq!(
        combined_output(&run),
        "::error::releases JSON cannot be read\n"
    );
    assert_eq!(tool_log(&work.path().join("gh.log")), GH_LIST_RELEASES_LOG);
}

#[test]
fn it_should_fail_when_deleting_a_draft_release_fails() {
    let work = TempDir::new().expect("work dir");
    let bin = TempDir::new().expect("bin dir");
    write_gh_releases_slurp(
        work.path(),
        &gh_slurp_pages(&[r#"{"id":42,"tag_name":"v1.0.0","draft":true}"#]),
    );
    fs::write(work.path().join("gh-delete-fail"), "").expect("gh delete fails");
    install_fake_gh(bin.path(), work.path());

    let run = run_remove_draft_releases(work.path(), bin.path(), "v1.0.0");

    assert_eq!(run.code, Some(1));
    assert_eq!(
        combined_output(&run),
        "::error::failed to delete draft release 42\n"
    );
}

#[test]
fn it_should_fail_when_the_draft_removal_script_gets_no_tag_argument() {
    let work = TempDir::new().expect("work dir");
    let bin = TempDir::new().expect("bin dir");
    install_fake_gh(bin.path(), work.path());

    let run = run_bash_script_with_env(
        ".github/scripts/remove-draft-releases.sh",
        &[],
        work.path(),
        Some(bin.path()),
        &[("GITHUB_REPOSITORY", "owner/repo")],
    );

    assert_eq!(run.code, Some(1));
    assert_eq!(combined_output(&run), "::error::tag argument is required\n");
}
