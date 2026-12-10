use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use crate::support;
use serde_json::json;
use support::git::git_ok;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::merge_app::commit_workflow;
use support::project::Project;

const MARK_LINE: &str = "omhl-commit-mark v1\n";
const JSON_ONLY_REFUSAL: &str = "error: this command only prints JSON; use --format json\n\nUsage: omhl [OPTIONS] <COMMAND>\n\nFor more information, try '--help'.\n";

fn write_mark(project: &Project) -> PathBuf {
    let mark = project.dir().join(".git/omhl-commit-mark");
    fs::write(&mark, MARK_LINE).expect("commit mark is written");

    mark
}

fn assert_mark_kept(code: ExitCode, stdout: &str, stderr: &str, mark: &PathBuf) {
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(stdout), json!({ "consumed": false }));
    assert_eq!(fs::read_to_string(mark).expect("mark remains"), MARK_LINE);
}

#[test]
fn it_should_consume_the_commit_mark_on_post_commit_in_dry_run_with_mark_branch() {
    let project = Project::with_git("acme");
    project.switch_to_declared_develop();
    let mark = write_mark(&project);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hooks", "post-commit"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), json!({ "consumed": true }));
    assert!(!mark.exists(), "commit mark was deleted");
}

#[test]
fn it_should_consume_the_commit_mark_on_post_merge_without_squash_flag() {
    let project = Project::with_git("acme");
    project.switch_to_declared_develop();
    let mark = write_mark(&project);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hooks", "post-merge", "0"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), json!({ "consumed": true }));
    assert!(!mark.exists(), "commit mark was deleted");
}

#[test]
fn it_should_report_not_consumed_when_commit_mark_is_absent_on_dry_run_with_mark_branch() {
    let project = Project::with_git("acme");
    project.switch_to_declared_develop();
    let mark = project.dir().join(".git/omhl-commit-mark");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hooks", "post-commit"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), json!({ "consumed": false }));
    assert!(!mark.exists(), "no mark was created");
}

#[test]
fn it_should_leave_the_commit_mark_untouched_on_a_work_item_branch() {
    let project = Project::with_git("acme");
    git_ok(project.dir(), &["checkout", "-q", "-b", "feat/wi-w1__x"]);
    let mark = write_mark(&project);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hooks", "post-commit"],
        "",
    );

    assert_mark_kept(code, &stdout, &stderr, &mark);
}

#[test]
fn it_should_leave_the_commit_mark_untouched_on_main_branch() {
    let project = Project::with_git("acme");
    let mark = write_mark(&project);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hooks", "post-commit"],
        "",
    );

    assert_mark_kept(code, &stdout, &stderr, &mark);
}

#[test]
fn it_should_leave_the_commit_mark_untouched_on_a_dry_run_branch() {
    let project = Project::with_git("acme");
    commit_workflow(
        &project,
        "version = 1\n\n[[branch.exception]]\npattern = \"chore/dry\"\nmode = \"dry-run\"\n",
    );
    git_ok(project.dir(), &["checkout", "-q", "-b", "chore/dry"]);
    let mark = write_mark(&project);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hooks", "post-commit"],
        "",
    );

    assert_mark_kept(code, &stdout, &stderr, &mark);
}

#[test]
fn it_should_leave_the_commit_mark_untouched_on_a_skip_branch() {
    let project = Project::with_git("acme");
    commit_workflow(
        &project,
        "version = 1\n\n[[branch.exception]]\npattern = \"chore/skip\"\nmode = \"skip\"\n",
    );
    git_ok(project.dir(), &["checkout", "-q", "-b", "chore/skip"]);
    let mark = write_mark(&project);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hooks", "post-commit"],
        "",
    );

    assert_mark_kept(code, &stdout, &stderr, &mark);
}

#[test]
fn it_should_leave_the_commit_mark_untouched_on_post_merge_squash() {
    let project = Project::with_git("acme");
    project.switch_to_declared_develop();
    let mark = write_mark(&project);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hooks", "post-merge", "1"],
        "",
    );

    assert_mark_kept(code, &stdout, &stderr, &mark);
}

#[test]
fn it_should_report_not_consumed_without_probing_git_on_post_merge_squash() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hooks", "post-merge", "1"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), json!({ "consumed": false }));
}

#[test]
fn it_should_exit_two_on_post_commit_with_format_agent() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "agent", "hooks", "post-commit"],
        "",
    );

    assert_eq!(code, ExitCode::from(2));
    assert_eq!(stdout, "");
    assert_eq!(stderr, JSON_ONLY_REFUSAL);
}

#[test]
fn it_should_exit_two_on_post_merge_with_format_human() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "human", "hooks", "post-merge", "0"],
        "",
    );

    assert_eq!(code, ExitCode::from(2));
    assert_eq!(stdout, "");
    assert_eq!(stderr, JSON_ONLY_REFUSAL);
}

#[test]
fn it_should_refuse_post_commit_with_probe_failed_outside_a_git_repo() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hooks", "post-commit"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr)["error"]["details"],
        json!([{
            "path": "/snapshot",
            "code": "probe-failed",
            "message": "probe-failed",
        }])
    );
}
