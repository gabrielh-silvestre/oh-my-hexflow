use omhl::git_snapshot::SnapshotKind;
use std::process::ExitCode;

use crate::support;

use hexcore::{AppendItem, Author, FieldName, ListFilter, PageRequest, RecordId, Scalar, Snapshot};
use omhl::app::App;
use omhl::app::action::{Action, Caller};
use omhl::app::retry::RetryPolicy;
use omhl::error::{OmhlError, RuleCode};
use omhl::facade::{Omhl, OmhlDeps};

use omhl::ports::git::GitProbe;
use omhl::probe::{ProbeOutcome, TreeSource};
use serde_json::{Value, json};
use support::delivery_gate::{attest_required, close, snapshots};
use support::forge::forge;
use support::git::GitRepo;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::omhl::{
    LINT_DOCS, OmhlHarness, PR_7, RUN_TESTS, acme, append_as, append_ok, attestation_data,
    attestation_id_for, attestation_item, check_data, closed_with_gate, decision_data,
    evaluated_attestation_id_for, node_item, premise_data, pull_request_data, refusal, request,
    retirement_item, revision_item, seed_pull_request, with_snapshot, work_item_data,
};
use support::project::Project;
use support::raw::RawHarness;
use support::{
    FakeProbe, agent_author, cli_author, executor_attestation_data, executor_author, loader_author,
    role_author, sid, snap, snap64, tname,
};

const ITEM_ID_POINTER: &str = "/items/0/body/id";
const SNAPSHOT_POINTER: &str = "/items/0/snapshot";
const WORK_ITEM_POINTER: &str = "/items/0/body/data/work_item";
const FMT: &str = "checks.fmt";
const LINT: &str = "checks.lint";
const EMPTY_SHA: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const HEAD_TREE: &str = "08585692ce06452da6f82ae66b90d98b55536fca";
const STATUS_POINTER: &str = "/items/0/body/data/status";
const SUITE: &str = "checks.test-suite";
const READ_DIFF: &str = "checks.read-diff";
const W1: &str = "work-items.w1";
const CI_GREEN: &str = "checks.ci-green-before-merge";
const RUN_POINTER: &str = "/items/0/body/data/run";
const BASE_POINTER: &str = "/items/0/base";
const CHECK_POINTER: &str = "/items/0/body/data/check";
// SHA-256 de "abc"
const BYPRODUCT: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

fn rule(code: RuleCode, pointer: &str) -> OmhlError {
    OmhlError::rule(code, pointer)
}

fn page() -> PageRequest {
    PageRequest {
        limit: 10,
        after_seq: None,
    }
}

fn filter_with(where_eq: Vec<(FieldName, Scalar)>) -> ListFilter {
    ListFilter {
        type_name: None,
        id_prefix: None,
        snapshot: None,
        where_eq,
    }
}

fn tree(fill: char) -> Snapshot {
    SnapshotKind::GitTree
        .snapshot(&fill.to_string().repeat(40))
        .expect("valid snapshot")
}

/// Sonda de `pre-commit`: o índice reproduz `tree('c')` e a working tree está suja para o `probe()`.
fn staged_tree_probe() -> FakeProbe {
    FakeProbe::dirty().with_tree(TreeSource::Index, Ok(ProbeOutcome::Reproducible(tree('c'))))
}

/// Check com `run`, como o `load` o grava.
fn mechanical_check(event: &str, run: &[&str], blocking: bool) -> Value {
    let mut data = check_data(event, "run it", blocking);
    data["run"] = json!(run);
    data["timeout_secs"] = json!(60);
    data["expect"] = json!([{ "exit": 0, "outcome": "passed" }]);

    data
}

fn refusal_as_executor(omhl: &mut Omhl<'_>, items: Vec<AppendItem>) -> OmhlError {
    append_as(omhl, executor_author(), items).expect_err("the append is refused")
}

/// Pull request `PR_7` aberto e o check `check` gravado pelo loader.
fn seed_pull_request_and_check(omhl: &mut Omhl<'_>, check: &str, event: &str) {
    seed_pull_request(omhl);
    let node = node_item(check, "check", mechanical_check(event, &["true"], true));
    append_as(omhl, loader_author(), vec![node]).expect("the check is accepted");
}

fn hook_author() -> Author {
    Author {
        agent: "hook".to_owned(),
        model: None,
        client: "hook".to_owned(),
    }
}

/// Check com `run`: é o campo que o torna mecânico.
fn mechanical_check_data() -> Value {
    let mut data = check_data("before-push", "Run the suite", true);
    data["concern"] = json!("test");
    data["variant"] = json!("suite");
    data["run"] = json!(["cargo", "test", "--workspace", "--locked"]);
    data["timeout_secs"] = json!(660);
    data["expect"] = json!([{ "exit": 0, "outcome": "passed" }]);

    data
}

fn without(mut data: Value, key: &str) -> Value {
    data.as_object_mut()
        .expect("the data is an object")
        .remove(key);

    data
}

/// Attestation de `SUITE` em `PR_7` no commit `a`, com os dados dados.
fn mechanical_attestation(data: Value) -> AppendItem {
    let id = attestation_id_for(&snap('a'), SUITE, PR_7);

    with_snapshot(node_item(&id, "attestation", data), &snap('a'))
}

fn appended(
    omhl: &mut Omhl<'_>,
    author: Author,
    items: Vec<AppendItem>,
) -> Result<usize, OmhlError> {
    append_as(omhl, author, items).map(|outcome| outcome.records.len())
}

/// Grava `SUITE` pelo loader e devolve o record, a `base` das revisões.
fn seed_suite(omhl: &mut Omhl<'_>) -> RecordId {
    let node = node_item(SUITE, "check", mechanical_check_data());
    let outcome = append_as(omhl, loader_author(), vec![node]).expect("the check is accepted");

    outcome.records[0].id.clone()
}

fn open_app<'a>(raw: &'a RawHarness, probe: &'a FakeProbe) -> App<'a> {
    let deps = OmhlDeps {
        clock: &raw.clock,
        ids: &raw.ids,
        probe,
        session: &crate::support::NO_SESSION,
    };

    App::open(&raw.db_path(), &acme(), deps, &RetryPolicy::default())
        .unwrap_or_else(|error| panic!("the app opens: {error}"))
}

fn append_wire(id: &str, type_name: &str, data: &Value) -> Action {
    Action::Append {
        request: json!({
            "items": [{ "body": { "kind": "node", "id": id, "type": type_name, "data": data } }]
        }),
    }
}

/// `W1` aberto pela CLI e o check gravado por `writer`.
fn seed_app(app: &mut App<'_>, check: &str, data: &Value, writer: &Caller) {
    let work_item = append_wire(W1, "work-item", &work_item_data("t"));
    app.dispatch(&Caller::cli(), &work_item)
        .unwrap_or_else(|error| panic!("the work item is accepted: {error}"));
    app.dispatch(writer, &append_wire(check, "check", data))
        .unwrap_or_else(|error| panic!("the check is accepted: {error}"));
}

fn attest_action(check: &str) -> Action {
    Action::Attest {
        check: check.to_owned(),
        work_item: W1.to_owned(),
        outcome: "passed".to_owned(),
        note: None,
    }
}

fn check_run_author_line() -> Value {
    json!({"error": {
        "code": "check-run-author",
        "message": "check-run-author at /check",
        "details": [{
            "path": "/check",
            "code": "check-run-author",
            "message": "check-run-author",
        }],
    }})
}

/// Attestation `passed` de um check com `run`, no id derivado do snapshot.
fn executor_attestation(snapshot: &Snapshot, check: &str) -> AppendItem {
    let id = attestation_id_for(snapshot, check, PR_7);
    let data = executor_attestation_data(check, PR_7, "passed", EMPTY_SHA);

    with_snapshot(node_item(&id, "attestation", data), snapshot)
}

fn attestation_count(omhl: &mut Omhl<'_>) -> usize {
    let filter = ListFilter {
        type_name: Some(tname("attestation")),
        ..filter_with(Vec::new())
    };

    omhl.list(&acme(), &filter, &page())
        .expect("the list is read")
        .items
        .len()
}

/// `count` pares `f0 = 0`, `f1 = 1`, ... em campos que nenhum node tem.
fn int_pairs(count: i64) -> Vec<(FieldName, Scalar)> {
    (0..count)
        .map(|i| {
            let name = FieldName::parse(&format!("f{i}")).expect("valid field name");

            (name, Scalar::Int(i))
        })
        .collect()
}

/// Dois pares: `f0 = 1` e `f1 = text`.
fn pairs_with_text(text: &str) -> Vec<(FieldName, Scalar)> {
    vec![
        (
            FieldName::parse("f0").expect("valid field name"),
            Scalar::Int(1),
        ),
        (
            FieldName::parse("f1").expect("valid field name"),
            Scalar::Str(text.to_owned()),
        ),
    ]
}

#[test]
fn it_should_accept_a_work_item_and_a_pull_request_created_open() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let work_item = node_item("work-items.wi-1", "work-item", work_item_data("Ship it"));
    let pull_request = node_item(PR_7, "pull-request", pull_request_data("Add gate"));

    let result = omhl.append(&request(vec![work_item, pull_request]));

    assert_eq!(result.map(|outcome| outcome.records.len()), Ok(2));
}

#[test]
fn it_should_refuse_a_work_item_created_closed() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let closed = closed_with_gate(work_item_data("Ship it"));

    let error = refusal(
        &mut omhl,
        vec![node_item("work-items.wi-1", "work-item", closed)],
    );

    assert_eq!(error, rule(RuleCode::UseCloseWorkItem, STATUS_POINTER));
}

#[test]
fn it_should_refuse_closing_a_work_item_through_append() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let base = seed_pull_request(&mut omhl);
    let closed = closed_with_gate(pull_request_data("Add gate"));

    let error = refusal(
        &mut omhl,
        vec![revision_item(PR_7, "pull-request", closed, &base)],
    );

    assert_eq!(error, rule(RuleCode::UseCloseWorkItem, STATUS_POINTER));
}

#[test]
fn it_should_refuse_a_work_item_carrying_abandonment() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let mut with_abandonment = work_item_data("Ship it");
    with_abandonment["abandonment"] = json!({ "reason": "obsolete", "note": "replaced" });

    let error = refusal(
        &mut omhl,
        vec![node_item("work-items.wi-1", "work-item", with_abandonment)],
    );

    assert_eq!(
        error,
        rule(RuleCode::UseCloseWorkItem, "/items/0/body/data/abandonment")
    );
}

#[test]
fn it_should_refuse_a_pull_request_carrying_delivery_failure() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let base = seed_pull_request(&mut omhl);
    let mut with_failure = pull_request_data("Add gate");
    with_failure["delivery_failure"] = json!({ "note": "reverted" });

    let error = refusal(
        &mut omhl,
        vec![revision_item(PR_7, "pull-request", with_failure, &base)],
    );

    assert_eq!(
        error,
        rule(
            RuleCode::UseCloseWorkItem,
            "/items/0/body/data/delivery_failure"
        )
    );
}

#[test]
fn it_should_accept_a_revision_that_keeps_the_work_item_open() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let base = seed_pull_request(&mut omhl);
    let retitled = pull_request_data("Add the gate");

    let result = omhl.append(&request(vec![revision_item(
        PR_7,
        "pull-request",
        retitled,
        &base,
    )]));

    assert_eq!(result.map(|outcome| outcome.records.len()), Ok(1));
}

#[test]
fn it_should_accept_an_attestation_at_the_clean_head_for_a_native_check() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let attestation = attestation_item(&snap('a'), RUN_TESTS, PR_7);

    let result = omhl.append(&request(vec![attestation]));

    assert_eq!(result.map(|outcome| outcome.records.len()), Ok(1));
}

#[test]
fn it_should_accept_an_attestation_for_a_project_check() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let project_check = node_item(
        LINT_DOCS,
        "check",
        check_data("before-commit", "run the linter", true),
    );
    append_ok(&mut omhl, vec![project_check]);
    let attestation = attestation_item(&snap('a'), LINT_DOCS, PR_7);

    let result = omhl.append(&request(vec![attestation]));

    assert_eq!(result.map(|outcome| outcome.records.len()), Ok(1));
}

#[test]
fn it_should_refuse_an_attestation_whose_id_does_not_match_its_data() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let id = attestation_id_for(&snap('a'), RUN_TESTS, "work-items.pr-8");
    let attestation = with_snapshot(
        node_item(
            &id,
            "attestation",
            attestation_data(RUN_TESTS, PR_7, "passed", true),
        ),
        &snap('a'),
    );

    let error = refusal(&mut omhl, vec![attestation]);

    assert_eq!(
        error,
        rule(RuleCode::AttestationIdMismatch, ITEM_ID_POINTER)
    );
}

#[test]
fn it_should_refuse_an_attestation_when_the_snapshot_differs_from_the_probe_head() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let attestation = attestation_item(&snap('b'), RUN_TESTS, PR_7);

    let error = refusal(&mut omhl, vec![attestation]);

    assert_eq!(error, rule(RuleCode::SnapshotNotHead, SNAPSHOT_POINTER));
}

#[test]
fn it_should_refuse_an_attestation_when_the_tree_is_dirty() {
    let harness = OmhlHarness::new(FakeProbe::dirty());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let attestation = attestation_item(&snap('a'), RUN_TESTS, PR_7);

    let error = refusal(&mut omhl, vec![attestation]);

    assert_eq!(error, rule(RuleCode::SnapshotDirty, SNAPSHOT_POINTER));
}

#[test]
fn it_should_refuse_an_attestation_when_the_probe_fails() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let attestation = attestation_item(&snap('a'), RUN_TESTS, PR_7);

    let error = refusal(&mut omhl, vec![attestation]);

    assert_eq!(error, rule(RuleCode::ProbeFailed, SNAPSHOT_POINTER));
}

#[test]
fn it_should_refuse_an_attestation_for_a_missing_work_item() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    let attestation = attestation_item(&snap('a'), RUN_TESTS, "work-items.pr-9");

    let error = refusal(&mut omhl, vec![attestation]);

    assert_eq!(error, rule(RuleCode::WorkItemNotFound, WORK_ITEM_POINTER));
}

#[test]
fn it_should_refuse_an_attestation_for_an_unknown_check() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let attestation = attestation_item(&snap('a'), "checks.unknown", PR_7);

    let error = refusal(&mut omhl, vec![attestation]);

    assert_eq!(
        error,
        rule(RuleCode::CheckNotFound, "/items/0/body/data/check")
    );
}

#[test]
fn it_should_refuse_changing_the_outcome_of_an_attestation() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let attestation = attestation_item(&snap('a'), RUN_TESTS, PR_7);
    let id = attestation_id_for(&snap('a'), RUN_TESTS, PR_7);
    let base = append_ok(&mut omhl, vec![attestation]).records[0]
        .id
        .clone();
    let failed = revision_item(
        &id,
        "attestation",
        attestation_data(RUN_TESTS, PR_7, "failed", false),
        &base,
    );

    let error = refusal(&mut omhl, vec![with_snapshot(failed, &snap('a'))]);

    assert_eq!(
        error,
        rule(RuleCode::OutcomeImmutable, "/items/0/body/data/outcome")
    );
}

#[test]
fn it_should_accept_the_merge_write_changing_the_outcome_of_the_ci_green_attestation() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let attestation = attestation_item(&snap('a'), CI_GREEN, PR_7);
    let id = attestation_id_for(&snap('a'), CI_GREEN, PR_7);
    let base = append_ok(&mut omhl, vec![attestation]).records[0]
        .id
        .clone();
    let failed = revision_item(
        &id,
        "attestation",
        attestation_data(CI_GREEN, PR_7, "failed", false),
        &base,
    );

    let result = omhl.append_merge_ci(&request(vec![with_snapshot(failed, &snap('a'))]));

    assert_eq!(result.map(|outcome| outcome.records.len()), Ok(1));
}

#[test]
fn it_should_refuse_the_merge_write_changing_the_outcome_of_another_check() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let attestation = attestation_item(&snap('a'), RUN_TESTS, PR_7);
    let id = attestation_id_for(&snap('a'), RUN_TESTS, PR_7);
    let base = append_ok(&mut omhl, vec![attestation]).records[0]
        .id
        .clone();
    let failed = revision_item(
        &id,
        "attestation",
        attestation_data(RUN_TESTS, PR_7, "failed", false),
        &base,
    );

    let error = omhl
        .append_merge_ci(&request(vec![with_snapshot(failed, &snap('a'))]))
        .expect_err("the merge write may only change the CI attestation");

    assert_eq!(
        error,
        rule(RuleCode::OutcomeImmutable, "/items/0/body/data/outcome")
    );
}

#[test]
fn it_should_accept_an_attestation_revision_that_only_changes_the_note() {
    let mut harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let id = attestation_id_for(&snap('a'), RUN_TESTS, PR_7);
    let base = {
        let mut omhl = harness.open();
        seed_pull_request(&mut omhl);
        let attestation = attestation_item(&snap('a'), RUN_TESTS, PR_7);

        append_ok(&mut omhl, vec![attestation]).records[0]
            .id
            .clone()
    };
    harness.set_probe(FakeProbe::failing());
    let mut omhl = harness.open();
    let mut data = attestation_data(RUN_TESTS, PR_7, "passed", true);
    data["note"] = "rechecked on CI".into();
    let revision = with_snapshot(revision_item(&id, "attestation", data, &base), &snap('a'));

    let result = omhl.append(&request(vec![revision]));

    assert_eq!(result.map(|outcome| outcome.records.len()), Ok(1));
}

#[test]
fn it_should_refuse_reactivating_a_retired_attestation() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let id = attestation_id_for(&snap('a'), RUN_TESTS, PR_7);
    let created = append_ok(
        &mut omhl,
        vec![attestation_item(&snap('a'), RUN_TESTS, PR_7)],
    );
    let retired = append_ok(
        &mut omhl,
        vec![retirement_item(&id, &created.records[0].id)],
    );
    let reactivation = with_snapshot(
        revision_item(
            &id,
            "attestation",
            attestation_data(RUN_TESTS, PR_7, "passed", true),
            &retired.records[0].id,
        ),
        &snap('a'),
    );

    let error = refusal(&mut omhl, vec![reactivation]);

    assert_eq!(
        error,
        rule(RuleCode::ReactivationUnsupported, "/items/0/base")
    );
}

#[test]
fn it_should_refuse_reactivating_a_retired_decision() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let created = append_ok(
        &mut omhl,
        vec![node_item(
            "decisions.d-1",
            "decision",
            decision_data("use sqlite", None),
        )],
    );
    let retired = append_ok(
        &mut omhl,
        vec![retirement_item("decisions.d-1", &created.records[0].id)],
    );
    let reactivation = revision_item(
        "decisions.d-1",
        "decision",
        decision_data("use sqlite", None),
        &retired.records[0].id,
    );

    let error = refusal(&mut omhl, vec![reactivation]);

    assert_eq!(
        error,
        rule(RuleCode::ReactivationUnsupported, "/items/0/base")
    );
}

#[test]
fn it_should_refuse_reactivating_a_retired_premise() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let created = append_ok(
        &mut omhl,
        vec![node_item(
            "premises.p-1",
            "premise",
            premise_data("tests are fast", None),
        )],
    );
    let retired = append_ok(
        &mut omhl,
        vec![retirement_item("premises.p-1", &created.records[0].id)],
    );
    let reactivation = revision_item(
        "premises.p-1",
        "premise",
        premise_data("tests are fast", None),
        &retired.records[0].id,
    );

    let error = refusal(&mut omhl, vec![reactivation]);

    assert_eq!(
        error,
        rule(RuleCode::ReactivationUnsupported, "/items/0/base")
    );
}

#[test]
fn it_should_refuse_a_node_id_outside_the_namespace_of_its_type() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let misplaced_check = node_item(
        "lint.docs",
        "check",
        check_data("before-commit", "run the linter", true),
    );
    let misplaced_decision = node_item("checks.x", "decision", decision_data("use sqlite", None));

    let errors = [
        refusal(&mut omhl, vec![misplaced_check]),
        refusal(&mut omhl, vec![misplaced_decision]),
    ];

    assert_eq!(
        errors,
        [
            rule(RuleCode::IdNamespace, ITEM_ID_POINTER),
            rule(RuleCode::IdNamespace, ITEM_ID_POINTER)
        ]
    );
}

#[test]
fn it_should_refuse_reactivating_a_retired_check() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let data = check_data("before-commit", "run the linter", true);
    let created = append_ok(&mut omhl, vec![node_item(LINT_DOCS, "check", data.clone())]);
    let retired = append_as(
        &mut omhl,
        loader_author(),
        vec![retirement_item(LINT_DOCS, &created.records[0].id)],
    )
    .expect("the loader retires the check");
    let reactivation = revision_item(LINT_DOCS, "check", data, &retired.records[0].id);

    let error = refusal(&mut omhl, vec![reactivation]);

    assert_eq!(
        error,
        rule(RuleCode::ReactivationUnsupported, "/items/0/base")
    );
}

#[test]
fn it_should_refuse_a_premise_or_a_decision_linked_to_a_missing_work_item() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let premise = node_item(
        "premises.p-1",
        "premise",
        premise_data("tests are fast", Some("work-items.pr-9")),
    );
    let decision = node_item(
        "decisions.d-1",
        "decision",
        decision_data("use sqlite", Some("work-items.pr-9")),
    );

    let errors = [
        refusal(&mut omhl, vec![premise]),
        refusal(&mut omhl, vec![decision]),
    ];

    assert_eq!(
        errors,
        [
            rule(RuleCode::WorkItemNotFound, WORK_ITEM_POINTER),
            rule(RuleCode::WorkItemNotFound, WORK_ITEM_POINTER)
        ]
    );
}

#[test]
fn it_should_refuse_a_premise_whose_work_item_is_created_in_the_same_batch() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let work_item = node_item("work-items.wi-1", "work-item", work_item_data("Ship it"));
    let premise = node_item(
        "premises.p-1",
        "premise",
        premise_data("tests are fast", Some("work-items.wi-1")),
    );

    let error = refusal(&mut omhl, vec![work_item, premise]);

    assert_eq!(
        error,
        rule(RuleCode::WorkItemNotFound, "/items/1/body/data/work_item")
    );
}

fn gap_data(work_item: Option<&str>) -> Value {
    let mut data = json!({ "question": "Who deploys?", "context": "the spec does not say" });
    if let Some(id) = work_item {
        data["work_item"] = json!(id);
    }

    data
}

fn divergence_data(work_item: &str) -> Value {
    json!({
        "source_ref": "spec#ac-3",
        "kind": "missing",
        "text": "the spec asks for a report the code does not have",
        "evidence": [{ "source": "docs", "summary": "the docs say so" }],
        "resolution": "open",
        "work_item": work_item,
    })
}

#[test]
fn it_should_refuse_a_gap_or_a_divergence_linked_to_a_missing_work_item() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let gap = node_item("gaps.g-1", "gap", gap_data(Some("work-items.pr-9")));
    let divergence = node_item(
        "divergences.v-1",
        "divergence",
        divergence_data("work-items.pr-9"),
    );

    let errors = [
        refusal(&mut omhl, vec![gap]),
        refusal(&mut omhl, vec![divergence]),
    ];

    assert_eq!(
        errors,
        [
            rule(RuleCode::WorkItemNotFound, WORK_ITEM_POINTER),
            rule(RuleCode::WorkItemNotFound, WORK_ITEM_POINTER)
        ]
    );
}

#[test]
fn it_should_accept_a_gap_and_a_divergence_linked_to_an_open_work_item() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let gap = node_item("gaps.g-1", "gap", gap_data(Some(PR_7)));
    let divergence = node_item("divergences.v-1", "divergence", divergence_data(PR_7));

    let result = omhl.append(&request(vec![gap, divergence]));

    assert_eq!(result.map(|outcome| outcome.records.len()), Ok(2));
}

#[test]
fn it_should_accept_a_gap_without_a_work_item() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let gap = node_item("gaps.g-1", "gap", gap_data(None));

    let result = omhl.append(&request(vec![gap]));

    assert_eq!(result.map(|outcome| outcome.records.len()), Ok(1));
}

#[test]
fn it_should_refuse_a_gap_or_a_divergence_id_outside_its_namespace() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let misplaced_gap = node_item("premises.g-1", "gap", gap_data(None));
    let misplaced_divergence = node_item("gaps.v-1", "divergence", divergence_data(PR_7));

    let errors = [
        refusal(&mut omhl, vec![misplaced_gap]),
        refusal(&mut omhl, vec![misplaced_divergence]),
    ];

    assert_eq!(
        errors,
        [
            rule(RuleCode::IdNamespace, ITEM_ID_POINTER),
            rule(RuleCode::IdNamespace, ITEM_ID_POINTER)
        ]
    );
}

#[test]
fn it_should_accept_a_decision_linked_to_an_open_work_item() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let decision = node_item(
        "decisions.d-1",
        "decision",
        decision_data("use sqlite", Some(PR_7)),
    );

    let result = omhl.append(&request(vec![decision]));

    assert_eq!(result.map(|outcome| outcome.records.len()), Ok(1));
}

#[test]
fn it_should_refuse_more_than_eight_where_eq_pairs_and_accept_eight() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();

    let nine = omhl
        .list(&acme(), &filter_with(int_pairs(9)), &page())
        .map(|found| found.items.len());
    let eight = omhl
        .list(&acme(), &filter_with(int_pairs(8)), &page())
        .map(|found| found.items.len());

    assert_eq!(
        (nine, eight),
        (
            Err(rule(RuleCode::WhereEqTooMany, "/filter/where_eq")),
            Ok(0)
        )
    );
}

#[test]
fn it_should_refuse_a_where_eq_string_above_256_characters_and_accept_256() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    // "é" ocupa 2 bytes: o teto conta caracteres, não bytes.
    let at_ceiling = "é".repeat(256);
    let above_ceiling = "é".repeat(257);

    let above = omhl
        .list(
            &acme(),
            &filter_with(pairs_with_text(&above_ceiling)),
            &page(),
        )
        .map(|found| found.items.len());
    let at = omhl
        .list(&acme(), &filter_with(pairs_with_text(&at_ceiling)), &page())
        .map(|found| found.items.len());

    assert_eq!(
        (above, at),
        (
            Err(rule(RuleCode::WhereEqValueTooLong, "/filter/where_eq/1")),
            Ok(0)
        )
    );
}

#[test]
fn it_should_pass_a_premise_append_through_without_consulting_the_probe() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let data = premise_data("tests are fast", None);
    let premise = node_item("premises.p-1", "premise", data.clone());

    let outcome = append_ok(&mut omhl, vec![premise]);
    let stored = omhl
        .get(&acme(), &sid("premises.p-1"))
        .expect("the node is read")
        .map(|node| node.data);

    assert_eq!(
        (outcome.replayed, outcome.records.len(), stored),
        (false, 1, Some(data))
    );
}

#[test]
fn it_should_check_every_item_of_the_batch_before_writing_any() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let head_before = omhl.chain_head(&acme()).expect("the head is read");
    let valid = node_item(
        "premises.p-1",
        "premise",
        premise_data("tests are fast", None),
    );
    let misplaced = node_item(
        "lint.docs",
        "check",
        check_data("before-commit", "run the linter", true),
    );

    let error = refusal(&mut omhl, vec![valid, misplaced]);
    let head_after = omhl.chain_head(&acme()).expect("the head is read");

    assert_eq!(
        (error, head_after),
        (rule(RuleCode::IdNamespace, "/items/1/body/id"), head_before)
    );
}

#[test]
fn it_should_refuse_an_attestation_whose_check_is_a_native_guideline() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let attestation = attestation_item(&snap('a'), "guidelines.commit-policy", PR_7);

    let error = refusal(&mut omhl, vec![attestation]);

    assert_eq!(
        error,
        rule(RuleCode::CheckNotFound, "/items/0/body/data/check")
    );
}

#[test]
fn it_should_refuse_reopening_a_closed_work_item_through_a_retirement() {
    let harness = OmhlHarness::new(
        FakeProbe::clean(snap('a'))
            .with_tree(TreeSource::Head, Ok(ProbeOutcome::Reproducible(tree('c')))),
    );
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    attest_required(&mut omhl, &snap('a'));
    let closed = close(&mut omhl, PR_7, &snapshots(&snap('a'), &tree('c')));
    let retired = append_ok(
        &mut omhl,
        vec![retirement_item(PR_7, &closed.outcome.records[0].id)],
    );
    let reopening = revision_item(
        PR_7,
        "pull-request",
        pull_request_data("Add gate"),
        &retired.records[0].id,
    );

    let error = refusal(&mut omhl, vec![reopening]);

    assert_eq!(
        error,
        rule(RuleCode::ReactivationUnsupported, "/items/0/base")
    );
}

#[test]
fn it_should_refuse_an_attestation_whose_work_item_id_is_not_a_work_item() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    append_ok(
        &mut omhl,
        vec![node_item(
            "decisions.d1",
            "decision",
            decision_data("use sqlite", None),
        )],
    );
    let attestation = attestation_item(&snap('a'), RUN_TESTS, "decisions.d1");

    let error = refusal(&mut omhl, vec![attestation]);

    assert_eq!(error, rule(RuleCode::WorkItemNotFound, WORK_ITEM_POINTER));
}

#[test]
fn it_should_refuse_a_premise_whose_work_item_id_is_not_a_work_item() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    append_ok(
        &mut omhl,
        vec![node_item(
            "decisions.d1",
            "decision",
            decision_data("use sqlite", None),
        )],
    );
    let premise = node_item(
        "premises.p-1",
        "premise",
        premise_data("tests are fast", Some("decisions.d1")),
    );

    let error = refusal(&mut omhl, vec![premise]);

    assert_eq!(error, rule(RuleCode::WorkItemNotFound, WORK_ITEM_POINTER));
}

#[test]
fn it_should_accept_a_git_tree_attestation_for_the_staged_tree() {
    let harness = OmhlHarness::new(staged_tree_probe());
    let mut omhl = harness.open();
    seed_pull_request_and_check(&mut omhl, FMT, "before-commit");
    let attestation = executor_attestation(&tree('c'), FMT);

    let result = append_as(&mut omhl, executor_author(), vec![attestation]);

    assert_eq!(result.map(|outcome| outcome.records.len()), Ok(1));
}

#[test]
fn it_should_refuse_a_git_tree_attestation_for_another_tree() {
    let harness = OmhlHarness::new(staged_tree_probe());
    let mut omhl = harness.open();
    seed_pull_request_and_check(&mut omhl, FMT, "before-commit");
    let attestation = executor_attestation(&tree('d'), FMT);

    let error = refusal_as_executor(&mut omhl, vec![attestation]);

    assert_eq!(
        (error, attestation_count(&mut omhl)),
        (rule(RuleCode::SnapshotTreeMismatch, SNAPSHOT_POINTER), 0)
    );
}

#[test]
fn it_should_accept_a_git_tree_attestation_for_the_head_tree_when_the_index_equals_it() {
    let repo = GitRepo::init();
    repo.write("a.txt", "a\n");
    repo.commit_all("init");
    repo.git(&["switch", "-c", "feat/wi-w1__x"]);
    let git_probe = GitProbe::new(repo.path());
    let raw = RawHarness::new();
    let deps = OmhlDeps {
        clock: &raw.clock,
        ids: &raw.ids,
        probe: &git_probe,
        session: &crate::support::NO_SESSION,
    };
    let mut omhl = Omhl::open(&raw.config(), deps).expect("omhl opens");
    omhl.ensure_tenant(&acme()).expect("the tenant is created");
    seed_pull_request_and_check(&mut omhl, FMT, "before-commit");
    let head_tree = SnapshotKind::GitTree
        .snapshot(HEAD_TREE)
        .expect("valid snapshot");
    let attestation = executor_attestation(&head_tree, FMT);

    let result = append_as(&mut omhl, executor_author(), vec![attestation]);

    assert_eq!(
        (
            result.map(|outcome| outcome.records.len()),
            repo.git(&["rev-parse", "HEAD^{tree}"]).trim().to_owned()
        ),
        (Ok(1), HEAD_TREE.to_owned())
    );
}

#[test]
fn it_should_refuse_a_git_tree_attestation_when_the_working_tree_differs_from_the_index() {
    let probe = FakeProbe::clean(snap('a')).with_tree(TreeSource::Index, Ok(ProbeOutcome::Dirty));
    let harness = OmhlHarness::new(probe);
    let mut omhl = harness.open();
    seed_pull_request_and_check(&mut omhl, FMT, "before-commit");
    let attestation = executor_attestation(&tree('c'), FMT);

    let error = refusal_as_executor(&mut omhl, vec![attestation]);

    assert_eq!(error, rule(RuleCode::SnapshotDirty, SNAPSHOT_POINTER));
}

#[test]
fn it_should_keep_refusing_a_git_commit_attestation_on_a_dirty_tree() {
    let probe =
        FakeProbe::dirty().with_tree(TreeSource::Index, Ok(ProbeOutcome::Reproducible(tree('a'))));
    let harness = OmhlHarness::new(probe);
    let mut omhl = harness.open();
    seed_pull_request_and_check(&mut omhl, LINT, "before-push");
    let attestation = executor_attestation(&snap('a'), LINT);

    let error = refusal_as_executor(&mut omhl, vec![attestation]);

    assert_eq!(error, rule(RuleCode::SnapshotDirty, SNAPSHOT_POINTER));
}

#[test]
fn it_should_answer_snapshot_tree_mismatch_with_its_own_code() {
    let harness = OmhlHarness::new(staged_tree_probe());
    let mut omhl = harness.open();
    seed_pull_request_and_check(&mut omhl, FMT, "before-commit");
    let attestation = executor_attestation(&tree('d'), FMT);

    let error = refusal_as_executor(&mut omhl, vec![attestation]);

    assert_eq!(
        (
            error.to_string(),
            RuleCode::SnapshotTreeMismatch.as_str(),
            RuleCode::SnapshotTreeMismatch != RuleCode::SnapshotNotHead
        ),
        (
            "snapshot-tree-mismatch at /items/0/snapshot".to_owned(),
            "snapshot-tree-mismatch",
            true
        )
    );
}

#[test]
fn it_should_accept_a_mechanical_check_authored_by_the_loader() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    let node = node_item(SUITE, "check", mechanical_check_data());

    let result = appended(&mut omhl, loader_author(), vec![node]);

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_refuse_a_mechanical_check_appended_by_the_agent() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    let node = node_item(SUITE, "check", mechanical_check_data());

    let result = appended(&mut omhl, agent_author(), vec![node]);

    assert_eq!(result, Err(rule(RuleCode::CheckRunAuthor, RUN_POINTER)));
}

#[test]
fn it_should_refuse_a_mechanical_check_appended_through_the_cli() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    let node = node_item(SUITE, "check", mechanical_check_data());

    let result = appended(&mut omhl, cli_author(), vec![node]);

    assert_eq!(result, Err(rule(RuleCode::CheckRunAuthor, RUN_POINTER)));
}

#[test]
fn it_should_refuse_a_mechanical_check_revised_by_the_agent() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    let base = seed_suite(&mut omhl);
    let mut data = mechanical_check_data();
    data["timeout_secs"] = json!(700);

    let result = appended(
        &mut omhl,
        agent_author(),
        vec![revision_item(SUITE, "check", data, &base)],
    );

    assert_eq!(result, Err(rule(RuleCode::CheckRunAuthor, RUN_POINTER)));
}

#[test]
fn it_should_still_accept_a_text_only_check_from_any_author() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    let text_only = |id: &str| {
        node_item(
            id,
            "check",
            check_data("before-push", "Read the diff", false),
        )
    };

    let results = vec![
        appended(&mut omhl, agent_author(), vec![text_only(READ_DIFF)]),
        appended(&mut omhl, cli_author(), vec![text_only("checks.read-docs")]),
        appended(
            &mut omhl,
            support::author(),
            vec![text_only("checks.read-plan")],
        ),
    ];

    assert_eq!(results, vec![Ok(1), Ok(1), Ok(1)]);
}

#[test]
fn it_should_refuse_an_attestation_of_a_mechanical_check_without_byproduct() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request_and_check(&mut omhl, SUITE, "before-push");
    let data = without(
        executor_attestation_data(SUITE, PR_7, "passed", BYPRODUCT),
        "byproduct",
    );

    let result = appended(
        &mut omhl,
        executor_author(),
        vec![mechanical_attestation(data)],
    );

    assert_eq!(
        result,
        Err(rule(
            RuleCode::AttestationIncomplete,
            "/items/0/body/data/byproduct"
        ))
    );
}

#[test]
fn it_should_refuse_an_attestation_of_a_mechanical_check_without_command() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request_and_check(&mut omhl, SUITE, "before-push");
    let data = without(
        executor_attestation_data(SUITE, PR_7, "passed", BYPRODUCT),
        "command",
    );

    let result = appended(
        &mut omhl,
        executor_author(),
        vec![mechanical_attestation(data)],
    );

    assert_eq!(
        result,
        Err(rule(
            RuleCode::AttestationIncomplete,
            "/items/0/body/data/command"
        ))
    );
}

#[test]
fn it_should_refuse_a_passed_attestation_of_a_mechanical_check_without_exit_code() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request_and_check(&mut omhl, SUITE, "before-push");
    let mut attest_without_exit_code = |outcome: &str| {
        let data = without(
            executor_attestation_data(SUITE, PR_7, outcome, BYPRODUCT),
            "exit_code",
        );

        appended(
            &mut omhl,
            executor_author(),
            vec![mechanical_attestation(data)],
        )
    };

    let results = vec![
        attest_without_exit_code("passed"),
        attest_without_exit_code("passed_with_warning"),
    ];

    let expected: Vec<Result<usize, OmhlError>> = (0..2)
        .map(|_| {
            Err(rule(
                RuleCode::AttestationIncomplete,
                "/items/0/body/data/exit_code",
            ))
        })
        .collect();
    assert_eq!(results, expected);
}

#[test]
fn it_should_accept_a_failed_attestation_of_a_mechanical_check_without_exit_code() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request_and_check(&mut omhl, SUITE, "before-push");
    let mut data = without(
        executor_attestation_data(SUITE, PR_7, "failed", BYPRODUCT),
        "exit_code",
    );
    data["timed_out"] = json!(true);

    let result = appended(
        &mut omhl,
        executor_author(),
        vec![mechanical_attestation(data)],
    );

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_accept_an_attestation_of_a_mechanical_check_with_byproduct_command_and_exit_code() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request_and_check(&mut omhl, SUITE, "before-push");
    let data = executor_attestation_data(SUITE, PR_7, "passed", BYPRODUCT);

    let result = appended(
        &mut omhl,
        executor_author(),
        vec![mechanical_attestation(data)],
    );

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_still_accept_a_manual_attestation_of_a_text_only_check() {
    let raw = RawHarness::new();
    let probe = FakeProbe::clean(snap('a'));
    let mut app = open_app(&raw, &probe);
    let data = check_data("before-push", "Read the diff", false);
    seed_app(&mut app, READ_DIFF, &data, &Caller::cli());

    let response = app
        .dispatch(&Caller::cli(), &attest_action(READ_DIFF))
        .unwrap_or_else(|error| panic!("the attest is accepted: {error}"));

    let attestation = &response["attestation"];
    assert_eq!(attestation["check"], json!(READ_DIFF));
    assert_eq!(attestation["outcome"], json!("passed"));
    assert_eq!(attestation["ok"], json!(true));
    assert_eq!(
        attestation["snapshot"],
        json!({ "kind": "git-commit", "id": "a".repeat(40) })
    );
}

#[test]
fn it_should_refuse_the_manual_attest_command_for_a_mechanical_check() {
    let raw = RawHarness::new();
    let probe = FakeProbe::clean(snap('a'));
    let mut app = open_app(&raw, &probe);
    seed_app(&mut app, SUITE, &mechanical_check_data(), &Caller::loader());

    let result = app.dispatch(&Caller::cli(), &attest_action(SUITE));

    assert_eq!(
        result.map_err(|error| error.to_json()),
        Err(check_run_author_line())
    );
}

#[test]
fn it_should_refuse_the_attest_through_the_agent_for_a_mechanical_check() {
    let raw = RawHarness::new();
    let probe = FakeProbe::clean(snap('a'));
    let mut app = open_app(&raw, &probe);
    seed_app(&mut app, SUITE, &mechanical_check_data(), &Caller::loader());

    let result = app.dispatch(&Caller::cli_under_claude_code(), &attest_action(SUITE));

    assert_eq!(
        result.map_err(|error| error.to_json()),
        Err(check_run_author_line())
    );
}

#[test]
fn it_should_refuse_a_mechanical_attestation_authored_by_anyone_but_the_executor() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request_and_check(&mut omhl, SUITE, "before-push");
    let authors = vec![
        loader_author(),
        cli_author(),
        agent_author(),
        hook_author(),
        support::author(),
    ];

    let results: Vec<Result<usize, OmhlError>> = authors
        .into_iter()
        .map(|author| {
            let data = executor_attestation_data(SUITE, PR_7, "passed", BYPRODUCT);

            appended(&mut omhl, author, vec![mechanical_attestation(data)])
        })
        .collect();

    let expected: Vec<Result<usize, OmhlError>> = (0..5)
        .map(|_| Err(rule(RuleCode::CheckRunAuthor, CHECK_POINTER)))
        .collect();
    assert_eq!(results, expected);
}

#[test]
fn it_should_refuse_to_drop_run_from_a_mechanical_check_revised_by_the_agent() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    let base = seed_suite(&mut omhl);
    let without_run = check_data("before-push", "Run the suite", true);

    let result = appended(
        &mut omhl,
        agent_author(),
        vec![revision_item(SUITE, "check", without_run, &base)],
    );

    assert_eq!(result, Err(rule(RuleCode::CheckRunAuthor, BASE_POINTER)));
}

#[test]
fn it_should_refuse_to_retire_a_mechanical_check_by_the_agent() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    let base = seed_suite(&mut omhl);

    let result = appended(
        &mut omhl,
        agent_author(),
        vec![retirement_item(SUITE, &base)],
    );

    assert_eq!(
        result,
        Err(rule(RuleCode::CheckLooseningRefused, BASE_POINTER))
    );
}

fn is_loosening_refusal<T>(result: &Result<T, OmhlError>) -> bool {
    matches!(
        result,
        Err(OmhlError::Rule {
            code: RuleCode::CheckLooseningRefused,
            ..
        })
    )
}

fn seed_text_check(omhl: &mut Omhl<'_>, blocking: bool) -> RecordId {
    let data = check_data("before-push", "Read the diff", blocking);
    let created = append_ok(omhl, vec![node_item(READ_DIFF, "check", data)]);

    created.records[0].id.clone()
}

fn retire_text_check_as(author: Author) -> Result<usize, OmhlError> {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    let base = seed_text_check(&mut omhl, false);

    appended(&mut omhl, author, vec![retirement_item(READ_DIFF, &base)])
}

fn revise_text_check_as(author: Author, how: &str, blocking: bool) -> Result<usize, OmhlError> {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    let base = seed_text_check(&mut omhl, true);
    let revised = check_data("before-push", how, blocking);

    appended(
        &mut omhl,
        author,
        vec![revision_item(READ_DIFF, "check", revised, &base)],
    )
}

#[test]
fn it_should_refuse_to_retire_a_text_check_by_the_agent() {
    let result = retire_text_check_as(agent_author());

    assert_eq!(
        result,
        Err(rule(RuleCode::CheckLooseningRefused, BASE_POINTER))
    );
}

#[test]
fn it_should_refuse_to_retire_a_text_check_through_the_cli() {
    let result = retire_text_check_as(cli_author());

    assert_eq!(
        result,
        Err(rule(RuleCode::CheckLooseningRefused, BASE_POINTER))
    );
}

#[test]
fn it_should_let_the_loader_retire_a_text_check() {
    let result = retire_text_check_as(loader_author());

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_refuse_a_text_check_revision_that_turns_blocking_off_by_the_agent() {
    let result = revise_text_check_as(agent_author(), "Read the diff", false);

    assert!(is_loosening_refusal(&result), "{result:?}");
}

#[test]
fn it_should_refuse_a_text_check_revision_that_turns_blocking_off_through_the_cli() {
    let result = revise_text_check_as(cli_author(), "Read the diff", false);

    assert!(is_loosening_refusal(&result), "{result:?}");
}

#[test]
fn it_should_let_the_loader_revise_a_check_to_non_blocking() {
    let result = revise_text_check_as(loader_author(), "Read the diff", false);

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_accept_a_text_check_revision_that_does_not_loosen_by_the_agent() {
    let result = revise_text_check_as(agent_author(), "Read the whole diff", true);

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_refuse_an_attestation_of_a_mechanical_check_without_spec_digest() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request_and_check(&mut omhl, SUITE, "before-push");
    let data = without(
        executor_attestation_data(SUITE, PR_7, "passed", BYPRODUCT),
        "spec_digest",
    );

    let result = appended(
        &mut omhl,
        executor_author(),
        vec![mechanical_attestation(data)],
    );

    assert_eq!(
        result,
        Err(rule(
            RuleCode::AttestationIncomplete,
            "/items/0/body/data/spec_digest"
        ))
    );
}

#[test]
fn it_should_refuse_a_spec_digest_in_an_attestation_of_a_text_check_authored_by_the_cli() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let text_check = node_item(
        SUITE,
        "check",
        check_data("before-push", "Review it by hand", true),
    );
    append_as(&mut omhl, loader_author(), vec![text_check]).expect("the check is accepted");
    let data = executor_attestation_data(SUITE, PR_7, "passed", BYPRODUCT);

    let result = appended(&mut omhl, cli_author(), vec![mechanical_attestation(data)]);

    assert_eq!(result, Err(rule(RuleCode::CheckRunAuthor, CHECK_POINTER)));
}

// Guarda da confirmação humana (R1 a R7) e autoria

const CONFIRMED_BY_POINTER: &str = "/items/0/body/data/confirmed_by";
const CONFIRMED_BY_BY_POINTER: &str = "/items/0/body/data/confirmed_by/by";
const KIND_POINTER: &str = "/items/0/body/data/kind";
const AMENDMENT_POINTER: &str = "/items/0/body/data/amendment";

fn confirmation(by: &str) -> Value {
    json!({ "by": by, "question": "Is this right?", "answer": "Yes, it is right." })
}

fn with_field(mut data: Value, key: &str, value: Value) -> Value {
    data[key] = value;

    data
}

fn confirmed_premise_data() -> Value {
    let data = with_field(
        premise_data("users pay monthly", Some(PR_7)),
        "kind",
        json!("business"),
    );

    with_field(data, "status", json!("confirmed"))
}

fn guideline_data() -> Value {
    json!({ "text": "keep pull requests small", "kind": "business" })
}

fn stale_divergence_data() -> Value {
    let data = with_field(divergence_data(PR_7), "resolution", json!("spec-stale"));
    let data = with_field(data, "confirmed_by", confirmation("person:gabriel"));

    with_field(data, "amendment", json!("emenda-01"))
}

fn without_field(mut data: Value, key: &str) -> Value {
    data.as_object_mut().expect("data is an object").remove(key);

    data
}

/// Grava um node pelo client `cli` sob o Claude Code, o do agente.
fn appended_by_agent(
    omhl: &mut Omhl<'_>,
    id: &str,
    type_name: &str,
    data: Value,
) -> Result<usize, OmhlError> {
    appended(omhl, agent_author(), vec![node_item(id, type_name, data)])
}

/// Harness cujo `PR_7`, uma vez gravado, pode ser fechado.
fn closable_harness() -> OmhlHarness {
    OmhlHarness::new(
        FakeProbe::clean(snap('a'))
            .with_tree(TreeSource::Head, Ok(ProbeOutcome::Reproducible(tree('c')))),
    )
}

fn close_pull_request(omhl: &mut Omhl<'_>) {
    attest_required(omhl, &snap('a'));
    close(omhl, PR_7, &snapshots(&snap('a'), &tree('c')));
}

// R1

#[test]
fn it_should_accept_a_confirmed_premise_with_a_confirmation() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let data = with_field(
        confirmed_premise_data(),
        "confirmed_by",
        confirmation("person:gabriel"),
    );

    let result = appended_by_agent(&mut omhl, "premises.p-1", "premise", data);

    assert_eq!(result, Ok(1));
}

// Rever se este bloqueio ainda é necessário: a instrução ao agente tem bastado para ele pedir a confirmação.
#[test]
fn it_should_refuse_a_confirmed_premise_without_a_confirmation() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);

    let result = appended_by_agent(
        &mut omhl,
        "premises.p-1",
        "premise",
        confirmed_premise_data(),
    );

    assert_eq!(
        result,
        Err(rule(RuleCode::ConfirmationRequired, CONFIRMED_BY_POINTER))
    );
}

#[test]
fn it_should_refuse_a_confirmed_premise_without_kind_and_without_a_confirmation() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let data = with_field(
        premise_data("tests are fast", None),
        "status",
        json!("confirmed"),
    );

    let result = appended_by_agent(&mut omhl, "premises.p-1", "premise", data);

    assert_eq!(
        result,
        Err(rule(RuleCode::ConfirmationRequired, CONFIRMED_BY_POINTER))
    );
}

#[test]
fn it_should_refuse_a_confirmed_premise_without_a_confirmation_from_the_cli() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let item = node_item("premises.p-1", "premise", confirmed_premise_data());

    let result = appended(&mut omhl, cli_author(), vec![item]);

    assert_eq!(
        result,
        Err(rule(RuleCode::ConfirmationRequired, CONFIRMED_BY_POINTER))
    );
}

#[test]
fn it_should_refuse_a_confirmed_premise_without_a_confirmation_from_a_hook() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let item = node_item("premises.p-1", "premise", confirmed_premise_data());
    let hook = Author {
        agent: "hook".to_owned(),
        model: None,
        client: "hook".to_owned(),
    };

    let result = appended(&mut omhl, hook, vec![item]);

    assert_eq!(
        result,
        Err(rule(RuleCode::ConfirmationRequired, CONFIRMED_BY_POINTER))
    );
}

#[test]
fn it_should_refuse_a_confirmed_premise_without_a_confirmation_from_the_executor() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let item = node_item("premises.p-1", "premise", confirmed_premise_data());

    let result = appended(&mut omhl, executor_author(), vec![item]);

    assert_eq!(
        result,
        Err(rule(RuleCode::ConfirmationRequired, CONFIRMED_BY_POINTER))
    );
}

// R2

#[test]
fn it_should_refuse_a_confirmation_whose_author_is_not_a_person() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let data = with_field(
        confirmed_premise_data(),
        "confirmed_by",
        confirmation("agent:claude"),
    );

    let result = appended_by_agent(&mut omhl, "premises.p-1", "premise", data);

    assert_eq!(
        result,
        Err(rule(RuleCode::ConfirmationInvalid, CONFIRMED_BY_BY_POINTER))
    );
}

#[test]
fn it_should_refuse_a_guideline_confirmation_whose_author_is_not_a_person() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let data = with_field(guideline_data(), "confirmed_by", confirmation("gabriel"));

    let result = appended_by_agent(&mut omhl, "guidelines.small-prs", "guideline", data);

    assert_eq!(
        result,
        Err(rule(RuleCode::ConfirmationInvalid, CONFIRMED_BY_BY_POINTER))
    );
}

#[test]
fn it_should_refuse_a_confirmation_whose_author_has_only_the_person_prefix() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let data = with_field(guideline_data(), "confirmed_by", confirmation("person:"));

    let result = appended_by_agent(&mut omhl, "guidelines.small-prs", "guideline", data);

    assert_eq!(
        result,
        Err(rule(RuleCode::ConfirmationInvalid, CONFIRMED_BY_BY_POINTER))
    );
}

/// Grava uma diretiva confirmada por `confirmed_by` e devolve a recusa da guarda.
fn guideline_refusal_confirmed_by(confirmed_by: Value) -> OmhlError {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let data = with_field(guideline_data(), "confirmed_by", confirmed_by);

    appended_by_agent(&mut omhl, "guidelines.small-prs", "guideline", data)
        .expect_err("the append is refused")
}

#[test]
fn it_should_refuse_a_person_with_only_blanks() {
    let error = guideline_refusal_confirmed_by(confirmation("person:   \t "));

    assert_eq!(
        error,
        rule(RuleCode::ConfirmationInvalid, CONFIRMED_BY_BY_POINTER)
    );
}

#[test]
fn it_should_refuse_a_person_with_two_visible_characters() {
    let error = guideline_refusal_confirmed_by(confirmation("person:ab"));

    assert_eq!(
        error,
        rule(RuleCode::ConfirmationInvalid, CONFIRMED_BY_BY_POINTER)
    );
}

#[test]
fn it_should_refuse_a_person_made_of_invisible_characters() {
    let invisible = confirmation("person:\u{200B}\u{202E}\u{FEFF}\u{3164}");

    let error = guideline_refusal_confirmed_by(invisible);

    assert_eq!(
        error,
        rule(RuleCode::ConfirmationInvalid, CONFIRMED_BY_BY_POINTER)
    );
}

#[test]
fn it_should_refuse_a_malformed_confirmed_by() {
    let malformed = [
        json!("person:gabriel"),
        json!(null),
        json!({ "by": 7, "question": "q", "answer": "a" }),
        json!({ "question": "q", "answer": "a" }),
    ];

    for confirmed_by in malformed {
        let error = guideline_refusal_confirmed_by(confirmed_by.clone());

        assert_eq!(
            error,
            rule(RuleCode::ConfirmationInvalid, CONFIRMED_BY_BY_POINTER),
            "{confirmed_by}"
        );
    }
}

// R3

#[test]
fn it_should_refuse_a_confirmation_on_an_assumed_premise() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let data = with_field(
        premise_data("users pay monthly", Some(PR_7)),
        "confirmed_by",
        confirmation("person:gabriel"),
    );

    let result = appended_by_agent(&mut omhl, "premises.p-1", "premise", data);

    assert_eq!(
        result,
        Err(rule(RuleCode::ConfirmationInvalid, CONFIRMED_BY_POINTER))
    );
}

#[test]
fn it_should_refuse_a_confirmation_on_a_divergence_that_is_not_spec_stale() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let data = with_field(
        divergence_data(PR_7),
        "confirmed_by",
        confirmation("person:gabriel"),
    );

    let result = appended_by_agent(&mut omhl, "divergences.v-1", "divergence", data);

    assert_eq!(
        result,
        Err(rule(RuleCode::ConfirmationInvalid, CONFIRMED_BY_POINTER))
    );
}

// R4

#[test]
fn it_should_accept_a_guideline_with_a_confirmation() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let data = with_field(
        guideline_data(),
        "confirmed_by",
        confirmation("person:gabriel"),
    );

    let result = appended_by_agent(&mut omhl, "guidelines.small-prs", "guideline", data);

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_refuse_a_guideline_from_the_agent_without_a_confirmation() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();

    let result = appended_by_agent(
        &mut omhl,
        "guidelines.small-prs",
        "guideline",
        guideline_data(),
    );

    assert_eq!(
        result,
        Err(rule(RuleCode::ConfirmationRequired, CONFIRMED_BY_POINTER))
    );
}

#[test]
fn it_should_refuse_a_guideline_from_the_cli_without_a_confirmation() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let item = node_item("guidelines.small-prs", "guideline", guideline_data());

    let result = appended(&mut omhl, cli_author(), vec![item]);

    assert_eq!(
        result,
        Err(rule(RuleCode::ConfirmationRequired, CONFIRMED_BY_POINTER))
    );
}

#[test]
fn it_should_still_accept_a_loader_guideline_without_confirmed_by() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let item = node_item("guidelines.small-prs", "guideline", guideline_data());

    let result = appended(&mut omhl, loader_author(), vec![item]);

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_refuse_a_loader_premise_without_confirmed_by() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let item = node_item("premises.p-1", "premise", confirmed_premise_data());

    let result = appended(&mut omhl, loader_author(), vec![item]);

    assert_eq!(
        result,
        Err(rule(RuleCode::ConfirmationRequired, CONFIRMED_BY_POINTER))
    );
}

#[test]
fn it_should_refuse_a_loader_premise_without_an_open_work_item() {
    let harness = closable_harness();
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    close_pull_request(&mut omhl);
    let data = premise_data("tests are fast", Some(PR_7));

    let result = appended(
        &mut omhl,
        loader_author(),
        vec![node_item("premises.p-1", "premise", data)],
    );

    assert_eq!(
        result,
        Err(rule(RuleCode::WorkItemClosed, WORK_ITEM_POINTER))
    );
}

// kind obrigatório na diretiva

#[test]
fn it_should_refuse_to_append_a_guideline_without_kind() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let data = with_field(
        without_field(guideline_data(), "kind"),
        "confirmed_by",
        confirmation("person:gabriel"),
    );

    let result = appended_by_agent(&mut omhl, "guidelines.small-prs", "guideline", data);

    assert_eq!(result, Err(rule(RuleCode::KindMissing, KIND_POINTER)));
}

#[test]
fn it_should_refuse_to_revise_a_guideline_dropping_its_kind() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let seed = node_item("guidelines.small-prs", "guideline", guideline_data());
    let base = append_as(&mut omhl, loader_author(), vec![seed]).expect("the guideline is seeded");
    let revision = revision_item(
        "guidelines.small-prs",
        "guideline",
        without_field(guideline_data(), "kind"),
        &base.records[0].id,
    );

    let result = appended(&mut omhl, loader_author(), vec![revision]);

    assert_eq!(result, Err(rule(RuleCode::KindMissing, KIND_POINTER)));
}

#[test]
fn it_should_refuse_a_guideline_without_kind_with_cause_and_next_step() {
    let raw = RawHarness::new();
    let probe = FakeProbe::failing();
    let mut app = open_app(&raw, &probe);
    let data = without_field(guideline_data(), "kind");

    let error = app
        .dispatch(
            &Caller::loader(),
            &append_wire("guidelines.small-prs", "guideline", &data),
        )
        .expect_err("the append is refused")
        .to_json();

    assert_eq!(error["error"]["code"], json!("kind-missing"));
    assert!(
        error["error"]["message"]
            .as_str()
            .is_some_and(|message| !message.is_empty())
    );
    assert!(
        error["error"]["details"][0]["next_step"]
            .as_str()
            .is_some_and(|step| !step.is_empty())
    );
}

#[test]
fn it_should_refuse_to_append_a_guideline_with_an_invalid_kind() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let data = with_field(
        with_field(guideline_data(), "kind", json!("tecnico")),
        "confirmed_by",
        confirmation("person:gabriel"),
    );

    let result = appended_by_agent(&mut omhl, "guidelines.small-prs", "guideline", data);

    assert_eq!(result, Err(rule(RuleCode::KindInvalid, KIND_POINTER)));
}

#[test]
fn it_should_refuse_a_guideline_with_an_invalid_kind_with_cause_and_next_step() {
    let raw = RawHarness::new();
    let probe = FakeProbe::failing();
    let mut app = open_app(&raw, &probe);
    let data = with_field(guideline_data(), "kind", json!("tecnico"));

    let error = app
        .dispatch(
            &Caller::loader(),
            &append_wire("guidelines.small-prs", "guideline", &data),
        )
        .expect_err("the append is refused")
        .to_json();

    assert_eq!(error["error"]["code"], json!("kind-invalid"));
    assert!(
        error["error"]["message"]
            .as_str()
            .is_some_and(|message| !message.is_empty())
    );
    assert!(
        error["error"]["details"][0]["next_step"]
            .as_str()
            .is_some_and(|step| !step.is_empty())
    );
    assert!(!error.to_string().contains("tecnico"));
}

// R5

#[test]
fn it_should_refuse_a_premise_with_a_kind_and_without_a_work_item() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let data = with_field(
        premise_data("tests are fast", None),
        "kind",
        json!("technical"),
    );

    let result = appended_by_agent(&mut omhl, "premises.p-1", "premise", data);

    assert_eq!(
        result,
        Err(rule(RuleCode::WorkItemNotFound, WORK_ITEM_POINTER))
    );
}

// R6

#[test]
fn it_should_refuse_a_new_premise_for_a_closed_work_item() {
    let harness = closable_harness();
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    close_pull_request(&mut omhl);

    let result = appended_by_agent(
        &mut omhl,
        "premises.p-1",
        "premise",
        premise_data("tests are fast", Some(PR_7)),
    );

    assert_eq!(
        result,
        Err(rule(RuleCode::WorkItemClosed, WORK_ITEM_POINTER))
    );
}

#[test]
fn it_should_refuse_a_new_gap_for_a_closed_work_item() {
    let harness = closable_harness();
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    close_pull_request(&mut omhl);

    let result = appended_by_agent(&mut omhl, "gaps.g-1", "gap", gap_data(Some(PR_7)));

    assert_eq!(
        result,
        Err(rule(RuleCode::WorkItemClosed, WORK_ITEM_POINTER))
    );
}

#[test]
fn it_should_refuse_a_new_divergence_for_a_closed_work_item() {
    let harness = closable_harness();
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    close_pull_request(&mut omhl);

    let result = appended_by_agent(
        &mut omhl,
        "divergences.v-1",
        "divergence",
        divergence_data(PR_7),
    );

    assert_eq!(
        result,
        Err(rule(RuleCode::WorkItemClosed, WORK_ITEM_POINTER))
    );
}

#[test]
fn it_should_accept_the_revision_of_an_existing_divergence_after_its_work_item_closed() {
    let harness = closable_harness();
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let created = append_ok(
        &mut omhl,
        vec![node_item(
            "divergences.v-1",
            "divergence",
            divergence_data(PR_7),
        )],
    );
    close_pull_request(&mut omhl);
    let revision = revision_item(
        "divergences.v-1",
        "divergence",
        stale_divergence_data(),
        &created.records[0].id,
    );

    let result = appended(&mut omhl, agent_author(), vec![revision]);

    assert_eq!(result, Ok(1));
}

// R7

#[test]
fn it_should_accept_a_spec_stale_divergence_with_a_confirmation_and_an_amendment() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);

    let result = appended_by_agent(
        &mut omhl,
        "divergences.v-1",
        "divergence",
        stale_divergence_data(),
    );

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_refuse_a_spec_stale_divergence_without_a_confirmation() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let data = without_field(stale_divergence_data(), "confirmed_by");

    let result = appended_by_agent(&mut omhl, "divergences.v-1", "divergence", data);

    assert_eq!(
        result,
        Err(rule(RuleCode::ConfirmationRequired, CONFIRMED_BY_POINTER))
    );
}

#[test]
fn it_should_refuse_a_spec_stale_divergence_without_an_amendment() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let data = without_field(stale_divergence_data(), "amendment");

    let result = appended_by_agent(&mut omhl, "divergences.v-1", "divergence", data);

    assert_eq!(
        result,
        Err(rule(RuleCode::ConfirmationRequired, AMENDMENT_POINTER))
    );
}

#[test]
fn it_should_refuse_an_amendment_outside_the_two_digit_form_of_both_families() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let amended =
        |amendment: &str| with_field(stale_divergence_data(), "amendment", json!(amendment));

    let results = ["emenda-1", "emenda-001", "amendment-1", "amend-01"].map(|amendment| {
        appended_by_agent(
            &mut omhl,
            "divergences.v-1",
            "divergence",
            amended(amendment),
        )
    });

    let refused = rule(RuleCode::ConfirmationInvalid, AMENDMENT_POINTER);
    assert_eq!(
        results,
        [
            Err(refused.clone()),
            Err(refused.clone()),
            Err(refused.clone()),
            Err(refused)
        ]
    );
}

#[test]
fn it_should_accept_an_amendment_named_in_the_english_family() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let data = with_field(stale_divergence_data(), "amendment", json!("amendment-01"));

    let result = appended_by_agent(&mut omhl, "divergences.v-1", "divergence", data);

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_refuse_an_amendment_on_a_divergence_that_is_not_spec_stale() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let data = with_field(divergence_data(PR_7), "amendment", json!("emenda-01"));

    let result = appended_by_agent(&mut omhl, "divergences.v-1", "divergence", data);

    assert_eq!(
        result,
        Err(rule(RuleCode::ConfirmationInvalid, AMENDMENT_POINTER))
    );
}

// Premissa técnica autônoma (AC 6)

#[test]
fn it_should_accept_an_assumed_technical_premise_without_a_confirmation() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let data = with_field(
        premise_data("the cache is warm", Some(PR_7)),
        "kind",
        json!("technical"),
    );

    let result = appended_by_agent(&mut omhl, "premises.p-1", "premise", data);

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_identify_an_assumed_technical_premise_as_the_agents_by_its_author() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let data = with_field(
        premise_data("the cache is warm", Some(PR_7)),
        "kind",
        json!("technical"),
    );
    appended_by_agent(&mut omhl, "premises.p-1", "premise", data).expect("the premise is accepted");

    let stored = omhl
        .get(&acme(), &sid("premises.p-1"))
        .expect("the premise is read")
        .expect("the premise exists");

    assert_eq!(stored.author, agent_author());
    assert_eq!(stored.data.get("confirmed_by"), None);
}

// Retirada de diretiva só pelo comando `guideline retire`

const SMALL_PRS: &str = "guidelines.small-prs";

/// O client do comando `omhl guideline retire`, o único que a guarda deixa retirar uma diretiva.
fn guideline_retire_author() -> Author {
    Author {
        agent: "user".to_owned(),
        model: None,
        client: "guideline-retire".to_owned(),
    }
}

/// Grava `SMALL_PRS` pelo loader (que dispensa a confirmação) e devolve o record, a `base` das retiradas.
fn seed_guideline(omhl: &mut Omhl<'_>) -> RecordId {
    let node = node_item(SMALL_PRS, "guideline", guideline_data());
    let outcome = append_as(omhl, loader_author(), vec![node]).expect("the guideline is accepted");

    outcome.records[0].id.clone()
}

#[test]
fn it_should_refuse_to_retire_a_guideline_by_append() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let base = seed_guideline(&mut omhl);

    let results = [
        appended(
            &mut omhl,
            cli_author(),
            vec![retirement_item(SMALL_PRS, &base)],
        ),
        appended(
            &mut omhl,
            agent_author(),
            vec![retirement_item(SMALL_PRS, &base)],
        ),
    ];

    let refused = rule(RuleCode::GuidelineRetireByCommand, BASE_POINTER);
    assert_eq!(results, [Err(refused.clone()), Err(refused)]);
}

#[test]
fn it_should_refuse_to_retire_a_guideline_from_the_loader() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let base = seed_guideline(&mut omhl);

    let result = appended(
        &mut omhl,
        loader_author(),
        vec![retirement_item(SMALL_PRS, &base)],
    );

    assert_eq!(
        result,
        Err(rule(RuleCode::GuidelineRetireByCommand, BASE_POINTER))
    );
}

#[test]
fn it_should_accept_the_retirement_of_a_guideline_from_the_retire_client() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let base = seed_guideline(&mut omhl);

    let result = appended(
        &mut omhl,
        guideline_retire_author(),
        vec![retirement_item(SMALL_PRS, &base)],
    );

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_refuse_to_reactivate_a_retired_guideline_by_append() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let base = seed_guideline(&mut omhl);
    let retired = appended_record(
        &mut omhl,
        guideline_retire_author(),
        vec![retirement_item(SMALL_PRS, &base)],
    );
    let reactivation = revision_item(SMALL_PRS, "guideline", guideline_data(), &retired);

    let result = appended(&mut omhl, loader_author(), vec![reactivation]);

    assert_eq!(
        result,
        Err(rule(RuleCode::ReactivationUnsupported, BASE_POINTER))
    );
}

#[test]
fn it_should_keep_requiring_the_confirmation_of_a_new_guideline_from_the_retire_client() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let item = node_item(SMALL_PRS, "guideline", guideline_data());

    let result = appended(&mut omhl, guideline_retire_author(), vec![item]);

    assert_eq!(
        result,
        Err(rule(RuleCode::ConfirmationRequired, CONFIRMED_BY_POINTER))
    );
}

/// Grava o lote e devolve o id do record do primeiro item.
fn appended_record(omhl: &mut Omhl<'_>, author: Author, items: Vec<AppendItem>) -> RecordId {
    let outcome = append_as(omhl, author, items).expect("the append is accepted");

    outcome.records[0].id.clone()
}

const ORIGIN_POINTER: &str = "/items/0/body/data/origin";
const ORIGIN_SECOND_ITEM_POINTER: &str = "/items/1/body/data/origin";
const LATE_ID: &str = "premises.late-1";
const DECISION_ID: &str = "decisions.d-1";

fn kinded_premise_data(kind: &str, late: bool) -> Value {
    let data = with_field(
        premise_data("users pay monthly", Some(PR_7)),
        "kind",
        json!(kind),
    );

    if late {
        with_field(data, "origin", json!("late"))
    } else {
        data
    }
}

fn decision_item() -> AppendItem {
    node_item(
        DECISION_ID,
        "decision",
        decision_data("use a queue", Some(PR_7)),
    )
}

fn open_omhl_after_a_decision(harness: &OmhlHarness) -> Omhl<'_> {
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    append_ok(&mut omhl, vec![decision_item()]);

    omhl
}

fn session_premise(omhl: &mut Omhl<'_>, id: &str, data: Value) -> Result<usize, OmhlError> {
    appended_by_agent(omhl, id, "premise", data)
}

fn session_revision(omhl: &mut Omhl<'_>, base: &RecordId, data: Value) -> Result<usize, OmhlError> {
    let item = revision_item(LATE_ID, "premise", data, base);

    appended(omhl, agent_author(), vec![item])
}

fn seeded_premise(omhl: &mut Omhl<'_>, data: Value) -> RecordId {
    appended_record(
        omhl,
        agent_author(),
        vec![node_item(LATE_ID, "premise", data)],
    )
}

#[test]
fn it_should_accept_origin_late_on_a_business_premise() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);

    let result = session_premise(&mut omhl, LATE_ID, kinded_premise_data("business", true));

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_refuse_origin_late_on_a_technical_premise() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);

    let result = session_premise(&mut omhl, LATE_ID, kinded_premise_data("technical", true));

    assert_eq!(result, Err(rule(RuleCode::OriginInvalid, ORIGIN_POINTER)));
}

#[test]
fn it_should_refuse_origin_late_on_a_premise_without_kind() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let data = with_field(
        premise_data("users pay monthly", None),
        "origin",
        json!("late"),
    );

    let result = session_premise(&mut omhl, LATE_ID, data);

    assert_eq!(result, Err(rule(RuleCode::OriginInvalid, ORIGIN_POINTER)));
}

#[test]
fn it_should_accept_a_late_premise_recorded_already_confirmed() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let data = with_field(
        with_field(
            kinded_premise_data("business", true),
            "status",
            json!("confirmed"),
        ),
        "confirmed_by",
        confirmation("person:gabriel"),
    );

    let result = session_premise(&mut omhl, LATE_ID, data);

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_refuse_an_unmarked_business_premise_after_a_decision() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = open_omhl_after_a_decision(&harness);

    let result = session_premise(&mut omhl, LATE_ID, kinded_premise_data("business", false));

    assert_eq!(result, Err(rule(RuleCode::OriginRequired, ORIGIN_POINTER)));
}

#[test]
fn it_should_accept_a_late_business_premise_after_a_decision() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = open_omhl_after_a_decision(&harness);

    let result = session_premise(&mut omhl, LATE_ID, kinded_premise_data("business", true));

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_count_a_decision_recorded_earlier_in_the_same_batch() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let premise = node_item(LATE_ID, "premise", kinded_premise_data("business", false));

    let result = appended(&mut omhl, agent_author(), vec![decision_item(), premise]);

    assert_eq!(
        result,
        Err(rule(RuleCode::OriginRequired, ORIGIN_SECOND_ITEM_POINTER))
    );
}

#[test]
fn it_should_accept_an_unmarked_business_premise_before_any_decision() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);

    let result = session_premise(&mut omhl, LATE_ID, kinded_premise_data("business", false));

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_refuse_a_revision_that_drops_the_origin() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let base = seeded_premise(&mut omhl, kinded_premise_data("business", true));

    let result = session_revision(&mut omhl, &base, kinded_premise_data("business", false));

    assert_eq!(result, Err(rule(RuleCode::OriginImmutable, ORIGIN_POINTER)));
}

#[test]
fn it_should_refuse_a_revision_that_adds_the_origin() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let base = seeded_premise(&mut omhl, kinded_premise_data("business", false));

    let result = session_revision(&mut omhl, &base, kinded_premise_data("business", true));

    assert_eq!(result, Err(rule(RuleCode::OriginImmutable, ORIGIN_POINTER)));
}

#[test]
fn it_should_accept_a_confirmation_revision_that_keeps_the_origin() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let base = seeded_premise(&mut omhl, kinded_premise_data("business", true));
    let confirmed = with_field(
        with_field(
            kinded_premise_data("business", true),
            "status",
            json!("confirmed"),
        ),
        "confirmed_by",
        confirmation("person:gabriel"),
    );

    let result = session_revision(&mut omhl, &base, confirmed);

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_refuse_turning_a_premise_into_an_unmarked_business_one_after_a_decision() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = open_omhl_after_a_decision(&harness);
    let base = seeded_premise(&mut omhl, kinded_premise_data("technical", false));

    let result = session_revision(&mut omhl, &base, kinded_premise_data("business", false));

    assert_eq!(result, Err(rule(RuleCode::OriginRequired, ORIGIN_POINTER)));
}

#[test]
fn it_should_refuse_turning_a_premise_into_a_late_business_one_by_revision() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = open_omhl_after_a_decision(&harness);
    let base = seeded_premise(&mut omhl, kinded_premise_data("technical", false));

    let result = session_revision(&mut omhl, &base, kinded_premise_data("business", true));

    assert_eq!(result, Err(rule(RuleCode::OriginImmutable, ORIGIN_POINTER)));
}

#[test]
fn it_should_accept_turning_a_premise_into_a_business_one_before_any_decision() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let base = seeded_premise(&mut omhl, kinded_premise_data("technical", false));

    let result = session_revision(&mut omhl, &base, kinded_premise_data("business", false));

    assert_eq!(result, Ok(1));
}

// Rótulos livres de `concern` e `variant` (o catálogo só limita o tamanho; o charset é do guard)

const LABEL_CODE: &str = "check-label-invalid";
const CONCERN_POINTER: &str = "/items/0/body/data/concern";
const VARIANT_POINTER: &str = "/items/0/body/data/variant";

fn append_labeled_check(concern: &str, variant: &str) -> Result<usize, OmhlError> {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let mut data = mechanical_check("before-push", &["true"], true);
    data["concern"] = json!(concern);
    data["variant"] = json!(variant);

    appended(
        &mut omhl,
        loader_author(),
        vec![node_item("checks.labeled", "check", data)],
    )
}

fn label_refusal(result: Result<usize, OmhlError>) -> Option<(&'static str, String)> {
    match result {
        Err(OmhlError::Rule { code, pointer }) => Some((code.as_str(), pointer)),
        _ => None,
    }
}

fn label_refusals_of(label: &str) -> Vec<Option<(&'static str, String)>> {
    vec![
        label_refusal(append_labeled_check(label, "ok")),
        label_refusal(append_labeled_check("ok", label)),
    ]
}

fn expected_label_refusals() -> Vec<Option<(&'static str, String)>> {
    vec![
        Some((LABEL_CODE, CONCERN_POINTER.to_owned())),
        Some((LABEL_CODE, VARIANT_POINTER.to_owned())),
    ]
}

#[test]
fn it_should_accept_a_check_with_labels_of_one_character() {
    let result = append_labeled_check("a", "b");

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_accept_a_check_with_labels_of_40_characters_of_lowercase_digits_and_hyphen() {
    let label = format!("{}z", "a1-".repeat(13));

    let result = append_labeled_check(&label, &label);

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_accept_a_check_with_free_labels_outside_the_former_vocabulary() {
    let result = append_labeled_check("docs", "review");

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_accept_a_check_with_a_former_pair() {
    let result = append_labeled_check("style", "lint");

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_refuse_a_check_with_a_label_of_41_characters() {
    let label = "a".repeat(41);

    let results = [
        append_labeled_check(&label, "ok"),
        append_labeled_check("ok", &label),
    ];

    assert!(results.iter().all(Result::is_err), "{results:?}");
}

#[test]
fn it_should_refuse_a_check_with_an_empty_label() {
    let results = [
        append_labeled_check("", "ok"),
        append_labeled_check("ok", ""),
    ];

    assert!(results.iter().all(Result::is_err), "{results:?}");
}

#[test]
fn it_should_refuse_a_check_with_a_label_with_an_uppercase_letter() {
    let found = label_refusals_of("Docs");

    assert_eq!(found, expected_label_refusals());
}

#[test]
fn it_should_refuse_a_check_with_a_label_with_a_space() {
    let found = label_refusals_of("my docs");

    assert_eq!(found, expected_label_refusals());
}

#[test]
fn it_should_refuse_a_check_with_a_label_with_an_underscore() {
    let found = label_refusals_of("my_docs");

    assert_eq!(found, expected_label_refusals());
}

#[test]
fn it_should_refuse_a_check_with_a_label_with_a_non_ascii_letter() {
    let found = label_refusals_of("revisão");

    assert_eq!(found, expected_label_refusals());
}

#[test]
fn it_should_refuse_a_check_with_only_a_concern() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let mut data = mechanical_check("before-push", &["true"], true);
    data["concern"] = json!("docs");

    let result = appended(
        &mut omhl,
        loader_author(),
        vec![node_item("checks.labeled", "check", data)],
    );

    assert!(result.is_err(), "{result:?}");
}

#[test]
fn it_should_refuse_a_check_with_only_a_variant() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let mut data = mechanical_check("before-push", &["true"], true);
    data["variant"] = json!("review");

    let result = appended(
        &mut omhl,
        loader_author(),
        vec![node_item("checks.labeled", "check", data)],
    );

    assert!(result.is_err(), "{result:?}");
}

// Id avaliado da attestation de um nativo com `spec_digest`

fn evaluated_executor_attestation(snapshot: &Snapshot, check: &str, work_item: &str) -> AppendItem {
    let id = evaluated_attestation_id_for(snapshot, check, work_item);
    let data = executor_attestation_data(check, work_item, "passed", EMPTY_SHA);

    with_snapshot(node_item(&id, "attestation", data), snapshot)
}

#[test]
fn it_should_accept_a_native_attestation_with_spec_digest_under_the_evaluated_id() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let attestation = evaluated_executor_attestation(&snap('a'), RUN_TESTS, PR_7);

    let result = appended(&mut omhl, executor_author(), vec![attestation]);

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_keep_the_in_force_native_attestation_with_spec_digest_under_the_base_id() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let attestation = executor_attestation(&snap('a'), RUN_TESTS);

    let result = appended(&mut omhl, executor_author(), vec![attestation]);

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_refuse_the_evaluated_id_on_a_project_check_with_spec_digest() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    seed_suite(&mut omhl);
    let attestation = evaluated_executor_attestation(&snap('a'), SUITE, PR_7);

    let error = appended(&mut omhl, executor_author(), vec![attestation]);

    assert_eq!(
        error,
        Err(rule(RuleCode::AttestationIdMismatch, ITEM_ID_POINTER))
    );
}

#[test]
fn it_should_refuse_the_evaluated_id_on_a_hand_attestation_without_spec_digest() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let id = evaluated_attestation_id_for(&snap('a'), RUN_TESTS, PR_7);
    let attestation = with_snapshot(
        node_item(
            &id,
            "attestation",
            attestation_data(RUN_TESTS, PR_7, "passed", true),
        ),
        &snap('a'),
    );

    let error = refusal(&mut omhl, vec![attestation]);

    assert_eq!(
        error,
        rule(RuleCode::AttestationIdMismatch, ITEM_ID_POINTER)
    );
}

#[test]
fn it_should_accept_an_evaluated_id_of_180_characters_for_a_sha256_tree_and_a_63_character_slug() {
    let work_item = format!("work-items.{}", "w".repeat(63));
    let harness = OmhlHarness::new(FakeProbe::clean(snap64('b')));
    let mut omhl = harness.open();
    append_ok(
        &mut omhl,
        vec![node_item(&work_item, "work-item", work_item_data("t"))],
    );
    let attestation = evaluated_executor_attestation(&snap64('b'), RUN_TESTS, &work_item);

    let result = appended(&mut omhl, executor_author(), vec![attestation]);

    assert_eq!(result, Ok(1));
}

fn division_confirmation(by: &str, question: &str, answer: &str) -> Value {
    json!({ "by": by, "question": question, "answer": answer })
}

fn division_child(id: &str, title: &str, depends_on: &[&str]) -> Value {
    json!({
        "id": id,
        "title": title,
        "depends_on": depends_on,
    })
}

fn division_data(branch: &str, children: &[Value], confirmed_by: Option<Value>) -> Value {
    let mut div = json!({
        "branch": branch,
        "children": children,
    });
    if let Some(cb) = confirmed_by {
        div["confirmed_by"] = cb;
    }
    let mut data = work_item_data("Parent");
    data["division"] = div;
    data
}

#[test]
fn it_should_accept_valid_division_proposals_approvals_removals_and_open_child_revision() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let proposal = division_data(
        "feat/wi-p1__epic",
        &[division_child("work-items.c1", "Child 1", &[])],
        None,
    );
    let r1 = appended_record(
        &mut omhl,
        agent_author(),
        vec![node_item("work-items.p1", "work-item", proposal)],
    );
    let approved = division_data(
        "feat/wi-p1__epic",
        &[division_child("work-items.c1", "Child 1", &[])],
        Some(division_confirmation(
            "person:gabriel",
            "Approve division?",
            "ok",
        )),
    );
    let r2 = appended_record(
        &mut omhl,
        agent_author(),
        vec![revision_item("work-items.p1", "work-item", approved, &r1)],
    );

    let removed = appended(
        &mut omhl,
        agent_author(),
        vec![revision_item(
            "work-items.p1",
            "work-item",
            work_item_data("Parent"),
            &r2,
        )],
    );
    let p2 = division_data(
        "feat/wi-p2__epic",
        &[division_child("work-items.c2", "Child 2", &[])],
        Some(division_confirmation(
            "person:gabriel",
            "Approve p2?",
            "yes",
        )),
    );
    let p2_rec = appended_record(
        &mut omhl,
        agent_author(),
        vec![node_item("work-items.p2", "work-item", p2.clone())],
    );
    let c2_rec = appended_record(
        &mut omhl,
        agent_author(),
        vec![node_item(
            "work-items.c2",
            "work-item",
            work_item_data("Child 2"),
        )],
    );
    let same_batch_revisions = appended(
        &mut omhl,
        agent_author(),
        vec![
            revision_item("work-items.p2", "work-item", p2, &p2_rec),
            revision_item(
                "work-items.c2",
                "work-item",
                work_item_data("Child 2 updated"),
                &c2_rec,
            ),
        ],
    );

    assert_eq!(removed, Ok(1));
    assert_eq!(same_batch_revisions, Ok(2));
}

#[test]
fn it_should_refuse_structurally_invalid_divisions() {
    let cases: [(&str, &[Value], &str); 7] = [
        (
            "non-work-item prefix",
            &[division_child("premises.bad", "Bad", &[])],
            "premises.bad",
        ),
        (
            "invalid work-item name",
            &[division_child("work-items.BadName", "Bad", &[])],
            "work-items.BadName",
        ),
        (
            "duplicate child id",
            &[
                division_child("work-items.c1", "First", &[]),
                division_child("work-items.c1", "Dup", &[]),
            ],
            "work-items.c1",
        ),
        (
            "self dependency",
            &[division_child("work-items.c1", "Self", &["work-items.c1"])],
            "work-items.c1",
        ),
        (
            "unknown dependency",
            &[division_child(
                "work-items.c1",
                "Missing dep",
                &["work-items.ghost"],
            )],
            "work-items.ghost",
        ),
        (
            "dependency cycle",
            &[
                division_child("work-items.c1", "First", &["work-items.c2"]),
                division_child("work-items.c2", "Second", &["work-items.c1"]),
            ],
            "work-items.c1",
        ),
        (
            "already existing work item",
            &[division_child("work-items.existing", "Existing", &[])],
            "work-items.existing",
        ),
    ];

    for (label, children, offending_id) in cases {
        let harness = OmhlHarness::new(FakeProbe::failing());
        let mut omhl = harness.open();
        append_ok(
            &mut omhl,
            vec![node_item(
                "work-items.existing",
                "work-item",
                work_item_data("Existing"),
            )],
        );
        let data = division_data("feat/wi-p1__epic", children, None);

        let err = refusal(
            &mut omhl,
            vec![node_item("work-items.p1", "work-item", data)],
        );

        assert_eq!(
            err,
            OmhlError::rule_with_id(
                RuleCode::DivisionInvalid,
                "/items/0/body/data/division/children",
                offending_id,
            ),
            "case: {label}"
        );
    }

    let project = support::project::Project::with_workflow(None);
    let payload = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": "work-items.p1",
                "type": "work-item",
                "data": division_data(
                    "feat/wi-p1__epic",
                    &[division_child("work-items.c1", "Self", &["work-items.c1"])],
                    None,
                ),
            }
        }]
    });
    let cli = support::inproc::run_inproc(&project, &["append"], &payload.to_string());
    assert!(
        cli.stderr.contains("division-invalid") && cli.stderr.contains("Next:"),
        "{}",
        cli.stderr
    );
}

#[test]
fn it_should_refuse_cross_parent_and_same_batch_division_collisions() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let p1 = division_data(
        "feat/wi-p1__epic",
        &[division_child("work-items.c1", "Child 1", &[])],
        None,
    );
    append_ok(&mut omhl, vec![node_item("work-items.p1", "work-item", p1)]);

    let cross_parent = refusal(
        &mut omhl,
        vec![node_item(
            "work-items.p2",
            "work-item",
            division_data(
                "feat/wi-p2__epic",
                &[division_child("work-items.c1", "Child 1", &[])],
                None,
            ),
        )],
    );
    let two_parents_same_batch = refusal(
        &mut omhl,
        vec![
            node_item(
                "work-items.p2",
                "work-item",
                division_data(
                    "feat/wi-p2__epic",
                    &[division_child("work-items.c2", "Child 2", &[])],
                    None,
                ),
            ),
            node_item(
                "work-items.p3",
                "work-item",
                division_data(
                    "feat/wi-p3__epic",
                    &[division_child("work-items.c2", "Child 2", &[])],
                    None,
                ),
            ),
        ],
    );
    let reserve_then_open = refusal(
        &mut omhl,
        vec![
            node_item(
                "work-items.p2",
                "work-item",
                division_data(
                    "feat/wi-p2__epic",
                    &[division_child("work-items.c2", "Child 2", &[])],
                    None,
                ),
            ),
            node_item("work-items.c2", "work-item", work_item_data("Child 2")),
        ],
    );
    let open_then_reserve = refusal(
        &mut omhl,
        vec![
            node_item("work-items.c2", "work-item", work_item_data("Child 2")),
            node_item(
                "work-items.p2",
                "work-item",
                division_data(
                    "feat/wi-p2__epic",
                    &[division_child("work-items.c2", "Child 2", &[])],
                    None,
                ),
            ),
        ],
    );
    let open_as_pr = refusal(
        &mut omhl,
        vec![node_item(
            "work-items.c1",
            "pull-request",
            pull_request_data("PR for reserved child"),
        )],
    );

    assert_eq!(
        cross_parent,
        OmhlError::rule_with_id(
            RuleCode::DivisionInvalid,
            "/items/0/body/data/division/children",
            "work-items.c1",
        )
    );
    assert_eq!(
        two_parents_same_batch,
        OmhlError::rule_with_id(
            RuleCode::DivisionInvalid,
            "/items/1/body/data/division/children",
            "work-items.c2",
        )
    );
    assert_eq!(
        reserve_then_open,
        OmhlError::rule_with_id(
            RuleCode::DivisionInvalid,
            "/items/0/body/data/division/children",
            "work-items.c2",
        )
    );
    assert_eq!(
        open_then_reserve,
        OmhlError::rule_with_id(
            RuleCode::DivisionInvalid,
            "/items/1/body/data/division/children",
            "work-items.c2",
        )
    );
    assert_eq!(
        open_as_pr,
        OmhlError::rule_with_id(
            RuleCode::DivisionInvalid,
            "/items/0/body/id",
            "work-items.c1"
        )
    );
}

#[test]
fn it_should_refuse_invalid_or_reused_division_approvals() {
    let cases = [
        (
            "invalid confirmer",
            division_confirmation("agent:claude", "Approve?", "ok"),
            RuleCode::ConfirmationInvalid,
            "/items/0/body/data/division/confirmed_by/by",
            false,
        ),
        (
            "reused question and answer on changed plan",
            division_confirmation("person:gabriel", "Approve division?", "ok"),
            RuleCode::DivisionConfirmationReused,
            "/items/0/body/data/division/confirmed_by",
            true,
        ),
    ];

    for (label, cb, code, pointer, is_revision) in cases {
        let harness = OmhlHarness::new(FakeProbe::failing());
        let mut omhl = harness.open();
        let err = if is_revision {
            let initial = division_data(
                "feat/wi-p1__epic",
                &[division_child("work-items.c1", "Child 1", &[])],
                Some(division_confirmation(
                    "person:gabriel",
                    "Approve division?",
                    "ok",
                )),
            );
            let rec = appended_record(
                &mut omhl,
                agent_author(),
                vec![node_item("work-items.p1", "work-item", initial)],
            );
            let changed = division_data(
                "feat/wi-p1__epic",
                &[
                    division_child("work-items.c1", "Child 1", &[]),
                    division_child("work-items.c2", "Child 2", &[]),
                ],
                Some(cb),
            );
            refusal(
                &mut omhl,
                vec![revision_item("work-items.p1", "work-item", changed, &rec)],
            )
        } else {
            let data = division_data(
                "feat/wi-p1__epic",
                &[division_child("work-items.c1", "Child 1", &[])],
                Some(cb),
            );
            refusal(
                &mut omhl,
                vec![node_item("work-items.p1", "work-item", data)],
            )
        };

        assert_eq!(err, rule(code, pointer), "case: {label}");
    }
}

#[test]
fn it_should_accept_new_approval_or_proposal_when_division_plan_changes() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let initial = division_data(
        "feat/wi-p1__epic",
        &[division_child("work-items.c1", "Child 1", &[])],
        Some(division_confirmation("person:gabriel", "Approve v1?", "ok")),
    );
    let r1 = appended_record(
        &mut omhl,
        agent_author(),
        vec![node_item("work-items.p1", "work-item", initial)],
    );

    let with_new_approval = division_data(
        "feat/wi-p1__epic",
        &[
            division_child("work-items.c1", "Child 1", &[]),
            division_child("work-items.c2", "Child 2", &[]),
        ],
        Some(division_confirmation(
            "person:gabriel",
            "Approve v2 with c2?",
            "ok",
        )),
    );
    let r2 = appended_record(
        &mut omhl,
        agent_author(),
        vec![revision_item(
            "work-items.p1",
            "work-item",
            with_new_approval,
            &r1,
        )],
    );
    let as_proposal = division_data(
        "feat/wi-p1__epic",
        &[
            division_child("work-items.c1", "Child 1", &[]),
            division_child("work-items.c2", "Child 2", &[]),
            division_child("work-items.c3", "Child 3", &[]),
        ],
        None,
    );
    let proposal_res = appended(
        &mut omhl,
        agent_author(),
        vec![revision_item(
            "work-items.p1",
            "work-item",
            as_proposal,
            &r2,
        )],
    );

    assert_eq!(proposal_res, Ok(1));
}

#[test]
fn it_should_keep_stored_approval_on_unchanged_plan_and_refuse_loss_or_change() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let approved = division_data(
        "feat/wi-p1__epic",
        &[division_child("work-items.c1", "Child 1", &[])],
        Some(division_confirmation(
            "person:gabriel",
            "Approve division?",
            "ok",
        )),
    );
    let r1 = appended_record(
        &mut omhl,
        agent_author(),
        vec![node_item("work-items.p1", "work-item", approved.clone())],
    );

    let dropped = refusal(
        &mut omhl,
        vec![revision_item(
            "work-items.p1",
            "work-item",
            division_data(
                "feat/wi-p1__epic",
                &[division_child("work-items.c1", "Child 1", &[])],
                None,
            ),
            &r1,
        )],
    );
    let changed = refusal(
        &mut omhl,
        vec![revision_item(
            "work-items.p1",
            "work-item",
            division_data(
                "feat/wi-p1__epic",
                &[division_child("work-items.c1", "Child 1", &[])],
                Some(division_confirmation(
                    "person:gabriel",
                    "Different question?",
                    "yes",
                )),
            ),
            &r1,
        )],
    );
    let kept = appended(
        &mut omhl,
        agent_author(),
        vec![revision_item("work-items.p1", "work-item", approved, &r1)],
    );

    assert_eq!(
        dropped,
        rule(
            RuleCode::DivisionApprovalImmutable,
            "/items/0/body/data/division/confirmed_by",
        )
    );
    assert_eq!(
        changed,
        rule(
            RuleCode::DivisionApprovalImmutable,
            "/items/0/body/data/division/confirmed_by",
        )
    );
    assert_eq!(kept, Ok(1));
}

#[test]
fn it_should_refuse_the_reserved_amendment_field_in_division() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let mut data = division_data(
        "feat/wi-p1__epic",
        &[division_child("work-items.c1", "Child 1", &[])],
        None,
    );
    data["division"]["amendment"] = json!("amendment-01");

    let err = refusal(
        &mut omhl,
        vec![node_item("work-items.p1", "work-item", data)],
    );

    assert_eq!(
        err,
        rule(
            RuleCode::DivisionAmendmentReserved,
            "/items/0/body/data/division/amendment",
        )
    );
}

#[test]
fn it_should_refuse_a_division_amendment_with_an_invalid_format() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    let mut data = division_data(
        "feat/wi-p1__epic",
        &[division_child("work-items.c1", "Child 1", &[])],
        None,
    );
    data["division"]["amendment"] = json!("amend-1");

    let err = refusal(
        &mut omhl,
        vec![node_item("work-items.p1", "work-item", data)],
    );

    assert_eq!(
        err,
        rule(
            RuleCode::DivisionInvalid,
            "/items/0/body/data/division/amendment",
        )
    );
}

fn interview_answer_data(work_item: &str) -> Value {
    json!({
        "work_item": work_item,
        "confirmed_by": {
            "by": "person:gabriel",
            "question": "Who owns this step?",
            "answer": "The main session.",
        },
    })
}

fn cli_append_ok(project: &Project, items: &[Value]) {
    let batch = json!({ "items": items }).to_string();
    let (code, _, stderr) = run_cli_at(project.dir(), project.xdg(), false, &["append"], &batch);
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
}

fn cli_append_refusal(project: &Project, items: &[Value]) -> (String, Value) {
    let batch = json!({ "items": items }).to_string();
    let (text_code, text_stdout, text_stderr) =
        run_cli_at(project.dir(), project.xdg(), false, &["append"], &batch);
    assert_eq!(text_code, ExitCode::FAILURE, "{text_stderr}");
    assert_eq!(text_stdout, "");

    let (json_code, json_stdout, json_stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["append", "--format", "json"],
        &batch,
    );
    assert_eq!(json_code, ExitCode::FAILURE, "{json_stderr}");
    assert_eq!(json_stdout, "");

    (text_stderr, json_line(&json_stderr))
}

fn cli_node(id: &str, type_name: &str, data: &Value) -> Value {
    json!({ "body": { "kind": "node", "id": id, "type": type_name, "data": data } })
}

fn cli_revision(id: &str, type_name: &str, data: &Value, base: &str) -> Value {
    json!({ "base": base, "body": { "kind": "node", "id": id, "type": type_name, "data": data } })
}

fn assert_refusal_code_and_pointer(text: &str, json_err: &Value, code: &str, pointer: &str) {
    assert!(text.contains(code), "text missing `{code}`:\n{text}");
    assert!(text.contains(pointer), "text missing `{pointer}`:\n{text}");
    assert_eq!(json_err["error"]["code"], json!(code));
    assert_eq!(json_err["error"]["details"][0]["code"], json!(code));
    assert_eq!(json_err["error"]["details"][0]["path"], json!(pointer));
}

fn record_id(omhl: &mut Omhl<'_>, id: &str) -> RecordId {
    omhl.get(&acme(), &sid(id))
        .expect("read node")
        .expect("node exists")
        .record_id
}

#[test]
fn it_should_allow_the_main_session_to_create_an_interview_answer_for_an_open_work_item() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    append_ok(
        &mut omhl,
        vec![node_item(W1, "work-item", work_item_data("Open item"))],
    );
    let item = node_item(
        "interview-answers.a1",
        "interview-answer",
        interview_answer_data(W1),
    );

    let result = appended(&mut omhl, cli_author(), vec![item]);

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_allow_the_main_session_to_revise_an_interview_answer_on_a_closed_work_item() {
    let harness = closable_harness();
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    append_ok(
        &mut omhl,
        vec![node_item(
            "interview-answers.a1",
            "interview-answer",
            interview_answer_data(PR_7),
        )],
    );
    close_pull_request(&mut omhl);
    let a1_base = record_id(&mut omhl, "interview-answers.a1");
    let mut updated = interview_answer_data(PR_7);
    updated["confirmed_by"]["answer"] = json!("Revised answer.");

    let result = appended(
        &mut omhl,
        cli_author(),
        vec![revision_item(
            "interview-answers.a1",
            "interview-answer",
            updated,
            &a1_base,
        )],
    );

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_allow_the_main_session_to_retire_an_interview_answer_on_a_closed_work_item() {
    let harness = closable_harness();
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    append_ok(
        &mut omhl,
        vec![node_item(
            "interview-answers.a1",
            "interview-answer",
            interview_answer_data(PR_7),
        )],
    );
    close_pull_request(&mut omhl);
    let a1_base = record_id(&mut omhl, "interview-answers.a1");

    let result = appended(
        &mut omhl,
        cli_author(),
        vec![retirement_item("interview-answers.a1", &a1_base)],
    );

    assert_eq!(result, Ok(1));
}

#[test]
fn it_should_refuse_creating_an_interview_answer_when_work_item_is_missing_batch_local_or_closed() {
    let cases = [
        (
            false,
            vec![cli_node(
                "interview-answers.a1",
                "interview-answer",
                &interview_answer_data(W1),
            )],
            "work-item-not-found",
            WORK_ITEM_POINTER,
        ),
        (
            false,
            vec![
                cli_node(W1, "work-item", &work_item_data("Batch local")),
                cli_node(
                    "interview-answers.a1",
                    "interview-answer",
                    &interview_answer_data(W1),
                ),
            ],
            "work-item-not-found",
            "/items/1/body/data/work_item",
        ),
        (
            true,
            vec![cli_node(
                "interview-answers.a1",
                "interview-answer",
                &interview_answer_data(W1),
            )],
            "work-item-closed",
            WORK_ITEM_POINTER,
        ),
    ];

    for (seed_closed, items, code, pointer) in cases {
        let project = Project::new("acme");
        if seed_closed {
            forge(
                &project,
                agent_author(),
                vec![node_item(
                    W1,
                    "work-item",
                    closed_with_gate(work_item_data("Closed")),
                )],
            );
        }

        let (text, json_err) = cli_append_refusal(&project, &items);

        assert_refusal_code_and_pointer(&text, &json_err, code, pointer);
    }
}

#[test]
fn it_should_refuse_an_interview_answer_revision_that_changes_work_item_in_text_and_json() {
    let project = Project::new("acme");
    cli_append_ok(
        &project,
        &[
            cli_node(W1, "work-item", &work_item_data("First")),
            cli_node("work-items.w2", "work-item", &work_item_data("Second")),
        ],
    );
    cli_append_ok(
        &project,
        &[cli_node(
            "interview-answers.a1",
            "interview-answer",
            &interview_answer_data(W1),
        )],
    );

    let (get_code, get_stdout, get_stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "list", "--type", "interview-answer"],
        "",
    );
    assert_eq!(get_code, ExitCode::SUCCESS, "{get_stderr}");
    let base = json_line(&get_stdout)["items"][0]["record_id"]
        .as_str()
        .expect("record_id")
        .to_owned();

    let (text, json_err) = cli_append_refusal(
        &project,
        &[cli_revision(
            "interview-answers.a1",
            "interview-answer",
            &interview_answer_data("work-items.w2"),
            &base,
        )],
    );

    assert_refusal_code_and_pointer(&text, &json_err, "work-item-immutable", WORK_ITEM_POINTER);
    assert!(
        text.contains(
            "keep the original work_item, or retire the record and append the exchange to the correct open work item"
        ),
        "text missing next step:\n{text}"
    );
}

#[test]
fn it_should_refuse_an_interview_answer_with_missing_or_non_person_confirmation() {
    let mut missing = interview_answer_data(W1);
    missing
        .as_object_mut()
        .expect("object")
        .remove("confirmed_by");
    let mut non_person = interview_answer_data(W1);
    non_person["confirmed_by"]["by"] = json!("critic");

    let cases = [
        (missing, "confirmation-required", CONFIRMED_BY_POINTER),
        (
            non_person,
            "confirmation-invalid",
            "/items/0/body/data/confirmed_by/by",
        ),
    ];

    for (data, code, pointer) in cases {
        let project = Project::new("acme");
        cli_append_ok(
            &project,
            &[cli_node(W1, "work-item", &work_item_data("Open"))],
        );

        let (text, json_err) = cli_append_refusal(
            &project,
            &[cli_node("interview-answers.a1", "interview-answer", &data)],
        );

        assert_refusal_code_and_pointer(&text, &json_err, code, pointer);
    }
}

#[test]
fn it_should_refuse_a_plugin_role_creating_revising_or_retiring_an_interview_answer() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    append_ok(
        &mut omhl,
        vec![node_item(W1, "work-item", work_item_data("Open item"))],
    );
    let create_item = node_item(
        "interview-answers.a1",
        "interview-answer",
        interview_answer_data(W1),
    );
    let reviewer = role_author("omhl:code-reviewer");
    let create_err = append_as(&mut omhl, reviewer.clone(), vec![create_item.clone()])
        .expect_err("role creation refused");
    append_ok(&mut omhl, vec![create_item]);
    let base = record_id(&mut omhl, "interview-answers.a1");
    let revise_err = append_as(
        &mut omhl,
        reviewer.clone(),
        vec![revision_item(
            "interview-answers.a1",
            "interview-answer",
            interview_answer_data(W1),
            &base,
        )],
    )
    .expect_err("role revision refused");
    let retire_err = append_as(
        &mut omhl,
        reviewer,
        vec![retirement_item("interview-answers.a1", &base)],
    )
    .expect_err("role retirement refused");

    assert_eq!(
        create_err,
        rule(RuleCode::RoleRecordForbidden, "/items/0/body/type")
    );
    assert_eq!(
        revise_err,
        rule(RuleCode::RoleRecordForbidden, "/items/0/body/type")
    );
    assert_eq!(
        retire_err,
        rule(RuleCode::RoleRetirementForbidden, "/items/0/base")
    );
}

fn cli_record(project: &Project, id: &str) -> Value {
    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "get", id],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    json_line(&stdout)["node"].clone()
}

fn cli_current_revision(project: &Project, id: &str, type_name: &str, data: &Value) -> Value {
    let base = cli_record(project, id)["record_id"].clone();
    cli_revision(
        id,
        type_name,
        data,
        base.as_str().expect("the record id is a string"),
    )
}

#[test]
fn it_should_refuse_an_amendment_added_to_a_division_that_is_not_frozen() {
    let project = Project::with_workflow(None);
    let children = [division_child("work-items.c1", "Child 1", &[])];
    let proposal = division_data("feat/wi-p1__epic", &children, None);
    let approved = division_data(
        "feat/wi-p1__epic",
        &children,
        Some(division_confirmation(
            "person:gabriel",
            "Approve division?",
            "ok",
        )),
    );
    cli_append_ok(
        &project,
        &[cli_node("work-items.p1", "work-item", &proposal)],
    );
    let approval = cli_current_revision(&project, "work-items.p1", "work-item", &approved);
    cli_append_ok(&project, &[approval]);
    let mut amended = approved;
    amended["division"]["amendment"] = json!("amendment-01");
    let item = cli_current_revision(&project, "work-items.p1", "work-item", &amended);

    let (text, error) = cli_append_refusal(&project, &[item]);

    assert_refusal_code_and_pointer(
        &text,
        &error,
        "division-amendment-reserved",
        "/items/0/body/data/division/amendment",
    );
}

#[test]
fn it_should_keep_the_history_of_a_no_amendment_needed_answer_that_no_amendment_can_reference() {
    const ANSWER: &str = "divergences.answer";
    let project = Project::with_workflow(None);
    forge(
        &project,
        agent_author(),
        vec![
            node_item(W1, "work-item", work_item_data("Child")),
            node_item(
                "premises.login-rule",
                "premise",
                json!({
                    "text": "Users have accounts",
                    "kind": "business",
                    "work_item": W1,
                    "status": "confirmed",
                    "confirmed_by": {
                        "by": "person:gabriel",
                        "question": "Confirmed?",
                        "answer": "yes",
                    }
                }),
            ),
        ],
    );
    let answer = json!({
        "work_item": W1,
        "source_ref": "divergences.parent-contract",
        "kind": "missing",
        "text": "The parent change does not reach this child.",
        "evidence": [{
            "source": ".omhl/specs/wi-parent__amend/amendment-01.md",
            "summary": "EMD-001 adds the field",
        }],
        "resolution": "no-amendment-needed",
    });
    cli_append_ok(&project, &[cli_node(ANSWER, "divergence", &answer)]);
    assert_eq!(
        cli_record(&project, ANSWER)["data"]["resolution"],
        json!("no-amendment-needed")
    );

    let spec_dir = project.dir().join(".omhl/specs/wi-w1__login");
    std::fs::create_dir_all(&spec_dir).expect("the spec folder is created");
    std::fs::write(spec_dir.join("part-01.md"), support::spec::VALID_PART)
        .expect("part-01.md is written");
    std::fs::write(
        spec_dir.join("amendment-01.md"),
        format!(
            "## Divergence\n\n{ANSWER}\n\n## Corrections\n\n- EMD-001 CMP-001: logs access.\n\n\
             ## Reason\n\nThe spec omitted it.\n"
        ),
    )
    .expect("the amendment is written");
    let validate = |args: &[&str]| run_cli_at(project.dir(), project.xdg(), false, args, "");
    let (_, text, text_err) = validate(&["spec", "validate", W1]);
    let (_, stdout, stderr) = validate(&["--format", "json", "spec", "validate", W1]);
    assert!(
        text.contains("amendment-divergence-closed"),
        "{text}{text_err}"
    );
    assert!(!stdout.is_empty(), "{stderr}");
    let violations = json_line(&stdout)["amendments"][0]["violations"].clone();
    assert_eq!(
        violations[0]["code"],
        json!("amendment-divergence-closed"),
        "{violations}"
    );

    let mut reopened = answer.clone();
    reopened["resolution"] = json!("open");
    reopened["evidence"]
        .as_array_mut()
        .expect("evidence is an array")
        .push(json!({ "source": "person:gabriel", "summary": "It does change this child." }));
    let item = cli_current_revision(&project, ANSWER, "divergence", &reopened);
    cli_append_ok(&project, &[item]);

    let history: Vec<Value> = support::forge::with_forged_hexcore(&project, |hexcore| {
        hexcore
            .lineage_records(&acme(), &hexcore::Lineage::Node(sid(ANSWER)))
            .expect("the lineage is read")
            .into_iter()
            .map(|revision| revision.data.expect("a live revision"))
            .collect()
    });
    assert_eq!(history, vec![answer, reopened]);
}

#[test]
fn it_should_show_basis_not_allowed_on_the_append_text_output() {
    let project = Project::new("acme");
    cli_append_ok(
        &project,
        &[cli_node(W1, "work-item", &work_item_data("First"))],
    );
    let mut data = premise_data("The queue is durable", Some(W1));
    data["kind"] = json!("technical");
    data["basis"] = json!("measurement");

    let (text, json_err) =
        cli_append_refusal(&project, &[cli_node("premises.fact", "premise", &data)]);

    assert_refusal_code_and_pointer(
        &text,
        &json_err,
        "basis-not-allowed",
        "/items/0/body/data/basis",
    );
}

#[test]
fn it_should_refuse_an_attestation_whose_program_lacks_invoked() {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    let id = attestation_id_for(&snap('a'), RUN_TESTS, PR_7);
    let mut data = attestation_data(RUN_TESTS, PR_7, "passed", true);
    data["program"] = json!({ "resolved": "/usr/bin/true" });
    let item = with_snapshot(node_item(&id, "attestation", data), &snap('a'));

    let error = omhl
        .append(&request(vec![item]))
        .expect_err("a program without invoked is refused by the schema");

    let OmhlError::Hexcore(refusal) = error else {
        panic!("the schema refuses the record: {error:?}");
    };
    assert_eq!(refusal.details[0].code, "required");
    assert_eq!(
        refusal.details[0].path,
        "/items/0/body/data/program/invoked"
    );
}
