use std::fs;
use std::path::Path;
use std::process::ExitCode;

use crate::support;
use omhl::app::action::Action;
use serde_json::{Value, json};
use support::appfx::AppFixture;
use support::forge::forge;
use support::git::git_ok;
use support::hook::json_line;
use support::inproc::{base_env, run_cli_at, run_cli_with_env};
use support::merge_app::{W1, W1_BRANCH, chore_work_item_data, dispatch_with_git};
use support::nesting::{
    CHILD, PARENT_BRANCH, parent_branch_exists, parent_branch_is_at_head, project_with_child_ahead,
};
use support::omhl::{check_data, node_item, work_item_data};
use support::project::Project;
use support::session::{Stamp, stamps};
use support::{FakeNative, agent_author};

const INTEGRATION_WORKFLOW: &str = "version = 1\n\n[branch]\nintegration = \"develop\"\n";
const INTEGRATION_REFUSE_WORKFLOW: &str = "version = 1\n\n[native]\nchecks = [\"checks.ci-green-before-merge\"]\n\n[branch]\nintegration = \"develop\"\n";

fn run_cli(cwd: &Path, xdg: &Path, args: &[&str]) -> (ExitCode, String, String) {
    run_cli_at(cwd, xdg, false, args, "")
}

fn chore_fixture() -> AppFixture {
    let fx = AppFixture::new().with_native(FakeNative::enabling(&[]));
    fx.append_as_user(json!({
        "items": [{ "body": {
            "kind": "node", "id": W1, "type": "work-item",
            "data": chore_work_item_data("Chore"),
        } }]
    }))
    .expect("work item is appended");

    fx
}

/// O work item `W1` de chore aberto no fluxo `solo`.
fn solo_chore_data() -> Value {
    let mut data = chore_work_item_data("Chore");
    data["flow"] = json!("solo");

    data
}

fn failed_delivery_project(workflow: Option<&str>, branch: &str, merged: bool) -> Project {
    failed_delivery_project_with(chore_work_item_data("Chore"), workflow, branch, merged)
}

/// `failed_delivery_project` com os dados dados no work item `W1`.
fn failed_delivery_project_with(
    data: Value,
    workflow: Option<&str>,
    branch: &str,
    merged: bool,
) -> Project {
    let project = Project::with_workflow(workflow);
    if merged {
        git_ok(project.dir(), &["switch", "-q", "-c", W1_BRANCH]);
        git_ok(
            project.dir(),
            &["commit", "-q", "--allow-empty", "-m", "work"],
        );
        git_ok(project.dir(), &["branch", "develop"]);
        if branch != W1_BRANCH {
            git_ok(project.dir(), &["switch", "-q", branch]);
        }
    } else if branch != "main" {
        git_ok(project.dir(), &["switch", "-q", "-c", branch]);
    }
    forge(
        &project,
        agent_author(),
        vec![node_item(W1, "work-item", data)],
    );

    project
}

fn refusal_json(code: &str, path: &str, message: &str, next_step: &str) -> Value {
    json!({
        "error": {
            "code": code,
            "message": message,
            "details": [{
                "path": path,
                "code": code,
                "message": message,
                "next_step": next_step,
            }],
        }
    })
}

#[test]
fn it_should_refuse_forced_close_when_a_refuse_question_fails() {
    let fx = AppFixture::new().with_native(FakeNative::enabling(&["checks.ci-green-before-merge"]));
    fx.append_as_user(json!({
        "items": [{ "body": {
            "kind": "node", "id": W1, "type": "work-item",
            "data": chore_work_item_data("Chore"),
        } }]
    }))
    .expect("work item is appended");

    let error = fx
        .close_forced(W1, "owner override")
        .expect_err("refuse question blocks forced close");

    assert_eq!(error["error"]["code"], json!("close-refused"));
    assert_eq!(fx.get(W1)["data"]["status"], json!("open"));
}

#[test]
fn it_should_refuse_plain_close_with_close_warnings_when_only_warn_questions_fail() {
    let fx = chore_fixture();
    fx.append_as_user(json!({
        "items": [{ "body": {
            "kind": "node",
            "id": "checks.lint-warn",
            "type": "check",
            "data": check_data("before-push", "Warn check.", true),
        } }]
    }))
    .expect("warn check is appended");

    let error = fx
        .close(W1)
        .expect_err("warn question without force is refused");

    assert_eq!(error["error"]["code"], json!("close-warnings"));
    assert_eq!(fx.get(W1)["data"]["status"], json!("open"));
}

#[test]
fn it_should_close_forced_with_passed_false_overridden_and_note_when_only_warn_fail() {
    let fx = chore_fixture();
    fx.append_as_user(json!({
        "items": [{ "body": {
            "kind": "node",
            "id": "checks.lint-warn",
            "type": "check",
            "data": check_data("before-push", "Warn check.", true),
        } }]
    }))
    .expect("warn check is appended");

    let closed = fx
        .close_forced(W1, "owner approved warn")
        .expect("forced close succeeds on warn");

    assert_eq!(closed["report"]["passed"], json!(false));
    let data = fx.get(W1)["data"].clone();
    assert_eq!(data["status"], json!("closed"));
    assert_eq!(data["gate"]["passed"], json!(false));
    assert_eq!(data["gate"]["forced"], json!(true));
    assert_eq!(data["gate"]["overridden"], json!(["checks.lint-warn"]));
    assert_eq!(data["gate"]["note"], json!("owner approved warn"));
}

#[test]
fn it_should_discard_note_and_close_unforced_when_gate_passes_with_force() {
    let project = Project::with_git("acme");
    forge(
        &project,
        agent_author(),
        vec![node_item(W1, "work-item", chore_work_item_data("Chore"))],
    );

    let (code, stdout, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &["close", W1, "--force", "--note", "unneeded note"],
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    assert_eq!(stderr, "");
    assert!(
        stdout.contains("⚠ note discarded · gate passed\n"),
        "{stdout}"
    );
    let node = dispatch_with_git(
        &project,
        project.dir(),
        &Action::Get { id: W1.to_owned() },
        None,
    )
    .expect("get closed work item");
    assert_eq!(node["node"]["data"]["status"], json!("closed"));
    assert_eq!(node["node"]["data"]["gate"]["passed"], json!(true));
    assert!(node["node"]["data"]["gate"].get("forced").is_none());
    assert!(node["node"]["data"]["gate"].get("note").is_none());
}

#[test]
fn it_should_refuse_close_force_without_note_with_exit_two() {
    let project = Project::new("acme");

    let (code, _, stderr) = run_cli(project.dir(), project.xdg(), &["close", W1, "--force"]);

    assert_eq!(code, ExitCode::from(2));
    assert!(stderr.contains("--note"), "{stderr}");
}

#[test]
fn it_should_refuse_close_note_without_mode_with_exit_two() {
    let project = Project::new("acme");

    let (code, _, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &["close", W1, "--note", "orphan"],
    );

    assert_eq!(code, ExitCode::from(2));
    assert!(stderr.contains("--note"), "{stderr}");
}

#[test]
fn it_should_refuse_close_abandon_without_note_with_exit_two() {
    let project = Project::new("acme");

    let (code, _, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &["close", W1, "--abandon", "--reason", "dropped"],
    );

    assert_eq!(code, ExitCode::from(2));
    assert!(stderr.contains("--note"), "{stderr}");
}

#[test]
fn it_should_refuse_close_abandon_with_force_with_exit_two() {
    let project = Project::new("acme");

    let (code, _, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &[
            "close",
            W1,
            "--abandon",
            "--force",
            "--reason",
            "dropped",
            "--note",
            "n",
        ],
    );

    assert_eq!(code, ExitCode::from(2));
    assert!(stderr.contains("--force"), "{stderr}");
}

#[test]
fn it_should_refuse_close_abandon_with_base_with_exit_two() {
    let project = Project::new("acme");

    let (code, _, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &[
            "close",
            W1,
            "--abandon",
            "--base",
            "main",
            "--reason",
            "dropped",
            "--note",
            "n",
        ],
    );

    assert_eq!(code, ExitCode::from(2));
    assert!(stderr.contains("--base"), "{stderr}");
}

#[test]
fn it_should_refuse_close_abandon_with_failed_delivery_with_exit_two() {
    let project = Project::new("acme");

    let (code, _, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &[
            "close",
            W1,
            "--abandon",
            "--failed-delivery",
            "--reason",
            "dropped",
            "--note",
            "n",
        ],
    );

    assert_eq!(code, ExitCode::from(2));
    assert!(stderr.contains("--failed-delivery"), "{stderr}");
}

#[test]
fn it_should_refuse_forced_close_with_a_blank_note_at_note_pointer() {
    let fx = chore_fixture();

    let error = fx
        .close_forced(W1, "   \t ")
        .expect_err("blank note is refused");

    assert_eq!(error["error"]["code"], json!("INVALID_INPUT"));
    assert_eq!(error["error"]["details"][0]["path"], json!("/note"));
    assert_eq!(fx.get(W1)["data"]["status"], json!("open"));
}

#[test]
fn it_should_refuse_forced_close_with_a_501_character_note_at_note_pointer() {
    let fx = chore_fixture();
    let long_note = "a".repeat(501);

    let error = fx
        .close_forced(W1, &long_note)
        .expect_err("501-char note is refused");

    assert_eq!(error["error"]["code"], json!("INVALID_INPUT"));
    assert_eq!(error["error"]["details"][0]["path"], json!("/note"));
    assert_eq!(fx.get(W1)["data"]["status"], json!("open"));
}

#[test]
fn it_should_refuse_close_with_spec_store_unusable_when_retro_has_an_item_and_two_spec_folders_exist()
 {
    let project = Project::with_git("acme");
    forge(
        &project,
        agent_author(),
        vec![
            node_item(W1, "work-item", chore_work_item_data("Chore")),
            node_item(
                "divergences.d1",
                "divergence",
                json!({
                    "source_ref": "CMP-001",
                    "kind": "partial",
                    "text": "code differs from spec",
                    "evidence": [{ "source": "docs", "summary": "summary" }],
                    "resolution": "open",
                    "work_item": W1,
                }),
            ),
        ],
    );
    fs::create_dir_all(project.dir().join(".omhl/specs/wi-w1__a")).expect("first folder");
    fs::create_dir_all(project.dir().join(".omhl/specs/wi-w1__b")).expect("second folder");

    let (code, stdout, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &["--format", "json", "close", W1],
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let error = json_line(&stderr);
    assert_eq!(error["error"]["code"], json!("spec-store-unusable"));
    assert_eq!(stamps(&project.db_path()).len(), 2);
}

#[test]
fn it_should_skip_reading_spec_store_and_close_with_null_retro_when_retro_is_empty() {
    let fx = chore_fixture();
    fs::create_dir_all(fx.ext().root().join(".omhl/specs/wi-w1__a")).expect("first folder");
    fs::create_dir_all(fx.ext().root().join(".omhl/specs/wi-w1__b")).expect("second folder");

    let closed = fx
        .close(W1)
        .expect("empty retro skips spec store and closes");

    assert_eq!(closed["report"]["passed"], json!(true));
    assert_eq!(fx.get(W1)["data"]["status"], json!("closed"));
    assert_eq!(closed["retro"], Value::Null);
}

#[test]
fn it_should_abandon_on_dirty_tree_and_invalid_workflow_printing_only_the_retro_line() {
    let project = Project::new("acme");
    project.write_workflow("version = [\n");
    git_ok(project.dir(), &["init", "-q", "-b", "main"]);
    git_ok(project.dir(), &["config", "user.name", "Test Author"]);
    git_ok(
        project.dir(),
        &["config", "user.email", "author@example.com"],
    );
    git_ok(project.dir(), &["add", "-A"]);
    git_ok(project.dir(), &["commit", "-q", "-m", "initial"]);
    fs::write(project.dir().join("dirty.txt"), "uncommitted\n").expect("dirty file");
    forge(
        &project,
        agent_author(),
        vec![node_item(W1, "work-item", work_item_data("Feature"))],
    );

    let (code, stdout, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &[
            "close",
            W1,
            "--abandon",
            "--reason",
            "superseded",
            "--note",
            "replaced",
        ],
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        stdout,
        "✔ close · retro · 1 abandonment\n- abandoned · superseded · replaced\nNext: propose one improvement per item to the owner and change nothing without the answer.\n"
    );
    let node = dispatch_with_git(
        &project,
        project.dir(),
        &Action::Get { id: W1.to_owned() },
        None,
    )
    .expect("get abandoned work item");
    assert_eq!(node["node"]["data"]["status"], json!("closed"));
    assert_eq!(
        node["node"]["data"]["abandonment"],
        json!({ "reason": "superseded", "note": "replaced" })
    );
}

#[test]
fn it_should_refuse_abandon_with_empty_reason_with_invalid_input() {
    let fx = chore_fixture();

    let error = fx
        .abandon(W1, "", "valid note")
        .expect_err("empty reason is refused");

    assert_eq!(error["error"]["code"], json!("INVALID_INPUT"));
    assert_eq!(error["error"]["details"][0]["path"], json!("/reason"));
}

#[test]
fn it_should_refuse_abandon_with_blank_note_with_invalid_input() {
    let fx = chore_fixture();

    let error = fx
        .abandon(W1, "superseded", "   ")
        .expect_err("blank note is refused");

    assert_eq!(error["error"]["code"], json!("INVALID_INPUT"));
    assert_eq!(error["error"]["details"][0]["path"], json!("/note"));
}

#[test]
fn it_should_refuse_abandon_with_501_char_note_with_invalid_input() {
    let fx = chore_fixture();
    let long_note = "a".repeat(501);

    let error = fx
        .abandon(W1, "superseded", &long_note)
        .expect_err("501-char note is refused");

    assert_eq!(error["error"]["code"], json!("INVALID_INPUT"));
    assert_eq!(error["error"]["details"][0]["path"], json!("/note"));
}

#[test]
fn it_should_keep_the_solo_flow_of_the_abandoned_work_item() {
    let project = failed_delivery_project_with(
        solo_chore_data(),
        Some(INTEGRATION_WORKFLOW),
        W1_BRANCH,
        true,
    );
    let get = || {
        dispatch_with_git(
            &project,
            project.dir(),
            &Action::Get { id: W1.to_owned() },
            None,
        )
        .expect("get the work item")
    };
    let open = get();
    assert_eq!(open["node"]["data"]["status"], json!("open"));
    assert_eq!(open["node"]["data"]["flow"], json!("solo"));

    let (code, stdout, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &[
            "close",
            W1,
            "--abandon",
            "--reason",
            "superseded",
            "--note",
            "replaced",
        ],
    );

    assert_eq!(code, ExitCode::SUCCESS, "stderr: {stderr}");
    assert_eq!(stderr, "");
    assert!(
        stdout.contains("- abandoned · superseded · replaced\n"),
        "{stdout}"
    );
    let abandoned = get();
    assert_eq!(abandoned["node"]["data"]["status"], json!("closed"));
    assert_eq!(
        abandoned["node"]["data"]["abandonment"],
        json!({ "reason": "superseded", "note": "replaced" })
    );
    assert_eq!(abandoned["node"]["data"]["flow"], json!("solo"));
}

#[test]
fn it_should_keep_the_solo_flow_of_the_work_item_closed_with_failed_delivery() {
    let project = failed_delivery_project_with(
        solo_chore_data(),
        Some(INTEGRATION_REFUSE_WORKFLOW),
        W1_BRANCH,
        true,
    );
    let get = || {
        dispatch_with_git(
            &project,
            project.dir(),
            &Action::Get { id: W1.to_owned() },
            None,
        )
        .expect("get the work item")
    };
    let open = get();
    assert_eq!(open["node"]["data"]["status"], json!("open"));
    assert_eq!(open["node"]["data"]["flow"], json!("solo"));

    let (code, stdout, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &["close", W1, "--failed-delivery", "--note", "hotfix merged"],
    );

    assert_eq!(code, ExitCode::SUCCESS, "stderr: {stderr}");
    assert!(
        stdout.contains("- delivery failure · hotfix merged\n"),
        "{stdout}"
    );
    let closed = get();
    assert_eq!(closed["node"]["data"]["status"], json!("closed"));
    assert_eq!(closed["node"]["data"]["flow"], json!("solo"));
}

#[test]
fn it_should_close_with_failed_delivery_when_merged_on_branch_and_refuse_question_failed() {
    let project = failed_delivery_project(Some(INTEGRATION_REFUSE_WORKFLOW), W1_BRANCH, true);
    let head = git_ok(project.dir(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();

    let (code, stdout, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &["close", W1, "--failed-delivery", "--note", "hotfix merged"],
    );

    assert_eq!(code, ExitCode::SUCCESS, "stderr: {stderr}");
    assert_eq!(stderr, "");
    assert!(
        stdout.contains("- delivery failure · hotfix merged\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("- failed question · checks.ci-green-before-merge · refuse\n"),
        "{stdout}"
    );
    let node = dispatch_with_git(
        &project,
        project.dir(),
        &Action::Get { id: W1.to_owned() },
        None,
    )
    .expect("get closed work item");
    assert_eq!(node["node"]["data"]["status"], json!("closed"));
    assert_eq!(
        node["node"]["data"]["delivery_failure"],
        json!({
            "failed": [{
                "class": "refuse",
                "label": "checks.ci-green-before-merge",
            }],
            "integration": { "ref": "develop", "commit": head },
            "note": "hotfix merged",
        })
    );
    assert!(node["node"]["data"]["gate"].get("forced").is_none());
}

#[test]
fn it_should_refuse_failed_delivery_when_whole_gate_passes() {
    let project = failed_delivery_project(Some(INTEGRATION_WORKFLOW), W1_BRANCH, true);

    let (code, _, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &[
            "--format",
            "json",
            "close",
            W1,
            "--failed-delivery",
            "--note",
            "not needed",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    let err = json_line(&stderr);
    assert_eq!(err["error"]["code"], json!("failed-delivery-unneeded"));
}

#[test]
fn it_should_refuse_failed_delivery_pointing_to_force_note_when_only_warn_fail() {
    let project = failed_delivery_project(Some(INTEGRATION_WORKFLOW), W1_BRANCH, true);
    let warn_check = check_data("before-push", "Warn.", true);
    dispatch_with_git(
        &project,
        project.dir(),
        &Action::Append {
            request: json!({
                "items": [{ "body": { "kind": "node", "id": "checks.warn", "type": "check", "data": warn_check } }]
            }),
        },
        None,
    )
    .expect("warn check is appended");

    let (code, _, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &[
            "--format",
            "json",
            "close",
            W1,
            "--failed-delivery",
            "--note",
            "only warn",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(
        json_line(&stderr),
        refusal_json(
            "failed-delivery-unneeded",
            "/failed_delivery",
            "no refuse question failed, so the failed delivery has nothing to record",
            "only warn questions failed: close with --force --note, with the owner's authorization",
        )
    );
}

#[test]
fn it_should_refuse_failed_delivery_when_on_develop_instead_of_work_item_branch() {
    let project = failed_delivery_project(Some(INTEGRATION_WORKFLOW), "develop", true);

    let (code, _, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &[
            "--format",
            "json",
            "close",
            W1,
            "--failed-delivery",
            "--note",
            "wrong branch",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    let err = json_line(&stderr);
    assert_eq!(
        err["error"]["code"],
        json!("delivery-not-on-work-item-branch")
    );
}

#[test]
fn it_should_refuse_failed_delivery_when_on_another_work_items_branch() {
    let project = failed_delivery_project(Some(INTEGRATION_WORKFLOW), "chore/wi-w2__other", false);

    let (code, _, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &[
            "--format",
            "json",
            "close",
            W1,
            "--failed-delivery",
            "--note",
            "other branch",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    let err = json_line(&stderr);
    assert_eq!(
        err["error"]["code"],
        json!("delivery-not-on-work-item-branch")
    );
}

#[test]
fn it_should_refuse_failed_delivery_when_no_integration_is_declared() {
    let project = failed_delivery_project(None, W1_BRANCH, false);

    let (code, _, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &[
            "--format",
            "json",
            "close",
            W1,
            "--failed-delivery",
            "--note",
            "no integration",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(
        json_line(&stderr),
        refusal_json(
            "delivery-not-integrated",
            "/work_item",
            "the workflow declares no integration branch, so the delivery cannot be checked",
            "declare the integration branch in branch.integration at the owner's request; without it, the only close left is --abandon",
        )
    );
}

#[test]
fn it_should_refuse_failed_delivery_when_local_integration_ref_is_missing() {
    let project = failed_delivery_project(Some(INTEGRATION_WORKFLOW), W1_BRANCH, false);

    let (code, _, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &[
            "--format",
            "json",
            "close",
            W1,
            "--failed-delivery",
            "--note",
            "no local ref",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    let err = json_line(&stderr);
    assert_eq!(err["error"]["code"], json!("delivery-not-integrated"));
}

#[test]
fn it_should_refuse_failed_delivery_when_head_is_not_in_local_integration() {
    let project = failed_delivery_project(Some(INTEGRATION_WORKFLOW), W1_BRANCH, true);
    git_ok(
        project.dir(),
        &["commit", "-q", "--allow-empty", "-m", "unmerged"],
    );

    let (code, _, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &[
            "--format",
            "json",
            "close",
            W1,
            "--failed-delivery",
            "--note",
            "not merged",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    let err = json_line(&stderr);
    assert_eq!(err["error"]["code"], json!("delivery-not-integrated"));
}

#[test]
fn it_should_refuse_failed_delivery_with_invalid_workflow_config_before_lookup() {
    let project = failed_delivery_project(Some("version = [\n"), W1_BRANCH, false);

    let (code, _, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &[
            "--format",
            "json",
            "close",
            "work-items.missing",
            "--failed-delivery",
            "--note",
            "invalid wf",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    let err = json_line(&stderr);
    assert_eq!(err["error"]["code"], json!("invalid-workflow-config"));
}

#[test]
fn it_should_refuse_failed_delivery_when_base_does_not_resolve() {
    let project = failed_delivery_project(Some(INTEGRATION_WORKFLOW), W1_BRANCH, true);

    let (code, _, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &[
            "--format",
            "json",
            "close",
            W1,
            "--failed-delivery",
            "--note",
            "bad base",
            "--base",
            "no-such-ref",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(
        json_line(&stderr),
        refusal_json(
            "review-base-invalid",
            "/base",
            "--base does not name a commit, or it is the same commit as HEAD, so there is no range to review",
            "pass --base with the merge-base of the pull request with its integration branch",
        )
    );
    assert_eq!(stamps(&project.db_path()).len(), 1);
}

#[test]
fn it_should_record_the_session_on_abandon() {
    let project = failed_delivery_project(Some(INTEGRATION_WORKFLOW), W1_BRANCH, true);
    let mut env = base_env(project.xdg(), false);
    env.session = Some("sess-abandon-1".into());

    let (code, stdout, stderr) = run_cli_with_env(
        project.dir(),
        &env,
        &[
            "--format",
            "json",
            "close",
            W1,
            "--abandon",
            "--reason",
            "superseded",
            "--note",
            "replaced",
        ],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout)["abandoned"]["reason"],
        json!("superseded")
    );
    assert_eq!(
        stamps(&project.db_path()).last(),
        Some(&Stamp::new(W1, false, "sess-abandon-1"))
    );
}

#[test]
fn it_should_record_the_session_on_failed_delivery() {
    let project = failed_delivery_project(Some(INTEGRATION_REFUSE_WORKFLOW), W1_BRANCH, true);
    let mut env = base_env(project.xdg(), false);
    env.session = Some("sess-fd-1".into());

    let (code, stdout, stderr) = run_cli_with_env(
        project.dir(),
        &env,
        &[
            "--format",
            "json",
            "close",
            W1,
            "--failed-delivery",
            "--note",
            "hotfix",
        ],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout)["report"]["passed"], json!(false));
    assert_eq!(
        stamps(&project.db_path()).last(),
        Some(&Stamp::new(W1, false, "sess-fd-1"))
    );
}

#[test]
fn it_should_allow_abandon_when_work_item_is_already_merged_into_integration() {
    let project = failed_delivery_project(Some(INTEGRATION_WORKFLOW), W1_BRANCH, true);

    let (code, stdout, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &[
            "close",
            W1,
            "--abandon",
            "--reason",
            "superseded",
            "--note",
            "already merged",
        ],
    );

    assert_eq!(code, ExitCode::SUCCESS, "stderr: {stderr}");
    assert_eq!(stderr, "");
    assert_eq!(
        stdout,
        "✔ close · retro · 1 abandonment\n- abandoned · superseded · already merged\nNext: propose one improvement per item to the owner and change nothing without the answer.\n"
    );
}

// A entrega de um work item aninhado é medida contra a branch do pai

/// O filho um commit além da `PARENT_BRANCH`, que existe e fica para trás.
fn child_ahead_of_parent_branch() -> Project {
    let project = project_with_child_ahead(None);
    git_ok(project.dir(), &["branch", PARENT_BRANCH]);
    git_ok(
        project.dir(),
        &["commit", "-q", "--allow-empty", "-m", "unmerged"],
    );

    project
}

#[test]
fn it_should_refuse_close_of_a_child_without_the_local_parent_branch() {
    let project = project_with_child_ahead(None);
    assert!(!parent_branch_exists(&project));

    let (code, _, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &["--format", "json", "close", CHILD],
    );

    assert_eq!(code, ExitCode::from(1));
    let err = json_line(&stderr);
    assert_eq!(err["error"]["code"], json!("review-base-invalid"));
    assert_eq!(
        err["error"],
        refusal_json(
            "review-base-invalid",
            "/base",
            &format!("the target branch {PARENT_BRANCH} has no local ref"),
            &format!("create or fetch the local branch {PARENT_BRANCH}, or fix branch.integration"),
        )["error"]
    );
}

#[test]
fn it_should_name_the_target_branch_in_the_text_refusal_of_close() {
    let project = project_with_child_ahead(None);
    assert!(!parent_branch_exists(&project));

    let (code, _, stderr) = run_cli(project.dir(), project.xdg(), &["close", CHILD]);

    assert_eq!(code, ExitCode::from(1));
    assert!(
        stderr.starts_with(&format!(
            "✘ review-base-invalid · the target branch {PARENT_BRANCH} has no local ref"
        )),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!(
            "create or fetch the local branch {PARENT_BRANCH}, or fix branch.integration"
        )),
        "{stderr}"
    );
}

#[test]
fn it_should_refuse_failed_delivery_of_a_child_not_in_the_parent_branch() {
    let project = child_ahead_of_parent_branch();
    assert!(parent_branch_exists(&project));
    assert!(!parent_branch_is_at_head(&project));

    let (code, _, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &[
            "--format",
            "json",
            "close",
            CHILD,
            "--failed-delivery",
            "--note",
            "not in the parent branch",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(
        json_line(&stderr)["error"],
        refusal_json(
            "delivery-not-integrated",
            "/work_item",
            &format!("the evaluated commit is not in the local target branch {PARENT_BRANCH}"),
            &format!(
                "update the local target branch {PARENT_BRANCH} from the remote without a new commit, or ask the owner for --abandon"
            ),
        )["error"]
    );
}

#[test]
fn it_should_name_the_target_branch_in_the_text_refusal_of_a_failed_delivery() {
    let project = child_ahead_of_parent_branch();
    assert!(parent_branch_exists(&project));
    assert!(!parent_branch_is_at_head(&project));

    let (code, _, stderr) = run_cli(
        project.dir(),
        project.xdg(),
        &[
            "close",
            CHILD,
            "--failed-delivery",
            "--note",
            "not in the parent branch",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    assert!(
        stderr.starts_with(&format!(
            "✘ delivery-not-integrated · the evaluated commit is not in the local target branch {PARENT_BRANCH}"
        )),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!(
            "update the local target branch {PARENT_BRANCH} from the remote without a new commit, or ask the owner for --abandon"
        )),
        "{stderr}"
    );
}
