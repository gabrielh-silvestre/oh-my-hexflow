use std::process::ExitCode;

use crate::support;
use support::agent_author;
use support::forge::forge;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::omhl::{OUTCOME_RULE, list_refusal, node_item, work_item_data};
use support::project::Project;
use support::session::chain_head;

const JSON_ONLY_REFUSAL: &str = "error: this command only prints JSON; use --format json\n\nUsage: omhl [OPTIONS] <COMMAND>\n\nFor more information, try '--help'.\n";

fn assert_json_only_refusal(code: ExitCode, stdout: &str, stderr: &str) {
    assert_eq!(code, ExitCode::from(2));
    assert_eq!(stdout, "");
    assert_eq!(stderr, JSON_ONLY_REFUSAL);
}

#[test]
fn it_should_default_an_active_command_to_agent_text_starting_with_a_cross_on_error() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["list", "--where", "status=nope"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "✘ invalid-arguments · value is not one of the values the field allows: assumed, confirmed, open, closed\n  - /where/0\n"
    );
}

#[test]
fn it_should_default_a_deferred_command_to_one_json_line() {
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
    assert_eq!(stdout, "{\"consumed\":false}\n");
}

#[test]
fn it_should_print_the_default_json_line_of_a_deferred_command_with_format_json() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "hooks", "post-merge", "1"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(stdout, "{\"consumed\":false}\n");
}

#[test]
fn it_should_refuse_format_agent_for_hook_session_start_before_running() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "agent", "hook", "session-start"],
        "",
    );

    assert_json_only_refusal(code, &stdout, &stderr);
}

#[test]
fn it_should_refuse_format_agent_for_hook_spec_lock_before_running() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "agent", "hook", "spec-lock"],
        "",
    );

    assert_json_only_refusal(code, &stdout, &stderr);
}

#[test]
fn it_should_refuse_format_agent_for_hook_agent_role_before_running() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "agent", "hook", "agent-role"],
        "",
    );

    assert_json_only_refusal(code, &stdout, &stderr);
}

#[test]
fn it_should_refuse_format_agent_for_hook_subagent_start_before_running() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "agent", "hook", "subagent-start"],
        "",
    );

    assert_json_only_refusal(code, &stdout, &stderr);
}

#[test]
fn it_should_refuse_format_agent_for_hook_branch_created_before_running() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "--format",
            "agent",
            "hook",
            "branch-created",
            "--branch",
            "feat/wi-w1__x",
        ],
        "",
    );

    assert_json_only_refusal(code, &stdout, &stderr);
}

#[test]
fn it_should_refuse_format_agent_for_hook_branch_birth_before_running() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "agent", "hook", "branch-birth"],
        "",
    );

    assert_json_only_refusal(code, &stdout, &stderr);
}

#[test]
fn it_should_refuse_format_agent_for_hook_command_guard_before_running() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "agent", "hook", "command-guard"],
        "",
    );

    assert_json_only_refusal(code, &stdout, &stderr);
}

#[test]
fn it_should_refuse_format_agent_for_hook_mcp_merge_guard_before_running() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "agent", "hook", "mcp-merge-guard"],
        "",
    );

    assert_json_only_refusal(code, &stdout, &stderr);
}

#[test]
fn it_should_refuse_format_agent_for_hook_mcp_write_warning_before_running() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "agent", "hook", "mcp-write-warning"],
        "",
    );

    assert_json_only_refusal(code, &stdout, &stderr);
}

#[test]
fn it_should_refuse_format_human_for_hook_session_start_before_running() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "human", "hook", "session-start"],
        "",
    );

    assert_json_only_refusal(code, &stdout, &stderr);
}

#[test]
fn it_should_print_one_compact_lf_terminated_sorted_key_json_line_on_success() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "verify"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let (_, head) = chain_head(&project.db_path());
    assert_eq!(
        stdout,
        format!(
            "{{\"breaks\":[],\"chain_head\":\"{head}\",\"ok\":true,\"total_breaks\":0,\"total_records\":0}}\n"
        )
    );
}

#[test]
fn it_should_print_one_compact_lf_terminated_sorted_key_error_line_on_stderr() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "--format",
            "json",
            "list",
            "--type",
            "premise",
            "--where",
            "status=nope",
        ],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "{\"error\":{\"code\":\"invalid-arguments\",\"details\":[{\"code\":\"invalid-arguments\",\"message\":\"value is not one of the values the field allows: assumed, confirmed\",\"path\":\"/where/0\"}],\"message\":\"value is not one of the values the field allows: assumed, confirmed\"}}\n"
    );
}

#[test]
fn it_should_refuse_attest_with_invalid_outcome_listing_accepted_outcomes_and_leaving_chain_unchanged()
 {
    let project = Project::new("acme");
    forge(
        &project,
        agent_author(),
        vec![node_item(
            "work-items.w1",
            "work-item",
            work_item_data("Payroll"),
        )],
    );
    let before = chain_head(&project.db_path());

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "--format",
            "json",
            "attest",
            "checks.run-tests",
            "work-items.w1",
            "--outcome",
            "nope",
        ],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(json_line(&stderr), list_refusal("/outcome", OUTCOME_RULE));
    assert_eq!(chain_head(&project.db_path()), before);
}
