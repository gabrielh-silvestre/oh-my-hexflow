//! Os avisos de revisão de decisão: quando aparecem, quando calam e que não seguram a entrega.

use std::process::ExitCode;

use omhl::provider::Strategy;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::support::agent_author;
use crate::support::forge::forge;
use crate::support::git::git_ok;
use crate::support::hook::{json_line, pre_tool_use};
use crate::support::knowledge::*;
use crate::support::merge::PROVIDER_ON;
use crate::support::merge_app::{MergeCase, W1};
use crate::support::nesting::commit_all;
use crate::support::omhl::{node_item, typed_work_item_data};
use crate::support::project::Project;

const BRANCH: &str = "chore/wi-ledger__work";
const DECISION: &str = "decisions.limit";
const FACT: &str = "facts.limit";
const PREMISE: &str = "premises.owner-answer";
const VERIFIER: Who = Who::Role("omhl:verifier");
const GATE_ON: &str = "version = 1\n\n[creation_gate]\nenabled = true\n";
const MISSING: &str = "decision-review-missing";
const STALE: &str = "decision-review-stale";
const UNSUPPORTED: &str = "decision-review-unsupported";

// ---------------------------------------------------------------- preparo

fn repository(workflow: Option<&str>) -> Project {
    let project = Project::new("acme");
    if let Some(text) = workflow {
        project.write_workflow(text);
    }
    write_source(project.dir(), SOURCE_FILE, SOURCE_TEXT);
    git_ok(project.dir(), &["init", "-q", "-b", "main"]);
    git_ok(project.dir(), &["config", "user.name", "Test Author"]);
    git_ok(
        project.dir(),
        &["config", "user.email", "author@example.com"],
    );
    commit_all(&project, "base");
    accept(
        &project,
        Who::Claude,
        &[node(WORK_ITEM, "work-item", typed_work_item_data("Ledger"))],
    );

    project
}

/// Uma decisão que cita um fact, ainda sem parecer.
fn unreviewed_in(workflow: Option<&str>) -> Project {
    let project = repository(workflow);
    accept(
        &project,
        Who::Claude,
        &[
            node(FACT, "fact", limit_fact()),
            node(DECISION, "decision", decision(&[FACT])),
        ],
    );

    project
}

fn unreviewed() -> Project {
    unreviewed_in(None)
}

fn record_review(project: &Project, id: &str, decision: &str, verdict: &str, failed: &[&str]) {
    accept(
        project,
        VERIFIER,
        &[node(
            id,
            "decision-review",
            review(decision, verdict, failed),
        )],
    );
}

fn supported(project: &Project) {
    record_review(project, "decision-reviews.ok", DECISION, "supported", &[]);
    assert_eq!(warnings(project), Vec::<Value>::new());
}

fn unsupported(project: &Project) {
    record_review(
        project,
        "decision-reviews.bad",
        DECISION,
        "unsupported",
        &[FACT],
    );
    assert_eq!(warnings(project), [unsupported_entry()]);
}

fn blind_review(project: &Project, verdict: &str, failed: &[&str]) {
    let mut data = review(DECISION, verdict, failed);
    data["blind"] = json!(true);
    accept(
        project,
        VERIFIER,
        &[node("decision-reviews.blind", "decision-review", data)],
    );
}

fn revise_decision(project: &Project) {
    let mut data = decision(&[FACT]);
    data["text"] = json!("Keep the limit at eleven");
    let base = record_id(project, DECISION);
    accept(
        project,
        Who::Claude,
        &[revision(DECISION, "decision", data, &base)],
    );
}

fn revise_fact(project: &Project) {
    let mut data = limit_fact();
    data["text"] = json!("the limit is still ten");
    let base = record_id(project, FACT);
    accept(project, Who::Claude, &[revision(FACT, "fact", data, &base)]);
}

fn retire(project: &Project, id: &str) {
    let base = record_id(project, id);
    accept(project, Who::User, &[retirement(id, &base)]);
}

fn owner_premise(confirmed: bool) -> Value {
    let mut data = json!({
        "text": "the owner keeps the limit",
        "kind": "business",
        "work_item": WORK_ITEM,
        "status": "assumed",
    });
    if confirmed {
        data["status"] = json!("confirmed");
        data["confirmed_by"] = json!({
            "by": "person:ana",
            "question": "Keep it?",
            "answer": "Keep it.",
        });
    }

    data
}

/// Premissa de negócio gravada depois de uma decisão só entra como tardia.
fn late_owner_premise(confirmed: bool) -> Value {
    let mut data = owner_premise(confirmed);
    data["origin"] = json!("late");

    data
}

fn relation(relation_type: &str) -> Value {
    json!({ "body": {
        "kind": "relation",
        "relation_type": relation_type,
        "from": PREMISE,
        "to": DECISION,
    } })
}

fn answer_of_the_owner(project: &Project, relation_type: &str, confirmed: bool) {
    accept(
        project,
        Who::Claude,
        &[
            node(PREMISE, "premise", late_owner_premise(confirmed)),
            relation(relation_type),
        ],
    );
}

// ---------------------------------------------------------------- leitura

fn omhl_at(project: &Project, args: &[&str], stdin: &str) -> (ExitCode, String, String) {
    run(project.dir(), project.xdg(), Who::User, args, stdin)
}

fn gate_worktree(project: &Project, branch: &str) -> Value {
    let (code, stdout, stderr) = omhl_at(
        project,
        &["--format", "json", "gate-worktree", "--branch", branch],
        "",
    );
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");

    json_line(&stdout)
}

/// As entradas sem a dica, que só precisa existir.
fn entries(output: &Value) -> Vec<Value> {
    let mut entries: Vec<Value> = output["warnings"].as_array().cloned().unwrap_or_default();
    for entry in &mut entries {
        let hint = entry
            .as_object_mut()
            .and_then(|fields| fields.remove("hint"));
        assert!(
            hint.as_ref()
                .and_then(Value::as_str)
                .is_some_and(|hint| !hint.is_empty()),
            "{output}"
        );
    }
    entries.sort_by_key(Value::to_string);

    entries
}

fn warnings(project: &Project) -> Vec<Value> {
    let output = gate_worktree(project, BRANCH);
    assert_eq!(output["reason"], json!("matrix-satisfied"), "{output}");

    entries(&output)
}

fn entry(code: &str) -> Value {
    json!({ "code": code, "decision": DECISION })
}

fn unsupported_entry() -> Value {
    json!({
        "code": UNSUPPORTED,
        "decision": DECISION,
        "review": "decision-reviews.bad",
        "failed": [FACT],
    })
}

fn hook_output(project: &Project, branch: &str) -> String {
    let payload = pre_tool_use(
        "Bash",
        Some(project.dir()),
        &json!({ "command": format!("git switch -c {branch}") }),
    );
    let (code, stdout, stderr) = omhl_at(project, &["hook", "command-guard"], &payload);
    assert_eq!((code, stderr.as_str()), (ExitCode::SUCCESS, ""));

    stdout
}

// ---------------------------------------------------------------- estado

#[test]
fn it_should_warn_a_missing_review_of_a_decision() {
    let project = unreviewed();

    assert_eq!(warnings(&project), [entry(MISSING)]);
}

#[test]
fn it_should_not_warn_a_decision_with_a_supported_review() {
    let project = unreviewed();
    assert_eq!(warnings(&project), [entry(MISSING)]);

    record_review(&project, "decision-reviews.ok", DECISION, "supported", &[]);

    assert_eq!(warnings(&project), Vec::<Value>::new());
}

#[test]
fn it_should_warn_an_unsupported_review_with_the_review_and_the_failed_sources() {
    let project = unreviewed();
    assert_eq!(warnings(&project), [entry(MISSING)]);

    record_review(
        &project,
        "decision-reviews.bad",
        DECISION,
        "unsupported",
        &[FACT],
    );

    assert_eq!(warnings(&project), [unsupported_entry()]);
}

#[test]
fn it_should_warn_a_stale_review_after_the_decision_is_revised() {
    let project = unreviewed();
    supported(&project);

    revise_decision(&project);

    assert_eq!(warnings(&project), [entry(STALE)]);
}

#[test]
fn it_should_warn_a_stale_review_after_a_cited_fact_is_revised() {
    let project = unreviewed();
    supported(&project);

    revise_fact(&project);

    assert_eq!(warnings(&project), [entry(STALE)]);
}

#[test]
fn it_should_warn_a_stale_review_after_a_cited_fact_is_retired() {
    let project = unreviewed();
    supported(&project);

    retire(&project, FACT);

    assert_eq!(warnings(&project), [entry(STALE)]);
}

#[test]
fn it_should_keep_a_review_missing_when_there_is_only_a_blind_one() {
    let project = unreviewed();

    blind_review(&project, "supported", &[]);

    assert_eq!(warnings(&project), [entry(MISSING)]);
}

#[test]
fn it_should_keep_a_supported_review_after_a_later_blind_unsupported_one() {
    let project = unreviewed();
    supported(&project);

    blind_review(&project, "unsupported", &[FACT]);

    assert_eq!(warnings(&project), Vec::<Value>::new());
}

#[test]
fn it_should_not_warn_a_retired_decision() {
    let project = unreviewed();
    assert_eq!(warnings(&project), [entry(MISSING)]);

    retire(&project, DECISION);

    assert_eq!(warnings(&project), Vec::<Value>::new());
}

#[test]
fn it_should_not_warn_a_decision_stored_without_the_discarded_option() {
    let project = repository(None);
    forge(
        &project,
        agent_author(),
        vec![node_item(DECISION, "decision", legacy_decision(&["docs"]))],
    );
    assert!(stored(&project, DECISION)["data"]["discarded"].is_null());

    assert_eq!(warnings(&project), Vec::<Value>::new());
}

#[test]
fn it_should_warn_only_the_decisions_of_the_work_item_of_the_branch() {
    let project = unreviewed();
    let mut other = decision(&["docs"]);
    other["work_item"] = json!("work-items.other");
    accept(
        &project,
        Who::Claude,
        &[node(
            "work-items.other",
            "work-item",
            typed_work_item_data("Other"),
        )],
    );
    accept(
        &project,
        Who::Claude,
        &[node("decisions.other", "decision", other)],
    );

    assert_eq!(warnings(&project), [entry(MISSING)]);
}

// ---------------------------------------------------------------- tratada

#[test]
fn it_should_not_warn_a_corrected_decision_with_a_later_supported_review() {
    let project = unreviewed();
    unsupported(&project);
    revise_decision(&project);
    assert_eq!(warnings(&project), [entry(STALE)]);

    record_review(&project, "decision-reviews.ok", DECISION, "supported", &[]);

    assert_eq!(warnings(&project), Vec::<Value>::new());
}

#[test]
fn it_should_not_warn_an_unsupported_decision_that_is_retired() {
    let project = unreviewed();
    unsupported(&project);

    retire(&project, DECISION);

    assert_eq!(warnings(&project), Vec::<Value>::new());
}

#[test]
fn it_should_silence_an_unsupported_review_taken_to_the_owner_who_supports_the_decision() {
    let project = unreviewed();
    unsupported(&project);

    answer_of_the_owner(&project, "supports", true);

    assert_eq!(warnings(&project), Vec::<Value>::new());
}

#[test]
fn it_should_silence_an_unsupported_review_taken_to_the_owner_who_contradicts_the_decision() {
    let project = unreviewed();
    unsupported(&project);

    answer_of_the_owner(&project, "contradicts", true);

    assert_eq!(warnings(&project), Vec::<Value>::new());
}

#[test]
fn it_should_keep_warning_while_the_premise_of_the_owner_is_not_confirmed() {
    let project = unreviewed();
    unsupported(&project);

    answer_of_the_owner(&project, "supports", false);

    assert_eq!(
        stored(&project, PREMISE)["data"]["status"],
        json!("assumed")
    );
    assert_eq!(warnings(&project), [unsupported_entry()]);
}

#[test]
fn it_should_keep_warning_when_the_premise_is_earlier_than_the_negative_review() {
    let project = unreviewed();
    answer_of_the_owner(&project, "supports", true);
    assert_eq!(warnings(&project), [entry(MISSING)]);

    record_review(
        &project,
        "decision-reviews.bad",
        DECISION,
        "unsupported",
        &[FACT],
    );

    assert_eq!(warnings(&project), [unsupported_entry()]);
}

#[test]
fn it_should_silence_when_the_earlier_premise_is_revised_after_the_negative_review() {
    let project = unreviewed();
    answer_of_the_owner(&project, "supports", true);
    unsupported(&project);
    let mut data = late_owner_premise(true);
    data["text"] = json!("the owner keeps the limit after the review");
    let base = record_id(&project, PREMISE);

    accept(
        &project,
        Who::Claude,
        &[revision(PREMISE, "premise", data, &base)],
    );

    assert_eq!(warnings(&project), Vec::<Value>::new());
}

#[test]
fn it_should_keep_warning_when_the_premise_is_not_confirmed_by_a_person() {
    let project = unreviewed();
    unsupported(&project);
    let mut data = owner_premise(true);
    data["confirmed_by"]["by"] = json!("agent:critic");

    forge(
        &project,
        agent_author(),
        vec![node_item(PREMISE, "premise", data)],
    );
    accept(&project, Who::Claude, &[relation("supports")]);

    assert_eq!(warnings(&project), [unsupported_entry()]);
}

#[test]
fn it_should_warn_stale_when_a_fact_is_revised_after_a_correction() {
    let project = unreviewed();
    unsupported(&project);
    revise_decision(&project);
    record_review(&project, "decision-reviews.ok", DECISION, "supported", &[]);
    assert_eq!(warnings(&project), Vec::<Value>::new());

    revise_fact(&project);

    assert_eq!(warnings(&project), [entry(STALE)]);
}

#[test]
fn it_should_warn_stale_when_a_fact_is_revised_after_the_owner_answered() {
    let project = unreviewed();
    unsupported(&project);
    answer_of_the_owner(&project, "supports", true);
    assert_eq!(warnings(&project), Vec::<Value>::new());

    revise_fact(&project);

    assert_eq!(warnings(&project), [entry(STALE)]);
}

#[test]
fn it_should_warn_stale_when_the_decision_is_revised_after_the_owner_answered() {
    let project = unreviewed();
    unsupported(&project);
    answer_of_the_owner(&project, "supports", true);
    assert_eq!(warnings(&project), Vec::<Value>::new());

    revise_decision(&project);

    assert_eq!(warnings(&project), [entry(STALE)]);
}

// ---------------------------------------------------------------- começo do código

/// Três decisões, uma em cada aviso.
fn three_warnings(workflow: Option<&str>) -> Project {
    let project = unreviewed_in(workflow);
    accept(
        &project,
        Who::Claude,
        &[
            node("decisions.stale", "decision", decision(&["docs"])),
            node("decisions.rejected", "decision", decision(&["docs"])),
        ],
    );
    record_review(
        &project,
        "decision-reviews.old",
        "decisions.stale",
        "supported",
        &[],
    );
    record_review(
        &project,
        "decision-reviews.bad",
        "decisions.rejected",
        "unsupported",
        &["docs"],
    );
    let mut data = decision(&["docs"]);
    data["text"] = json!("Keep the limit at twelve");
    let base = record_id(&project, "decisions.stale");
    accept(
        &project,
        Who::Claude,
        &[revision("decisions.stale", "decision", data, &base)],
    );

    project
}

fn three_entries() -> Vec<Value> {
    let mut entries = vec![
        entry(MISSING),
        json!({ "code": STALE, "decision": "decisions.stale" }),
        json!({
            "code": UNSUPPORTED,
            "decision": "decisions.rejected",
            "review": "decision-reviews.bad",
            "failed": ["docs"],
        }),
    ];
    entries.sort_by_key(Value::to_string);

    entries
}

/// Cada aviso em uma linha própria do texto, com os identificadores e a dica do JSON.
fn assert_warning_lines(text: &str, json_output: &Value) {
    let warnings = json_output["warnings"].as_array().expect("warnings");
    assert_eq!(warnings.len(), 3, "{json_output}");
    for warning in warnings {
        let code = warning["code"].as_str().expect("code");
        let line = text
            .lines()
            .find(|line| line.starts_with(&format!("⚠ {code}:")))
            .unwrap_or_else(|| panic!("no line for {code} in {text}"));
        let failed = warning["failed"].as_array().into_iter().flatten();
        let expected = [&warning["decision"], &warning["review"], &warning["hint"]]
            .into_iter()
            .chain(failed)
            .filter_map(Value::as_str);
        for part in expected {
            assert!(line.contains(part), "`{part}` missing from {line}");
        }
    }
}

#[test]
fn it_should_allow_the_branch_and_list_the_warnings_in_gate_worktree() {
    let project = three_warnings(None);

    let output = gate_worktree(&project, BRANCH);

    assert_eq!(
        (&output["allowed"], &output["reason"]),
        (&json!(true), &json!("matrix-satisfied"))
    );
    assert_eq!(entries(&output), three_entries());
}

#[test]
fn it_should_print_the_warnings_in_the_default_output_of_gate_worktree() {
    let project = three_warnings(None);

    let (code, stdout, stderr) = omhl_at(&project, &["gate-worktree", "--branch", BRANCH], "");

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    assert_eq!(entries(&json_line(&stdout)), three_entries());
}

#[test]
fn it_should_let_the_creation_go_on_with_one_notice_line_in_the_hook() {
    let project = three_warnings(Some(GATE_ON));

    let stdout = hook_output(&project, BRANCH);

    assert_eq!(
        json_line(&stdout),
        json!({ "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "additionalContext": format!(
                "{WORK_ITEM} has decision review warnings ({MISSING}: 1, {STALE}: 1, {UNSUPPORTED}: 1); the branch creation goes on; see omhl report decision-reviews --work-item {WORK_ITEM}"
            ),
        } })
    );
}

#[test]
fn it_should_give_no_notice_in_the_hook_with_the_creation_gate_off() {
    let project = three_warnings(None);
    assert_eq!(warnings(&project), three_entries());

    assert_eq!(hook_output(&project, BRANCH), "");
}

#[test]
fn it_should_show_no_warning_for_an_exempt_branch() {
    let project = three_warnings(Some(GATE_ON));
    assert_eq!(warnings(&project), three_entries());

    let output = gate_worktree(&project, "main");

    assert_eq!(
        output,
        json!({ "allowed": true, "branch": "main", "reason": "exempt-branch" })
    );
    assert_eq!(hook_output(&project, "main"), "");
}

#[test]
fn it_should_show_no_warning_for_an_existing_worktree() {
    let project = three_warnings(Some(GATE_ON));
    assert_eq!(warnings(&project), three_entries());
    let folder = TempDir::new().expect("worktree folder is created");
    let path = folder.path().join("wt").display().to_string();
    git_ok(
        project.dir(),
        &["worktree", "add", "-q", "-b", BRANCH, &path],
    );

    let output = gate_worktree(&project, BRANCH);

    assert_eq!(
        output,
        json!({ "allowed": true, "branch": BRANCH, "reason": "worktree-exists" })
    );
}

// ---------------------------------------------------------------- pull request

/// Ancora as decisões numa premissa confirmada, para o `gate-delivery` passar.
fn anchor(project: &Project) {
    let mut items = vec![node(PREMISE, "premise", late_owner_premise(true))];
    for decision in [DECISION, "decisions.stale", "decisions.rejected"] {
        items.push(json!({ "body": {
            "kind": "relation",
            "relation_type": "rests-on",
            "from": decision,
            "to": PREMISE,
        } }));
    }
    accept(project, Who::Claude, &items);
}

fn gate_delivery(project: &Project, format: &[&str]) -> (ExitCode, String) {
    let args: Vec<&str> = format
        .iter()
        .copied()
        .chain(["gate-delivery", WORK_ITEM])
        .collect();
    let (code, stdout, stderr) = omhl_at(project, &args, "");
    assert_eq!(stderr, "");

    (code, stdout)
}

#[test]
fn it_should_add_the_warnings_to_gate_delivery() {
    let project = three_warnings(None);

    let (_, stdout) = gate_delivery(&project, &["--format", "json"]);

    assert_eq!(entries(&json_line(&stdout)), three_entries());
}

#[test]
fn it_should_print_each_warning_in_the_text_of_gate_delivery() {
    let project = three_warnings(None);
    let (_, stdout) = gate_delivery(&project, &["--format", "json"]);

    let (_, text) = gate_delivery(&project, &[]);

    assert_warning_lines(&text, &json_line(&stdout));
}

#[test]
fn it_should_answer_gate_delivery_the_same_with_and_without_the_warnings() {
    let project = three_warnings(None);
    anchor(&project);
    let (warned_code, warned) = gate_delivery(&project, &["--format", "json"]);
    let warned = json_line(&warned);
    assert_eq!(entries(&warned), three_entries());

    record_review(&project, "decision-reviews.one", DECISION, "supported", &[]);
    for (review, decision) in [
        ("decision-reviews.two", "decisions.stale"),
        ("decision-reviews.three", "decisions.rejected"),
    ] {
        record_review(&project, review, decision, "supported", &[]);
    }
    let (clean_code, clean) = gate_delivery(&project, &["--format", "json"]);
    let clean = json_line(&clean);

    assert_eq!(entries(&clean), Vec::<Value>::new());
    assert_eq!(warned["passed"], json!(true), "{warned}");
    assert_eq!(
        (warned_code, &warned["passed"], &warned["questions"]),
        (clean_code, &clean["passed"], &clean["questions"])
    );
}

#[test]
fn it_should_merge_a_work_item_with_review_warnings_without_force() {
    let case = MergeCase::new(Some(PROVIDER_ON));
    let dir = case.project.dir();
    let xdg = case.project.xdg();
    let mut data = decision(&["docs"]);
    data["work_item"] = json!(W1);
    let mut premise = owner_premise(true);
    premise["work_item"] = json!(W1);
    accept_in(
        dir,
        xdg,
        Who::Claude,
        &[
            node(PREMISE, "premise", premise),
            node(DECISION, "decision", data),
            json!({ "body": {
                "kind": "relation",
                "relation_type": "rests-on",
                "from": DECISION,
                "to": PREMISE,
            } }),
        ],
    );
    let (_, stdout, stderr) = run(
        dir,
        xdg,
        Who::User,
        &["--format", "json", "gate-delivery", W1],
        "",
    );
    assert_eq!(stderr, "");
    assert_eq!(entries(&json_line(&stdout)), [entry(MISSING)]);

    let result = case.merge(W1, Strategy::Merge, None);

    assert_eq!(
        result.expect("the merge needs no force")["work_item"],
        json!(W1)
    );
}
