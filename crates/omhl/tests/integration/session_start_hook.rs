use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::ExitCode;

use crate::support;
use serde_json::{Value, json};
use support::git::{git_in, git_ok};
use support::hook::json_line;
use support::inproc::{base_env, run_cli_at, run_cli_with_env};
use support::output_agent_report::context_text;
use support::project::{Project, database_exists};
use tempfile::TempDir;

fn additional_context_of(stdout: &str) -> String {
    json_line(stdout)["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .expect("additionalContext")
        .to_owned()
}

fn system_message_of(stdout: &str) -> Option<String> {
    json_line(stdout)
        .get("systemMessage")
        .and_then(|value| value.as_str().map(str::to_owned))
}

fn run_session_start(cwd: &Path, xdg: &Path, stdin: &str) -> (ExitCode, String, String) {
    run_cli_at(cwd, xdg, true, &["hook", "session-start"], stdin)
}

fn force_install_hooks(project: &Project) -> std::path::PathBuf {
    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "hooks", "install", "--force"],
        "",
    );
    let stdout = (code == ExitCode::SUCCESS)
        .then_some(stdout)
        .expect(&stderr);

    std::path::PathBuf::from(
        json_line(&stdout)["hooks_path"]
            .as_str()
            .expect("hooks_path"),
    )
}

fn assert_no_hooks_config_or_scripts(project: &Project) {
    let probed = git_in(
        project.dir(),
        &["config", "--local", "--get", "core.hooksPath"],
    );
    assert_eq!(probed.status.code(), Some(1));
    assert_eq!(probed.stdout.as_slice(), b"");
    assert!(!project.xdg().join("omhl/hooks").exists());
}

fn run_session_start_with_language(
    project_dir: &Path,
    xdg: &Path,
    language: Option<&str>,
    stdin: &str,
) -> (ExitCode, String, String) {
    let mut env = base_env(xdg, true);
    env.claude.plugin_option_language = language.map(Into::into);
    run_cli_with_env(project_dir, &env, &["hook", "session-start"], stdin)
}

#[test]
fn it_should_create_no_database_when_session_start_runs_outside_a_project() {
    let outside = TempDir::new().expect("outside dir is created");
    let xdg = TempDir::new().expect("xdg dir is created");
    let payload = json!({ "cwd": outside.path() }).to_string();

    let (code, stdout, stderr) = run_session_start(outside.path(), xdg.path(), &payload);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
    assert!(!database_exists(xdg.path()));
}

#[test]
fn it_should_find_the_marker_from_a_subdirectory_cwd_in_session_start() {
    let project = Project::with_git("acme");
    let expected_context = context_text(&project);
    let sub = project.dir().join("crates/app");
    fs::create_dir_all(&sub).expect("subdir is created");
    let payload = json!({ "cwd": sub }).to_string();

    let (code, stdout, stderr) = run_session_start(project.dir(), project.xdg(), &payload);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let envelope = json_line(&stdout);
    assert_eq!(
        envelope["hookSpecificOutput"]["hookEventName"],
        json!("SessionStart")
    );
    assert_eq!(additional_context_of(&stdout), expected_context);
}

#[test]
fn it_should_emit_no_language_line_in_session_start_even_with_plugin_option_language() {
    let project = Project::with_git("acme");
    let payload = json!({ "cwd": project.dir() }).to_string();

    let (code, stdout, stderr) =
        run_session_start_with_language(project.dir(), project.xdg(), Some("pt-BR"), &payload);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let envelope = json_line(&stdout);
    assert_eq!(
        envelope["hookSpecificOutput"]["hookEventName"],
        json!("SessionStart")
    );
    let context = additional_context_of(&stdout);
    assert!(!context.contains("addressed to the person"), "{context}");
    assert!(!context.contains("pt-BR"), "{context}");
}

#[test]
fn it_should_refuse_session_start_with_invalid_json_on_stdin() {
    let project = Project::with_git("acme");

    let (code, stdout, stderr) = run_session_start(project.dir(), project.xdg(), "{not json");

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let err: Value = json_line(&stderr);
    assert_eq!(err["error"]["code"], json!("input-invalid-json"));
}

#[test]
fn it_should_refuse_session_start_with_a_relative_cwd() {
    let project = Project::with_git("acme");
    let payload = json!({ "cwd": "relative/path" }).to_string();

    let (code, stdout, stderr) = run_session_start(project.dir(), project.xdg(), &payload);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let err: Value = json_line(&stderr);
    assert_eq!(err["error"]["code"], json!("invalid-hook-input"));
}

#[test]
fn it_should_refuse_session_start_on_an_invalid_marker_without_climbing() {
    let parent = Project::new("acme");
    let child = parent.dir().join("nested");
    fs::create_dir_all(&child).expect("child dir is created");
    fs::write(child.join(".omhl.toml"), "not valid toml [").expect("invalid marker written");
    let payload = json!({ "cwd": child }).to_string();

    let (code, stdout, stderr) = run_session_start(&child, parent.xdg(), &payload);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let err: Value = json_line(&stderr);
    assert_eq!(err["error"]["code"], json!("invalid-marker"));
}

#[test]
fn it_should_keep_the_database_untouched_when_session_start_reports_pending_extensions() {
    let project = Project::with_git("acme");
    fs::create_dir_all(project.dir().join(".omhl/guidelines")).expect("guidelines dir");
    fs::write(
        project.dir().join(".omhl/guidelines/tone.toml"),
        "kind = \"business\"\ntext = \"Keep tone brief.\"\n",
    )
    .expect("guideline file written");
    let payload = json!({ "cwd": project.dir() }).to_string();

    let (code, stdout, stderr) = run_session_start(project.dir(), project.xdg(), &payload);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let context = additional_context_of(&stdout);
    assert!(
        context.contains("NOTE: 1 extension change(s) not loaded into tenant acme; run omhl load"),
        "{context}"
    );
    let (get_code, get_out, get_err) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "get", "guidelines.tone"],
        "",
    );
    assert_eq!(get_code, ExitCode::SUCCESS, "{get_err}");
    assert_eq!(json_line(&get_out), json!({ "node": null }));
}

#[test]
fn it_should_omit_extension_notices_when_extensions_are_in_sync() {
    let project = Project::with_git("acme");
    let payload = json!({ "cwd": project.dir() }).to_string();

    let (code, stdout, stderr) = run_session_start(project.dir(), project.xdg(), &payload);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let envelope = json_line(&stdout);
    let context = additional_context_of(&stdout);
    assert!(!context.contains("NOTE:"), "{context}");
    assert!(
        !context.contains("WARNING: extensions not checked"),
        "{context}"
    );
    assert!(system_message_of(&stdout).is_none(), "{envelope}");
    assert_no_hooks_config_or_scripts(&project);
}

#[test]
fn it_should_summarize_extension_failure_counts_without_paths_within_480_chars() {
    let project = Project::with_git("acme");
    fs::create_dir_all(project.dir().join(".omhl/guidelines")).expect("guidelines dir");
    fs::write(
        project.dir().join(".omhl/guidelines/broken-one.toml"),
        "not valid toml [",
    )
    .expect("first bad guideline written");
    fs::write(
        project.dir().join(".omhl/guidelines/broken-two.toml"),
        "not valid toml [",
    )
    .expect("second bad guideline written");
    let render_text = context_text(&project);
    let payload = json!({ "cwd": project.dir() }).to_string();

    let (code, stdout, stderr) = run_session_start(project.dir(), project.xdg(), &payload);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let warning =
        "WARNING: extensions not checked (invalid-toml x2); run omhl load --dry-run for details";
    let context = additional_context_of(&stdout);
    assert_eq!(context, format!("{render_text}\n{warning}\n"));
    let warning_line = context
        .lines()
        .find(|line| line.starts_with("WARNING: extensions not checked ("))
        .expect("warning line is present");
    assert_eq!(warning_line, warning);
    assert!(!warning_line.contains("broken-one"), "{warning_line}");
    assert!(!warning_line.contains("broken-two"), "{warning_line}");
    assert!(warning_line.len() <= 480, "len={}", warning_line.len());
}

#[test]
fn it_should_warn_about_an_invalid_main_workflow_in_session_start_context() {
    let project = Project::with_git("acme");
    project.write_workflow("version = [\n");
    let payload = json!({ "cwd": project.dir() }).to_string();

    let (code, stdout, stderr) = run_session_start(project.dir(), project.xdg(), &payload);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let context = additional_context_of(&stdout);
    assert!(context.contains("invalid-workflow-config"), "{context}");
}

#[test]
fn it_should_include_git_hooks_outdated_when_a_hook_script_is_different() {
    let project = Project::with_git("acme");
    project.write_workflow("version = 1\n\n[git]\nhooks = true\n");
    let hooks_path = force_install_hooks(&project);
    fs::write(hooks_path.join("pre-commit"), "#!/bin/sh\necho old\n").expect("old hook");
    let payload = json!({ "cwd": project.dir() }).to_string();

    let (code, stdout, stderr) = run_session_start(project.dir(), project.xdg(), &payload);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let notice = system_message_of(&stdout).expect("systemMessage is a string");
    assert!(notice.starts_with("git-hooks-outdated:"), "{notice}");
    assert!(additional_context_of(&stdout).contains(&notice));
}

#[test]
fn it_should_include_git_hooks_outdated_when_a_hook_script_is_missing() {
    let project = Project::with_git("acme");
    project.write_workflow("version = 1\n\n[git]\nhooks = true\n");
    let hooks_path = force_install_hooks(&project);
    fs::remove_file(hooks_path.join("pre-commit")).expect("pre-commit is removed");
    let payload = json!({ "cwd": project.dir() }).to_string();

    let (code, stdout, stderr) = run_session_start(project.dir(), project.xdg(), &payload);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let notice = "git-hooks-outdated: the omhl git hooks of this clone differ from what omhl hooks install writes now (pre-commit); installing the git hooks is an action of the person: the agent runs omhl hooks install only when the person asks";
    assert_eq!(system_message_of(&stdout).as_deref(), Some(notice));
    assert!(additional_context_of(&stdout).contains(notice));
}

#[test]
fn it_should_emit_no_git_warning_when_the_git_is_2_31_or_newer() {
    // This machine's git is 2.31 or newer, so the silent branch of the version notice is the one under test.
    let project = Project::with_git("acme");
    let payload = json!({ "cwd": project.dir() }).to_string();

    let (code, stdout, stderr) = run_session_start(project.dir(), project.xdg(), &payload);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let envelope = json_line(&stdout);
    assert!(system_message_of(&stdout).is_none(), "{envelope}");
    let context = additional_context_of(&stdout);
    assert!(
        !context.contains("WARNING: git was not found; omhl needs git 2.31 or newer"),
        "{context}"
    );
    assert!(
        !context.contains("is too old; omhl needs git 2.31 or newer"),
        "{context}"
    );
}

#[test]
fn it_should_emit_no_git_hooks_notice_when_the_installed_scripts_match() {
    let project = Project::with_git("acme");
    project.write_workflow("version = 1\n\n[git]\nhooks = true\n");
    let hooks_path = force_install_hooks(&project);
    let payload = json!({ "cwd": project.dir() }).to_string();

    let (code, stdout, stderr) = run_session_start(project.dir(), project.xdg(), &payload);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let envelope = json_line(&stdout);
    assert!(system_message_of(&stdout).is_none(), "{envelope}");
    assert_eq!(
        git_ok(
            project.dir(),
            &["config", "--local", "--get", "core.hooksPath"]
        )
        .trim(),
        hooks_path.to_string_lossy()
    );
    let mut names = fs::read_dir(&hooks_path)
        .expect("hooks dir")
        .map(|entry| {
            entry
                .expect("dir entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(
        names,
        vec![
            "post-commit",
            "post-merge",
            "pre-commit",
            "pre-merge-commit",
            "pre-push",
        ]
    );
}

#[test]
fn it_should_include_hooks_path_conflict_when_core_hooks_path_points_elsewhere() {
    let project = Project::with_git("acme");
    project.write_workflow("version = 1\n\n[git]\nhooks = true\n");
    git_ok(
        project.dir(),
        &["config", "core.hooksPath", "/tmp/other-hooks"],
    );
    let payload = json!({ "cwd": project.dir() }).to_string();

    let (code, stdout, stderr) = run_session_start(project.dir(), project.xdg(), &payload);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let notice = system_message_of(&stdout).expect("systemMessage is a string");
    assert!(notice.starts_with("hooks-path-conflict:"), "{notice}");
    assert!(notice.contains("--force"), "{notice}");
}

#[test]
fn it_should_include_hooks_existing_when_foreign_hook_exists_in_default_dir() {
    let project = Project::with_git("acme");
    project.write_workflow("version = 1\n\n[git]\nhooks = true\n");
    let hook_file = project.dir().join(".git/hooks/pre-commit");
    fs::create_dir_all(hook_file.parent().expect("parent")).expect("hooks dir");
    fs::write(&hook_file, "#!/bin/sh\nexit 0\n").expect("foreign hook written");
    let payload = json!({ "cwd": project.dir() }).to_string();

    let (code, stdout, stderr) = run_session_start(project.dir(), project.xdg(), &payload);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let notice = system_message_of(&stdout).expect("systemMessage is a string");
    assert!(notice.starts_with("hooks-existing:"), "{notice}");
    assert!(notice.contains("--force"), "{notice}");
}

#[test]
fn it_should_emit_no_git_hooks_notice_when_git_hooks_is_false() {
    let project = Project::with_git("acme");
    project.write_workflow("version = 1\n\n[git]\nhooks = false\n");
    let payload = json!({ "cwd": project.dir() }).to_string();

    let (code, stdout, stderr) = run_session_start(project.dir(), project.xdg(), &payload);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let envelope = json_line(&stdout);
    assert!(system_message_of(&stdout).is_none(), "{envelope}");
    assert_no_hooks_config_or_scripts(&project);
}

#[test]
fn it_should_emit_no_git_hooks_notice_when_workflow_is_unreadable() {
    let project = Project::with_git("acme");
    project.write_workflow("version = [\n");
    let payload = json!({ "cwd": project.dir() }).to_string();

    let (code, stdout, stderr) = run_session_start(project.dir(), project.xdg(), &payload);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let envelope = json_line(&stdout);
    assert!(system_message_of(&stdout).is_none(), "{envelope}");
    assert_no_hooks_config_or_scripts(&project);
}

#[test]
fn it_should_report_freeze_mark_unwritable_on_stderr_and_keep_session_start_stdout_valid() {
    let project = Project::with_git("acme");
    let target = TempDir::new().expect("symlink target is created");
    fs::create_dir_all(project.dir().join(".omhl/specs")).expect("specs dir is created");
    symlink(target.path(), project.dir().join(".omhl/specs/wi-w1__link"))
        .expect("spec symlink is created");
    git_ok(project.dir(), &["branch", "feat/wi-w1__link"]);
    let payload = json!({ "cwd": project.dir() }).to_string();

    let (code, stdout, stderr) = run_session_start(project.dir(), project.xdg(), &payload);

    assert_eq!(code, ExitCode::SUCCESS);
    let mut output = json_line(&stdout);
    let context = additional_context_of(&stdout);
    assert!(!context.is_empty());
    output["hookSpecificOutput"]["additionalContext"] = json!("<rendered>");
    assert_eq!(
        output,
        json!({
            "hookSpecificOutput": {
                "hookEventName": "SessionStart",
                "additionalContext": "<rendered>",
            }
        })
    );
    assert_eq!(stderr.matches('\n').count(), 1);
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "freeze-mark-unwritable",
                "message": "the freeze mark of work item w1 could not be written; the lock decided without it",
                "details": [],
            }
        })
    );
}
