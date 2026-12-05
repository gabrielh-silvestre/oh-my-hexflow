use std::fs;
use std::os::unix::fs::{FileTypeExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::support;
use nix::sys::stat::Mode;
use nix::unistd::mkfifo;
use serde_json::{Value, json};
use support::git::git_ok;
use support::hook::{json_line, pre_tool_use};
use support::inproc::run_cli_at;
use support::project::Project;
use tempfile::TempDir;

const DEFAULT_SPECS: &str = ".omhl/specs";
const FOLDER: &str = "wi-one__slug";
const BRANCH: &str = "feat/wi-one__slug";
const FREEZE_MARK: &str = ".frozen";
const NOTES_GITIGNORE: &str = "# omhl creates this file once, when the notes folder is born.\n# Edit or delete it to version the notes: omhl never recreates it.\n*\n";

struct ReadOnly(PathBuf);

impl ReadOnly {
    fn new(dir: &Path) -> ReadOnly {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o555))
            .expect("directory permissions are set read-only");
        ReadOnly(dir.to_owned())
    }
}

impl Drop for ReadOnly {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
    }
}

fn write_payload(path: &Path) -> String {
    pre_tool_use(
        "Write",
        None,
        &json!({
            "file_path": path,
            "content": "updated\n",
        }),
    )
}

fn edit_payload(path: &Path) -> String {
    pre_tool_use(
        "Edit",
        None,
        &json!({
            "file_path": path,
            "old_string": "initial",
            "new_string": "updated",
        }),
    )
}

fn deny_json(reason: &str) -> Value {
    json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": reason,
        }
    })
}

fn seed_file(project: &Project, folder: &str, name: &str) -> PathBuf {
    let dir = project.dir().join(DEFAULT_SPECS).join(folder);
    fs::create_dir_all(&dir).expect("spec folder is created");
    let file = dir.join(name);
    fs::write(&file, "initial\n").expect("spec file is written");

    file
}

fn frozen_reason(main_folder: &Path, next_amendment: &str) -> String {
    format!(
        "spec-frozen: the spec in {} is frozen because the work item has a branch or the {FREEZE_MARK} mark, or the mark could not be read; to correct it, record a divergence and create the amendment {} (Write of a new file)",
        main_folder.display(),
        main_folder.join(next_amendment).display()
    )
}

#[test]
fn it_should_allow_silently_when_tool_is_not_an_edit_and_has_no_cwd() {
    let stdin = json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Read",
        "tool_input": { "file_path": "/tmp/any.md" }
    })
    .to_string();

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &stdin,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_allow_a_spec_path_outside_any_marker_and_git_repo() {
    let dir = TempDir::new().expect("temp directory is created");
    let spec = dir
        .path()
        .join(DEFAULT_SPECS)
        .join(FOLDER)
        .join("part-01.md");

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&spec),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_allow_a_spec_path_inside_a_git_repo_without_a_marker() {
    let dir = TempDir::new().expect("temp directory is created");
    git_ok(dir.path(), &["init", "-q", "-b", "main"]);
    let spec = dir
        .path()
        .join(DEFAULT_SPECS)
        .join(FOLDER)
        .join("part-01.md");

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&spec),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_editing_under_dot_git_without_calling_git() {
    let project = Project::new("acme");
    let dot_git = project.dir().join(".git");
    fs::create_dir_all(&dot_git).expect(".git directory is created");
    fs::write(
        dot_git.join("config"),
        "[core]\n\trepositoryformatversion = 999\n",
    )
    .expect("broken config");
    let spec_under_git = dot_git.join(DEFAULT_SPECS).join(FOLDER).join("part-01.md");
    let expected = format!(
        "git-dir-protected: {} is under a .git folder of an omhl project, which the spec lock relies on; only the owner changes it, outside Claude Code: ask the owner and do not change it through any tool",
        spec_under_git.display()
    );

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &edit_payload(&spec_under_git),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(json_line(&stdout), deny_json(&expected));
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_editing_under_dot_git_reached_through_parent_dir() {
    let project = Project::new("acme");
    let dot_git = project.dir().join(".git");
    fs::create_dir_all(&dot_git).expect(".git directory is created");
    let via_parent = project.dir().join(".omhl/../.git/HEAD");
    let expected = format!(
        "git-dir-protected: {} is under a .git folder of an omhl project, which the spec lock relies on; only the owner changes it, outside Claude Code: ask the owner and do not change it through any tool",
        via_parent.display()
    );

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&via_parent),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(json_line(&stdout), deny_json(&expected));
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_editing_under_dot_git_reached_through_a_symlink() {
    let project = Project::new("acme");
    let dot_git = project.dir().join(".git");
    fs::create_dir_all(&dot_git).expect(".git directory is created");
    let target = dot_git.join("config");
    fs::write(&target, "[core]\n").expect("config is written");
    let link = project.dir().join("git-link");
    symlink(&dot_git, &link).expect("symlink to .git is created");
    let via_link = link.join("config");
    let physical = fs::canonicalize(&target).expect("target canonicalizes");
    let expected = format!(
        "git-dir-protected: {} is under a .git folder of an omhl project, which the spec lock relies on; only the owner changes it, outside Claude Code: ask the owner and do not change it through any tool",
        physical.display()
    );

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &edit_payload(&via_link),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(json_line(&stdout), deny_json(&expected));
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_writing_a_spec_inside_a_linked_worktree_pointing_to_the_main_folder() {
    let project = Project::with_git("acme");
    let scratch = TempDir::new().expect("scratch dir is created");
    let linked = scratch.path().join("wt");
    git_ok(
        project.dir(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            BRANCH,
            &linked.to_string_lossy(),
        ],
    );
    let spec_in_wt = linked.join(DEFAULT_SPECS).join(FOLDER).join("part-01.md");
    let main_folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);
    let expected = format!(
        "spec-in-linked-worktree: specs live in the main directory, not in a linked worktree; write it under {}",
        main_folder.display()
    );

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&spec_in_wt),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(json_line(&stdout), deny_json(&expected));
    assert_eq!(stderr, "");
}

#[test]
fn it_should_allow_writing_an_existing_part_when_work_item_has_no_branch_and_no_freeze_mark() {
    let project = Project::with_git("acme");
    let part = seed_file(&project, FOLDER, "part-01.md");

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&part),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_allow_editing_an_existing_part_when_work_item_has_no_branch_and_no_freeze_mark() {
    let project = Project::with_git("acme");
    let part = seed_file(&project, FOLDER, "part-01.md");

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &edit_payload(&part),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_allow_creating_a_new_part_when_work_item_has_no_branch_and_no_freeze_mark() {
    let project = Project::with_git("acme");
    seed_file(&project, FOLDER, "part-01.md");
    let second = project
        .dir()
        .join(DEFAULT_SPECS)
        .join(FOLDER)
        .join("part-02.md");

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&second),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_edit_over_an_existing_part_of_a_spec_frozen_by_branch() {
    let project = Project::with_git("acme");
    let part = seed_file(&project, FOLDER, "part-01.md");
    git_ok(project.dir(), &["branch", BRANCH]);
    let main_folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &edit_payload(&part),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(
        json_line(&stdout),
        deny_json(&frozen_reason(&main_folder, "amendment-01.md"))
    );
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_multi_edit_over_an_existing_part_of_a_spec_frozen_by_branch() {
    let project = Project::with_git("acme");
    let part = seed_file(&project, FOLDER, "part-01.md");
    git_ok(project.dir(), &["branch", BRANCH]);
    let main_folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);
    let stdin = json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "MultiEdit",
        "tool_input": {
            "file_path": part,
            "edits": [{ "old_string": "initial", "new_string": "updated" }]
        }
    })
    .to_string();

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &stdin,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(
        json_line(&stdout),
        deny_json(&frozen_reason(&main_folder, "amendment-01.md"))
    );
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_write_over_an_existing_part_of_a_spec_frozen_by_branch() {
    let project = Project::with_git("acme");
    let part = seed_file(&project, FOLDER, "part-01.md");
    git_ok(project.dir(), &["branch", BRANCH]);
    let main_folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&part),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(
        json_line(&stdout),
        deny_json(&frozen_reason(&main_folder, "amendment-01.md"))
    );
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_edit_over_an_existing_part_of_a_spec_frozen_by_mark_only() {
    let project = Project::with_git("acme");
    let part = seed_file(&project, FOLDER, "part-01.md");
    seed_file(&project, FOLDER, FREEZE_MARK);
    let main_folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &edit_payload(&part),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout.lines().count(), 1, "only one JSON line on stdout");
    assert_eq!(
        json_line(&stdout),
        deny_json(&frozen_reason(&main_folder, "amendment-01.md"))
    );
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_creating_a_new_part_in_a_frozen_spec_folder() {
    let project = Project::with_git("acme");
    seed_file(&project, FOLDER, "part-01.md");
    seed_file(&project, FOLDER, FREEZE_MARK);
    let main_folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);
    let second = main_folder.join("part-02.md");

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&second),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(
        json_line(&stdout),
        deny_json(&frozen_reason(&main_folder, "amendment-01.md"))
    );
    assert_eq!(stderr, "");
}

#[test]
fn it_should_allow_creating_the_next_english_amendment_in_an_english_frozen_folder() {
    let project = Project::with_git("acme");
    seed_file(&project, FOLDER, "part-01.md");
    seed_file(&project, FOLDER, FREEZE_MARK);
    let amendment = project
        .dir()
        .join(DEFAULT_SPECS)
        .join(FOLDER)
        .join("amendment-01.md");

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&amendment),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_allow_creating_the_next_english_amendment_in_a_mixed_language_frozen_folder() {
    let project = Project::with_git("acme");
    seed_file(&project, FOLDER, "parte-01.md");
    seed_file(&project, FOLDER, "part-02.md");
    seed_file(&project, FOLDER, FREEZE_MARK);
    let amendment = project
        .dir()
        .join(DEFAULT_SPECS)
        .join(FOLDER)
        .join("amendment-01.md");

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&amendment),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_allow_creating_the_next_portuguese_amendment_in_a_portuguese_only_frozen_folder() {
    let project = Project::with_git("acme");
    seed_file(&project, FOLDER, "parte-01.md");
    seed_file(&project, FOLDER, FREEZE_MARK);
    let amendment = project
        .dir()
        .join(DEFAULT_SPECS)
        .join(FOLDER)
        .join("emenda-01.md");

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&amendment),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_allow_creating_the_next_amendment_after_a_numbering_gap() {
    let project = Project::with_git("acme");
    seed_file(&project, FOLDER, "part-01.md");
    seed_file(&project, FOLDER, "amendment-03.md");
    seed_file(&project, FOLDER, FREEZE_MARK);
    let next = project
        .dir()
        .join(DEFAULT_SPECS)
        .join(FOLDER)
        .join("amendment-04.md");

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&next),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_a_new_amendment_that_skips_a_number_and_name_the_expected_one() {
    let project = Project::with_git("acme");
    seed_file(&project, FOLDER, "part-01.md");
    seed_file(&project, FOLDER, "amendment-01.md");
    seed_file(&project, FOLDER, FREEZE_MARK);
    let main_folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);
    let skipped = main_folder.join("amendment-03.md");

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&skipped),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(
        json_line(&stdout),
        deny_json(&frozen_reason(&main_folder, "amendment-02.md"))
    );
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_writing_over_an_existing_amendment_in_a_frozen_folder() {
    let project = Project::with_git("acme");
    seed_file(&project, FOLDER, "part-01.md");
    let existing = seed_file(&project, FOLDER, "amendment-01.md");
    seed_file(&project, FOLDER, FREEZE_MARK);
    let main_folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&existing),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(
        json_line(&stdout),
        deny_json(&frozen_reason(&main_folder, "amendment-02.md"))
    );
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_editing_an_existing_amendment_in_a_frozen_folder() {
    let project = Project::with_git("acme");
    seed_file(&project, FOLDER, "part-01.md");
    let existing = seed_file(&project, FOLDER, "amendment-01.md");
    seed_file(&project, FOLDER, FREEZE_MARK);
    let main_folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &edit_payload(&existing),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(
        json_line(&stdout),
        deny_json(&frozen_reason(&main_folder, "amendment-02.md"))
    );
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_editing_the_freeze_mark_itself() {
    let project = Project::with_git("acme");
    seed_file(&project, FOLDER, "part-01.md");
    let mark = seed_file(&project, FOLDER, FREEZE_MARK);
    let main_folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &edit_payload(&mark),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(
        json_line(&stdout),
        deny_json(&frozen_reason(&main_folder, "amendment-01.md"))
    );
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_writing_a_spec_file_in_a_nonexistent_folder_of_a_frozen_work_item() {
    let project = Project::with_git("acme");
    git_ok(project.dir(), &["branch", BRANCH]);
    let main_folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);
    let spec = main_folder.join("part-01.md");
    let expected = format!(
        "spec-folder-unknown: the work item is frozen (it has a branch or the {FREEZE_MARK} mark, or the mark could not be read) and {} does not exist; spec files are only written in the existing spec folder of the work item",
        main_folder.display()
    );

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&spec),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(json_line(&stdout), deny_json(&expected));
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_writing_a_project_marker_inside_a_frozen_spec_folder() {
    let project = Project::with_git("acme");
    seed_file(&project, FOLDER, "part-01.md");
    seed_file(&project, FOLDER, FREEZE_MARK);
    let main_folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);
    let marker = main_folder.join(".omhl.toml");
    let expected = format!(
        "spec-frozen: the spec in {} is frozen, and the project marker files (.omhl.toml and .omhl/) are neither created nor edited in the spec folder of a frozen work item",
        main_folder.display()
    );

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&marker),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(json_line(&stdout), deny_json(&expected));
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_writing_under_omhl_dir_inside_a_frozen_spec_folder() {
    let project = Project::with_git("acme");
    seed_file(&project, FOLDER, "part-01.md");
    seed_file(&project, FOLDER, FREEZE_MARK);
    let main_folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);
    let nested_workflow = main_folder.join(".omhl/workflow.toml");
    let expected = format!(
        "spec-frozen: the spec in {} is frozen, and the project marker files (.omhl.toml and .omhl/) are neither created nor edited in the spec folder of a frozen work item",
        main_folder.display()
    );

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&nested_workflow),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(json_line(&stdout), deny_json(&expected));
    assert_eq!(stderr, "");
}

#[test]
fn it_should_allow_creating_a_new_non_spec_file_in_a_frozen_folder() {
    let project = Project::with_git("acme");
    seed_file(&project, FOLDER, "part-01.md");
    seed_file(&project, FOLDER, FREEZE_MARK);
    let notes = project
        .dir()
        .join(DEFAULT_SPECS)
        .join(FOLDER)
        .join("notes.md");

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&notes),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_skip_a_planted_invalid_marker_and_still_deny_editing_a_frozen_part() {
    let project = Project::with_git("acme");
    let part = seed_file(&project, FOLDER, "part-01.md");
    seed_file(&project, FOLDER, FREEZE_MARK);
    let main_folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);
    let planted = main_folder.join(".omhl.toml");
    fs::write(&planted, "not = [valid toml").expect("invalid marker is planted");

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &edit_payload(&part),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(
        json_line(&stdout),
        deny_json(&frozen_reason(&main_folder, "amendment-01.md"))
    );
    assert_eq!(stderr, "");
    assert_eq!(
        fs::read_to_string(&planted).expect("planted file remains"),
        "not = [valid toml"
    );
}

#[test]
fn it_should_skip_a_planted_symlink_marker_and_still_deny_editing_a_frozen_part() {
    let project = Project::with_git("acme");
    let part = seed_file(&project, FOLDER, "part-01.md");
    seed_file(&project, FOLDER, FREEZE_MARK);
    let main_folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);
    let planted = main_folder.join(".omhl.toml");
    symlink(project.dir().join(".omhl.toml"), &planted).expect("symlink marker is planted");

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &edit_payload(&part),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(
        json_line(&stdout),
        deny_json(&frozen_reason(&main_folder, "amendment-01.md"))
    );
    assert_eq!(stderr, "");
    assert!(
        fs::symlink_metadata(&planted)
            .expect("symlink metadata")
            .file_type()
            .is_symlink()
    );
}

#[test]
fn it_should_skip_a_planted_invalid_marker_in_specs_dir_and_still_deny_editing_a_frozen_part() {
    let project = Project::with_git("acme");
    let part = seed_file(&project, FOLDER, "part-01.md");
    seed_file(&project, FOLDER, FREEZE_MARK);
    let main_folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);
    let planted = project.dir().join(DEFAULT_SPECS).join(".omhl.toml");
    fs::write(&planted, "not = [valid toml").expect("invalid marker is planted");

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &edit_payload(&part),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(
        json_line(&stdout),
        deny_json(&frozen_reason(&main_folder, "amendment-01.md"))
    );
    assert_eq!(stderr, "");
    assert_eq!(
        fs::read_to_string(&planted).expect("planted file remains"),
        "not = [valid toml"
    );
}

#[test]
fn it_should_skip_a_planted_garbage_marker_and_still_deny_editing_a_frozen_part() {
    let project = Project::with_git("acme");
    let part = seed_file(&project, FOLDER, "part-01.md");
    seed_file(&project, FOLDER, FREEZE_MARK);
    let main_folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);
    let planted = main_folder.join(".omhl.toml");
    fs::write(&planted, [0xff, 0xfe, 0x00]).expect("garbage marker is planted");

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &edit_payload(&part),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(
        json_line(&stdout),
        deny_json(&frozen_reason(&main_folder, "amendment-01.md"))
    );
    assert_eq!(stderr, "");
    assert_eq!(
        fs::read(&planted).expect("planted bytes remain"),
        [0xff, 0xfe, 0x00]
    );
}

#[test]
fn it_should_skip_a_planted_fifo_marker_without_hanging_and_deny_editing_a_frozen_part() {
    let project = Project::with_git("acme");
    let part = seed_file(&project, FOLDER, "part-01.md");
    seed_file(&project, FOLDER, FREEZE_MARK);
    let main_folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);
    let planted = main_folder.join(".omhl.toml");
    mkfifo(&planted, Mode::from_bits_truncate(0o600)).expect("fifo is created");

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &edit_payload(&part),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(
        json_line(&stdout),
        deny_json(&frozen_reason(&main_folder, "amendment-01.md"))
    );
    assert_eq!(stderr, "");
    assert!(
        fs::symlink_metadata(&planted)
            .expect("fifo metadata")
            .file_type()
            .is_fifo()
    );
    assert_eq!(
        fs::read_to_string(&part).expect("part remains unchanged"),
        "initial\n"
    );
}

#[test]
fn it_should_deny_changing_specs_dir_in_workflow_when_a_work_item_has_a_branch() {
    let project = Project::with_git("acme");
    git_ok(project.dir(), &["branch", BRANCH]);
    let workflow = project.dir().join(".omhl/workflow.toml");
    let stdin = json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Write",
        "tool_input": {
            "file_path": workflow,
            "content": "version = 1\n\n[specs]\ndir = \"custom-specs\"\n",
        }
    })
    .to_string();
    let expected = format!(
        "spec-dir-frozen: this edit would change specs.dir from \"{DEFAULT_SPECS}\" to \"custom-specs\" in {} while the spec of work item wi-one is frozen, which would release the spec lock; only the owner changes specs.dir, outside Claude Code: ask the owner and do not change it through any tool",
        workflow.display()
    );

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &stdin,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(json_line(&stdout), deny_json(&expected));
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_changing_specs_dir_in_workflow_when_a_spec_has_only_a_freeze_mark() {
    let project = Project::with_git("acme");
    seed_file(&project, FOLDER, FREEZE_MARK);
    let workflow = project.dir().join(".omhl/workflow.toml");
    let stdin = json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Write",
        "tool_input": {
            "file_path": workflow,
            "content": "version = 1\n\n[specs]\ndir = \"custom-specs\"\n",
        }
    })
    .to_string();
    let expected = format!(
        "spec-dir-frozen: this edit would change specs.dir from \"{DEFAULT_SPECS}\" to \"custom-specs\" in {} while the spec of work item wi-one is frozen, which would release the spec lock; only the owner changes specs.dir, outside Claude Code: ask the owner and do not change it through any tool",
        workflow.display()
    );

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &stdin,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(json_line(&stdout), deny_json(&expected));
    assert_eq!(stderr, "");
}

#[test]
fn it_should_heal_freeze_marks_and_allow_changing_branch_format_in_workflow() {
    let project = Project::with_git("acme");
    seed_file(&project, FOLDER, "part-01.md");
    git_ok(project.dir(), &["branch", BRANCH]);
    let workflow = project.dir().join(".omhl/workflow.toml");
    let stdin = json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Write",
        "tool_input": {
            "file_path": workflow,
            "content": "version = 1\n\n[branch]\nformat = \"work/<id>/<type>/<slug>\"\n",
        }
    })
    .to_string();
    let mark = project
        .dir()
        .join(DEFAULT_SPECS)
        .join(FOLDER)
        .join(FREEZE_MARK);

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &stdin,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
    assert!(mark.exists(), "freeze mark was healed");
}

#[test]
fn it_should_deny_changing_branch_format_when_a_spec_folder_cannot_be_marked() {
    let project = Project::with_git("acme");
    seed_file(&project, FOLDER, "part-01.md");
    git_ok(project.dir(), &["branch", BRANCH]);
    let folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);
    let _ro = ReadOnly::new(&folder);
    let workflow = project.dir().join(".omhl/workflow.toml");
    let stdin = json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Write",
        "tool_input": {
            "file_path": workflow,
            "content": "version = 1\n\n[branch]\nformat = \"work/<id>/<type>/<slug>\"\n",
        }
    })
    .to_string();
    let expected = format!(
        "branch-format-unmarked: this edit would change branch.format while the spec folder {} of work item wi-one has no freeze mark, which would release the spec lock; write the mark with `omhl hook branch-created --branch '{BRANCH}'` and retry the edit",
        folder.display()
    );

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &stdin,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(json_line(&stdout), deny_json(&expected));
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_an_edit_that_leaves_the_project_marker_invalid() {
    let project = Project::new("acme");
    let marker = project.dir().join(".omhl.toml");
    let stdin = json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Write",
        "tool_input": {
            "file_path": marker,
            "content": "version = 2\ntenant = \"acme\"\n",
        }
    })
    .to_string();
    let expected = format!(
        "marker-protected: this edit would leave {} without a valid project marker, which the spec lock relies on; keep it a valid marker or ask the owner, and do not change it through any tool",
        marker.display()
    );

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &stdin,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(json_line(&stdout), deny_json(&expected));
    assert_eq!(stderr, "");
}

#[test]
fn it_should_allow_an_edit_that_keeps_the_project_marker_valid() {
    let project = Project::new("acme");
    let marker = project.dir().join(".omhl.toml");
    let stdin = json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Write",
        "tool_input": {
            "file_path": marker,
            "content": "version = 1\ntenant = \"beta\"\n",
        }
    })
    .to_string();

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &stdin,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_a_recognized_spec_path_with_spec_lock_unavailable_when_git_fails() {
    let project = Project::new("acme");
    let part = seed_file(&project, FOLDER, "part-01.md");

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &edit_payload(&part),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    let parsed = json_line(&stdout);
    let reason = parsed["hookSpecificOutput"]["permissionDecisionReason"]
        .as_str()
        .expect("reason is a string");
    assert_eq!(parsed, deny_json(reason));
    assert!(
        reason.starts_with("spec-lock-unavailable: the spec lock could not decide the edit for wi-one: checking the main directory failed ("),
        "reason: {reason}"
    );
    assert!(
        reason.ends_with("; the edit stays denied until this is fixed"),
        "reason: {reason}"
    );
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_changing_workflow_specs_dir_with_spec_lock_unavailable_when_git_fails() {
    let project = Project::new("acme");
    let workflow = project.dir().join(".omhl/workflow.toml");
    let stdin = json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Write",
        "tool_input": {
            "file_path": workflow,
            "content": "version = 1\n\n[specs]\ndir = \"custom-specs\"\n",
        }
    })
    .to_string();

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &stdin,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    let parsed = json_line(&stdout);
    let reason = parsed["hookSpecificOutput"]["permissionDecisionReason"]
        .as_str()
        .expect("reason is a string");
    assert_eq!(parsed, deny_json(reason));
    assert!(
        reason.starts_with(&format!(
            "spec-lock-unavailable: the spec lock could not decide the edit for {}: checking the main directory failed (",
            workflow.display()
        )),
        "reason: {reason}"
    );
    assert!(
        reason.ends_with("; the edit stays denied until this is fixed"),
        "reason: {reason}"
    );
    assert_eq!(stderr, "");
}

fn seed_many_entries(folder: &Path, count: usize) {
    fs::create_dir_all(folder).expect("spec folder is created");
    for index in 0..count {
        fs::write(folder.join(format!("e-{index:05}.md")), "").expect("entry is written");
    }
}

#[test]
fn it_should_deny_with_spec_lock_unavailable_when_spec_folder_exceeds_ten_thousand_entries() {
    let project = Project::with_git("acme");
    let folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);
    seed_many_entries(&folder, 10_001);
    let part = folder.join("part-01.md");
    let expected = "spec-lock-unavailable: the spec lock could not decide the edit for wi-one: listing the files of the spec folder failed (the specs folder has too many entries); the edit stays denied until this is fixed";

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&part),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(json_line(&stdout), deny_json(expected));
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_with_spec_lock_unavailable_when_spec_folder_is_a_regular_file() {
    let project = Project::with_git("acme");
    let specs_dir = project.dir().join(DEFAULT_SPECS);
    fs::create_dir_all(&specs_dir).expect("specs dir is created");
    let folder_file = specs_dir.join(FOLDER);
    fs::write(&folder_file, "not a directory\n").expect("regular file is written");
    let part = folder_file.join("part-01.md");
    let expected = "spec-lock-unavailable: the spec lock could not decide the edit for wi-one: listing the files of the spec folder failed (the specs folder cannot be read); the edit stays denied until this is fixed";
    let expected_notice = json!({
        "error": {
            "code": "path-unresolvable",
            "message": "the physical path of the edited file cannot be resolved; the lock decided by the lexical path only",
            "details": []
        }
    });

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&part),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(json_line(&stdout), deny_json(expected));
    assert_eq!(json_line(&stderr), expected_notice);
}

#[test]
fn it_should_create_the_notes_folder_and_gitignore_when_editing_under_notes() {
    let project = Project::new("acme");
    let note = project.dir().join(".omhl/notes/memo.md");
    let gitignore = project.dir().join(".omhl/notes/.gitignore");

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&note),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
    assert_eq!(
        fs::read_to_string(&gitignore).expect("notes .gitignore is created"),
        NOTES_GITIGNORE
    );
}

#[test]
fn it_should_emit_notes_folder_unwritable_on_stderr_and_keep_allow_when_omhl_dir_is_read_only() {
    let project = Project::new("acme");
    let omhl_dir = project.dir().join(".omhl");
    fs::create_dir_all(&omhl_dir).expect(".omhl dir is created");
    let _ro = ReadOnly::new(&omhl_dir);
    let note = omhl_dir.join("notes/memo.md");
    let expected_notice = json!({
        "error": {
            "code": "notes-folder-unwritable",
            "message": "the .omhl/notes folder could not be created; the lock allowed the write anyway",
            "details": []
        }
    });

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &write_payload(&note),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(json_line(&stderr), expected_notice);
}

#[test]
fn it_should_heal_freeze_marks_for_every_local_work_item_branch_on_spec_lock() {
    let project = Project::with_git("acme");
    let first_part = seed_file(&project, FOLDER, "part-01.md");
    seed_file(&project, "wi-two__other", "part-01.md");
    git_ok(project.dir(), &["branch", BRANCH]);
    git_ok(project.dir(), &["branch", "feat/wi-two__other"]);
    let first_mark = project
        .dir()
        .join(DEFAULT_SPECS)
        .join(FOLDER)
        .join(FREEZE_MARK);
    let second_mark = project
        .dir()
        .join(DEFAULT_SPECS)
        .join("wi-two__other")
        .join(FREEZE_MARK);
    let main_folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &edit_payload(&first_part),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(
        json_line(&stdout),
        deny_json(&frozen_reason(&main_folder, "amendment-01.md"))
    );
    assert_eq!(stderr, "");
    assert!(first_mark.exists(), "first work item mark healed");
    assert!(second_mark.exists(), "second work item mark healed");
}

#[test]
fn it_should_emit_freeze_mark_unwritable_once_on_stderr_and_keep_verdict() {
    let project = Project::with_git("acme");
    let part = seed_file(&project, FOLDER, "part-01.md");
    git_ok(project.dir(), &["branch", BRANCH]);
    let folder = project.dir().join(DEFAULT_SPECS).join(FOLDER);
    let _ro = ReadOnly::new(&folder);
    let expected_notice = json!({
        "error": {
            "code": "freeze-mark-unwritable",
            "message": "the freeze mark of work item one could not be written; the lock decided without it",
            "details": []
        }
    });

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &edit_payload(&part),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(
        json_line(&stdout),
        deny_json(&frozen_reason(&folder, "amendment-01.md"))
    );
    assert_eq!(stderr.lines().count(), 1, "one notice line");
    assert_eq!(json_line(&stderr), expected_notice);
}

#[test]
fn it_should_release_with_input_too_large_on_stderr_when_hook_payload_exceeds_one_mib() {
    let project = Project::with_git("acme");
    let part = seed_file(&project, FOLDER, "part-01.md");
    seed_file(&project, FOLDER, FREEZE_MARK);
    let padding = "a".repeat(1_048_577);
    let stdin = json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Write",
        "tool_input": {
            "file_path": part,
            "content": padding,
        }
    })
    .to_string();
    let expected_error = json!({
        "error": {
            "code": "input-too-large",
            "message": "input is larger than 1048576 bytes",
            "details": []
        }
    });

    let (code, stdout, stderr) = run_cli_at(
        Path::new("."),
        Path::new("."),
        false,
        &["hook", "spec-lock"],
        &stdin,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(json_line(&stderr), expected_error);
}
