use crate::support;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::ExitCode;

use serde_json::json;
use support::git::git_ok;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::project::{Project, database_exists};
use tempfile::TempDir;

const SPEC_BODY: &str = "## Objective\n\nAllow login.\n";

fn create_spec_file(project: &Project, folder: &str, file: &str, content: &str) {
    let dir = project.dir().join(".omhl/specs").join(folder);
    fs::create_dir_all(&dir).expect("spec folder is created");
    fs::write(dir.join(file), content).expect("spec file is written");
}

fn bash_hook_payload(cwd: &Path, event_name: &str, command: &str) -> String {
    json!({
        "session_id": "s1",
        "hook_event_name": event_name,
        "cwd": cwd,
        "tool_name": "Bash",
        "tool_input": { "command": command },
    })
    .to_string()
}

#[test]
fn it_should_mark_all_unmarked_folders_of_a_work_item_branch_without_opening_the_db() {
    let project = Project::with_git("acme");
    create_spec_file(&project, "wi-w1__alpha", "parte-01.md", SPEC_BODY);
    create_spec_file(&project, "wi-w1__beta", "parte-01.md", SPEC_BODY);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "branch-created", "--branch", "feat/wi-w1__alpha"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({ "marked": ["wi-w1__alpha", "wi-w1__beta"], "already": [] })
    );
    assert!(
        project
            .dir()
            .join(".omhl/specs/wi-w1__alpha/.frozen")
            .is_file()
    );
    assert!(
        project
            .dir()
            .join(".omhl/specs/wi-w1__beta/.frozen")
            .is_file()
    );
    assert_eq!(
        fs::read(project.dir().join(".omhl/specs/wi-w1__alpha/parte-01.md")).expect("spec file"),
        SPEC_BODY.as_bytes()
    );
    assert_eq!(
        fs::read(project.dir().join(".omhl/specs/wi-w1__beta/parte-01.md")).expect("spec file"),
        SPEC_BODY.as_bytes()
    );
    assert!(!database_exists(project.xdg()));
}

#[test]
fn it_should_report_already_marked_folders_on_a_second_branch_created_run() {
    let project = Project::with_git("acme");
    create_spec_file(&project, "wi-w1__alpha", "parte-01.md", SPEC_BODY);
    fs::write(project.dir().join(".omhl/specs/wi-w1__alpha/.frozen"), "")
        .expect("freeze mark is written");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "branch-created", "--branch", "feat/wi-w1__alpha"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({ "marked": [], "already": ["wi-w1__alpha"] })
    );
}

#[test]
fn it_should_leave_specs_unmarked_for_a_non_work_item_feature_branch() {
    let project = Project::with_git("acme");
    create_spec_file(&project, "wi-w1__alpha", "parte-01.md", SPEC_BODY);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "branch-created", "--branch", "feat/login"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), json!({ "marked": [], "already": [] }));
    assert!(
        !project
            .dir()
            .join(".omhl/specs/wi-w1__alpha/.frozen")
            .exists()
    );
}

#[test]
fn it_should_leave_specs_unmarked_for_develop_branch() {
    let project = Project::with_git("acme");
    create_spec_file(&project, "wi-w1__alpha", "parte-01.md", SPEC_BODY);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "branch-created", "--branch", "develop"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), json!({ "marked": [], "already": [] }));
    assert!(
        !project
            .dir()
            .join(".omhl/specs/wi-w1__alpha/.frozen")
            .exists()
    );
}

#[test]
fn it_should_leave_specs_unmarked_for_main_branch() {
    let project = Project::with_git("acme");
    create_spec_file(&project, "wi-w1__alpha", "parte-01.md", SPEC_BODY);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "branch-created", "--branch", "main"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), json!({ "marked": [], "already": [] }));
    assert!(
        !project
            .dir()
            .join(".omhl/specs/wi-w1__alpha/.frozen")
            .exists()
    );
}

#[test]
fn it_should_exit_silently_with_zero_when_branch_created_runs_outside_any_marker() {
    let dir = TempDir::new().expect("temporary directory is created");
    let xdg = TempDir::new().expect("xdg directory is created");

    let (code, stdout, stderr) = run_cli_at(
        dir.path(),
        xdg.path(),
        false,
        &["hook", "branch-created", "--branch", "feat/wi-w1__alpha"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_succeed_when_branch_created_receives_invalid_json_on_stdin() {
    let project = Project::with_git("acme");
    create_spec_file(&project, "wi-w1__alpha", "parte-01.md", SPEC_BODY);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "branch-created", "--branch", "feat/wi-w1__alpha"],
        "not json{{",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({ "marked": ["wi-w1__alpha"], "already": [] })
    );
}

#[test]
fn it_should_mark_real_folders_first_and_fail_on_a_symlinked_spec_folder() {
    let project = Project::with_git("acme");
    let target = TempDir::new().expect("symlink target is created");
    create_spec_file(&project, "wi-w1__real", "parte-01.md", SPEC_BODY);
    symlink(target.path(), project.dir().join(".omhl/specs/wi-w1__link"))
        .expect("spec symlink is created");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "branch-created", "--branch", "feat/wi-w1__real"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "spec-store-unusable",
                "message": "the spec folder is a symlink",
                "details": [{
                    "path": "/work_item",
                    "code": "spec-store-unusable",
                    "message": "the spec folder is a symlink",
                }],
            }
        })
    );
    assert!(
        project
            .dir()
            .join(".omhl/specs/wi-w1__real/.frozen")
            .is_file()
    );
}

#[test]
fn it_should_ignore_a_regular_file_sharing_the_work_item_prefix_and_mark_the_real_folder() {
    let project = Project::with_git("acme");
    create_spec_file(&project, "wi-w1__real", "parte-01.md", SPEC_BODY);
    fs::write(project.dir().join(".omhl/specs/wi-w1__note"), "not a dir\n")
        .expect("regular file is written");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "branch-created", "--branch", "feat/wi-w1__real"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({ "marked": ["wi-w1__real"], "already": [] })
    );
    assert!(
        project
            .dir()
            .join(".omhl/specs/wi-w1__real/.frozen")
            .is_file()
    );
}

#[test]
fn it_should_read_the_branch_policy_from_head_when_main_workflow_is_invalid_toml() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[branch]\nformat = \"work/<id>/<type>/<slug>\"\n",
    ));
    create_spec_file(&project, "wi-w1__login", "parte-01.md", SPEC_BODY);
    fs::write(project.dir().join(".omhl/workflow.toml"), "not toml = [")
        .expect("invalid workflow is written");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "branch-created", "--branch", "work/w1/feat/login"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({ "marked": ["wi-w1__login"], "already": [] })
    );
    assert!(
        project
            .dir()
            .join(".omhl/specs/wi-w1__login/.frozen")
            .is_file()
    );
}

#[test]
fn it_should_mark_the_spec_and_exit_one_when_git_check_ignore_fails() {
    let project = Project::with_git("acme");
    create_spec_file(&project, "wi-w1__login", "parte-01.md", SPEC_BODY);
    git_ok(
        project.dir(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/other",
            ".worktrees/wt1",
        ],
    );
    // core.excludesFile pointing to a directory makes git check-ignore fail.
    let excludes = project.dir().to_string_lossy().into_owned();
    git_ok(project.dir(), &["config", "core.excludesFile", &excludes]);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "branch-created", "--branch", "feat/wi-w1__login"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "worktree-exclude-unreadable",
                "message": "git check-ignore could not tell whether the worktree folder is ignored; nothing was written to info/exclude",
                "details": [],
            }
        })
    );
    assert!(
        project
            .dir()
            .join(".omhl/specs/wi-w1__login/.frozen")
            .is_file()
    );
}

#[test]
fn it_should_heal_every_local_work_item_branch_on_post_tool_use_branch_birth() {
    let project = Project::with_git("acme");
    create_spec_file(&project, "wi-w1__one", "parte-01.md", SPEC_BODY);
    create_spec_file(&project, "wi-w2__two", "parte-01.md", SPEC_BODY);
    git_ok(project.dir(), &["branch", "feat/wi-w1__one"]);
    git_ok(project.dir(), &["branch", "fix/wi-w2__two"]);
    let payload = bash_hook_payload(
        project.dir(),
        "PostToolUse",
        "git switch -c feat/wi-w1__one",
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["hook", "branch-birth"],
        &payload,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
    assert!(
        project
            .dir()
            .join(".omhl/specs/wi-w1__one/.frozen")
            .is_file()
    );
    assert!(
        project
            .dir()
            .join(".omhl/specs/wi-w2__two/.frozen")
            .is_file()
    );
}

#[test]
fn it_should_heal_every_local_work_item_branch_on_post_tool_use_failure_branch_birth() {
    let project = Project::with_git("acme");
    create_spec_file(&project, "wi-w1__one", "parte-01.md", SPEC_BODY);
    create_spec_file(&project, "wi-w2__two", "parte-01.md", SPEC_BODY);
    git_ok(project.dir(), &["branch", "feat/wi-w1__one"]);
    git_ok(project.dir(), &["branch", "fix/wi-w2__two"]);
    let payload = bash_hook_payload(
        project.dir(),
        "PostToolUseFailure",
        "git switch -c feat/wi-w1__one",
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["hook", "branch-birth"],
        &payload,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
    assert!(
        project
            .dir()
            .join(".omhl/specs/wi-w1__one/.frozen")
            .is_file()
    );
    assert!(
        project
            .dir()
            .join(".omhl/specs/wi-w2__two/.frozen")
            .is_file()
    );
}

#[test]
fn it_should_leave_specs_unmarked_when_branch_birth_runs_before_any_branch_exists() {
    let project = Project::with_git("acme");
    create_spec_file(&project, "wi-w1__one", "parte-01.md", SPEC_BODY);
    let payload = bash_hook_payload(
        project.dir(),
        "PostToolUseFailure",
        "git switch -c feat/wi-w1__one",
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["hook", "branch-birth"],
        &payload,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
    assert!(
        !project
            .dir()
            .join(".omhl/specs/wi-w1__one/.frozen")
            .exists()
    );
}

#[test]
fn it_should_exit_silently_when_branch_birth_runs_outside_any_marker() {
    let dir = TempDir::new().expect("temporary directory is created");
    let xdg = TempDir::new().expect("xdg directory is created");
    let payload = bash_hook_payload(dir.path(), "PostToolUse", "git switch -c feat/wi-w1__one");

    let (code, stdout, stderr) = run_cli_at(
        dir.path(),
        xdg.path(),
        true,
        &["hook", "branch-birth"],
        &payload,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_emit_one_error_line_and_exit_zero_when_branch_birth_cannot_write_the_mark() {
    let project = Project::with_git("acme");
    let target = TempDir::new().expect("symlink target is created");
    fs::create_dir_all(project.dir().join(".omhl/specs")).expect("specs dir is created");
    symlink(target.path(), project.dir().join(".omhl/specs/wi-w1__link"))
        .expect("spec symlink is created");
    git_ok(project.dir(), &["branch", "feat/wi-w1__link"]);
    let payload = bash_hook_payload(
        project.dir(),
        "PostToolUse",
        "git switch -c feat/wi-w1__link",
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["hook", "branch-birth"],
        &payload,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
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

#[test]
fn it_should_heal_freeze_marks_on_session_start_for_branches_created_outside_the_plugin() {
    let project = Project::with_git("acme");
    create_spec_file(&project, "wi-w1__one", "parte-01.md", SPEC_BODY);
    git_ok(project.dir(), &["branch", "feat/wi-w1__one"]);
    let payload = json!({ "cwd": project.dir() }).to_string();

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["hook", "session-start"],
        &payload,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let mut output = json_line(&stdout);
    let context = output["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .expect("additionalContext is a string");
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
    assert!(
        project
            .dir()
            .join(".omhl/specs/wi-w1__one/.frozen")
            .is_file()
    );
}

#[test]
fn it_should_leave_a_deleted_branch_spec_unmarked_on_session_start() {
    let project = Project::with_git("acme");
    create_spec_file(&project, "wi-w1__one", "parte-01.md", SPEC_BODY);
    git_ok(project.dir(), &["branch", "feat/wi-w1__one"]);
    git_ok(project.dir(), &["branch", "-D", "feat/wi-w1__one"]);
    let payload = json!({ "cwd": project.dir() }).to_string();

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["hook", "session-start"],
        &payload,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let mut output = json_line(&stdout);
    let context = output["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .expect("additionalContext is a string");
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
    assert!(
        !project
            .dir()
            .join(".omhl/specs/wi-w1__one/.frozen")
            .exists()
    );
}

#[test]
fn it_should_append_the_relative_worktree_dir_to_info_exclude_when_not_ignored() {
    let project = Project::with_git("acme");
    git_ok(
        project.dir(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/other",
            ".worktrees/wt1",
        ],
    );
    let exclude_path = project.dir().join(".git/info/exclude");
    let before = fs::read_to_string(&exclude_path).expect("info/exclude is readable");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "branch-created", "--branch", "feat/other"],
        "",
    );

    let after = fs::read_to_string(&exclude_path).expect("info/exclude is readable");
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), json!({ "marked": [], "already": [] }));
    assert_eq!(after, format!("{before}/.worktrees/\n"));
}

#[test]
fn it_should_write_nothing_to_info_exclude_when_worktree_dir_is_outside_main_dir() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[worktree]\ndir = \"../outside-worktrees\"\n",
    ));
    let outside = TempDir::new().expect("outside directory is created");
    let outside_wt = outside.path().join("wt1");
    let outside_arg = outside_wt.to_string_lossy().into_owned();
    git_ok(
        project.dir(),
        &["worktree", "add", "-q", "-b", "feat/other", &outside_arg],
    );
    let exclude_path = project.dir().join(".git/info/exclude");
    let before = fs::read(&exclude_path).expect("info/exclude is readable");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "branch-created", "--branch", "feat/other"],
        "",
    );

    let after = fs::read(&exclude_path).expect("info/exclude is readable");
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), json!({ "marked": [], "already": [] }));
    assert_eq!(after, before);
}

#[test]
fn it_should_write_nothing_to_info_exclude_when_no_linked_worktree_exists_under_the_folder() {
    let project = Project::with_git("acme");
    let exclude_path = project.dir().join(".git/info/exclude");
    let before = fs::read(&exclude_path).expect("info/exclude is readable");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "branch-created", "--branch", "feat/other"],
        "",
    );

    let after = fs::read(&exclude_path).expect("info/exclude is readable");
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), json!({ "marked": [], "already": [] }));
    assert_eq!(after, before);
}

#[test]
fn it_should_write_nothing_to_info_exclude_when_the_worktree_folder_is_already_ignored() {
    let project = Project::with_git("acme");
    fs::write(project.dir().join(".gitignore"), "/.worktrees/\n").expect("gitignore is written");
    git_ok(project.dir(), &["add", ".gitignore"]);
    git_ok(project.dir(), &["commit", "-q", "-m", "ignore worktrees"]);
    git_ok(
        project.dir(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/other",
            ".worktrees/wt1",
        ],
    );
    let exclude_path = project.dir().join(".git/info/exclude");
    let before = fs::read(&exclude_path).expect("info/exclude is readable");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "branch-created", "--branch", "feat/other"],
        "",
    );

    let after = fs::read(&exclude_path).expect("info/exclude is readable");
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), json!({ "marked": [], "already": [] }));
    assert_eq!(after, before);
}

#[test]
fn it_should_report_worktree_exclude_unreadable_on_stderr_and_keep_session_start_stdout_valid() {
    let project = Project::with_git("acme");
    git_ok(
        project.dir(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/other",
            ".worktrees/wt1",
        ],
    );
    // core.excludesFile pointing to a directory makes git check-ignore fail.
    let excludes = project.dir().to_string_lossy().into_owned();
    git_ok(project.dir(), &["config", "core.excludesFile", &excludes]);
    let payload = json!({ "cwd": project.dir() }).to_string();

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["hook", "session-start"],
        &payload,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    let mut output = json_line(&stdout);
    let context = output["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .expect("additionalContext is a string");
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
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "worktree-exclude-unreadable",
                "message": "git check-ignore could not tell whether the worktree folder is ignored; nothing was written to info/exclude",
                "details": [],
            }
        })
    );
}
