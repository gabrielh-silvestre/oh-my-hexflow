use omhl::git_snapshot::SnapshotKind;
use std::process::ExitCode;

use crate::support;

use hexcore::{AppendRequest, Author, RecordId, Snapshot};
use omhl::error::{OmhlError, RuleCode};
use omhl::facade::Omhl;
use serde_json::{Value, json};
use support::delivery_gate::{
    ANCHORS_CONFIRMED, DECISION, DECISIONS_ANCHORED, attest_required, gate_of, question,
    relation_item, snapshots,
};
use support::forge::forge;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::omhl::{
    OmhlHarness, PR_7, acme, append_as, append_ok_as, closed_with_gate, node_item, request,
    revision_item, seed_pull_request, work_item_data,
};
use support::project::Project;
use support::{FakeProbe, agent_author, loader_author, snap};

const W1: &str = "work-items.w1";
const TARGET: &str = "guidelines.harness-target";
const RETIRED_TARGET: &str = "guidelines.harness-retired";
const LOADER_TARGET: &str = "guidelines.loader-target";
const ADJ1: &str = "harness-adjustments.adj-one";
const COMMIT_POINTER: &str = "/items/0/body/data/commit";
const WORK_ITEM_POINTER: &str = "/items/0/body/data/work_item";
const TRANSPOSES_FROM_POINTER: &str = "/items/0/body/from";
const VALID_COMMIT: &str = "deadbeefdeadbeefdeadbeefdeadbeefdeadbeef";
const TRANSPOSITION_DATA_POINTER: &str = "/items/0/body/data/transposition";
const TRANSPOSITION_CONFIRMATION_CAUSE: &str =
    "declaring or revoking a complete transposition needs the owner's confirmation";
const TRANSPOSITION_CONFIRMATION_NEXT: &str = "add transposition_confirmed_by with by person:<name> and the owner's literal question and answer";
const TRANSPOSITION_TRANSITION_CAUSE: &str =
    "this change of transposition is not allowed through append";
const TRANSPOSITION_TRANSITION_NEXT: &str = "declare transposed only from partially-transposed and revoke only from transposed; the close writes partially-transposed";
const GUIDELINE_RETIRED_GUARD_CAUSE: &str =
    "a retired guideline cannot be transposed, anchored or have its transposition changed";
const GUIDELINE_RETIRED_GUARD_NEXT: &str = "point the record at a guideline in force";
const ADJUSTMENT_COMMIT_INVALID_CAUSE: &str =
    "a harness adjustment commit must be 40 to 64 lowercase hexadecimal characters";
const ADJUSTMENT_COMMIT_INVALID_NEXT: &str =
    "pin the full lowercase SHA of the commit that made the adjustment";
const TRANSPOSITION_CONFIRMATION_REUSED_CAUSE: &str = "the confirmation is a copy of the one already stored; each declaration or revocation needs a new answer from the owner";
const TRANSPOSITION_CONFIRMATION_REUSED_NEXT: &str =
    "ask the owner again and record the new literal question and answer";
const MISSING_WORK_ITEM: &str = "work-items.missing-adjust";

fn guided_agent_stderr(code: &str, cause: &str, pointer: &str, next_step: &str) -> String {
    format!("✘ {code} · {cause}\n  - {pointer}\nNext: {next_step}.\n")
}

fn guided_rule_json(code: &str, cause: &str, pointer: &str, next_step: &str) -> Value {
    json!({
        "error": {
            "code": code,
            "message": cause,
            "details": [{
                "path": pointer,
                "code": code,
                "message": cause,
                "next_step": next_step,
            }],
        }
    })
}

fn unguided_agent_stderr(code: &str, pointer: &str) -> String {
    format!("✘ {code} · {code} at {pointer}\n  - {pointer} · {code}\n")
}

fn unguided_rule_json(code: &str, pointer: &str) -> Value {
    json!({
        "error": {
            "code": code,
            "message": format!("{code} at {pointer}"),
            "details": [{
                "path": pointer,
                "code": code,
                "message": code,
            }],
        }
    })
}

fn rule(code: RuleCode, pointer: &str) -> OmhlError {
    OmhlError::rule(code, pointer)
}

fn business_guideline(text: &str) -> Value {
    json!({ "text": text, "kind": "business" })
}

fn transposition_confirmation() -> Value {
    json!({
        "by": "person:owner",
        "question": "Is transposition complete?",
        "answer": "Yes, it is complete.",
    })
}

fn adjustment_data(work_item: &str, commit: Option<&str>) -> Value {
    let mut data = json!({
        "text": "Record the harness change.",
        "work_item": work_item,
    });
    if let Some(sha) = commit {
        data["commit"] = json!(sha);
    }

    data
}

fn head_probe() -> FakeProbe {
    FakeProbe::clean(snap('a'))
}

fn guideline_retire_author() -> Author {
    Author {
        agent: "user".to_owned(),
        model: None,
        client: "guideline-retire".to_owned(),
    }
}

fn loader_forge_request(items: Vec<hexcore::AppendItem>) -> AppendRequest {
    AppendRequest {
        tenant: acme(),
        author: loader_author(),
        key: None,
        items,
    }
}

fn forge_loader_guideline(harness: &OmhlHarness, id: &str, data: Value) -> RecordId {
    harness
        .forge(&loader_forge_request(vec![node_item(
            id,
            "guideline",
            data,
        )]))
        .records[0]
        .id
        .clone()
}

fn tree(fill: char) -> Snapshot {
    SnapshotKind::GitTree
        .snapshot(&fill.to_string().repeat(40))
        .expect("valid snapshot")
}

fn appended(omhl: &mut Omhl<'_>, items: Vec<hexcore::AppendItem>) -> Result<usize, OmhlError> {
    append_as(omhl, agent_author(), items).map(|outcome| outcome.records.len())
}

fn seed_in_force_guideline(omhl: &mut Omhl<'_>) {
    append_ok_as(
        omhl,
        loader_author(),
        vec![node_item(
            TARGET,
            "guideline",
            business_guideline("Harness target."),
        )],
    );
}

fn seed_open_work_item(project: &Project) {
    forge(
        project,
        agent_author(),
        vec![node_item(W1, "work-item", work_item_data("Harness work"))],
    );
}

fn append_json(project: &Project, body: &str) -> (ExitCode, String, String) {
    run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["--format", "json", "append"],
        body,
    )
}

fn append_agent(project: &Project, body: &str) -> (ExitCode, String, String) {
    run_cli_at(project.dir(), project.xdg(), true, &["append"], body)
}

// CMP-003 / A5

#[test]
fn it_should_accept_a_harness_adjustment_with_transposes_on_an_open_work_item() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    append_ok_as(
        &mut omhl,
        agent_author(),
        vec![node_item(W1, "work-item", work_item_data("Harness work"))],
    );
    seed_in_force_guideline(&mut omhl);

    let result = appended(
        &mut omhl,
        vec![
            node_item(ADJ1, "harness-adjustment", adjustment_data(W1, None)),
            relation_item("transposes", ADJ1, TARGET),
        ],
    );

    assert_eq!(result, Ok(2));
}

#[test]
fn it_should_refuse_a_harness_adjustment_whose_work_item_is_closed() {
    let project = Project::new("acme");
    forge(
        &project,
        agent_author(),
        vec![
            node_item(
                W1,
                "work-item",
                closed_with_gate(work_item_data("Closed harness")),
            ),
            node_item(TARGET, "guideline", business_guideline("Harness target.")),
        ],
    );
    let body = json!({
        "items": [
            { "body": { "kind": "node", "id": ADJ1, "type": "harness-adjustment", "data": adjustment_data(W1, None) } },
            { "body": { "kind": "relation", "relation_type": "transposes", "from": ADJ1, "to": TARGET } },
        ]
    })
    .to_string();

    let (code, stdout, stderr) = append_agent(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        unguided_agent_stderr("work-item-closed", WORK_ITEM_POINTER)
    );
}

#[test]
fn it_should_refuse_a_harness_adjustment_whose_work_item_is_closed_in_json() {
    let project = Project::new("acme");
    forge(
        &project,
        agent_author(),
        vec![
            node_item(
                W1,
                "work-item",
                closed_with_gate(work_item_data("Closed harness")),
            ),
            node_item(TARGET, "guideline", business_guideline("Harness target.")),
        ],
    );
    let body = json!({
        "items": [
            { "body": { "kind": "node", "id": ADJ1, "type": "harness-adjustment", "data": adjustment_data(W1, None) } },
            { "body": { "kind": "relation", "relation_type": "transposes", "from": ADJ1, "to": TARGET } },
        ]
    })
    .to_string();

    let (code, stdout, stderr) = append_json(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        unguided_rule_json("work-item-closed", WORK_ITEM_POINTER)
    );
}

#[test]
fn it_should_refuse_transposes_to_a_retired_guideline() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![
            node_item(W1, "work-item", work_item_data("Harness work")),
            node_item(
                RETIRED_TARGET,
                "guideline",
                json!({
                    "text": "Retired target.",
                    "kind": "business",
                    "force": "retired",
                }),
            ),
        ],
    );
    let body = json!({
        "items": [
            { "body": { "kind": "node", "id": ADJ1, "type": "harness-adjustment", "data": adjustment_data(W1, None) } },
            { "body": { "kind": "relation", "relation_type": "transposes", "from": ADJ1, "to": RETIRED_TARGET } },
        ]
    })
    .to_string();

    let (code, stdout, stderr) = append_json(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr)["error"]["code"],
        json!("guideline-retired")
    );
}

#[test]
fn it_should_refuse_revising_a_harness_adjustment_after_its_work_item_closed() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let work_item = append_ok_as(
        &mut omhl,
        agent_author(),
        vec![node_item(W1, "work-item", work_item_data("Harness work"))],
    );
    seed_in_force_guideline(&mut omhl);
    let base = append_ok_as(
        &mut omhl,
        agent_author(),
        vec![node_item(
            ADJ1,
            "harness-adjustment",
            adjustment_data(W1, None),
        )],
    )
    .records[0]
        .id
        .clone();
    let mut closed = work_item_data("Harness work");
    closed = closed_with_gate(closed);
    harness.forge(&request(vec![revision_item(
        W1,
        "work-item",
        closed,
        &work_item.records[0].id,
    )]));
    let revision = revision_item(
        ADJ1,
        "harness-adjustment",
        adjustment_data(W1, Some(VALID_COMMIT)),
        &base,
    );

    let result = appended(&mut omhl, vec![revision]);

    assert_eq!(
        result,
        Err(rule(RuleCode::WorkItemClosed, WORK_ITEM_POINTER))
    );
}

#[test]
fn it_should_refuse_a_new_transposes_edge_from_an_adjustment_whose_work_item_closed() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let work_item = append_ok_as(
        &mut omhl,
        agent_author(),
        vec![node_item(W1, "work-item", work_item_data("Harness work"))],
    );
    seed_in_force_guideline(&mut omhl);
    append_ok_as(
        &mut omhl,
        agent_author(),
        vec![node_item(
            ADJ1,
            "harness-adjustment",
            adjustment_data(W1, None),
        )],
    );
    let mut closed = work_item_data("Harness work");
    closed = closed_with_gate(closed);
    harness.forge(&request(vec![revision_item(
        W1,
        "work-item",
        closed,
        &work_item.records[0].id,
    )]));
    let result = appended(&mut omhl, vec![relation_item("transposes", ADJ1, TARGET)]);

    assert_eq!(
        result,
        Err(rule(RuleCode::WorkItemClosed, TRANSPOSES_FROM_POINTER))
    );
}

#[test]
fn it_should_refuse_a_harness_adjustment_commit_shorter_than_forty_hex_characters() {
    let project = Project::new("acme");
    seed_open_work_item(&project);
    let body = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": ADJ1,
                "type": "harness-adjustment",
                "data": {
                    "text": "Record the harness change.",
                    "work_item": W1,
                    "commit": "a".repeat(39),
                },
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_json(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "INVALID_RECORD",
                "message": "record content is invalid",
                "details": [{
                    "path": COMMIT_POINTER,
                    "code": "min-length",
                    "message": "min length",
                }],
            }
        })
    );
}

// CMP-005 / A6

#[test]
fn it_should_accept_declaring_transposition_with_transposition_confirmed_by() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let base = forge_loader_guideline(
        &harness,
        TARGET,
        json!({
            "text": "Harness target.",
            "kind": "business",
            "transposition": "partially-transposed",
        }),
    );
    let revision = revision_item(
        TARGET,
        "guideline",
        json!({
            "text": "Harness target.",
            "kind": "business",
            "transposition": "transposed",
            "transposition_confirmed_by": transposition_confirmation(),
        }),
        &base,
    );

    let result = appended(&mut omhl, vec![revision]);

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_accept_declaring_transposition_on_a_loader_guideline_without_confirmed_by() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let base = forge_loader_guideline(
        &harness,
        LOADER_TARGET,
        json!({
            "text": "Loader guideline.",
            "kind": "business",
            "transposition": "partially-transposed",
        }),
    );
    let revision = revision_item(
        LOADER_TARGET,
        "guideline",
        json!({
            "text": "Loader guideline.",
            "kind": "business",
            "transposition": "transposed",
            "transposition_confirmed_by": transposition_confirmation(),
        }),
        &base,
    );

    let result = appended(&mut omhl, vec![revision]);

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_accept_revoking_transposition_from_transposed_to_partially_transposed() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let base = forge_loader_guideline(
        &harness,
        TARGET,
        json!({
            "text": "Harness target.",
            "kind": "business",
            "transposition": "transposed",
            "transposition_confirmed_by": transposition_confirmation(),
        }),
    );
    let mut revoke_confirmation = transposition_confirmation();
    revoke_confirmation["question"] = json!("Should we revoke the complete transposition?");
    revoke_confirmation["answer"] = json!("Yes, revoke it.");
    let revision = revision_item(
        TARGET,
        "guideline",
        json!({
            "text": "Harness target.",
            "kind": "business",
            "transposition": "partially-transposed",
            "transposition_confirmed_by": revoke_confirmation,
        }),
        &base,
    );

    let result = appended(&mut omhl, vec![revision]);

    assert_eq!(result, Ok(1));
}

fn partial_guideline_revision_body(project: &Project, data: &Value) -> String {
    forge(
        project,
        loader_author(),
        vec![node_item(
            TARGET,
            "guideline",
            json!({
                "text": "Harness target.",
                "kind": "business",
                "transposition": "partially-transposed",
            }),
        )],
    );
    let node =
        support::inproc::run_inproc(project, &["--format", "json", "get", TARGET], "").stdout;
    let record_id = json_line(&node)["node"]["record_id"]
        .as_str()
        .expect("record id")
        .to_owned();
    json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": TARGET,
                "type": "guideline",
                "base": record_id,
                "data": data,
            }
        }]
    })
    .to_string()
}

fn transposed_guideline_revision_body(project: &Project, data: &Value) -> String {
    forge(
        project,
        loader_author(),
        vec![node_item(
            TARGET,
            "guideline",
            json!({
                "text": "Harness target.",
                "kind": "business",
                "transposition": "transposed",
                "transposition_confirmed_by": transposition_confirmation(),
            }),
        )],
    );
    let node =
        support::inproc::run_inproc(project, &["--format", "json", "get", TARGET], "").stdout;
    let record_id = json_line(&node)["node"]["record_id"]
        .as_str()
        .expect("record id")
        .to_owned();
    json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": TARGET,
                "type": "guideline",
                "base": record_id,
                "data": data,
            }
        }]
    })
    .to_string()
}

#[test]
fn it_should_refuse_declaring_transposition_without_transposition_confirmed_by_in_agent_text() {
    let project = Project::new("acme");
    let body = partial_guideline_revision_body(
        &project,
        &json!({
            "text": "Harness target.",
            "kind": "business",
            "transposition": "transposed",
        }),
    );

    let (code, stdout, stderr) = append_agent(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        guided_agent_stderr(
            "transposition-confirmation-required",
            TRANSPOSITION_CONFIRMATION_CAUSE,
            "/items/0/body/data/transposition_confirmed_by",
            TRANSPOSITION_CONFIRMATION_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_declaring_transposition_without_transposition_confirmed_by_in_json() {
    let project = Project::new("acme");
    let body = partial_guideline_revision_body(
        &project,
        &json!({
            "text": "Harness target.",
            "kind": "business",
            "transposition": "transposed",
        }),
    );

    let (code, stdout, stderr) = append_json(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        guided_rule_json(
            "transposition-confirmation-required",
            TRANSPOSITION_CONFIRMATION_CAUSE,
            "/items/0/body/data/transposition_confirmed_by",
            TRANSPOSITION_CONFIRMATION_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_declaring_transposition_with_a_non_person_by_in_agent_text() {
    let project = Project::new("acme");
    let mut confirmed = transposition_confirmation();
    confirmed["by"] = json!("agent:claude");
    let body = partial_guideline_revision_body(
        &project,
        &json!({
            "text": "Harness target.",
            "kind": "business",
            "transposition": "transposed",
            "transposition_confirmed_by": confirmed,
        }),
    );

    let (code, stdout, stderr) = append_agent(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        guided_agent_stderr(
            "transposition-confirmation-required",
            TRANSPOSITION_CONFIRMATION_CAUSE,
            "/items/0/body/data/transposition_confirmed_by/by",
            TRANSPOSITION_CONFIRMATION_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_declaring_transposition_with_a_non_person_by_in_json() {
    let project = Project::new("acme");
    let mut confirmed = transposition_confirmation();
    confirmed["by"] = json!("agent:claude");
    let body = partial_guideline_revision_body(
        &project,
        &json!({
            "text": "Harness target.",
            "kind": "business",
            "transposition": "transposed",
            "transposition_confirmed_by": confirmed,
        }),
    );

    let (code, stdout, stderr) = append_json(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        guided_rule_json(
            "transposition-confirmation-required",
            TRANSPOSITION_CONFIRMATION_CAUSE,
            "/items/0/body/data/transposition_confirmed_by/by",
            TRANSPOSITION_CONFIRMATION_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_declaring_transposition_with_an_empty_question_in_agent_text() {
    let project = Project::new("acme");
    let mut confirmed = transposition_confirmation();
    confirmed["question"] = json!("");
    let body = partial_guideline_revision_body(
        &project,
        &json!({
            "text": "Harness target.",
            "kind": "business",
            "transposition": "transposed",
            "transposition_confirmed_by": confirmed,
        }),
    );

    let (code, stdout, stderr) = append_agent(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        guided_agent_stderr(
            "transposition-confirmation-required",
            TRANSPOSITION_CONFIRMATION_CAUSE,
            "/items/0/body/data/transposition_confirmed_by/question",
            TRANSPOSITION_CONFIRMATION_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_declaring_transposition_with_an_empty_question_in_json() {
    let project = Project::new("acme");
    let mut confirmed = transposition_confirmation();
    confirmed["question"] = json!("");
    let body = partial_guideline_revision_body(
        &project,
        &json!({
            "text": "Harness target.",
            "kind": "business",
            "transposition": "transposed",
            "transposition_confirmed_by": confirmed,
        }),
    );

    let (code, stdout, stderr) = append_json(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        guided_rule_json(
            "transposition-confirmation-required",
            TRANSPOSITION_CONFIRMATION_CAUSE,
            "/items/0/body/data/transposition_confirmed_by/question",
            TRANSPOSITION_CONFIRMATION_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_revoking_transposition_without_transposition_confirmed_by_in_agent_text() {
    let project = Project::new("acme");
    let body = transposed_guideline_revision_body(
        &project,
        &json!({
            "text": "Harness target.",
            "kind": "business",
            "transposition": "partially-transposed",
        }),
    );

    let (code, stdout, stderr) = append_agent(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        guided_agent_stderr(
            "transposition-confirmation-required",
            TRANSPOSITION_CONFIRMATION_CAUSE,
            "/items/0/body/data/transposition_confirmed_by",
            TRANSPOSITION_CONFIRMATION_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_revoking_transposition_without_transposition_confirmed_by_in_json() {
    let project = Project::new("acme");
    let body = transposed_guideline_revision_body(
        &project,
        &json!({
            "text": "Harness target.",
            "kind": "business",
            "transposition": "partially-transposed",
        }),
    );

    let (code, stdout, stderr) = append_json(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        guided_rule_json(
            "transposition-confirmation-required",
            TRANSPOSITION_CONFIRMATION_CAUSE,
            "/items/0/body/data/transposition_confirmed_by",
            TRANSPOSITION_CONFIRMATION_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_declaring_transposition_from_not_transposed_in_agent_text() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![node_item(
            TARGET,
            "guideline",
            business_guideline("Harness target."),
        )],
    );
    let node =
        support::inproc::run_inproc(&project, &["--format", "json", "get", TARGET], "").stdout;
    let record_id = json_line(&node)["node"]["record_id"]
        .as_str()
        .expect("record id")
        .to_owned();
    let body = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": TARGET,
                "type": "guideline",
                "base": record_id,
                "data": {
                    "text": "Harness target.",
                    "kind": "business",
                    "transposition": "transposed",
                    "transposition_confirmed_by": transposition_confirmation(),
                },
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_agent(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        guided_agent_stderr(
            "transposition-transition-invalid",
            TRANSPOSITION_TRANSITION_CAUSE,
            TRANSPOSITION_DATA_POINTER,
            TRANSPOSITION_TRANSITION_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_declaring_transposition_from_not_transposed_in_json() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![node_item(
            TARGET,
            "guideline",
            business_guideline("Harness target."),
        )],
    );
    let node =
        support::inproc::run_inproc(&project, &["--format", "json", "get", TARGET], "").stdout;
    let record_id = json_line(&node)["node"]["record_id"]
        .as_str()
        .expect("record id")
        .to_owned();
    let body = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": TARGET,
                "type": "guideline",
                "base": record_id,
                "data": {
                    "text": "Harness target.",
                    "kind": "business",
                    "transposition": "transposed",
                    "transposition_confirmed_by": transposition_confirmation(),
                },
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_json(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        guided_rule_json(
            "transposition-transition-invalid",
            TRANSPOSITION_TRANSITION_CAUSE,
            TRANSPOSITION_DATA_POINTER,
            TRANSPOSITION_TRANSITION_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_partial_transposition_from_not_transposed_through_append_in_agent_text() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![node_item(
            TARGET,
            "guideline",
            business_guideline("Harness target."),
        )],
    );
    let node =
        support::inproc::run_inproc(&project, &["--format", "json", "get", TARGET], "").stdout;
    let record_id = json_line(&node)["node"]["record_id"]
        .as_str()
        .expect("record id")
        .to_owned();
    let body = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": TARGET,
                "type": "guideline",
                "base": record_id,
                "data": {
                    "text": "Harness target.",
                    "kind": "business",
                    "transposition": "partially-transposed",
                },
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_agent(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        guided_agent_stderr(
            "transposition-transition-invalid",
            TRANSPOSITION_TRANSITION_CAUSE,
            TRANSPOSITION_DATA_POINTER,
            TRANSPOSITION_TRANSITION_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_partial_transposition_from_not_transposed_through_append_in_json() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![node_item(
            TARGET,
            "guideline",
            business_guideline("Harness target."),
        )],
    );
    let node =
        support::inproc::run_inproc(&project, &["--format", "json", "get", TARGET], "").stdout;
    let record_id = json_line(&node)["node"]["record_id"]
        .as_str()
        .expect("record id")
        .to_owned();
    let body = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": TARGET,
                "type": "guideline",
                "base": record_id,
                "data": {
                    "text": "Harness target.",
                    "kind": "business",
                    "transposition": "partially-transposed",
                },
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_json(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        guided_rule_json(
            "transposition-transition-invalid",
            TRANSPOSITION_TRANSITION_CAUSE,
            TRANSPOSITION_DATA_POINTER,
            TRANSPOSITION_TRANSITION_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_revoking_a_partially_transposed_guideline_in_agent_text() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![node_item(
            TARGET,
            "guideline",
            json!({
                "text": "Harness target.",
                "kind": "business",
                "transposition": "partially-transposed",
            }),
        )],
    );
    let node =
        support::inproc::run_inproc(&project, &["--format", "json", "get", TARGET], "").stdout;
    let record_id = json_line(&node)["node"]["record_id"]
        .as_str()
        .expect("record id")
        .to_owned();
    let body = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": TARGET,
                "type": "guideline",
                "base": record_id,
                "data": {
                    "text": "Harness target.",
                    "kind": "business",
                    "transposition": "partially-transposed",
                    "transposition_confirmed_by": transposition_confirmation(),
                },
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_agent(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        guided_agent_stderr(
            "transposition-transition-invalid",
            TRANSPOSITION_TRANSITION_CAUSE,
            TRANSPOSITION_DATA_POINTER,
            TRANSPOSITION_TRANSITION_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_revoking_a_partially_transposed_guideline_in_json() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![node_item(
            TARGET,
            "guideline",
            json!({
                "text": "Harness target.",
                "kind": "business",
                "transposition": "partially-transposed",
            }),
        )],
    );
    let node =
        support::inproc::run_inproc(&project, &["--format", "json", "get", TARGET], "").stdout;
    let record_id = json_line(&node)["node"]["record_id"]
        .as_str()
        .expect("record id")
        .to_owned();
    let body = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": TARGET,
                "type": "guideline",
                "base": record_id,
                "data": {
                    "text": "Harness target.",
                    "kind": "business",
                    "transposition": "partially-transposed",
                    "transposition_confirmed_by": transposition_confirmation(),
                },
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_json(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        guided_rule_json(
            "transposition-transition-invalid",
            TRANSPOSITION_TRANSITION_CAUSE,
            TRANSPOSITION_DATA_POINTER,
            TRANSPOSITION_TRANSITION_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_any_transposition_change_on_a_retired_guideline_in_agent_text() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![node_item(
            TARGET,
            "guideline",
            json!({
                "text": "Harness target.",
                "kind": "business",
                "force": "retired",
            }),
        )],
    );
    let node =
        support::inproc::run_inproc(&project, &["--format", "json", "get", TARGET], "").stdout;
    let record_id = json_line(&node)["node"]["record_id"]
        .as_str()
        .expect("record id")
        .to_owned();
    let body = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": TARGET,
                "type": "guideline",
                "base": record_id,
                "data": {
                    "text": "Harness target.",
                    "kind": "business",
                    "force": "retired",
                    "transposition": "transposed",
                    "transposition_confirmed_by": transposition_confirmation(),
                },
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_agent(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        guided_agent_stderr(
            "guideline-retired",
            GUIDELINE_RETIRED_GUARD_CAUSE,
            TRANSPOSITION_DATA_POINTER,
            GUIDELINE_RETIRED_GUARD_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_any_transposition_change_on_a_retired_guideline_in_json() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![node_item(
            TARGET,
            "guideline",
            json!({
                "text": "Harness target.",
                "kind": "business",
                "force": "retired",
            }),
        )],
    );
    let node =
        support::inproc::run_inproc(&project, &["--format", "json", "get", TARGET], "").stdout;
    let record_id = json_line(&node)["node"]["record_id"]
        .as_str()
        .expect("record id")
        .to_owned();
    let body = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": TARGET,
                "type": "guideline",
                "base": record_id,
                "data": {
                    "text": "Harness target.",
                    "kind": "business",
                    "force": "retired",
                    "transposition": "transposed",
                    "transposition_confirmed_by": transposition_confirmation(),
                },
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_json(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        guided_rule_json(
            "guideline-retired",
            GUIDELINE_RETIRED_GUARD_CAUSE,
            TRANSPOSITION_DATA_POINTER,
            GUIDELINE_RETIRED_GUARD_NEXT,
        )
    );
}

// CMP-008 / A7

#[test]
fn it_should_refuse_rests_on_to_a_retired_guideline() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![
            node_item(TARGET, "guideline", business_guideline("Source guideline.")),
            node_item(
                RETIRED_TARGET,
                "guideline",
                json!({
                    "text": "Retired anchor.",
                    "kind": "business",
                    "force": "retired",
                }),
            ),
        ],
    );
    let body = json!({
        "items": [{
            "body": {
                "kind": "relation",
                "relation_type": "rests-on",
                "from": TARGET,
                "to": RETIRED_TARGET,
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_json(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr)["error"]["code"],
        json!("guideline-retired")
    );
}

#[test]
fn it_should_accept_rests_on_to_an_in_force_transposed_guideline() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_in_force_guideline(&mut omhl);
    forge_loader_guideline(
        &harness,
        LOADER_TARGET,
        json!({
            "text": "Transposed anchor.",
            "kind": "business",
            "transposition": "transposed",
        }),
    );

    let result = appended(
        &mut omhl,
        vec![relation_item("rests-on", TARGET, LOADER_TARGET)],
    );

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_fail_anchors_confirmed_when_the_only_anchor_is_retired() {
    let harness = OmhlHarness::new(head_probe());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let anchor = append_ok_as(
        &mut omhl,
        loader_author(),
        vec![node_item(
            RETIRED_TARGET,
            "guideline",
            business_guideline("Anchor before retire."),
        )],
    );
    append_ok_as(
        &mut omhl,
        loader_author(),
        vec![
            node_item(
                DECISION,
                "decision",
                json!({
                    "text": "Use SQLite",
                    "evidence": [{ "source": "docs", "summary": "the docs say so" }],
                    "discarded": crate::support::omhl::discarded_option(),
                    "work_item": PR_7,
                }),
            ),
            relation_item("rests-on", DECISION, RETIRED_TARGET),
        ],
    );
    let _ = append_ok_as(
        &mut omhl,
        guideline_retire_author(),
        vec![revision_item(
            RETIRED_TARGET,
            "guideline",
            json!({
                "text": "Anchor before retire.",
                "kind": "business",
                "force": "retired",
            }),
            &anchor.records[0].id,
        )],
    );
    attest_required(&mut omhl, &snap('a'));

    let report = gate_of(&mut omhl, &snapshots(&snap('a'), &tree('c')));

    assert!(question(&report, DECISIONS_ANCHORED).passed);
    assert!(!question(&report, ANCHORS_CONFIRMED).passed);
}

#[test]
fn it_should_refuse_a_harness_adjustment_whose_work_item_does_not_exist_in_agent_text() {
    let project = Project::new("acme");
    seed_open_work_item(&project);
    let body = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": ADJ1,
                "type": "harness-adjustment",
                "data": adjustment_data(MISSING_WORK_ITEM, None),
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_agent(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        unguided_agent_stderr("work-item-not-found", WORK_ITEM_POINTER)
    );
}

#[test]
fn it_should_refuse_a_harness_adjustment_whose_work_item_does_not_exist_in_json() {
    let project = Project::new("acme");
    seed_open_work_item(&project);
    let body = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": ADJ1,
                "type": "harness-adjustment",
                "data": adjustment_data(MISSING_WORK_ITEM, None),
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_json(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        unguided_rule_json("work-item-not-found", WORK_ITEM_POINTER)
    );
}

#[test]
fn it_should_refuse_declaring_transposition_with_an_empty_answer_in_agent_text() {
    let project = Project::new("acme");
    let mut confirmed = transposition_confirmation();
    confirmed["answer"] = json!("");
    let body = partial_guideline_revision_body(
        &project,
        &json!({
            "text": "Harness target.",
            "kind": "business",
            "transposition": "transposed",
            "transposition_confirmed_by": confirmed,
        }),
    );

    let (code, stdout, stderr) = append_agent(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        guided_agent_stderr(
            "transposition-confirmation-required",
            TRANSPOSITION_CONFIRMATION_CAUSE,
            "/items/0/body/data/transposition_confirmed_by/answer",
            TRANSPOSITION_CONFIRMATION_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_a_non_hex_harness_adjustment_commit_in_agent_text() {
    let project = Project::new("acme");
    seed_open_work_item(&project);
    let body = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": ADJ1,
                "type": "harness-adjustment",
                "data": adjustment_data(W1, Some("g".repeat(40).as_str())),
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_agent(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        guided_agent_stderr(
            "adjustment-commit-invalid",
            ADJUSTMENT_COMMIT_INVALID_CAUSE,
            COMMIT_POINTER,
            ADJUSTMENT_COMMIT_INVALID_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_reusing_the_stored_transposition_confirmation_answer_in_agent_text() {
    let project = Project::new("acme");
    let mut fresh = transposition_confirmation();
    fresh["question"] = json!("A different question?");
    let body = transposed_guideline_revision_body(
        &project,
        &json!({
            "text": "Harness target.",
            "kind": "business",
            "transposition": "partially-transposed",
            "transposition_confirmed_by": fresh,
        }),
    );

    let (code, stdout, stderr) = append_agent(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        guided_agent_stderr(
            "transposition-confirmation-reused",
            TRANSPOSITION_CONFIRMATION_REUSED_CAUSE,
            "/items/0/body/data/transposition_confirmed_by",
            TRANSPOSITION_CONFIRMATION_REUSED_NEXT,
        )
    );
}

const FORCE_POINTER: &str = "/items/0/body/data/force";
const GUIDELINE_RETIRE_BY_COMMAND_CAUSE: &str =
    "a guideline can only be retired by the retire command";
const GUIDELINE_RETIRE_BY_COMMAND_NEXT: &str = "retire a guideline with omhl guideline retire";

#[test]
fn it_should_refuse_a_harness_adjustment_commit_longer_than_sixty_four_hex_characters() {
    let project = Project::new("acme");
    seed_open_work_item(&project);
    let body = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": ADJ1,
                "type": "harness-adjustment",
                "data": {
                    "text": "Record the harness change.",
                    "work_item": W1,
                    "commit": "a".repeat(65),
                },
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_json(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "INVALID_RECORD",
                "message": "record content is invalid",
                "details": [{
                    "path": COMMIT_POINTER,
                    "code": "max-length",
                    "message": "max length",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_declaring_transposition_with_an_empty_answer_in_json() {
    let project = Project::new("acme");
    let mut confirmed = transposition_confirmation();
    confirmed["answer"] = json!("");
    let body = partial_guideline_revision_body(
        &project,
        &json!({
            "text": "Harness target.",
            "kind": "business",
            "transposition": "transposed",
            "transposition_confirmed_by": confirmed,
        }),
    );

    let (code, stdout, stderr) = append_json(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        guided_rule_json(
            "transposition-confirmation-required",
            TRANSPOSITION_CONFIRMATION_CAUSE,
            "/items/0/body/data/transposition_confirmed_by/answer",
            TRANSPOSITION_CONFIRMATION_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_a_non_hex_harness_adjustment_commit_in_json() {
    let project = Project::new("acme");
    seed_open_work_item(&project);
    let body = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": ADJ1,
                "type": "harness-adjustment",
                "data": adjustment_data(W1, Some("g".repeat(40).as_str())),
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_json(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        guided_rule_json(
            "adjustment-commit-invalid",
            ADJUSTMENT_COMMIT_INVALID_CAUSE,
            COMMIT_POINTER,
            ADJUSTMENT_COMMIT_INVALID_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_reusing_the_stored_transposition_confirmation_answer_in_json() {
    let project = Project::new("acme");
    let mut fresh = transposition_confirmation();
    fresh["question"] = json!("A different question?");
    let body = transposed_guideline_revision_body(
        &project,
        &json!({
            "text": "Harness target.",
            "kind": "business",
            "transposition": "partially-transposed",
            "transposition_confirmed_by": fresh,
        }),
    );

    let (code, stdout, stderr) = append_json(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        guided_rule_json(
            "transposition-confirmation-reused",
            TRANSPOSITION_CONFIRMATION_REUSED_CAUSE,
            "/items/0/body/data/transposition_confirmed_by",
            TRANSPOSITION_CONFIRMATION_REUSED_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_creating_a_guideline_with_force_retired_in_agent_text() {
    let project = Project::new("acme");
    let body = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": "guidelines.created-retired",
                "type": "guideline",
                "data": {
                    "text": "New retired.",
                    "kind": "business",
                    "force": "retired",
                },
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_agent(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        guided_agent_stderr(
            "guideline-retire-by-command",
            GUIDELINE_RETIRE_BY_COMMAND_CAUSE,
            FORCE_POINTER,
            GUIDELINE_RETIRE_BY_COMMAND_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_creating_a_guideline_with_force_retired_in_json() {
    let project = Project::new("acme");
    let body = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": "guidelines.created-retired",
                "type": "guideline",
                "data": {
                    "text": "New retired.",
                    "kind": "business",
                    "force": "retired",
                },
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_json(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        guided_rule_json(
            "guideline-retire-by-command",
            GUIDELINE_RETIRE_BY_COMMAND_CAUSE,
            FORCE_POINTER,
            GUIDELINE_RETIRE_BY_COMMAND_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_creating_a_guideline_with_non_default_transposition_in_agent_text() {
    let project = Project::new("acme");
    let body = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": "guidelines.created-partial",
                "type": "guideline",
                "data": {
                    "text": "New partial.",
                    "kind": "business",
                    "transposition": "partially-transposed",
                },
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_agent(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        guided_agent_stderr(
            "transposition-transition-invalid",
            TRANSPOSITION_TRANSITION_CAUSE,
            TRANSPOSITION_DATA_POINTER,
            TRANSPOSITION_TRANSITION_NEXT,
        )
    );
}

#[test]
fn it_should_refuse_creating_a_guideline_with_non_default_transposition_in_json() {
    let project = Project::new("acme");
    let body = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": "guidelines.created-partial",
                "type": "guideline",
                "data": {
                    "text": "New partial.",
                    "kind": "business",
                    "transposition": "partially-transposed",
                },
            }
        }]
    })
    .to_string();

    let (code, stdout, stderr) = append_json(&project, &body);

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        guided_rule_json(
            "transposition-transition-invalid",
            TRANSPOSITION_TRANSITION_CAUSE,
            TRANSPOSITION_DATA_POINTER,
            TRANSPOSITION_TRANSITION_NEXT,
        )
    );
}
