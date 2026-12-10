use std::process::ExitCode;

use crate::support;
use support::inproc::run_cli_at;
use support::project::Project;

#[test]
fn it_should_accept_the_format_after_the_subcommand() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["list", "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(stdout, "{\"items\":[]}\n");
}

#[test]
fn it_should_let_format_after_subcommand_override_format_before_subcommand() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "human", "list", "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(stdout, "{\"items\":[]}\n");
}

#[test]
fn it_should_name_agent_as_the_default_output_format_in_the_help_of_get() {
    let project = Project::new("acme");

    let (code, stdout, stderr) =
        run_cli_at(project.dir(), project.xdg(), false, &["get", "--help"], "");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert!(stdout.contains(
        "      --format <FORMAT>            Output format: `agent` (text for agents), `human` (text for people) or `json` (one JSON line). The default of each command is in `omhl --help` and in the help of the command; a command whose default is `json` only prints JSON [possible values: agent, human, json]"
    ));
    assert!(stdout.contains("Default output format: agent."));
}

#[test]
fn it_should_name_json_as_the_default_output_format_in_the_help_of_gate_worktree() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["gate-worktree", "--help"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert!(stdout.contains(
        "      --format <FORMAT>            Output format: `agent` (text for agents), `human` (text for people) or `json` (one JSON line). The default of each command is in `omhl --help` and in the help of the command; a command whose default is `json` only prints JSON [possible values: agent, human, json]"
    ));
    assert!(stdout.contains("Default output format: json."));
}
