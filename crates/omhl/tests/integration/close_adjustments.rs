use std::fs;
use std::process::ExitCode;

use crate::support;

use omhl::app::action::Action;
use omhl::provider::Strategy;
use serde_json::{Value, json};
use support::delivery_gate::relation_item;
use support::forge::forge;
use support::git::git_ok;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::merge_app::{
    MergeCase, W1, W1_BRANCH, chore_work_item_data, dispatch_with_git, forge_more,
};
use support::omhl::node_item;
use support::project::Project;
use support::{agent_author, loader_author};

const INTEGRATION_WORKFLOW: &str = "version = 1\n\n[branch]\nintegration = \"develop\"\n";
const INTEGRATION_REFUSE_WORKFLOW: &str = "version = 1\n\n[native]\nchecks = [\"checks.ci-green-before-merge\"]\n\n[branch]\nintegration = \"develop\"\n";
const TARGET: &str = "guidelines.close-target";
const LOADER_TARGET: &str = "guidelines.loader-close-target";
const PARTIAL_TARGET: &str = "guidelines.partial-close-target";
const ADJ: &str = "harness-adjustments.close-adj";
const WORK_ITEM_POINTER: &str = "/work_item";
const MISSING_CAUSE: &str = "a harness adjustment of the work item has no commit";
const MISSING_NEXT: &str = "revise the adjustment with the commit that made it, then close again";
const NOT_ANCESTOR_CAUSE: &str =
    "a harness adjustment commit is not an ancestor of the closing HEAD";
const NOT_ANCESTOR_NEXT: &str = "pin a commit of this delivery, or close with --abandon";
const MISSING_COMMIT_SHA: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const FORCE_NOTE: &str = "owner approved delivery";
const MERGE_CLOSE_WORKFLOW: &str = "version = 1\n\n[provider]\nname = \"github\"\n";
const LOADER_DECISION: &str = "decisions.loader-anchor";
const ANCHORS_CONFIRMED: &str = "anchors-confirmed";
const GUIDED_CLOSE_GATE: &str = "\
✔ close · delivery · passed · 3 questions\n\
✔ no-open-contradiction · matched 0\n\
✔ decisions-anchored · anchored · matched 0\n\
✔ anchors-confirmed · anchored · matched 0\n";

fn guided_close_error(code: &str, cause: &str, next_step: &str) -> Value {
    json!({
        "error": {
            "code": code,
            "message": cause,
            "details": [{
                "path": WORK_ITEM_POINTER,
                "code": code,
                "message": cause,
                "next_step": next_step,
            }],
        }
    })
}

fn guided_close_stderr(code: &str, cause: &str, next_step: &str) -> String {
    format!("✘ {code} · {cause}\n  - {WORK_ITEM_POINTER}\nNext: {next_step}.\n")
}

const INTEGRATION_BRANCH: &str = "develop";

/// `merge-base` entre `refs/heads/develop` e `HEAD`, como `GitProbe::merge_base` na recusa do `close`.
fn close_review_merge_base(project: &Project) -> String {
    let integration = git_ok(project.dir(), &["rev-parse", INTEGRATION_BRANCH])
        .trim()
        .to_owned();
    git_ok(project.dir(), &["merge-base", &integration, "HEAD"])
        .trim()
        .to_owned()
}

fn guided_close_stderr_with_review_base(
    code: &str,
    cause: &str,
    next_step: &str,
    merge_base: &str,
) -> String {
    format!(
        "✘ {code} · {cause}\n  - {WORK_ITEM_POINTER}\n  review_base.base: {INTEGRATION_BRANCH}\n  review_base.merge_base: {merge_base}\n  review_base.origin: integration branch {INTEGRATION_BRANCH}\nNext: {next_step}.\n"
    )
}

fn project_on_work_branch() -> Project {
    merged_work_branch_project(INTEGRATION_WORKFLOW)
}

fn merged_work_branch_project(workflow: &str) -> Project {
    let project = Project::with_workflow(Some(workflow));
    git_ok(project.dir(), &["switch", "-q", "-c", W1_BRANCH]);
    git_ok(
        project.dir(),
        &["commit", "-q", "--allow-empty", "-m", "delivery"],
    );
    git_ok(project.dir(), &["branch", "develop"]);
    git_ok(project.dir(), &["switch", "-q", W1_BRANCH]);

    project
}

fn head_sha(project: &Project) -> String {
    git_ok(project.dir(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned()
}

fn seed_adjustment_graph(
    project: &Project,
    target: &str,
    commit: Option<&str>,
    transposition: &str,
) {
    let mut adjustment = json!({
        "text": "Pin the harness change.",
        "work_item": W1,
    });
    if let Some(sha) = commit {
        adjustment["commit"] = json!(sha);
    }
    let guideline = if transposition == "not-transposed" {
        json!({
            "text": "Directive under close.",
            "kind": "business",
        })
    } else {
        json!({
            "text": "Directive under close.",
            "kind": "business",
            "transposition": transposition,
        })
    };
    forge(
        project,
        agent_author(),
        vec![
            node_item(W1, "work-item", chore_work_item_data("Close adjustments")),
            node_item(target, "guideline", guideline),
            node_item(ADJ, "harness-adjustment", adjustment),
            relation_item("transposes", ADJ, target),
        ],
    );
}

fn seed_loader_graph(project: &Project, commit: &str) {
    forge(
        project,
        loader_author(),
        vec![
            node_item(W1, "work-item", chore_work_item_data("Close adjustments")),
            node_item(
                LOADER_TARGET,
                "guideline",
                json!({
                    "text": "Loader directive.",
                    "kind": "business",
                }),
            ),
            node_item(
                ADJ,
                "harness-adjustment",
                json!({
                    "text": "Pin the harness change.",
                    "work_item": W1,
                    "commit": commit,
                }),
            ),
            relation_item("transposes", ADJ, LOADER_TARGET),
        ],
    );
}

fn close_cli(project: &Project, args: &[&str]) -> (ExitCode, String, String) {
    run_cli_at(project.dir(), project.xdg(), false, args, "")
}

fn transposition_confirmation() -> Value {
    json!({
        "by": "person:owner",
        "question": "Is transposition complete?",
        "answer": "Yes, it is complete.",
    })
}

fn gate_question_passed(gate: &Value, label: &str) -> bool {
    gate["questions"]
        .as_array()
        .expect("the gate lists its questions")
        .iter()
        .find(|question| question["label"] == label)
        .unwrap_or_else(|| panic!("the gate asks {label}: {gate}"))["passed"]
        .as_bool()
        .expect("the question has a verdict")
}

fn gate_delivery(project: &Project) -> Value {
    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "gate-delivery", W1],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    assert_eq!(stderr, "");
    json_line(&stdout)
}

fn append_agent(project: &Project, body: &str) -> (ExitCode, String, String) {
    run_cli_at(project.dir(), project.xdg(), true, &["append"], body)
}

fn forge_adjustment_tail(
    project: &Project,
    target: &str,
    commit: Option<&str>,
    transposition: &str,
) {
    let mut adjustment = json!({
        "text": "Pin the harness change.",
        "work_item": W1,
    });
    if let Some(sha) = commit {
        adjustment["commit"] = json!(sha);
    }
    let guideline = if transposition == "not-transposed" {
        json!({
            "text": "Directive under close.",
            "kind": "business",
        })
    } else {
        json!({
            "text": "Directive under close.",
            "kind": "business",
            "transposition": transposition,
        })
    };
    forge_more(
        project,
        agent_author(),
        vec![
            node_item(target, "guideline", guideline),
            node_item(ADJ, "harness-adjustment", adjustment),
            relation_item("transposes", ADJ, target),
        ],
    );
}

fn seed_merge_adjustment(case: &MergeCase, commit: Option<&str>) {
    forge_adjustment_tail(&case.project, TARGET, commit, "not-transposed");
}

fn get_node(project: &Project, id: &str) -> Value {
    dispatch_with_git(
        project,
        project.dir(),
        &Action::Get { id: id.to_owned() },
        None,
    )
    .expect("get is accepted")
}

fn closing_record_line(record_id: &str, seq: u64) -> String {
    format!("- {record_id} · seq {seq}")
}

fn expected_close_stdout_after(
    project: &Project,
    work_item_id: &str,
    guideline_id: &str,
) -> String {
    let work_item = get_node(project, work_item_id);
    let guideline = get_node(project, guideline_id);
    let wi_id = work_item["node"]["record_id"]
        .as_str()
        .expect("work item record id");
    let wi_seq = work_item["node"]["seq"].as_u64().expect("work item seq");
    let gl_id = guideline["node"]["record_id"]
        .as_str()
        .expect("guideline record id");
    let gl_seq = guideline["node"]["seq"].as_u64().expect("guideline seq");
    format!(
        "{GUIDED_CLOSE_GATE}✔ closed · 2 records\n{}\n{}\n",
        closing_record_line(wi_id, wi_seq),
        closing_record_line(gl_id, gl_seq),
    )
}

fn expected_append_one_record_stdout(record_id: &str, seq: u64) -> String {
    format!(
        "✔ append · 1 record\n{}\n",
        closing_record_line(record_id, seq)
    )
}

fn expect_close_success(project: &Project, args: &[&str]) {
    let (code, _, stderr) = close_cli(project, args);
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
}

fn project_with_branch_only_commit() -> (Project, String) {
    let project = Project::with_workflow(Some(INTEGRATION_WORKFLOW));
    git_ok(project.dir(), &["branch", "develop"]);
    git_ok(project.dir(), &["switch", "-q", "develop"]);
    git_ok(project.dir(), &["switch", "-q", "-c", W1_BRANCH]);
    git_ok(
        project.dir(),
        &["commit", "-q", "--allow-empty", "-m", "only on branch"],
    );
    git_ok(project.dir(), &["switch", "-q", "-c", "feat/foreign"]);
    git_ok(
        project.dir(),
        &["commit", "-q", "--allow-empty", "-m", "foreign tip"],
    );
    let foreign = head_sha(&project);
    git_ok(project.dir(), &["switch", "-q", W1_BRANCH]);

    (project, foreign)
}

fn project_with_foreign_commit_on_work_branch(workflow: &str) -> (Project, String) {
    let project = merged_work_branch_project(workflow);
    git_ok(project.dir(), &["switch", "-q", "-c", "feat/foreign"]);
    git_ok(
        project.dir(),
        &["commit", "-q", "--allow-empty", "-m", "foreign tip"],
    );
    let foreign = head_sha(&project);
    git_ok(project.dir(), &["switch", "-q", W1_BRANCH]);

    (project, foreign)
}

fn project_after_squash_merge() -> (Project, String, String) {
    let project = Project::with_workflow(Some(INTEGRATION_WORKFLOW));
    git_ok(project.dir(), &["branch", "develop"]);
    git_ok(project.dir(), &["switch", "-q", "develop"]);
    git_ok(project.dir(), &["switch", "-q", "-c", W1_BRANCH]);
    fs::write(project.dir().join("squash-delivery.txt"), "delivery\n")
        .expect("delivery file for squash");
    git_ok(project.dir(), &["add", "squash-delivery.txt"]);
    git_ok(project.dir(), &["commit", "-q", "-m", "adjustment commit"]);
    let adjustment = head_sha(&project);
    git_ok(
        project.dir(),
        &["commit", "-q", "--allow-empty", "-m", "pr head"],
    );
    let pr_head = head_sha(&project);
    git_ok(project.dir(), &["switch", "-q", "develop"]);
    git_ok(project.dir(), &["merge", "--squash", "-q", W1_BRANCH]);
    git_ok(project.dir(), &["commit", "-q", "-m", "squashed delivery"]);
    git_ok(project.dir(), &["switch", "-q", W1_BRANCH]);

    (project, adjustment, pr_head)
}

#[test]
fn it_should_refuse_close_when_an_adjustment_has_no_commit() {
    let project = project_on_work_branch();
    seed_adjustment_graph(&project, TARGET, None, "not-transposed");

    let (code, stdout, stderr) = close_cli(&project, &["close", W1]);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        guided_close_stderr("adjustment-commit-missing", MISSING_CAUSE, MISSING_NEXT)
    );
}

#[test]
fn it_should_refuse_failed_delivery_close_when_an_adjustment_has_no_commit() {
    let project = project_on_work_branch();
    seed_adjustment_graph(&project, TARGET, None, "not-transposed");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "--format",
            "json",
            "close",
            W1,
            "--failed-delivery",
            "--note",
            "merged with missing pin",
        ],
        "",
    );

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        guided_close_error("adjustment-commit-missing", MISSING_CAUSE, MISSING_NEXT)
    );
}

#[test]
fn it_should_refuse_close_when_an_adjustment_commit_is_not_an_ancestor_of_head() {
    let (project, branch_only) = project_with_branch_only_commit();
    seed_adjustment_graph(&project, TARGET, Some(&branch_only), "not-transposed");
    let merge_base = close_review_merge_base(&project);

    let (code, stdout, stderr) = close_cli(&project, &["close", W1]);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        guided_close_stderr_with_review_base(
            "adjustment-commit-not-ancestor",
            NOT_ANCESTOR_CAUSE,
            NOT_ANCESTOR_NEXT,
            &merge_base,
        )
    );
}

#[test]
fn it_should_refuse_failed_delivery_close_when_an_adjustment_commit_is_not_an_ancestor_of_head() {
    let (project, foreign) =
        project_with_foreign_commit_on_work_branch(INTEGRATION_REFUSE_WORKFLOW);
    seed_adjustment_graph(&project, TARGET, Some(&foreign), "not-transposed");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "--format",
            "json",
            "close",
            W1,
            "--failed-delivery",
            "--note",
            "not an ancestor",
        ],
        "",
    );

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        guided_close_error(
            "adjustment-commit-not-ancestor",
            NOT_ANCESTOR_CAUSE,
            NOT_ANCESTOR_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_close_when_an_adjustment_commit_does_not_exist_in_the_repository() {
    let project = project_on_work_branch();
    seed_adjustment_graph(&project, TARGET, Some(MISSING_COMMIT_SHA), "not-transposed");

    let (code, stdout, stderr) = close_cli(&project, &["close", W1]);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        guided_close_stderr(
            "adjustment-commit-not-ancestor",
            NOT_ANCESTOR_CAUSE,
            NOT_ANCESTOR_NEXT,
        )
    );
}

#[test]
fn it_should_partially_transpose_a_guideline_on_close_with_a_valid_adjustment() {
    let project = project_on_work_branch();
    let commit = head_sha(&project);
    seed_adjustment_graph(&project, TARGET, Some(&commit), "not-transposed");

    let (code, stdout, stderr) = close_cli(&project, &["close", W1]);

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    assert_eq!(stdout, expected_close_stdout_after(&project, W1, TARGET));
    let node = get_node(&project, TARGET)["node"].clone();
    assert_eq!(
        node["data"],
        json!({
            "force": "in-force",
            "kind": "business",
            "text": "Directive under close.",
            "transposition": "partially-transposed",
        })
    );
    assert_eq!(
        get_node(&project, W1)["node"]["data"]["status"],
        json!("closed")
    );
}

#[test]
fn it_should_partially_transpose_a_guideline_on_failed_delivery_close_with_a_valid_adjustment() {
    let project = merged_work_branch_project(INTEGRATION_REFUSE_WORKFLOW);
    let commit = head_sha(&project);
    seed_adjustment_graph(&project, TARGET, Some(&commit), "not-transposed");

    let (code, _, stderr) = close_cli(
        &project,
        &["close", W1, "--failed-delivery", "--note", "hotfix merged"],
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    let node = get_node(&project, TARGET)["node"].clone();
    assert_eq!(node["data"]["transposition"], json!("partially-transposed"));
}

#[test]
fn it_should_partially_transpose_a_loader_guideline_on_close_without_confirmed_by() {
    let project = project_on_work_branch();
    let commit = head_sha(&project);
    seed_loader_graph(&project, &commit);

    let (code, _, stderr) = close_cli(&project, &["close", W1]);

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    let node = get_node(&project, LOADER_TARGET)["node"].clone();
    assert_eq!(node["data"]["transposition"], json!("partially-transposed"));
}

#[test]
fn it_should_leave_an_already_partially_transposed_guideline_unchanged_on_close() {
    let project = project_on_work_branch();
    let commit = head_sha(&project);
    seed_adjustment_graph(
        &project,
        PARTIAL_TARGET,
        Some(&commit),
        "partially-transposed",
    );
    let before_record = get_node(&project, PARTIAL_TARGET)["node"]["record_id"]
        .as_str()
        .expect("guideline record id before close")
        .to_owned();

    let (code, _, stderr) = close_cli(&project, &["close", W1]);

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    let node = get_node(&project, PARTIAL_TARGET)["node"].clone();
    assert_eq!(
        node["record_id"].as_str().expect("record id after close"),
        before_record.as_str()
    );
    assert_eq!(node["data"]["transposition"], json!("partially-transposed"));
}

#[test]
fn it_should_close_at_pull_request_head_after_a_squash_merge_when_the_adjustment_commit_is_an_ancestor_of_head()
 {
    let (project, adjustment, _pr_head) = project_after_squash_merge();
    seed_adjustment_graph(&project, TARGET, Some(&adjustment), "not-transposed");

    let (code, _, stderr) = close_cli(&project, &["close", W1]);

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    let node = get_node(&project, TARGET)["node"].clone();
    assert_eq!(node["data"]["transposition"], json!("partially-transposed"));
}

#[test]
fn it_should_abandon_close_without_validating_an_adjustment_missing_commit() {
    let project = project_on_work_branch();
    seed_adjustment_graph(&project, TARGET, None, "not-transposed");

    let (code, _, stderr) = close_cli(
        &project,
        &[
            "close",
            W1,
            "--abandon",
            "--reason",
            "superseded",
            "--note",
            "drop delivery",
        ],
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    let guideline = get_node(&project, TARGET);
    assert_eq!(
        guideline["node"]["data"]["transposition"],
        json!("not-transposed")
    );
    assert_eq!(guideline["adjustments"][0]["holds"], json!(false));
}

#[test]
fn it_should_leave_the_work_item_and_guideline_unchanged_when_close_is_refused_for_missing_commit()
{
    let project = project_on_work_branch();
    seed_adjustment_graph(&project, TARGET, None, "not-transposed");

    let (code, _, _) = close_cli(&project, &["close", W1]);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(
        get_node(&project, W1)["node"]["data"]["status"],
        json!("open")
    );
    assert_eq!(
        get_node(&project, TARGET)["node"]["data"]["transposition"],
        json!("not-transposed")
    );
}

// EMD-001 / §5: close --force and merge paths

#[test]
fn it_should_refuse_forced_close_when_an_adjustment_has_no_commit() {
    let project = project_on_work_branch();
    seed_adjustment_graph(&project, TARGET, None, "not-transposed");

    let (code, stdout, stderr) =
        close_cli(&project, &["close", W1, "--force", "--note", FORCE_NOTE]);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        guided_close_stderr("adjustment-commit-missing", MISSING_CAUSE, MISSING_NEXT)
    );
}

#[test]
fn it_should_partially_transpose_a_guideline_on_forced_close_with_a_valid_adjustment() {
    let project = project_on_work_branch();
    let commit = head_sha(&project);
    seed_adjustment_graph(&project, TARGET, Some(&commit), "not-transposed");

    let (code, _, stderr) = close_cli(&project, &["close", W1, "--force", "--note", FORCE_NOTE]);

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    assert_eq!(
        get_node(&project, TARGET)["node"]["data"]["transposition"],
        json!("partially-transposed")
    );
}

#[test]
fn it_should_refuse_merge_when_an_adjustment_has_no_commit() {
    let case = MergeCase::new(Some(MERGE_CLOSE_WORKFLOW));
    seed_merge_adjustment(&case, None);

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("merge is refused for missing adjustment commit");

    assert_eq!(error["error"]["code"], json!("adjustment-commit-missing"));
}

#[test]
fn it_should_partially_transpose_a_guideline_on_merge_with_a_valid_adjustment() {
    let case = MergeCase::new(Some(MERGE_CLOSE_WORKFLOW));
    seed_merge_adjustment(&case, Some(case.head.as_str()));

    let result = case
        .merge(W1, Strategy::Merge, None)
        .expect("merge closes with a pinned adjustment");

    assert_eq!(result["work_item"], json!(W1));
    let node = get_node(&case.project, TARGET)["node"].clone();
    assert_eq!(node["data"]["transposition"], json!("partially-transposed"));
}

// §2 loader guideline after close

#[test]
fn it_should_pass_anchors_confirmed_for_a_decision_resting_on_a_loader_guideline_after_close() {
    let project = project_on_work_branch();
    let commit = head_sha(&project);
    seed_loader_graph(&project, &commit);

    let (code, _, stderr) = close_cli(&project, &["close", W1]);
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    assert_eq!(
        get_node(&project, LOADER_TARGET)["node"]["data"]["transposition"],
        json!("partially-transposed")
    );

    forge_more(
        &project,
        agent_author(),
        vec![
            node_item(
                LOADER_DECISION,
                "decision",
                json!({
                    "text": "Follow the loader directive.",
                    "evidence": [{ "source": "docs", "summary": "The docs align." }],
                    "discarded": crate::support::omhl::discarded_option(),
                    "work_item": W1,
                }),
            ),
            relation_item("rests-on", LOADER_DECISION, LOADER_TARGET),
        ],
    );

    let gate = gate_delivery(&project);
    assert!(gate_question_passed(&gate, ANCHORS_CONFIRMED));
}

#[test]
fn it_should_accept_declaring_transposed_on_a_loader_guideline_after_close_without_confirmed_by() {
    let project = project_on_work_branch();
    let commit = head_sha(&project);
    seed_loader_graph(&project, &commit);

    expect_close_success(&project, &["close", W1]);

    let base = get_node(&project, LOADER_TARGET)["node"]["record_id"]
        .as_str()
        .expect("record id")
        .to_owned();
    let body = json!({
        "items": [{
            "base": base,
            "body": {
                "kind": "node",
                "id": LOADER_TARGET,
                "type": "guideline",
                "data": {
                    "text": "Loader directive.",
                    "kind": "business",
                    "transposition": "transposed",
                    "transposition_confirmed_by": transposition_confirmation(),
                },
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_agent(&project, &body);

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    assert_eq!(stderr, "");
    let revised = get_node(&project, LOADER_TARGET)["node"].clone();
    let record_id = revised["record_id"].as_str().expect("revised record id");
    let seq = revised["seq"].as_u64().expect("revised seq");
    assert_eq!(stdout, expected_append_one_record_stdout(record_id, seq));
    assert_eq!(revised["data"]["transposition"], json!("transposed"));
}
