use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use crate::support;
use hexcore::AppendItem;
use serde_json::json;
use support::agent_author;
use support::forge::forge;
use support::git::{commit_marker, git_ok};
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::nesting::{
    CHILD, CHILD_BRANCH, FEAT_CHILD_BRANCH, NO_ANSWER_MINIMUM, PARENT, PARENT_BRANCH, SIBLING,
    answer_release, commit_all, delivered_child, eligible_sprint, failed_delivery_child,
    open_child, owner_answers,
};
use support::omhl::{closed_with_gate, node_item, work_item_data};
use support::project::{DEVELOP_WORKFLOW, Project, database_exists};
use support::spec::write_valid_spec;
use support::unreadable::Unreadable;
use tempfile::TempDir;

const WORK_ITEM: &str = "work-items.w1";
const BRANCH: &str = "feat/wi-w1__login";
const CONFIRMED_BY: (&str, &str, &str) = ("person:ana", "Is it right?", "Yes, it is.");

fn run_gate(project: &Project, branch: &str) -> (ExitCode, String, String) {
    run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["gate-worktree", "--branch", branch],
        "",
    )
}

fn premise_item(id: &str, kind: &str, confirmed: bool, late: bool) -> AppendItem {
    let mut data = json!({
        "text": "Premise text",
        "kind": kind,
        "work_item": WORK_ITEM,
        "status": if confirmed { "confirmed" } else { "assumed" },
    });
    if confirmed {
        data["confirmed_by"] = json!({
            "by": CONFIRMED_BY.0,
            "question": CONFIRMED_BY.1,
            "answer": CONFIRMED_BY.2,
        });
    }
    if late {
        data["origin"] = json!("late");
    }
    node_item(id, "premise", data)
}

#[test]
fn it_should_exit_silently_without_creating_a_database_when_no_marker_exists() {
    let dir = TempDir::new().expect("repo dir is created");
    let xdg = TempDir::new().expect("xdg dir is created");
    fs::write(dir.path().join("README.md"), "hello\n").expect("file is written");
    commit_marker(dir.path());

    let (code, stdout, stderr) = run_cli_at(
        dir.path(),
        xdg.path(),
        false,
        &["gate-worktree", "--branch", BRANCH],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
    assert!(!database_exists(xdg.path()));
}

#[test]
fn it_should_exit_silently_with_format_json_when_no_marker_exists() {
    let dir = TempDir::new().expect("repo dir is created");
    let xdg = TempDir::new().expect("xdg dir is created");
    fs::write(dir.path().join("README.md"), "hello\n").expect("file is written");
    commit_marker(dir.path());

    let (code, stdout, stderr) = run_cli_at(
        dir.path(),
        xdg.path(),
        false,
        &["--format", "json", "gate-worktree", "--branch", BRANCH],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
    assert!(!database_exists(xdg.path()));
}

#[test]
fn it_should_refuse_format_agent_with_usage_exit_code() {
    let project = Project::with_workflow(None);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "agent", "gate-worktree", "--branch", "main"],
        "",
    );

    assert_eq!(code, ExitCode::from(2));
    assert_eq!(stdout, "");
    assert!(
        stderr.starts_with("error: this command only prints JSON; use --format json\n"),
        "stderr: {stderr}"
    );
}

#[test]
fn it_should_refuse_format_human_with_usage_exit_code() {
    let project = Project::with_workflow(None);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "human", "gate-worktree", "--branch", "main"],
        "",
    );

    assert_eq!(code, ExitCode::from(2));
    assert_eq!(stdout, "");
    assert!(
        stderr.starts_with("error: this command only prints JSON; use --format json\n"),
        "stderr: {stderr}"
    );
}

#[test]
fn it_should_refuse_with_invalid_project_dir_when_the_project_dir_does_not_exist() {
    let scratch = TempDir::new().expect("scratch dir is created");
    let xdg = TempDir::new().expect("xdg dir is created");
    let missing = scratch.path().join("missing");

    let (code, stdout, stderr) = run_cli_at(
        &missing,
        xdg.path(),
        false,
        &["gate-worktree", "--branch", "main"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "invalid-project-dir",
                "message": "the project directory does not exist",
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_fail_with_main_dir_unknown_when_git_cannot_find_the_main_dir() {
    let project = Project::new("acme");
    fs::write(project.dir().join(".git"), "gitdir: /nonexistent\n")
        .expect("broken git pointer is written");

    let (code, stdout, stderr) = run_gate(&project, "main");

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "main-dir-unknown",
                "message": "the main directory of the repository cannot be resolved",
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_allow_main_as_an_exempt_branch_without_opening_the_database() {
    let project = Project::with_workflow(None);

    let (code, stdout, stderr) = run_gate(&project, "main");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({ "allowed": true, "branch": "main", "reason": "exempt-branch" })
    );
    assert!(!database_exists(project.xdg()));
}

#[test]
fn it_should_allow_a_dry_run_with_mark_exception_as_an_exempt_branch() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[branch]\n[[branch.exception]]\npattern = \"develop\"\nmode = \"dry-run-with-mark\"\n",
    ));

    let (code, stdout, stderr) = run_gate(&project, "develop");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({ "allowed": true, "branch": "develop", "reason": "exempt-branch" })
    );
    assert!(!database_exists(project.xdg()));
}

#[test]
fn it_should_allow_a_skip_exception_as_an_exempt_branch() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[branch]\n[[branch.exception]]\npattern = \"poc/*\"\nmode = \"skip\"\n",
    ));

    let (code, stdout, stderr) = run_gate(&project, "poc/trial");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({ "allowed": true, "branch": "poc/trial", "reason": "exempt-branch" })
    );
    assert!(!database_exists(project.xdg()));
}

#[test]
fn it_should_answer_exempt_branch_rather_than_worktree_exists_when_exempt_branch_has_a_worktree() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[branch]\n[[branch.exception]]\npattern = \"develop\"\nmode = \"dry-run-with-mark\"\n",
    ));
    let scratch = TempDir::new().expect("scratch dir is created");
    let wt: PathBuf = scratch.path().join("wt");
    git_ok(
        project.dir(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "develop",
            &wt.to_string_lossy(),
        ],
    );

    let (code, stdout, stderr) = run_gate(&project, "develop");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({ "allowed": true, "branch": "develop", "reason": "exempt-branch" })
    );
    assert!(!database_exists(project.xdg()));
}

#[test]
fn it_should_allow_a_branch_that_already_has_a_worktree() {
    let project = Project::with_workflow(None);
    let scratch = TempDir::new().expect("scratch dir is created");
    let wt: PathBuf = scratch.path().join("wt");
    git_ok(
        project.dir(),
        &["worktree", "add", "-q", "-b", BRANCH, &wt.to_string_lossy()],
    );

    let (code, stdout, stderr) = run_gate(&project, BRANCH);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({ "allowed": true, "branch": BRANCH, "reason": "worktree-exists" })
    );
}

#[test]
fn it_should_refuse_a_branch_outside_branch_format() {
    let project = Project::with_workflow(None);

    let (code, stdout, stderr) = run_gate(&project, "topic/something");

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "prefix-not-allowed",
                "message": "the branch name must be <type>/wi-<id>__<slug> with a type listed in the workflow prefixes",
                "details": [{
                    "path": "/branch",
                    "code": "prefix-not-allowed",
                    "message": "the branch name must be <type>/wi-<id>__<slug> with a type listed in the workflow prefixes",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_undeclared_develop_when_not_in_branch_exceptions() {
    let project = Project::with_workflow(None);

    let (code, stdout, stderr) = run_gate(&project, "develop");

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "prefix-not-allowed",
                "message": "the branch name must be <type>/wi-<id>__<slug> with a type listed in the workflow prefixes",
                "details": [{
                    "path": "/branch",
                    "code": "prefix-not-allowed",
                    "message": "the branch name must be <type>/wi-<id>__<slug> with a type listed in the workflow prefixes",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_an_unknown_branch_prefix_when_work_item_has_no_recorded_type() {
    let project = Project::with_workflow(None);
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", work_item_data("Login"))],
    );

    let (code, stdout, stderr) = run_gate(&project, "spike/wi-w1__login");

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "prefix-not-allowed",
                "message": "the branch name must be <type>/wi-<id>__<slug> with a type listed in the workflow prefixes",
                "details": [{
                    "path": "/branch",
                    "code": "prefix-not-allowed",
                    "message": "the branch name must be <type>/wi-<id>__<slug> with a type listed in the workflow prefixes",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_with_work_item_type_unknown_when_format_has_no_type_and_item_has_none() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[branch]\nformat = \"wi-<id>__<slug>\"\n",
    ));
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", work_item_data("Login"))],
    );

    let (code, stdout, stderr) = run_gate(&project, "wi-w1__login");

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "work-item-type-unknown",
                "message": "the work item has no type the project's matrix knows",
                "details": [{
                    "path": "/branch",
                    "code": "work-item-type-unknown",
                    "message": "the work item has no type the project's matrix knows",
                    "next_step": "record the type with omhl append (field type) on the work item, or name the branch with its prefix in the table",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_when_work_item_is_not_in_database() {
    let project = Project::with_workflow(None);

    let (code, stdout, stderr) = run_gate(&project, BRANCH);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "work-item-not-found",
                "message": "work-item-not-found at /branch",
                "details": [{
                    "path": "/branch",
                    "code": "work-item-not-found",
                    "message": "work-item-not-found",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_even_chore_when_work_item_is_closed() {
    let project = Project::with_workflow(None);
    forge(
        &project,
        agent_author(),
        vec![node_item(
            WORK_ITEM,
            "work-item",
            closed_with_gate(work_item_data("Chore")),
        )],
    );

    let (code, stdout, stderr) = run_gate(&project, "chore/wi-w1__cleanup");

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "work-item-closed",
                "message": "work-item-closed at /branch",
                "details": [{
                    "path": "/branch",
                    "code": "work-item-closed",
                    "message": "work-item-closed",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_feat_missing_business_premise_when_only_a_late_business_premise_exists() {
    let project = Project::with_workflow(None);
    forge(
        &project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Login")),
            premise_item("premises.login-rule", "business", true, true),
        ],
    );
    write_valid_spec(&project, "wi-w1__login");

    let (code, stdout, stderr) = run_gate(&project, BRANCH);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "worktree-gate-refused",
                "message": "the premises the branch prefix requires are missing",
                "details": [{
                    "path": "/branch",
                    "code": "worktree-gate-refused",
                    "message": "the premises the branch prefix requires are missing",
                    "context": {
                        "kind": "worktree-gate-refused",
                        "branch": BRANCH,
                        "prefix": "feat",
                        "work_item": WORK_ITEM,
                        "missing": ["business-premise", "spec"],
                        "main_dir": project.dir().to_string_lossy(),
                    },
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_fix_missing_business_premise_when_no_business_premise_exists() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[specs]\ncite_business_premise = false\n",
    ));
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", work_item_data("Login"))],
    );
    let dir = project.dir().join(".omhl/specs/wi-w1__login");
    fs::create_dir_all(&dir).expect("spec folder is created");
    fs::write(
        dir.join("part-01.md"),
        "## Objective\n\nFix login.\n\n## Applicable directives and premises\n\nNone.\n\n## Behaviors\n\n- CMP-001: the system authenticates the user.\n\n## Acceptance criteria\n\n- CA-001: valid login returns a session.\n\n## Out of scope\n\nLogout.\n",
    )
    .expect("part-01.md is written");

    let (code, stdout, stderr) = run_gate(&project, "fix/wi-w1__login");

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "worktree-gate-refused",
                "message": "the premises the branch prefix requires are missing",
                "details": [{
                    "path": "/branch",
                    "code": "worktree-gate-refused",
                    "message": "the premises the branch prefix requires are missing",
                    "context": {
                        "kind": "worktree-gate-refused",
                        "branch": "fix/wi-w1__login",
                        "prefix": "fix",
                        "work_item": WORK_ITEM,
                        "missing": ["business-premise"],
                        "main_dir": project.dir().to_string_lossy(),
                    },
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_feat_missing_business_premise_when_business_premise_is_not_confirmed() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[specs]\ncite_business_premise = false\n",
    ));
    forge(
        &project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Login")),
            premise_item("premises.login-rule", "business", false, false),
        ],
    );
    let dir = project.dir().join(".omhl/specs/wi-w1__login");
    fs::create_dir_all(&dir).expect("spec folder is created");
    fs::write(
        dir.join("part-01.md"),
        "## Objective\n\nAllow login.\n\n## Applicable directives and premises\n\nNone.\n\n## Behaviors\n\n- CMP-001: the system authenticates the user.\n\n## Acceptance criteria\n\n- CA-001: valid login returns a session.\n\n## Out of scope\n\nLogout.\n",
    )
    .expect("part-01.md is written");

    let (code, stdout, stderr) = run_gate(&project, BRANCH);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "worktree-gate-refused",
                "message": "the premises the branch prefix requires are missing",
                "details": [{
                    "path": "/branch",
                    "code": "worktree-gate-refused",
                    "message": "the premises the branch prefix requires are missing",
                    "context": {
                        "kind": "worktree-gate-refused",
                        "branch": BRANCH,
                        "prefix": "feat",
                        "work_item": WORK_ITEM,
                        "missing": ["business-premise"],
                        "main_dir": project.dir().to_string_lossy(),
                    },
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_feat_missing_spec_when_spec_folder_is_absent() {
    let project = Project::with_workflow(None);
    forge(
        &project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Login")),
            premise_item("premises.login-rule", "business", true, false),
        ],
    );

    let (code, stdout, stderr) = run_gate(&project, BRANCH);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "worktree-gate-refused",
                "message": "the premises the branch prefix requires are missing",
                "details": [{
                    "path": "/branch",
                    "code": "worktree-gate-refused",
                    "message": "the premises the branch prefix requires are missing",
                    "context": {
                        "kind": "worktree-gate-refused",
                        "branch": BRANCH,
                        "prefix": "feat",
                        "work_item": WORK_ITEM,
                        "missing": ["spec"],
                        "main_dir": project.dir().to_string_lossy(),
                    },
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_fix_missing_spec_when_spec_is_only_a_skeleton() {
    let project = Project::with_workflow(None);
    forge(
        &project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Login")),
            premise_item("premises.login-rule", "business", true, false),
        ],
    );
    let spec_dir = project.dir().join(".omhl/specs/wi-w1__login");
    fs::create_dir_all(&spec_dir).expect("spec folder is created");
    fs::write(
        spec_dir.join("part-01.md"),
        "## Objective\n\n## Applicable directives and premises\n\n## Behaviors\n\n## Acceptance criteria\n\n## Out of scope\n",
    )
    .expect("skeleton part-01.md is written");

    let (code, stdout, stderr) = run_gate(&project, "fix/wi-w1__login");

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "worktree-gate-refused",
                "message": "the premises the branch prefix requires are missing",
                "details": [{
                    "path": "/branch",
                    "code": "worktree-gate-refused",
                    "message": "the premises the branch prefix requires are missing",
                    "context": {
                        "kind": "worktree-gate-refused",
                        "branch": "fix/wi-w1__login",
                        "prefix": "fix",
                        "work_item": WORK_ITEM,
                        "missing": ["spec"],
                        "main_dir": project.dir().to_string_lossy(),
                    },
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_refactor_when_technical_premise_is_unconfirmed() {
    let project = Project::with_workflow(None);
    forge(
        &project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Refactor")),
            premise_item("premises.tech-rule", "technical", false, false),
        ],
    );

    let (code, stdout, stderr) = run_gate(&project, "refactor/wi-w1__cleanup");

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "worktree-gate-refused",
                "message": "the premises the branch prefix requires are missing",
                "details": [{
                    "path": "/branch",
                    "code": "worktree-gate-refused",
                    "message": "the premises the branch prefix requires are missing",
                    "context": {
                        "kind": "worktree-gate-refused",
                        "branch": "refactor/wi-w1__cleanup",
                        "prefix": "refactor",
                        "work_item": WORK_ITEM,
                        "missing": ["technical-premise-confirmed"],
                        "main_dir": project.dir().to_string_lossy(),
                    },
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_tests_when_technical_premise_is_missing() {
    let project = Project::with_workflow(None);
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", work_item_data("Tests"))],
    );

    let (code, stdout, stderr) = run_gate(&project, "tests/wi-w1__coverage");

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "worktree-gate-refused",
                "message": "the premises the branch prefix requires are missing",
                "details": [{
                    "path": "/branch",
                    "code": "worktree-gate-refused",
                    "message": "the premises the branch prefix requires are missing",
                    "context": {
                        "kind": "worktree-gate-refused",
                        "branch": "tests/wi-w1__coverage",
                        "prefix": "tests",
                        "work_item": WORK_ITEM,
                        "missing": ["technical-premise-confirmed"],
                        "main_dir": project.dir().to_string_lossy(),
                    },
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_bugfix_when_no_technical_premise_exists() {
    let project = Project::with_workflow(None);
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", work_item_data("Bugfix"))],
    );

    let (code, stdout, stderr) = run_gate(&project, "bugfix/wi-w1__typo");

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "worktree-gate-refused",
                "message": "the premises the branch prefix requires are missing",
                "details": [{
                    "path": "/branch",
                    "code": "worktree-gate-refused",
                    "message": "the premises the branch prefix requires are missing",
                    "context": {
                        "kind": "worktree-gate-refused",
                        "branch": "bugfix/wi-w1__typo",
                        "prefix": "bugfix",
                        "work_item": WORK_ITEM,
                        "missing": ["agent-premise"],
                        "main_dir": project.dir().to_string_lossy(),
                    },
                }],
            }
        })
    );
}

#[test]
fn it_should_allow_chore_when_work_item_is_open() {
    let project = Project::with_workflow(None);
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", work_item_data("Chore"))],
    );

    let (code, stdout, stderr) = run_gate(&project, "chore/wi-w1__cleanup");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({ "allowed": true, "branch": "chore/wi-w1__cleanup", "reason": "matrix-satisfied" })
    );
}

#[test]
fn it_should_allow_docs_when_work_item_is_open() {
    let project = Project::with_workflow(None);
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", work_item_data("Docs"))],
    );

    let (code, stdout, stderr) = run_gate(&project, "docs/wi-w1__readme");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({ "allowed": true, "branch": "docs/wi-w1__readme", "reason": "matrix-satisfied" })
    );
}

#[test]
fn it_should_allow_feat_when_business_premise_and_spec_are_met() {
    let project = Project::with_workflow(None);
    forge(
        &project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Login")),
            premise_item("premises.login-rule", "business", true, false),
        ],
    );
    write_valid_spec(&project, "wi-w1__login");

    let (code, stdout, stderr) = run_gate(&project, BRANCH);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({ "allowed": true, "branch": BRANCH, "reason": "matrix-satisfied" })
    );
}

#[test]
fn it_should_allow_refactor_when_confirmed_technical_premise_exists() {
    let project = Project::with_workflow(None);
    forge(
        &project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Refactor")),
            premise_item("premises.tech-rule", "technical", true, false),
        ],
    );

    let (code, stdout, stderr) = run_gate(&project, "refactor/wi-w1__cleanup");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({ "allowed": true, "branch": "refactor/wi-w1__cleanup", "reason": "matrix-satisfied" })
    );
}

#[test]
fn it_should_allow_bugfix_when_an_unconfirmed_technical_premise_exists() {
    let project = Project::with_workflow(None);
    forge(
        &project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Bugfix")),
            premise_item("premises.tech-rule", "technical", false, false),
        ],
    );

    let (code, stdout, stderr) = run_gate(&project, "bugfix/wi-w1__typo");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({ "allowed": true, "branch": "bugfix/wi-w1__typo", "reason": "matrix-satisfied" })
    );
}

#[test]
fn it_should_allow_a_custom_prefix_when_its_required_atoms_are_met() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[prefix.spike]\nrequire = [\"agent-premise\"]\n",
    ));
    forge(
        &project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Spike")),
            premise_item("premises.tech-rule", "technical", false, false),
        ],
    );

    let (code, stdout, stderr) = run_gate(&project, "spike/wi-w1__probe");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({ "allowed": true, "branch": "spike/wi-w1__probe", "reason": "matrix-satisfied" })
    );
}

#[test]
fn it_should_fail_with_spec_store_unusable_when_spec_folder_is_duplicated() {
    let project = Project::with_workflow(None);
    forge(
        &project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Login")),
            premise_item("premises.login-rule", "business", true, false),
        ],
    );
    write_valid_spec(&project, "wi-w1__one");
    write_valid_spec(&project, "wi-w1__two");

    let (code, stdout, stderr) = run_gate(&project, BRANCH);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "spec-store-unusable",
                "message": "the work item has more than one spec folder",
                "details": [{
                    "path": "/work_item",
                    "code": "spec-store-unusable",
                    "message": "the work item has more than one spec folder",
                }],
            }
        })
    );
}

#[test]
fn it_should_fail_with_spec_store_unusable_when_specs_folder_is_unreadable() {
    let project = Project::with_workflow(None);
    forge(
        &project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Login")),
            premise_item("premises.login-rule", "business", true, false),
        ],
    );
    let specs_dir = project.dir().join(".omhl/specs");
    fs::create_dir_all(&specs_dir).expect("specs folder is created");
    let _guard = Unreadable::new(&specs_dir);

    let (code, stdout, stderr) = run_gate(&project, BRANCH);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "spec-store-unusable",
                "message": "the specs folder cannot be read",
                "details": [{
                    "path": "/work_item",
                    "code": "spec-store-unusable",
                    "message": "the specs folder cannot be read",
                }],
            }
        })
    );
}

#[test]
fn it_should_report_all_four_parent_blockers_and_missing_atoms_in_gate_worktree_json() {
    let cases = [
        (
            "division-branch-mismatch",
            "feat/wi-w1__other",
            true,
            true,
            false,
            Some("feat/wi-w1__other"),
        ),
        ("division-not-approved", BRANCH, false, true, false, None),
        ("parent-spec-invalid", BRANCH, true, false, false, None),
        ("parent-spec-unreadable", BRANCH, true, true, true, None),
    ];

    for (reason, recorded_branch, approved, valid_spec, unreadable_spec, expected_branch) in cases {
        let project = Project::with_workflow(None);
        let mut parent = work_item_data("Login");
        parent["type"] = json!("chore");
        let mut div = json!({
            "branch": recorded_branch,
            "children": [{
                "id": "work-items.c1",
                "title": "Child 1",
                "depends_on": [],
            }],
        });
        if approved {
            div["confirmed_by"] = json!({
                "by": CONFIRMED_BY.0,
                "question": CONFIRMED_BY.1,
                "answer": CONFIRMED_BY.2,
            });
        }
        parent["division"] = div;
        forge(
            &project,
            agent_author(),
            vec![node_item(WORK_ITEM, "work-item", parent)],
        );
        if valid_spec {
            write_valid_spec(&project, "wi-w1__login");
        }
        let _guard = if unreadable_spec {
            Some(Unreadable::new(
                &project.dir().join(".omhl/specs/wi-w1__login"),
            ))
        } else {
            None
        };

        let (code, stdout, stderr) = run_gate(&project, BRANCH);

        assert_eq!(code, ExitCode::from(1), "reason: {reason}");
        assert_eq!(stdout, "");
        let payload = json_line(&stderr);
        assert_eq!(
            payload["error"]["code"], "worktree-gate-refused",
            "{payload}"
        );
        let blockers = payload["error"]["details"][0]["context"]["blockers"]
            .as_array()
            .expect("blockers array");
        let blocker = blockers
            .iter()
            .find(|b| b["reason"] == reason)
            .unwrap_or_else(|| panic!("missing blocker {reason} in {payload}"));
        assert_eq!(
            blocker.get("expected").and_then(|v| v.as_str()),
            expected_branch,
            "reason: {reason}"
        );
        assert!(
            blocker["next_step"].as_str().is_some_and(|s| !s.is_empty()),
            "reason: {reason}"
        );
    }

    let combined_project = Project::with_workflow(None);
    let mut parent = work_item_data("Login");
    parent["division"] = json!({
        "branch": "feat/wi-w1__other",
        "children": [{
            "id": "work-items.c1",
            "title": "Child 1",
            "depends_on": [],
        }],
    });
    forge(
        &combined_project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", parent)],
    );

    let (code, _, stderr) = run_gate(&combined_project, BRANCH);

    assert_eq!(code, ExitCode::from(1));
    let payload = json_line(&stderr);
    let context = &payload["error"]["details"][0]["context"];
    assert_eq!(context["missing"], json!(["business-premise", "spec"]));
    let reasons: Vec<&str> = context["blockers"]
        .as_array()
        .expect("blockers array")
        .iter()
        .filter_map(|b| b["reason"].as_str())
        .collect();
    assert_eq!(
        reasons,
        vec![
            "division-branch-mismatch",
            "division-not-approved",
            "parent-spec-invalid",
        ]
    );
}

// A branch de entrega (`base`) na saída

#[test]
fn it_should_return_the_parent_branch_as_the_base_of_a_child() {
    let project = eligible_sprint(None, &[(CHILD, &[])], vec![open_child(CHILD, "chore")]);

    let (code, stdout, stderr) = run_gate(&project, CHILD_BRANCH);

    assert_eq!(code, ExitCode::SUCCESS, "stderr: {stderr}");
    assert_eq!(
        json_line(&stdout),
        json!({
            "allowed": true,
            "branch": CHILD_BRANCH,
            "reason": "matrix-satisfied",
            "base": PARENT_BRANCH,
        })
    );
}

#[test]
fn it_should_return_the_declared_integration_as_the_base_of_a_non_child() {
    let project = Project::with_workflow(Some(DEVELOP_WORKFLOW));
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", work_item_data("Chore"))],
    );

    let (code, stdout, stderr) = run_gate(&project, "chore/wi-w1__cleanup");

    assert_eq!(code, ExitCode::SUCCESS, "stderr: {stderr}");
    assert_eq!(
        json_line(&stdout),
        json!({
            "allowed": true,
            "branch": "chore/wi-w1__cleanup",
            "reason": "matrix-satisfied",
            "base": "develop",
        })
    );
}

#[test]
fn it_should_omit_the_base_from_an_exempt_branch() {
    let project = Project::with_workflow(Some(DEVELOP_WORKFLOW));

    let (code, stdout, stderr) = run_gate(&project, "develop");

    assert_eq!(code, ExitCode::SUCCESS, "stderr: {stderr}");
    assert_eq!(
        json_line(&stdout),
        json!({ "allowed": true, "branch": "develop", "reason": "exempt-branch" })
    );
}

#[test]
fn it_should_omit_the_base_from_a_branch_that_already_has_a_worktree() {
    let project = Project::with_workflow(Some(DEVELOP_WORKFLOW));
    let scratch = TempDir::new().expect("scratch dir is created");
    let wt: PathBuf = scratch.path().join("wt");
    git_ok(
        project.dir(),
        &["worktree", "add", "-q", "-b", BRANCH, &wt.to_string_lossy()],
    );

    let (code, stdout, stderr) = run_gate(&project, BRANCH);

    assert_eq!(code, ExitCode::SUCCESS, "stderr: {stderr}");
    assert_eq!(
        json_line(&stdout),
        json!({ "allowed": true, "branch": BRANCH, "reason": "worktree-exists" })
    );
}

// Bloqueios de início de um filho

#[test]
fn it_should_report_every_child_blocker_at_once_when_the_child_cannot_start() {
    let project = eligible_sprint(
        None,
        &[(SIBLING, &[]), (CHILD, &[SIBLING])],
        vec![open_child(SIBLING, "chore")],
    );
    let payload = json!({ "items": [{ "body": {
        "kind": "node", "id": CHILD, "type": "work-item",
        "data": { "title": "Child", "status": "open", "type": "feat" },
    } }] });
    let (code, _, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["append"],
        &payload.to_string(),
    );
    assert_eq!(code, ExitCode::SUCCESS, "the parent is eligible: {stderr}");
    git_ok(project.dir(), &["branch", "-q", "-D", PARENT_BRANCH]);
    fs::write(
        project.dir().join(".omhl/specs/wi-parent__epic/part-01.md"),
        "## Objective\n",
    )
    .expect("the parent spec is broken");

    let text = run_gate(&project, FEAT_CHILD_BRANCH);
    let json_run = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "--format",
            "json",
            "gate-worktree",
            "--branch",
            FEAT_CHILD_BRANCH,
        ],
        "",
    );

    let blockers = json!([
        {
            "reason": format!("parent-branch-exists:{PARENT}"),
            "next_step": "create or fetch the branch of the parent",
        },
        {
            "reason": format!("parent-spec-valid:{PARENT}"),
            "next_step": "run omhl spec validate on the parent and fix it",
        },
        {
            "reason": format!("dependency-delivered:{SIBLING}"),
            "next_step": "deliver that child first; if the wait is not real, remove it by an amendment",
        },
        {
            "reason": "owner-answers-minimum",
            "next_step": "record the missing answers or the owner's release; see omhl report answers",
            "count": 0,
            "minimum": 5,
        },
    ]);
    for (code, stdout, stderr) in [text, json_run] {
        assert_eq!(code, ExitCode::from(1));
        assert_eq!(stdout, "");
        let error = json_line(&stderr);
        assert_eq!(error["error"]["code"], "worktree-gate-refused", "{error}");
        assert_eq!(
            error["error"]["details"][0]["context"]["blockers"], blockers,
            "{error}"
        );
    }
}

#[test]
fn it_should_not_block_a_child_whose_answer_minimum_or_dependency_is_satisfied() {
    let alone: &[(&str, &[&str])] = &[(CHILD, &[])];
    let waiting: &[(&str, &[&str])] = &[(SIBLING, &[]), (CHILD, &[SIBLING])];
    let cases = [
        (
            "chore child has no answer minimum",
            None,
            alone,
            vec![open_child(CHILD, "chore")],
            CHILD_BRANCH,
        ),
        (
            "owner released the answer minimum",
            None,
            alone,
            vec![open_child(CHILD, "feat"), answer_release(CHILD)],
            FEAT_CHILD_BRANCH,
        ),
        (
            "answer minimum turned off",
            Some(NO_ANSWER_MINIMUM),
            alone,
            vec![open_child(CHILD, "feat")],
            FEAT_CHILD_BRANCH,
        ),
        (
            "sibling failed its delivery",
            None,
            waiting,
            vec![failed_delivery_child(SIBLING), open_child(CHILD, "chore")],
            CHILD_BRANCH,
        ),
    ];

    for (label, workflow, children, items, branch) in cases {
        let project = eligible_sprint(workflow, children, items);
        write_valid_spec(&project, "wi-child__sub");
        commit_all(&project, "add the child spec");

        let (code, stdout, stderr) = run_gate(&project, branch);

        assert_eq!(code, ExitCode::SUCCESS, "{label}: {stderr}");
        assert_eq!(json_line(&stdout)["allowed"], json!(true), "{label}");
    }
}

#[test]
fn it_should_allow_a_feat_child_with_eligible_parent_delivered_dependency_and_enough_answers() {
    let mut items = vec![delivered_child(SIBLING), open_child(CHILD, "feat")];
    items.extend(owner_answers(CHILD, 5));
    let project = eligible_sprint(None, &[(SIBLING, &[]), (CHILD, &[SIBLING])], items);
    write_valid_spec(&project, "wi-child__sub");
    commit_all(&project, "add the child spec");

    let (code, stdout, stderr) = run_gate(&project, FEAT_CHILD_BRANCH);

    assert_eq!(code, ExitCode::SUCCESS, "stderr: {stderr}");
    assert_eq!(
        json_line(&stdout),
        json!({
            "allowed": true,
            "branch": FEAT_CHILD_BRANCH,
            "reason": "matrix-satisfied",
            "base": PARENT_BRANCH,
        })
    );
}
