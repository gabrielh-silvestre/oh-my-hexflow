use std::process::ExitCode;

use crate::support;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::project::Project;

const INVALID_WORKFLOW_NOTICE: &str = "WARNING: .omhl/workflow.toml is not accepted (invalid-workflow-config): gate-delivery and close refuse until it is fixed and no native check is printed meanwhile; run omhl load --dry-run for details";

#[test]
fn it_should_render_without_native_block_and_with_invalid_workflow_config_preamble_when_workflow_is_bad()
 {
    let project = Project::with_workflow(Some("version = 999\n"));

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "render"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let text = json_line(&stdout)["text"]
        .as_str()
        .expect("render output has text")
        .to_owned();
    assert_eq!(text.lines().nth(2), Some(INVALID_WORKFLOW_NOTICE));
    assert!(!text.contains("checks.run-tests"), "text: {text}");
}
