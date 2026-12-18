use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::ExitCode;

use crate::support;
use nix::sys::stat::Mode;
use nix::unistd::mkfifo;
use serde_json::{Value, json};
use support::hook::json_line;
use support::inproc::{hook_env, run_cli_with_env};
use support::project::Project;
use support::unreadable::Unreadable;
use tempfile::TempDir;

fn run_subagent_start(
    stdin: &str,
    home: Option<&Path>,
    config_dir: Option<&Path>,
) -> (ExitCode, String, String) {
    let mut env = hook_env();
    env.home = home.map(Path::as_os_str);
    env.claude.config_dir = config_dir.map(|path| path.as_os_str().to_owned());

    run_cli_with_env(Path::new("/"), &env, &["hook", "subagent-start"], stdin)
}

// An empty config dir keeps the hook away from the settings file of the real user.
fn run_for(project: &Project, config_dir: &Path) -> (ExitCode, String, String) {
    run_subagent_start(
        &subagent_payload(project.dir(), "oh-my-hexflow:analyst"),
        None,
        Some(config_dir),
    )
}

// The managed path is swapped by the test: the real one lives under /etc.
fn run_with_managed(
    project: &Project,
    config_dir: &Path,
    managed: &Path,
) -> (ExitCode, String, String) {
    let mut env = hook_env();
    env.claude.config_dir = Some(config_dir.as_os_str().to_owned());
    env.claude.managed_settings = Some(managed.to_path_buf());
    let stdin = subagent_payload(project.dir(), "oh-my-hexflow:analyst");

    run_cli_with_env(Path::new("/"), &env, &["hook", "subagent-start"], &stdin)
}

fn subagent_payload(cwd: &Path, agent_type: &str) -> String {
    json!({
        "hook_event_name": "SubagentStart",
        "agent_id": "agent-1",
        "agent_type": agent_type,
        "cwd": cwd,
    })
    .to_string()
}

fn write_settings(dir: &Path, file: &str, language: &str) {
    fs::create_dir_all(dir).expect("settings directory is created");
    fs::write(dir.join(file), json!({ "language": language }).to_string())
        .expect("settings file is written");
}

fn expected_language_output(language: &str) -> Value {
    json!({
        "hookSpecificOutput": {
            "hookEventName": "SubagentStart",
            "additionalContext": format!(
                "The language of the person's conversation is \"{language}\"; write any text addressed to the person in that language."
            ),
        }
    })
}

#[test]
fn it_should_read_language_from_project_local_settings_over_project_and_user() {
    let project = Project::new("acme");
    let config_dir = TempDir::new().expect("config dir is created");
    write_settings(
        &project.dir().join(".claude"),
        "settings.local.json",
        "  pt-BR  ",
    );
    write_settings(&project.dir().join(".claude"), "settings.json", "es");
    write_settings(config_dir.path(), "settings.json", "fr");

    let (code, stdout, stderr) = run_for(&project, config_dir.path());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), expected_language_output("pt-BR"));
}

#[test]
fn it_should_read_language_from_project_settings_over_user_settings() {
    let project = Project::new("acme");
    let config_dir = TempDir::new().expect("config dir is created");
    write_settings(&project.dir().join(".claude"), "settings.json", "es");
    write_settings(config_dir.path(), "settings.json", "fr");

    let (code, stdout, stderr) = run_for(&project, config_dir.path());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), expected_language_output("es"));
}

#[test]
fn it_should_read_language_from_user_settings_via_claude_config_dir() {
    let project = Project::new("acme");
    let config_dir = TempDir::new().expect("config dir is created");
    write_settings(config_dir.path(), "settings.json", "fr");

    let (code, stdout, stderr) = run_for(&project, config_dir.path());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), expected_language_output("fr"));
}

#[test]
fn it_should_read_language_from_user_settings_via_home_dot_claude() {
    let project = Project::new("acme");
    let home = TempDir::new().expect("home dir is created");
    write_settings(&home.path().join(".claude"), "settings.json", "de");

    let (code, stdout, stderr) = run_subagent_start(
        &subagent_payload(project.dir(), "oh-my-hexflow:analyst"),
        Some(home.path()),
        None,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), expected_language_output("de"));
}

#[test]
fn it_should_treat_an_overlong_language_value_as_absent_and_fall_through_to_next_rung() {
    let project = Project::new("acme");
    let config_dir = TempDir::new().expect("config dir is created");
    write_settings(
        &project.dir().join(".claude"),
        "settings.local.json",
        &"a".repeat(65),
    );
    write_settings(&project.dir().join(".claude"), "settings.json", "es");

    let (code, stdout, stderr) = run_for(&project, config_dir.path());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), expected_language_output("es"));
}

#[test]
fn it_should_ignore_a_symlinked_project_settings_file() {
    let project = Project::new("acme");
    let config_dir = TempDir::new().expect("config dir is created");
    let target = TempDir::new().expect("target dir is created");
    write_settings(target.path(), "real.json", "es");
    let claude_dir = project.dir().join(".claude");
    fs::create_dir_all(&claude_dir).expect(".claude dir is created");
    symlink(
        target.path().join("real.json"),
        claude_dir.join("settings.json"),
    )
    .expect("symlink is created");

    let (code, stdout, stderr) = run_for(&project, config_dir.path());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_follow_a_symlinked_user_settings_file_to_a_regular_file() {
    let project = Project::new("acme");
    let config_dir = TempDir::new().expect("config dir is created");
    let target = TempDir::new().expect("target dir is created");
    write_settings(target.path(), "dotfiles.json", "ja");
    symlink(
        target.path().join("dotfiles.json"),
        config_dir.path().join("settings.json"),
    )
    .expect("user settings symlink is created");

    let (code, stdout, stderr) = run_for(&project, config_dir.path());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), expected_language_output("ja"));
}

#[test]
fn it_should_skip_a_fifo_settings_file_without_blocking() {
    let project = Project::new("acme");
    let config_dir = TempDir::new().expect("config dir is created");
    let claude_dir = project.dir().join(".claude");
    fs::create_dir_all(&claude_dir).expect(".claude dir is created");
    mkfifo(
        &claude_dir.join("settings.json"),
        Mode::from_bits_truncate(0o600),
    )
    .expect("fifo is created");
    write_settings(config_dir.path(), "settings.json", "fr");

    let (code, stdout, stderr) = run_for(&project, config_dir.path());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), expected_language_output("fr"));
}

#[test]
fn it_should_skip_a_settings_file_larger_than_sixty_four_kib() {
    let project = Project::new("acme");
    let config_dir = TempDir::new().expect("config dir is created");
    let claude_dir = project.dir().join(".claude");
    fs::create_dir_all(&claude_dir).expect(".claude dir is created");
    let big = format!(
        "{{\"language\":\"es\",\"pad\":\"{}\"}}",
        "x".repeat(64 * 1024 + 1)
    );
    fs::write(claude_dir.join("settings.json"), big).expect("oversized settings is written");
    write_settings(config_dir.path(), "settings.json", "fr");

    let (code, stdout, stderr) = run_for(&project, config_dir.path());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), expected_language_output("fr"));
}

#[test]
fn it_should_skip_an_unreadable_settings_file() {
    let project = Project::new("acme");
    let config_dir = TempDir::new().expect("config dir is created");
    let claude_dir = project.dir().join(".claude");
    write_settings(&claude_dir, "settings.json", "es");
    write_settings(config_dir.path(), "settings.json", "fr");
    let _guard = Unreadable::new(&claude_dir);

    let (code, stdout, stderr) = run_for(&project, config_dir.path());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), expected_language_output("fr"));
}

#[test]
fn it_should_skip_an_invalid_json_settings_file() {
    let project = Project::new("acme");
    let config_dir = TempDir::new().expect("config dir is created");
    let claude_dir = project.dir().join(".claude");
    fs::create_dir_all(&claude_dir).expect(".claude dir is created");
    fs::write(claude_dir.join("settings.json"), "{not json").expect("invalid json is written");
    write_settings(config_dir.path(), "settings.json", "fr");

    let (code, stdout, stderr) = run_for(&project, config_dir.path());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), expected_language_output("fr"));
}

#[test]
fn it_should_print_nothing_and_exit_zero_when_nothing_to_inject_with_marker() {
    let project = Project::new("acme");
    let config_dir = TempDir::new().expect("config dir is created");

    let (code, stdout, stderr) = run_for(&project, config_dir.path());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_print_nothing_and_exit_zero_when_nothing_to_inject_without_marker() {
    let dir = TempDir::new().expect("temp dir is created");
    let config_dir = TempDir::new().expect("config dir is created");

    let (code, stdout, stderr) = run_subagent_start(
        &subagent_payload(dir.path(), "oh-my-hexflow:analyst"),
        None,
        Some(config_dir.path()),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_print_nothing_and_exit_zero_when_subagent_start_stdin_is_not_json() {
    let config_dir = TempDir::new().expect("config dir is created");

    let (code, stdout, stderr) =
        run_subagent_start("not json at all\n", None, Some(config_dir.path()));

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_prefer_the_managed_settings_over_local_project_and_user_settings() {
    let project = Project::new("acme");
    let config_dir = TempDir::new().expect("config dir is created");
    let managed = TempDir::new().expect("managed dir is created");
    write_settings(managed.path(), "managed-settings.json", "it");
    write_settings(&project.dir().join(".claude"), "settings.local.json", "es");
    write_settings(&project.dir().join(".claude"), "settings.json", "fr");
    write_settings(config_dir.path(), "settings.json", "de");

    let (code, stdout, stderr) = run_with_managed(
        &project,
        config_dir.path(),
        &managed.path().join("managed-settings.json"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), expected_language_output("it"));
}

#[test]
fn it_should_ignore_a_symlinked_managed_settings_file() {
    let project = Project::new("acme");
    let config_dir = TempDir::new().expect("config dir is created");
    let managed = TempDir::new().expect("managed dir is created");
    write_settings(managed.path(), "real.json", "it");
    symlink(
        managed.path().join("real.json"),
        managed.path().join("managed-settings.json"),
    )
    .expect("symlink is created");
    write_settings(&project.dir().join(".claude"), "settings.json", "fr");

    let (code, stdout, stderr) = run_with_managed(
        &project,
        config_dir.path(),
        &managed.path().join("managed-settings.json"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), expected_language_output("fr"));
}

#[test]
fn it_should_fall_through_when_the_managed_settings_path_does_not_exist() {
    let project = Project::new("acme");
    let config_dir = TempDir::new().expect("config dir is created");
    let managed = TempDir::new().expect("managed dir is created");
    write_settings(config_dir.path(), "settings.json", "de");

    let (code, stdout, stderr) = run_with_managed(
        &project,
        config_dir.path(),
        &managed.path().join("managed-settings.json"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), expected_language_output("de"));
}

#[test]
fn it_should_not_look_for_managed_settings_when_the_environment_has_no_path() {
    let project = Project::new("acme");
    let config_dir = TempDir::new().expect("config dir is created");
    write_settings(config_dir.path(), "managed-settings.json", "it");
    write_settings(
        &project.dir().join(".claude"),
        "managed-settings.json",
        "it",
    );
    write_settings(config_dir.path(), "settings.json", "de");

    let (code, stdout, stderr) = run_for(&project, config_dir.path());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), expected_language_output("de"));
}
