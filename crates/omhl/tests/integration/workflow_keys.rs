use std::fs;
use std::process::ExitCode;

use crate::support;
use omhl::ports::workflow::read_policy;
use omhl::workflow::config::NestingConfig;
use serde_json::json;
use support::agent_author;
use support::forge::forge;
use support::git::git_ok;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::omhl::{
    assert_invalid_workflow_refusal, find_warning, forge_open_work_item, node_item, work_item_data,
};
use support::project::Project;
use support::spec::VALID_PART;

const WORK_ITEM: &str = "work-items.w1";

fn gate_worktree(project: &Project, branch: &str) -> (ExitCode, String, String) {
    run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "gate-worktree", "--branch", branch],
        "",
    )
}

#[test]
fn it_should_warn_invalid_workflow_config_in_check_run_when_native_run_names_another_check() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[native.run.\"checks.lint\"]\nrun = [\"true\"]\ntimeout_secs = 10\n",
    ));
    forge_open_work_item(&project, work_item_data("Login"));
    git_ok(project.dir(), &["switch", "-q", "-c", "chore/wi-w1__x"]);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "--format",
            "json",
            "check",
            "run",
            "--event",
            "before-commit",
        ],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let output = json_line(&stdout);
    let warning = find_warning(&output, "invalid-workflow-config");
    assert!(
        warning["message"]
            .as_str()
            .expect("message")
            .contains("native.run.checks.lint: only checks.run-tests takes a command"),
        "{warning}"
    );
    assert_eq!(
        warning["hint"],
        json!(
            "fix the workflow file named in the message; `omhl load --dry-run` details the problem"
        )
    );
}

#[test]
fn it_should_keep_default_atoms_and_add_listed_ones_for_a_default_prefix() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[prefix.feat]\nrequire = [\"agent-premise\"]\n",
    ));
    forge_open_work_item(&project, work_item_data("Login"));

    let (code, stdout, stderr) = gate_worktree(&project, "feat/wi-w1__login");

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let parsed = json_line(&stderr);
    assert_eq!(parsed["error"]["code"], json!("worktree-gate-refused"));
    assert_eq!(
        parsed["error"]["details"][0]["context"]["missing"],
        json!(["business-premise", "spec", "agent-premise"])
    );
}

#[test]
fn it_should_keep_default_atoms_when_a_default_prefix_lists_empty_require() {
    let project = Project::with_workflow(Some("version = 1\n\n[prefix.feat]\nrequire = []\n"));
    forge_open_work_item(&project, work_item_data("Login"));

    let (code, stdout, stderr) = gate_worktree(&project, "feat/wi-w1__login");

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let parsed = json_line(&stderr);
    assert_eq!(parsed["error"]["code"], json!("worktree-gate-refused"));
    assert_eq!(
        parsed["error"]["details"][0]["context"]["missing"],
        json!(["business-premise", "spec"])
    );
}

#[test]
fn it_should_give_a_new_prefix_only_its_listed_atoms() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[prefix.spike]\nrequire = [\"agent-premise\"]\n",
    ));
    forge_open_work_item(&project, work_item_data("Login"));

    let (code, stdout, stderr) = gate_worktree(&project, "spike/wi-w1__explore");

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let parsed = json_line(&stderr);
    assert_eq!(parsed["error"]["code"], json!("worktree-gate-refused"));
    assert_eq!(
        parsed["error"]["details"][0]["context"]["missing"],
        json!(["agent-premise"])
    );
}

#[test]
fn it_should_default_specs_dir_to_dot_omhl_specs_in_spec_init() {
    let project = Project::with_workflow(Some("version = 1\n"));
    forge_open_work_item(&project, work_item_data("Login"));

    let (code, _, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "spec", "init", "--", WORK_ITEM, "login"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert!(
        project
            .dir()
            .join(".omhl/specs/wi-w1__login/part-01.md")
            .is_file()
    );
}

#[test]
fn it_should_override_specs_dir_in_spec_init() {
    let project = Project::with_workflow(Some("version = 1\n\n[specs]\ndir = \"docs/specs\"\n"));
    forge_open_work_item(&project, work_item_data("Login"));

    let (code, _, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "spec", "init", "--", WORK_ITEM, "login"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert!(
        project
            .dir()
            .join("docs/specs/wi-w1__login/part-01.md")
            .is_file()
    );
    assert!(!project.dir().join(".omhl/specs").exists());
}

#[test]
fn it_should_replace_default_placeholders_when_specs_placeholders_is_configured() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[specs]\nplaceholders = [\"WIP\"]\ncite_business_premise = false\n",
    ));
    forge(
        &project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Login")),
            node_item(
                "premises.login-rule",
                "premise",
                json!({
                    "text": "Users log in.",
                    "kind": "business",
                    "work_item": WORK_ITEM,
                    "status": "confirmed",
                    "confirmed_by": {
                        "by": "person:ana",
                        "question": "Q?",
                        "answer": "A.",
                    },
                }),
            ),
        ],
    );
    let spec_dir = project.dir().join(".omhl/specs/wi-w1__login");
    fs::create_dir_all(&spec_dir).expect("spec dir");
    let with_todo = VALID_PART.replace("No placeholders here.", "TODO: keep going.");
    fs::write(spec_dir.join("part-01.md"), with_todo).expect("part written");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "spec", "validate", WORK_ITEM],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout)["ok"], json!(true));
}

#[test]
fn it_should_default_promotion_min_work_items_to_three_in_report_recurrences() {
    let project = Project::with_workflow(Some("version = 1\n"));

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "report", "recurrences"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), json!({ "min": 3, "recurrences": [] }));
}

#[test]
fn it_should_override_promotion_min_work_items_in_report_recurrences() {
    let project = Project::with_workflow(Some("version = 1\n\n[promotion]\nmin_work_items = 1\n"));

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "report", "recurrences"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), json!({ "min": 1, "recurrences": [] }));
}

#[test]
fn it_should_refuse_gate_delivery_when_promotion_min_work_items_is_zero() {
    let project = Project::with_workflow(Some("version = 1\n\n[promotion]\nmin_work_items = 0\n"));
    assert_invalid_workflow_refusal(
        &project,
        &["--format", "json", "gate-delivery", "work-items.missing"],
        "promotion.min_work_items must be at least 1 at line 4, column 18",
    );
}

#[test]
fn it_should_refuse_gate_delivery_when_native_checks_has_an_unknown_id() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[native]\nchecks = [\"checks.unknown\"]\n",
    ));
    assert_invalid_workflow_refusal(
        &project,
        &["--format", "json", "gate-delivery", "work-items.missing"],
        "native.checks must list only native check ids at line 4, column 11",
    );
}

#[test]
fn it_should_refuse_gate_delivery_when_interview_threshold_is_zero() {
    let project = Project::with_workflow(Some("version = 1\n\n[interview]\nthreshold = 0.0\n"));
    assert_invalid_workflow_refusal(
        &project,
        &["--format", "json", "gate-delivery", "work-items.missing"],
        "interview.threshold must be in (0, 1]",
    );
}

#[test]
fn it_should_accept_an_interview_table_at_the_edge_of_the_valid_range() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[interview]\nthreshold = 1.0\n\n[interview.weights]\nobjective = 1.0\nconstraints = 0.0\nsuccess = 0.0\ncontext = 0.0\n",
    ));
    let mut data = work_item_data("Login");
    data["type"] = json!("chore");
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", data)],
    );

    let (code, _stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "gate-delivery", WORK_ITEM],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
}

#[test]
fn it_should_refuse_gate_delivery_when_prefix_has_an_unknown_key() {
    let project = Project::with_workflow(Some("version = 1\n\n[prefix.feat]\nunknown = true\n"));
    assert_invalid_workflow_refusal(
        &project,
        &["--format", "json", "gate-delivery", "work-items.missing"],
        "not a valid workflow file at line 4, column 1",
    );
}

#[test]
fn it_should_refuse_gate_delivery_when_provider_name_is_not_github() {
    let project = Project::with_workflow(Some("version = 1\n\n[provider]\nname = \"gitlab\"\n"));
    assert_invalid_workflow_refusal(
        &project,
        &["--format", "json", "gate-delivery", "work-items.missing"],
        "provider.name must be one of: github at line 4, column 8",
    );
}

#[test]
fn it_should_apply_independent_nesting_defaults_from_read_policy() {
    let cases = [
        (
            None,
            NestingConfig {
                min_owner_answers: 5,
                max_gaps: 15,
            },
        ),
        (
            Some("version = 1\n\n[nesting]\nmin_owner_answers = 2\n"),
            NestingConfig {
                min_owner_answers: 2,
                max_gaps: 15,
            },
        ),
        (
            Some("version = 1\n\n[nesting]\nmax_gaps = 8\n"),
            NestingConfig {
                min_owner_answers: 5,
                max_gaps: 8,
            },
        ),
    ];

    for (toml, expected) in cases {
        let project = Project::with_workflow(toml);
        let config = read_policy(project.dir()).expect("policy reads nesting defaults");
        assert_eq!(config.nesting, expected);
    }
}

#[test]
fn it_should_disable_only_the_zeroed_nesting_limit_from_read_policy() {
    let cases = [
        (
            "version = 1\n\n[nesting]\nmin_owner_answers = 0\n",
            NestingConfig {
                min_owner_answers: 0,
                max_gaps: 15,
            },
        ),
        (
            "version = 1\n\n[nesting]\nmax_gaps = 0\n",
            NestingConfig {
                min_owner_answers: 5,
                max_gaps: 0,
            },
        ),
    ];

    for (toml, expected) in cases {
        let project = Project::with_workflow(Some(toml));
        let config = read_policy(project.dir()).expect("policy reads zero limit");
        assert_eq!(config.nesting, expected);
    }
}

#[test]
fn it_should_refuse_invalid_and_unknown_nesting_keys_from_read_policy() {
    let cases = [
        (
            "version = 1\n\n[nesting]\nmin_owner_answers = -1\n",
            &["nesting.min_owner_answers", "4294967295"][..],
        ),
        (
            "version = 1\n\n[nesting]\nmax_gaps = \"15\"\n",
            &["nesting.max_gaps", "4294967295"][..],
        ),
        (
            "version = 1\n\n[nesting]\nunknown = 3\n",
            &["unknown", "min_owner_answers", "max_gaps"][..],
        ),
    ];

    for (toml, needles) in cases {
        let project = Project::with_workflow(Some(toml));
        let error = read_policy(project.dir()).expect_err("invalid nesting is refused");
        assert_eq!(error.code, "invalid-workflow-config");
        for needle in needles {
            assert!(
                error.message.contains(needle),
                "missing `{needle}` in: {}",
                error.message
            );
        }
    }
}
