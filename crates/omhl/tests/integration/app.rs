use crate::support;

use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use hexlog::{ChainHead, RelationQuery, Snapshot, SnapshotKind};
use omhl::adapters::cli;
use omhl::app::App;
use omhl::app::action::{Action, Caller};
use omhl::app::error::AppError;

use omhl::app::retry::RetryPolicy;
use omhl::app::runtime::Runtime;
use omhl::facade::{Omhl, OmhlDeps};
use omhl::probe::{ProbeOutcome, TreeSource};
use omhl::project::Env;
use serde_json::{Value, json};
use support::busy::{AttemptClock, with_write_lock, with_write_lock_until_attempt};
use support::inproc::run_inproc;
use support::omhl::{
    DIVERGENCE_TEXT, FIELD_NOT_TEXT, FIELD_NOT_TEXT_ANY, FIELD_REPEATED, FIELD_UNDECLARED,
    ID_PREFIX_RULE, LIMIT_RULE, NO_TYPE_DECLARES_ALL, PREFIX_NAMESPACE_ANY, PREFIX_NAMESPACE_TYPE,
    TYPE_NOT_DEFINED, VALUE_OUTSIDE_ENUM, acme, check_data, decision_data, divergence_wires,
    divergence_work_item_wires, enum_values, list_refusal, premise_data, pull_request_data,
    work_item_data,
};
use support::project::Project;
use support::raw::RawHarness;
use support::{DEFAULT_INSTANT, FakeNative, FakeProbe, rty, sid, snap};
use tempfile::TempDir;

const W1: &str = "work-items.w1";
const W2: &str = "work-items.w2";
const RUN_TESTS: &str = "checks.run-tests";
const CI_GREEN: &str = "checks.ci-green-before-merge";
const USE_WAL: &str = "decisions.use-wal";
const TREE_A: &str = "08585692ce06452da6f82ae66b90d98b55536fca";
const TREE_ATTESTATION: &str =
    "attestations.08585692ce06452da6f82ae66b90d98b.55536fca.checks.run-tests.work-items.w1";
const BUSY_MESSAGE: &str =
    "database is busy: another omhl process is writing; run the command again";

// Montagem do ambiente e das ações

struct Fixture {
    raw: RawHarness,
    probe: FakeProbe,
    native: FakeNative,
}

impl Fixture {
    fn new(probe: FakeProbe) -> Fixture {
        Fixture {
            raw: RawHarness::new(),
            probe,
            native: FakeNative::all_enabled(),
        }
    }

    fn clean() -> Fixture {
        Fixture::new(
            FakeProbe::clean(snap('a'))
                .with_tree(TreeSource::Head, Ok(ProbeOutcome::Reproducible(tree('c')))),
        )
    }

    fn deps(&self) -> OmhlDeps<'_> {
        OmhlDeps {
            clock: &self.raw.clock,
            ids: &self.raw.ids,
            probe: &self.probe,
            session: &crate::support::NO_SESSION,
        }
    }

    fn try_open(&self, retry: &RetryPolicy) -> Result<App<'_>, AppError> {
        App::open(&self.raw.db_path(), &acme(), self.deps(), retry)
            .map(|app| app.with_native_resolver(&self.native))
    }

    fn open_with(&self, retry: &RetryPolicy) -> App<'_> {
        match self.try_open(retry) {
            Ok(app) => app,
            Err(error) => panic!("the app opens: {error}"),
        }
    }

    fn open(&self) -> App<'_> {
        self.open_with(&no_retry())
    }

    fn open_error(&self) -> AppError {
        match self.try_open(&no_retry()) {
            Ok(_) => panic!("the app must refuse to open"),
            Err(error) => error,
        }
    }

    fn omhl(&self) -> Omhl<'_> {
        Omhl::open(&self.raw.config(), self.deps()).expect("omhl opens")
    }
}

fn no_retry() -> RetryPolicy {
    RetryPolicy {
        busy_timeout: Duration::from_millis(50),
        pauses: Vec::new(),
    }
}

fn run_as(app: &mut App<'_>, caller: &Caller, action: &Action) -> Value {
    match app.dispatch(caller, action) {
        Ok(value) => value,
        Err(error) => panic!("the action is accepted: {error}"),
    }
}

fn run(app: &mut App<'_>, action: &Action) -> Value {
    run_as(app, &Caller::cli(), action)
}

fn refuse(app: &mut App<'_>, action: &Action) -> AppError {
    match app.dispatch(&Caller::cli(), action) {
        Ok(value) => panic!("the action must be refused, got {value}"),
        Err(error) => error,
    }
}

fn node_wire(id: &str, type_name: &str, data: &Value) -> Value {
    json!({ "body": { "kind": "node", "id": id, "type": type_name, "data": data } })
}

fn relation_wire(relation_type: &str, from: &str, to: &str) -> Value {
    json!({
        "body": { "kind": "relation", "relation_type": relation_type, "from": from, "to": to }
    })
}

fn retirement_wire(id: &str, base: &str) -> Value {
    json!({
        "body": { "kind": "retirement", "lineage": { "kind": "node", "id": id } },
        "base": base,
    })
}

fn with_base(mut item: Value, base: &str) -> Value {
    item["base"] = json!(base);

    item
}

fn decision_wire(id: &str) -> Value {
    node_wire(id, "decision", &decision_data("Use WAL", None))
}

fn append_action(items: Vec<Value>) -> Action {
    let mut request = serde_json::Map::new();
    request.insert("items".to_owned(), Value::Array(items));

    Action::Append {
        request: Value::Object(request),
    }
}

fn raw_append_action(request: Value) -> Action {
    Action::Append { request }
}

fn get_action(id: &str) -> Action {
    Action::Get { id: id.to_owned() }
}

fn list_action(type_name: Option<&str>, limit: Option<u32>, after_seq: Option<u64>) -> Action {
    Action::List {
        type_name: type_name.map(str::to_owned),
        id_prefix: None,
        limit,
        after_seq,
        where_eq: Vec::new(),
    }
}

fn where_action(type_name: &str, pairs: &[(&str, &str)]) -> Action {
    Action::List {
        type_name: Some(type_name.to_owned()),
        id_prefix: None,
        limit: None,
        after_seq: None,
        where_eq: pairs
            .iter()
            .map(|(field, value)| ((*field).to_owned(), (*value).to_owned()))
            .collect(),
    }
}

fn attest_action(check: &str, outcome: &str, note: Option<&str>) -> Action {
    Action::Attest {
        check: check.to_owned(),
        work_item: W1.to_owned(),
        outcome: outcome.to_owned(),
        note: note.map(str::to_owned),
    }
}

fn gate_delivery_action() -> Action {
    Action::GateDelivery {
        work_item: W1.to_owned(),
        base: None,
    }
}

fn close_action() -> Action {
    Action::Close {
        work_item: W1.to_owned(),
        note: None,
        base: None,
    }
}

fn tree(fill: char) -> Snapshot {
    Snapshot::new(SnapshotKind::GitTree, &fill.to_string().repeat(40)).expect("valid snapshot")
}

fn tree_a() -> Snapshot {
    Snapshot::new(SnapshotKind::GitTree, TREE_A).expect("valid snapshot")
}

/// Sonda limpa sobre a tree `TREE_A`; `with_head` também responde à fonte `Head`.
fn tree_probe(with_head: bool) -> FakeProbe {
    let probe = FakeProbe::clean(tree_a())
        .with_tree(TreeSource::Index, Ok(ProbeOutcome::Reproducible(tree_a())));
    if with_head {
        return probe.with_tree(TreeSource::Head, Ok(ProbeOutcome::Reproducible(tree_a())));
    }

    probe
}

/// Pedido cru que grava o atestado de `RUN_TESTS` em `W1` sobre `TREE_A` com o `kind` dado.
fn tree_attestation_action(kind: &str) -> Action {
    raw_append_action(json!({"items": [{
        "body": {
            "kind": "node",
            "id": TREE_ATTESTATION,
            "type": "attestation",
            "data": {
                "check": RUN_TESTS,
                "work_item": W1,
                "outcome": "passed",
                "ok": true,
            },
        },
        "snapshot": { "kind": kind, "id": TREE_A },
    }]}))
}

fn open_work_item(app: &mut App<'_>) {
    // Com tipo gravado o `close` não lê o branch: a fixture não tem raiz de projeto nem repositório.
    let mut data = work_item_data("Ship it");
    data["type"] = json!("chore");
    let item = node_wire(W1, "work-item", &data);

    run(app, &append_action(vec![item]));
}

// Leitura das respostas

fn node_of(app: &mut App<'_>, id: &str) -> Value {
    run(app, &get_action(id))["node"].clone()
}

fn record_id_of(response: &Value) -> String {
    response["records"][0]["id"]
        .as_str()
        .expect("the response carries a record id")
        .to_owned()
}

fn item_ids(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .expect("the page carries items")
        .iter()
        .map(|item| item["id"].as_str().expect("an item has an id").to_owned())
        .collect()
}

fn detail_paths(error: &AppError) -> Vec<String> {
    error.to_json()["error"]["details"]
        .as_array()
        .expect("the error carries details")
        .iter()
        .map(|detail| {
            detail["path"]
                .as_str()
                .expect("a detail has a path")
                .to_owned()
        })
        .collect()
}

fn head(fixture: &Fixture) -> ChainHead {
    fixture
        .omhl()
        .chain_head(&acme())
        .expect("the head is read")
}

fn cli_error_json(stdout: &[u8], stderr: &[u8]) -> Value {
    assert!(stdout.is_empty());
    let text = std::str::from_utf8(stderr).expect("utf8 stderr");

    serde_json::from_str(text.trim()).expect("json error")
}

fn replace_db_bytes(path: &Path, from: &[u8], to: &[u8]) {
    assert_eq!(
        from.len(),
        to.len(),
        "replacement must preserve byte length"
    );
    let mut bytes = fs::read(path).expect("database bytes are read");
    let offset = bytes
        .windows(from.len())
        .position(|window| window == from)
        .unwrap_or_else(|| panic!("byte sequence {from:?} not found in database"));
    bytes[offset..offset + from.len()].copy_from_slice(to);
    fs::write(path, bytes).expect("tampered database is written");
}

fn append_invalid(path: &str, message: &str) -> Value {
    json!({
        "error": {
            "code": "append-invalid",
            "message": message,
            "details": [{ "path": path, "code": "append-invalid", "message": message }],
        }
    })
}

// Conversão do fio do append

#[test]
fn it_should_convert_a_node_item() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let data = decision_data("Use WAL", None);

    let appended = run(
        &mut app,
        &append_action(vec![node_wire(USE_WAL, "decision", &data)]),
    );
    let stored = run(&mut app, &get_action(USE_WAL));

    assert_eq!(appended["records"].as_array().map(Vec::len), Some(1));
    assert_eq!(stored["node"]["data"], data);
}

#[test]
fn it_should_report_replayed_false_and_the_stored_chain_head_on_a_first_write() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let appended = run(&mut app, &append_action(vec![decision_wire(USE_WAL)]));
    let stored_head = head(&fixture);

    assert_eq!(appended["replayed"], json!(false));
    assert_eq!(
        appended["chain_head"],
        json!({ "seq": stored_head.seq, "hash": stored_head.hash })
    );
}

#[test]
fn it_should_convert_a_relation_item() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let items = vec![
        decision_wire("decisions.a"),
        decision_wire("decisions.b"),
        relation_wire("supports", "decisions.a", "decisions.b"),
    ];
    run(&mut app, &append_action(items));
    let mut omhl = fixture.omhl();
    let query = RelationQuery {
        relation_type: Some(rty("supports")),
        from: None,
        to: None,
        include_retired: false,
    };

    let relations = omhl.relations(&acme(), &query).expect("relations are read");

    let endpoints: Vec<_> = relations.into_iter().map(|r| (r.from, r.to)).collect();
    assert_eq!(endpoints, vec![(sid("decisions.a"), sid("decisions.b"))]);
}

#[test]
fn it_should_convert_a_retirement_item() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let appended = run(&mut app, &append_action(vec![decision_wire(USE_WAL)]));
    let base = record_id_of(&appended);

    run(
        &mut app,
        &append_action(vec![retirement_wire(USE_WAL, &base)]),
    );
    let stored = run(&mut app, &get_action(USE_WAL));

    assert_eq!(stored, json!({ "node": null }));
}

#[test]
fn it_should_convert_a_base_into_a_revision() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let appended = run(&mut app, &append_action(vec![decision_wire(USE_WAL)]));
    let base = record_id_of(&appended);
    let revised = decision_data("Use WAL with checkpoints", None);
    let revision = with_base(node_wire(USE_WAL, "decision", &revised), &base);

    run(&mut app, &append_action(vec![revision]));
    let stored = run(&mut app, &get_action(USE_WAL));

    assert_eq!(stored["node"]["data"], revised);
}

#[test]
fn it_should_refuse_an_unknown_item_key() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let mut item = decision_wire(USE_WAL);
    item["foo"] = json!(1);

    let error = refuse(&mut app, &append_action(vec![item]));

    assert_eq!(
        error.to_json(),
        append_invalid("/items/0/foo", "unknown key")
    );
}

#[test]
fn it_should_refuse_an_unknown_body_kind() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let mut item = decision_wire(USE_WAL);
    item["body"]["kind"] = json!("edge");

    let error = refuse(&mut app, &append_action(vec![item]));

    assert_eq!(
        error.to_json(),
        append_invalid("/items/0/body/kind", "unknown kind")
    );
}

#[test]
fn it_should_refuse_a_request_without_items() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let error = refuse(&mut app, &raw_append_action(json!({})));

    assert_eq!(error.to_json(), append_invalid("/items", "missing key"));
}

#[test]
fn it_should_refuse_a_non_object_append_request() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let error = refuse(&mut app, &raw_append_action(json!([])));

    assert_eq!(error.to_json(), append_invalid("", "wrong type"));
}

#[test]
fn it_should_refuse_non_array_items_in_an_append_request() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let error = refuse(&mut app, &raw_append_action(json!({ "items": {} })));

    assert_eq!(error.to_json(), append_invalid("/items", "wrong type"));
}

#[test]
fn it_should_refuse_non_object_node_data_in_an_append_item() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let item = node_wire(USE_WAL, "decision", &json!("not-an-object"));

    let error = refuse(&mut app, &append_action(vec![item]));

    assert_eq!(
        error.to_json(),
        append_invalid("/items/0/body/data", "wrong type")
    );
}

#[test]
fn it_should_refuse_a_tenant_key_in_the_request() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let request = json!({ "tenant": "other", "items": [decision_wire(USE_WAL)] });

    let error = refuse(&mut app, &raw_append_action(request));

    assert_eq!(error.to_json(), append_invalid("/tenant", "unknown key"));
}

#[test]
fn it_should_refuse_the_actions_the_runtime_runs_outside_the_engine() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let actions = [
        Action::CheckSweep,
        Action::GateWorktree {
            branch: "feat/wi-x__y".to_owned(),
        },
    ];

    let codes: Vec<String> = actions
        .iter()
        .map(|action| refuse(&mut app, action).code().to_owned())
        .collect();

    assert_eq!(codes, vec!["action-outside-engine"; 2]);
}

#[test]
fn it_should_set_the_author_from_the_caller() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    run_as(
        &mut app,
        &Caller::cli_under_claude_code(),
        &append_action(vec![decision_wire(USE_WAL)]),
    );

    let node = node_of(&mut app, USE_WAL);

    assert_eq!(
        node["author"],
        json!({ "agent": "claude", "client": "cli" })
    );
}

#[test]
fn it_should_record_the_user_author_for_a_cli_caller_outside_claude_code() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    run_as(
        &mut app,
        &Caller::cli(),
        &append_action(vec![decision_wire(USE_WAL)]),
    );

    let node = node_of(&mut app, USE_WAL);

    assert_eq!(node["author"], json!({ "agent": "user", "client": "cli" }));
}

#[test]
fn it_should_refuse_appending_a_node_with_a_reserved_native_id() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let item = node_wire(
        RUN_TESTS,
        "check",
        &check_data("before-commit", "run tests", true),
    );

    let error = refuse(&mut app, &append_action(vec![item]));

    assert_eq!(
        error.to_json(),
        json!({
            "error": {
                "code": "RESERVED_ID",
                "message": "semantic id is reserved by a native node",
                "details": [{
                    "path": "/items/0/body/id",
                    "code": "reserved-id",
                    "message": "semantic id is reserved by a native node",
                }],
            }
        })
    );
}

#[test]
fn it_should_replay_the_same_idempotency_key() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let action = raw_append_action(json!({ "key": "k1", "items": [decision_wire(USE_WAL)] }));
    run(&mut app, &action);

    let second = run(&mut app, &action);
    let listed = run(&mut app, &list_action(Some("decision"), None, None));

    assert_eq!(second["replayed"], json!(true));
    assert_eq!(item_ids(&listed), vec![USE_WAL]);
}

#[test]
fn it_should_refuse_reusing_an_idempotency_key_with_different_items() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    run(
        &mut app,
        &raw_append_action(json!({ "key": "k1", "items": [decision_wire(USE_WAL)] })),
    );
    let head_before = head(&fixture);

    let error = refuse(
        &mut app,
        &raw_append_action(json!({ "key": "k1", "items": [decision_wire("decisions.other")] })),
    );
    let head_after = head(&fixture);

    assert_eq!(
        error.to_json(),
        json!({
            "error": {
                "code": "IDEMPOTENCY_CONFLICT",
                "message": "idempotency key was used with different items",
                "details": [{
                    "path": "/key",
                    "code": "key-reused",
                    "message": "idempotency key was used with different items",
                }],
            }
        })
    );
    assert_eq!(head_after, head_before);
}

#[test]
fn it_should_refuse_an_empty_idempotency_key() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let error = refuse(
        &mut app,
        &raw_append_action(json!({ "key": "", "items": [decision_wire(USE_WAL)] })),
    );

    assert_eq!(
        error.to_json(),
        json!({
            "error": {
                "code": "INVALID_INPUT",
                "message": "invalid idempotency key",
                "details": [{
                    "path": "/key",
                    "code": "idempotency-key-format",
                    "message": "invalid idempotency key",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_an_idempotency_key_longer_than_the_limit() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let overlong = "k".repeat(201);

    let error = refuse(
        &mut app,
        &raw_append_action(json!({ "key": overlong, "items": [decision_wire(USE_WAL)] })),
    );

    assert_eq!(
        error.to_json(),
        json!({
            "error": {
                "code": "INVALID_INPUT",
                "message": "invalid idempotency key",
                "details": [{
                    "path": "/key",
                    "code": "idempotency-key-format",
                    "message": "invalid idempotency key",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_a_retry_with_the_same_key_when_the_guard_refuses_without_replaying() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let opened = run(
        &mut app,
        &append_action(vec![node_wire(W1, "work-item", &work_item_data("Ship it"))]),
    );
    let decision = node_wire(USE_WAL, "decision", &decision_data("Use WAL", Some(W1)));
    let retryable = raw_append_action(json!({ "key": "k1", "items": [decision] }));
    run(&mut app, &retryable);
    let base = record_id_of(&opened);
    run(&mut app, &append_action(vec![retirement_wire(W1, &base)]));
    let head_before = head(&fixture);

    let error = refuse(&mut app, &retryable);
    let head_after = head(&fixture);

    assert_eq!(
        error.to_json(),
        json!({
            "error": {
                "code": "work-item-not-found",
                "message": "work-item-not-found at /items/0/body/data/work_item",
                "details": [{
                    "path": "/items/0/body/data/work_item",
                    "code": "work-item-not-found",
                    "message": "work-item-not-found",
                }],
            }
        })
    );
    assert_eq!(head_after, head_before);
}

// Leitura

#[test]
fn it_should_list_by_type() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let items = vec![
        decision_wire("decisions.a"),
        decision_wire("decisions.b"),
        node_wire(
            "premises.p",
            "premise",
            &premise_data("SQLite is fast", None),
        ),
    ];
    run(&mut app, &append_action(items));

    let listed = run(&mut app, &list_action(Some("decision"), None, None));

    assert_eq!(item_ids(&listed), vec!["decisions.a", "decisions.b"]);
}

#[test]
fn it_should_paginate_a_list() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let items = vec![
        decision_wire("decisions.d1"),
        decision_wire("decisions.d2"),
        decision_wire("decisions.d3"),
    ];
    run(&mut app, &append_action(items));
    let mut pages = Vec::new();
    let mut after = None;

    for _ in 0..5 {
        let page = run(&mut app, &list_action(Some("decision"), Some(1), after));
        pages.push(item_ids(&page));
        after = page["next_after_seq"].as_u64();
        if after.is_none() {
            break;
        }
    }

    assert_eq!(
        pages,
        vec![
            vec!["decisions.d1"],
            vec!["decisions.d2"],
            vec!["decisions.d3"]
        ]
    );
    assert_eq!(after, None);
}

#[test]
fn it_should_get_a_node_by_semantic_id() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let data = decision_data("Use WAL", None);
    let appended = run(
        &mut app,
        &append_action(vec![node_wire(USE_WAL, "decision", &data)]),
    );

    let stored = run(&mut app, &get_action(USE_WAL));

    let expected = json!({
        "id": USE_WAL,
        "type": "decision",
        "record_id": record_id_of(&appended),
        "seq": appended["records"][0]["seq"],
        "at": DEFAULT_INSTANT,
        "data": data,
        "author": { "agent": "user", "client": "cli" },
        "shadowed": false,
    });
    assert_eq!(stored["node"], expected);
}

#[test]
fn it_should_get_null_for_an_unknown_id() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let stored = run(&mut app, &get_action("decisions.missing"));

    assert_eq!(stored, json!({ "node": null }));
}

#[test]
fn it_should_refuse_a_malformed_semantic_id() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let error = refuse(&mut app, &get_action("Bad Id"));

    assert_eq!(error.code(), "INVALID_INPUT");
    assert_eq!(detail_paths(&error), vec!["/id"]);
}

#[test]
fn it_should_refuse_an_id_prefix_longer_than_two_hundred_characters() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let action = Action::List {
        type_name: None,
        id_prefix: Some("a".repeat(201)),
        limit: None,
        after_seq: None,
        where_eq: Vec::new(),
    };

    let error = refuse(&mut app, &action);

    assert_eq!(
        error.to_json(),
        json!({
            "error": {
                "code": "invalid-arguments",
                "message": ID_PREFIX_RULE,
                "details": [{
                    "path": "/id_prefix",
                    "code": "invalid-arguments",
                    "message": ID_PREFIX_RULE,
                }],
            }
        })
    );
}

// Consulta por campo

/// Grava `w1`, `w2` e as três divergências de `DIVERGENCE_ROWS` (os work items primeiro).
fn seed_divergences(app: &mut App<'_>) {
    run(app, &append_action(divergence_work_item_wires()));
    run(app, &append_action(divergence_wires()));
}

fn divergence_ids_where(app: &mut App<'_>, pairs: &[(&str, &str)]) -> Vec<String> {
    item_ids(&run(app, &where_action("divergence", pairs)))
}

#[test]
fn it_should_list_the_divergences_of_a_work_item_by_where_eq() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    seed_divergences(&mut app);

    let ids = divergence_ids_where(&mut app, &[("work_item", W2)]);

    assert_eq!(ids, ["divergences.d2", "divergences.d3"]);
}

#[test]
fn it_should_list_the_divergences_of_a_kind_by_where_eq() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    seed_divergences(&mut app);

    let ids = divergence_ids_where(&mut app, &[("kind", "missing")]);

    assert_eq!(ids, ["divergences.d1", "divergences.d2"]);
}

#[test]
fn it_should_list_the_divergences_of_a_resolution_by_where_eq() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    seed_divergences(&mut app);

    let ids = divergence_ids_where(&mut app, &[("resolution", "open")]);

    assert_eq!(ids, ["divergences.d1", "divergences.d3"]);
}

#[test]
fn it_should_combine_every_where_eq_pair_into_one_match() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    seed_divergences(&mut app);
    let pairs = [
        ("work_item", W2),
        ("kind", "missing"),
        ("resolution", "code-fixed"),
    ];

    let ids = divergence_ids_where(&mut app, &pairs);

    assert_eq!(ids, ["divergences.d2"]);
}

#[test]
fn it_should_return_nothing_when_no_divergence_matches_every_where_eq_pair() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    seed_divergences(&mut app);
    let pairs = [
        ("work_item", W2),
        ("kind", "missing"),
        ("resolution", "open"),
    ];

    let ids = divergence_ids_where(&mut app, &pairs);

    assert!(ids.is_empty(), "each pair matches a different row: {ids:?}");
}

#[test]
fn it_should_accept_eight_where_eq_pairs() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let pairs = [("text", "absent"); 8];

    let ids = divergence_ids_where(&mut app, &pairs);

    assert!(ids.is_empty(), "nothing is stored: {ids:?}");
}

#[test]
fn it_should_refuse_more_than_eight_where_eq_pairs() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let pairs = [("text", "absent"); 9];

    let error = refuse(&mut app, &where_action("divergence", &pairs));

    assert_eq!(
        error.to_json(),
        json!({
            "error": {
                "code": "where-eq-too-many",
                "message": "where-eq-too-many at /filter/where_eq",
                "details": [{
                    "path": "/filter/where_eq",
                    "code": "where-eq-too-many",
                    "message": "where-eq-too-many",
                }],
            }
        })
    );
}

#[test]
fn it_should_accept_a_where_eq_value_of_256_characters() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let value = "x".repeat(256);

    let ids = divergence_ids_where(&mut app, &[("text", &value)]);

    assert!(ids.is_empty(), "nothing is stored: {ids:?}");
}

#[test]
fn it_should_refuse_a_where_eq_value_longer_than_256_characters() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let value = "x".repeat(257);

    let error = refuse(&mut app, &where_action("divergence", &[("text", &value)]));

    assert_eq!(
        error.to_json(),
        json!({
            "error": {
                "code": "where-eq-value-too-long",
                "message": "where-eq-value-too-long at /filter/where_eq/0",
                "details": [{
                    "path": "/filter/where_eq/0",
                    "code": "where-eq-value-too-long",
                    "message": "where-eq-value-too-long",
                }],
            }
        })
    );
}

// Regras do filtro do `list`

fn filter_action(
    type_name: Option<&str>,
    id_prefix: Option<&str>,
    pairs: &[(&str, &str)],
) -> Action {
    Action::List {
        type_name: type_name.map(str::to_owned),
        id_prefix: id_prefix.map(str::to_owned),
        limit: None,
        after_seq: None,
        where_eq: pairs
            .iter()
            .map(|(field, value)| ((*field).to_owned(), (*value).to_owned()))
            .collect(),
    }
}

fn filter_refusal(
    app: &mut App<'_>,
    type_name: Option<&str>,
    id_prefix: Option<&str>,
    pairs: &[(&str, &str)],
) -> Value {
    refuse(app, &filter_action(type_name, id_prefix, pairs)).to_json()
}

fn filter_ids(
    app: &mut App<'_>,
    type_name: Option<&str>,
    id_prefix: Option<&str>,
    pairs: &[(&str, &str)],
) -> Vec<String> {
    item_ids(&run(app, &filter_action(type_name, id_prefix, pairs)))
}

/// `premises` seguido de segmentos de `a` com os tamanhos dados.
fn premises_prefix(segments: &[usize]) -> String {
    let mut parts = vec!["premises".to_owned()];
    parts.extend(segments.iter().map(|size| "a".repeat(*size)));

    parts.join(".")
}

// I3: sintaxe do prefixo

#[test]
fn it_should_refuse_an_id_prefix_with_an_invalid_segment() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let segment_too_long = format!("premises.{}", "a".repeat(64));
    let prefixes = [
        "",
        "premises.",
        ".a",
        "a..b",
        "premises.-x",
        "Premises.x",
        "premises.a_b",
        &segment_too_long,
    ];

    for prefix in prefixes {
        let refusal = filter_refusal(&mut app, None, Some(prefix), &[]);

        assert_eq!(
            refusal,
            list_refusal("/id_prefix", ID_PREFIX_RULE),
            "{prefix:?}"
        );
    }
}

#[test]
fn it_should_accept_an_id_prefix_of_one_namespace() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let ids = filter_ids(&mut app, None, Some("premises"), &[]);

    assert!(ids.is_empty(), "nothing is stored: {ids:?}");
}

#[test]
fn it_should_accept_an_id_prefix_with_a_hyphenated_segment() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let ids = filter_ids(&mut app, None, Some("premises.cli1-b1"), &[]);

    assert!(ids.is_empty(), "nothing is stored: {ids:?}");
}

#[test]
fn it_should_accept_an_id_prefix_segment_of_63_characters() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let prefix = premises_prefix(&[63]);

    let ids = filter_ids(&mut app, None, Some(&prefix), &[]);

    assert!(ids.is_empty(), "nothing is stored: {ids:?}");
}

#[test]
fn it_should_refuse_an_id_prefix_segment_of_64_characters() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let prefix = premises_prefix(&[64]);

    let refusal = filter_refusal(&mut app, None, Some(&prefix), &[]);

    assert_eq!(refusal, list_refusal("/id_prefix", ID_PREFIX_RULE));
}

#[test]
fn it_should_accept_an_id_prefix_of_200_characters() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let prefix = premises_prefix(&[63, 63, 63]);

    let ids = filter_ids(&mut app, None, Some(&prefix), &[]);

    assert_eq!(prefix.len(), 200);
    assert!(ids.is_empty(), "nothing is stored: {ids:?}");
}

#[test]
fn it_should_refuse_an_id_prefix_of_201_characters() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let prefix = premises_prefix(&[63, 63, 62, 1]);

    let refusal = filter_refusal(&mut app, None, Some(&prefix), &[]);

    assert_eq!(prefix.len(), 201);
    assert_eq!(refusal, list_refusal("/id_prefix", ID_PREFIX_RULE));
}

// I6: tipo fora do catálogo

#[test]
fn it_should_refuse_a_type_that_is_not_in_the_catalog() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    for type_name in ["nopetype", "premises"] {
        let refusal = filter_refusal(&mut app, Some(type_name), None, &[]);

        assert_eq!(
            refusal,
            list_refusal("/type", TYPE_NOT_DEFINED),
            "{type_name}"
        );
    }
}

// I12: namespace do prefixo

#[test]
fn it_should_refuse_an_id_prefix_outside_every_namespace() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    for prefix in ["premise", "premis"] {
        let refusal = filter_refusal(&mut app, None, Some(prefix), &[]);

        assert_eq!(
            refusal,
            list_refusal("/id_prefix", PREFIX_NAMESPACE_ANY),
            "{prefix}"
        );
    }
}

#[test]
fn it_should_refuse_an_id_prefix_outside_the_namespace_of_the_type() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let refusal = filter_refusal(&mut app, Some("premise"), Some("decisions"), &[]);

    assert_eq!(refusal, list_refusal("/id_prefix", PREFIX_NAMESPACE_TYPE));
}

#[test]
fn it_should_accept_an_id_prefix_inside_the_namespace_of_the_type() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let ids = filter_ids(&mut app, Some("premise"), Some("premises.cli1"), &[]);

    assert!(ids.is_empty(), "nothing is stored: {ids:?}");
}

#[test]
fn it_should_accept_the_shared_work_items_namespace_for_a_pull_request() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let ids = filter_ids(&mut app, Some("pull-request"), Some("work-items"), &[]);

    assert!(ids.is_empty(), "nothing is stored: {ids:?}");
}

// I4: --where com --type

#[test]
fn it_should_refuse_where_on_a_non_text_field() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let refusal = filter_refusal(&mut app, Some("check"), None, &[("blocking", "true")]);

    assert_eq!(refusal, list_refusal("/where/0", FIELD_NOT_TEXT));
}

#[test]
fn it_should_refuse_where_on_an_undeclared_field() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let refusal = filter_refusal(&mut app, Some("divergence"), None, &[("nope", "x")]);

    assert_eq!(refusal, list_refusal("/where/0", FIELD_UNDECLARED));
}

#[test]
fn it_should_refuse_where_on_a_field_name_that_is_not_a_valid_name() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let error = refuse(
        &mut app,
        &filter_action(Some("divergence"), None, &[("Bad Field", "x")]),
    );

    assert_eq!(error.code(), "INVALID_INPUT");
    assert_eq!(detail_paths(&error), vec!["/where/0"]);
}

#[test]
fn it_should_refuse_where_with_a_value_outside_the_enum() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let cases = [("premise", "status", "confimed")];

    for (type_name, field, value) in cases {
        let allowed = enum_values(type_name, field);
        let refusal = filter_refusal(&mut app, Some(type_name), None, &[(field, value)]);

        assert_eq!(
            refusal,
            list_refusal("/where/0", &format!("{VALUE_OUTSIDE_ENUM}: {allowed}")),
            "{type_name} {field}"
        );
    }
}

#[test]
fn it_should_list_the_accepted_kinds_of_the_type_when_the_where_kind_is_outside_the_enum() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let refusal = filter_refusal(&mut app, Some("divergence"), None, &[("kind", "nope")]);

    assert_eq!(
        refusal,
        list_refusal(
            "/where/0",
            &format!(
                "{VALUE_OUTSIDE_ENUM}: {}",
                enum_values("divergence", "kind")
            )
        )
    );
}

#[test]
fn it_should_refuse_an_invalid_where_with_the_same_error_when_an_id_prefix_is_given() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let without = filter_refusal(&mut app, Some("premise"), None, &[("status", "nope")]);

    let with = filter_refusal(
        &mut app,
        Some("premise"),
        Some("premises"),
        &[("status", "nope")],
    );

    assert_eq!(with, without);
}

#[test]
fn it_should_accept_where_on_an_enum_value_of_a_premise() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let ids = filter_ids(&mut app, Some("premise"), None, &[("status", "confirmed")]);

    assert!(ids.is_empty(), "nothing is stored: {ids:?}");
}

#[test]
fn it_should_accept_where_on_an_enum_value_of_a_check() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let ids = filter_ids(&mut app, Some("check"), None, &[("concern", "test")]);

    assert!(ids.is_empty(), "nothing is stored: {ids:?}");
}

#[test]
fn it_should_accept_where_on_the_text_of_a_divergence() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    seed_divergences(&mut app);

    let ids = filter_ids(
        &mut app,
        Some("divergence"),
        None,
        &[("text", DIVERGENCE_TEXT)],
    );

    assert_eq!(ids, ["divergences.d1", "divergences.d2", "divergences.d3"]);
}

// I5: campo repetido

#[test]
fn it_should_refuse_a_repeated_where_field_with_different_values() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let pairs = [("status", "assumed"), ("status", "confirmed")];

    for type_name in [Some("premise"), None] {
        let refusal = filter_refusal(&mut app, type_name, None, &pairs);

        assert_eq!(
            refusal,
            list_refusal("/where/1", FIELD_REPEATED),
            "{type_name:?}"
        );
    }
}

#[test]
fn it_should_refuse_a_repeated_text_field_without_a_type() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let pairs = [("title", "a"), ("title", "b")];

    let refusal = filter_refusal(&mut app, None, None, &pairs);

    assert_eq!(refusal, list_refusal("/where/1", FIELD_REPEATED));
}

#[test]
fn it_should_refuse_a_repeated_status_without_a_type_even_when_each_value_fits_some_type() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let pairs = [("status", "open"), ("status", "confirmed")];

    let refusal = filter_refusal(&mut app, None, None, &pairs);

    assert_eq!(refusal, list_refusal("/where/1", FIELD_REPEATED));
}

#[test]
fn it_should_refuse_a_repeated_status_of_a_work_item_even_when_one_value_is_outside_its_enum() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let pairs = [("status", "open"), ("status", "confirmed")];

    let refusal = filter_refusal(&mut app, Some("work-item"), None, &pairs);

    assert_eq!(refusal, list_refusal("/where/1", FIELD_REPEATED));
}

#[test]
fn it_should_accept_the_same_where_pair_twice() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    seed_divergences(&mut app);
    let pairs = [("kind", "missing"), ("kind", "missing")];

    let ids = filter_ids(&mut app, Some("divergence"), None, &pairs);

    assert_eq!(ids, ["divergences.d1", "divergences.d2"]);
}

// I10: --where sem --type

#[test]
fn it_should_refuse_where_without_type_on_an_unknown_field() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let refusal = filter_refusal(&mut app, None, None, &[("blokcing", "true")]);

    assert_eq!(refusal, list_refusal("/where/0", FIELD_NOT_TEXT_ANY));
}

#[test]
fn it_should_refuse_where_without_type_on_a_field_that_is_never_text() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let refusal = filter_refusal(&mut app, None, None, &[("blocking", "true")]);

    assert_eq!(refusal, list_refusal("/where/0", FIELD_NOT_TEXT_ANY));
}

#[test]
fn it_should_refuse_where_when_the_id_prefix_type_lacks_the_field() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let cases = [("checks", "kind", "missing"), ("work-items", "kind", "x")];

    for (prefix, field, value) in cases {
        let refusal = filter_refusal(&mut app, None, Some(prefix), &[(field, value)]);

        assert_eq!(
            refusal,
            list_refusal("/where/0", FIELD_NOT_TEXT_ANY),
            "{prefix}"
        );
    }
}

#[test]
fn it_should_refuse_where_fields_that_no_single_type_declares() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let cases = [
        [("title", "x"), ("kind", "missing")],
        [("outcome", "passed"), ("status", "open")],
    ];

    for pairs in cases {
        let refusal = filter_refusal(&mut app, None, None, &pairs);

        assert_eq!(
            refusal,
            list_refusal("/where/1", NO_TYPE_DECLARES_ALL),
            "{pairs:?}"
        );
    }
}

/// A união dos `enum` de `status`: tipos em ordem de nome, valores na ordem declarada por cada tipo.
const UNTYPED_STATUS_VALUES: &str = "assumed, confirmed, open, closed";

#[test]
fn it_should_refuse_where_without_type_with_a_value_outside_every_enum() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let refusal = filter_refusal(&mut app, None, None, &[("status", "confimed")]);

    assert_eq!(
        refusal,
        list_refusal(
            "/where/0",
            &format!("{VALUE_OUTSIDE_ENUM}: {UNTYPED_STATUS_VALUES}")
        )
    );
}

#[test]
fn it_should_accept_where_without_type_on_a_text_field() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    seed_divergences(&mut app);

    let ids = filter_ids(&mut app, None, None, &[("work_item", W2)]);

    assert_eq!(ids, ["divergences.d2", "divergences.d3"]);
}

#[test]
fn it_should_accept_where_without_type_on_a_status_enum_that_has_no_type() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    seed_divergences(&mut app);

    let ids = filter_ids(&mut app, None, None, &[("status", "open")]);

    assert_eq!(ids, [W1, W2]);
}

#[test]
fn it_should_accept_where_without_type_on_a_kind_enum_that_has_no_type() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    seed_divergences(&mut app);

    let ids = filter_ids(&mut app, None, None, &[("kind", "missing")]);

    assert_eq!(ids, ["divergences.d1", "divergences.d2"]);
}

#[test]
fn it_should_accept_where_fields_that_the_premise_type_declares_together() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let pairs = [("work_item", W1), ("status", "confirmed")];

    let ids = filter_ids(&mut app, None, None, &pairs);

    assert!(ids.is_empty(), "no premise is stored: {ids:?}");
}

#[test]
fn it_should_accept_where_fields_that_the_work_item_types_declare_together() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    seed_divergences(&mut app);

    let ids = filter_ids(&mut app, None, None, &[("title", "t"), ("status", "open")]);

    assert_eq!(ids, [W1, W2]);
}

#[test]
fn it_should_accept_where_on_an_id_prefix_that_fixes_the_candidate_types() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    seed_divergences(&mut app);

    let ids = filter_ids(&mut app, None, Some("work-items"), &[("status", "open")]);

    assert_eq!(ids, [W1, W2]);
}

fn paged(action: Action, limit: Option<u32>, after_seq: Option<u64>) -> Action {
    let Action::List {
        type_name,
        id_prefix,
        where_eq,
        ..
    } = action
    else {
        unreachable!("filter_action builds a list")
    };

    Action::List {
        type_name,
        id_prefix,
        limit,
        after_seq,
        where_eq,
    }
}

#[test]
fn it_should_refuse_a_limit_of_zero() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let action = paged(filter_action(None, None, &[]), Some(0), None);

    let refusal = refuse(&mut app, &action).to_json();

    assert_eq!(refusal, list_refusal("/limit", LIMIT_RULE));
}

#[test]
fn it_should_refuse_a_limit_above_the_page_maximum() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let action = paged(filter_action(None, None, &[]), Some(201), None);

    let refusal = refuse(&mut app, &action).to_json();

    assert_eq!(refusal, list_refusal("/limit", LIMIT_RULE));
}

#[test]
fn it_should_continue_a_filtered_list_after_the_given_seq() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    seed_divergences(&mut app);
    let pairs = [("kind", "missing")];
    let first = run(
        &mut app,
        &paged(
            filter_action(Some("divergence"), None, &pairs),
            Some(1),
            None,
        ),
    );
    let after = first["next_after_seq"].as_u64();
    let action = paged(
        filter_action(Some("divergence"), None, &pairs),
        Some(1),
        after,
    );

    let second = run(&mut app, &action);

    assert_eq!(item_ids(&second), ["divergences.d2"]);
}

#[test]
fn it_should_list_only_the_items_under_a_namespace_id_prefix() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    seed_divergences(&mut app);

    let ids = filter_ids(&mut app, None, Some("divergences"), &[]);

    assert_eq!(ids, ["divergences.d1", "divergences.d2", "divergences.d3"]);
}

#[test]
fn it_should_list_only_the_work_items_under_the_work_items_id_prefix() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    seed_divergences(&mut app);

    let ids = filter_ids(&mut app, None, Some("work-items"), &[]);

    assert_eq!(ids, [W1, W2]);
}

#[test]
fn it_should_list_only_the_item_of_an_exact_id_prefix() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    seed_divergences(&mut app);

    let ids = filter_ids(&mut app, None, Some("divergences.d2"), &[]);

    assert_eq!(ids, ["divergences.d2"]);
}

#[test]
fn it_should_respect_the_dot_boundary_in_id_prefix() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let items = vec![
        node_wire(
            "work-items.a",
            "work-item",
            &json!({ "title": "A", "status": "open" }),
        ),
        node_wire(
            "work-items.ab",
            "work-item",
            &json!({ "title": "AB", "status": "open" }),
        ),
    ];
    run(&mut app, &append_action(items));

    let ids = filter_ids(&mut app, None, Some("work-items.a"), &[]);

    assert_eq!(ids, ["work-items.a"]);
}

#[test]
fn it_should_accept_a_limit_of_two_hundred() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    run(
        &mut app,
        &append_action(vec![decision_wire("decisions.d1")]),
    );
    let action = paged(filter_action(None, None, &[]), Some(200), None);

    let page = run(&mut app, &action);

    assert_eq!(item_ids(&page), ["decisions.d1"]);
}

#[test]
fn it_should_paginate_list_at_fifty_nodes_per_page_by_default() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let expected: Vec<String> = (1..=50).map(|n| format!("decisions.d{n:02}")).collect();
    let first_fifty: Vec<Value> = expected.iter().map(|id| decision_wire(id)).collect();
    run(&mut app, &append_action(first_fifty));
    run(
        &mut app,
        &append_action(vec![decision_wire("decisions.d51")]),
    );

    let page = run(&mut app, &list_action(None, None, None));

    assert_eq!(item_ids(&page), expected);
    assert_eq!(page["next_after_seq"], json!(50));
}

#[test]
fn it_should_verify_a_fresh_chain() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let report = run(&mut app, &Action::Verify);

    assert_eq!(report["ok"], json!(true));
    assert_eq!(report["breaks"], json!([]));
    assert_eq!(report["total_breaks"], json!(0));
}

// Gate, atestado e fechamento

#[test]
fn it_should_evaluate_the_delivery_gate_with_the_probe_snapshot() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    open_work_item(&mut app);

    let report = run(&mut app, &gate_delivery_action());

    assert_eq!(report["gate"], json!("delivery"));
    assert_eq!(report["passed"], json!(false));
    assert!(report["chain_head"]["seq"].is_u64());
    assert!(report["chain_head"]["hash"].is_string());
}

#[test]
fn it_should_refuse_the_delivery_gate_when_the_probe_fails() {
    let fixture = Fixture::new(FakeProbe::failing());
    let mut app = fixture.open();
    open_work_item(&mut app);

    let error = refuse(&mut app, &gate_delivery_action());

    assert_eq!(error.code(), "probe-failed");
    assert_eq!(
        error.message(),
        "probe-failed at /snapshot: probe unavailable"
    );
}

#[test]
fn it_should_pass_the_delivery_gate_when_every_required_check_is_attested() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    open_work_item(&mut app);
    run(&mut app, &attest_action(RUN_TESTS, "passed", None));
    run(
        &mut app,
        &attest_action(CI_GREEN, "passed_with_warning", None),
    );

    let report = run(&mut app, &gate_delivery_action());

    let matched: Vec<&Value> = report["questions"]
        .as_array()
        .expect("the report carries questions")
        .iter()
        .filter(|question| question["kind"] == json!("occurred"))
        .map(|question| &question["matched"])
        .collect();
    assert_eq!(report["passed"], json!(true));
    assert_eq!(matched, vec![&json!(1), &json!(1)]);
}

#[test]
fn it_should_attest_a_check_at_the_probe_snapshot_with_the_derived_id() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    open_work_item(&mut app);
    let id = format!(
        "attestations.{}.{}.checks.run-tests.work-items.w1",
        "a".repeat(32),
        "a".repeat(8)
    );
    let sha = "a".repeat(40);

    let attested = run(&mut app, &attest_action(RUN_TESTS, "failed", Some("flaky")));
    let node = node_of(&mut app, &id);

    assert_eq!(
        attested["attestation"],
        json!({
            "id": id,
            "check": RUN_TESTS,
            "work_item": W1,
            "outcome": "failed",
            "ok": false,
            "snapshot": { "kind": "git-commit", "id": sha },
            "note": "flaky",
        })
    );
    assert_eq!(
        node["data"],
        json!({
            "check": RUN_TESTS,
            "work_item": W1,
            "outcome": "failed",
            "ok": false,
            "note": "flaky",
        })
    );
    assert_eq!(node["snapshot"], json!({ "kind": "git-commit", "id": sha }));
    assert_eq!(node["author"], json!({ "agent": "user", "client": "cli" }));
}

#[test]
fn it_should_refuse_to_attest_when_the_tree_is_dirty() {
    let fixture = Fixture::new(FakeProbe::dirty());
    let mut app = fixture.open();
    open_work_item(&mut app);

    let error = refuse(&mut app, &attest_action(RUN_TESTS, "passed", None));
    let attestations = run(&mut app, &list_action(Some("attestation"), None, None));

    assert_eq!(error.code(), "snapshot-dirty");
    assert_eq!(detail_paths(&error), vec!["/snapshot"]);
    assert_eq!(attestations["items"], json!([]));
}

#[test]
fn it_should_refuse_to_attest_for_a_closed_work_item() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    open_work_item(&mut app);
    run(&mut app, &attest_action(RUN_TESTS, "passed", None));
    run(&mut app, &attest_action(CI_GREEN, "passed", None));
    run(&mut app, &close_action());

    let error = refuse(&mut app, &attest_action(RUN_TESTS, "passed", None));

    assert_eq!(error.code(), "work-item-closed");
    assert_eq!(detail_paths(&error), vec!["/work_item"]);
}

#[test]
fn it_should_revise_with_the_same_outcome_and_refuse_a_different_one() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    open_work_item(&mut app);
    let first = run(&mut app, &attest_action(RUN_TESTS, "passed", None));

    let second = run(&mut app, &attest_action(RUN_TESTS, "passed", None));
    let error = refuse(&mut app, &attest_action(RUN_TESTS, "failed", None));

    assert_eq!(second["attestation"]["id"], first["attestation"]["id"]);
    assert_eq!(second["replayed"], json!(false));
    assert_eq!(error.code(), "outcome-immutable");
    assert_eq!(detail_paths(&error), vec!["/outcome"]);
}

#[test]
fn it_should_refuse_closing_a_work_item_when_the_gate_fails_without_force() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    open_work_item(&mut app);

    let error = refuse(&mut app, &close_action());
    let node = node_of(&mut app, W1);

    assert_eq!(error.code(), "close-refused");
    assert_eq!(node["data"]["status"], json!("open"));
    assert!(node["data"].get("gate").is_none());
}

#[test]
fn it_should_refuse_closing_when_the_tree_is_dirty_in_the_app() {
    let fixture = Fixture::new(FakeProbe::dirty());
    let mut app = fixture.open();
    open_work_item(&mut app);

    let error = refuse(&mut app, &close_action());
    let node = node_of(&mut app, W1);

    assert_eq!(error.code(), "snapshot-dirty");
    assert_eq!(node["data"]["status"], json!("open"));
}

#[test]
fn it_should_append_an_attestation_with_a_git_tree_snapshot_through_the_wire_format() {
    let fixture = Fixture::new(tree_probe(false));
    let mut app = fixture.open();
    open_work_item(&mut app);

    run(&mut app, &tree_attestation_action("git-tree"));
    let node = node_of(&mut app, TREE_ATTESTATION);

    assert_eq!(
        node["snapshot"],
        json!({ "kind": "git-tree", "id": TREE_A })
    );
    assert_eq!(
        node["data"],
        json!({
            "check": RUN_TESTS,
            "work_item": W1,
            "outcome": "passed",
            "ok": true,
        })
    );
}

#[test]
fn it_should_refuse_an_unknown_snapshot_kind_through_the_wire_format() {
    let fixture = Fixture::new(tree_probe(false));
    let mut app = fixture.open();
    open_work_item(&mut app);

    let error = refuse(&mut app, &tree_attestation_action("git-blob"));
    let listed = run(&mut app, &list_action(Some("attestation"), None, None));

    assert_eq!(
        error.to_json(),
        append_invalid("/items/0/snapshot/kind", "unknown kind")
    );
    assert_eq!(listed["items"], json!([]));
}

#[test]
fn it_should_still_refuse_a_git_tree_snapshot_in_the_work_item_gate() {
    let fixture = Fixture::new(tree_probe(true));
    let mut app = fixture.open();
    open_work_item(&mut app);
    run(&mut app, &attest_action(RUN_TESTS, "passed", None));
    run(&mut app, &attest_action(CI_GREEN, "passed", None));

    let error = refuse(&mut app, &close_action());
    let node = node_of(&mut app, W1);

    assert_eq!(error.code(), "INVALID_RECORD");
    assert_eq!(
        error.to_json()["error"]["details"],
        json!([{
            "code": "const",
            "message": "const",
            "path": "/items/0/body/data/gate/snapshot/kind",
        }])
    );
    assert_eq!(node["data"]["status"], json!("open"));
    assert!(node["data"].get("gate").is_none());
}

// Erros em JSON

#[test]
fn it_should_render_a_rule_error_as_json() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let error = refuse(&mut app, &append_action(vec![decision_wire("foo.bar")]));

    assert_eq!(error.to_json()["error"]["code"], json!("id-namespace"));
    assert_eq!(detail_paths(&error), vec!["/items/0/body/id"]);
}

#[test]
fn it_should_render_an_engine_error_with_its_wire_name_and_details() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let data = json!({
        "when": { "vocabulary": "closed", "event": "before-commit" },
        "blocking": true,
    });
    let item = node_wire("checks.no-how", "check", &data);

    let error = refuse(&mut app, &append_action(vec![item]));

    assert_eq!(error.to_json()["error"]["code"], json!("INVALID_RECORD"));
    assert!(!detail_paths(&error).is_empty());
}

/// Os dados do work item `W1` com o `flow` dado.
fn work_item_with_flow(flow: &str) -> Value {
    let mut data = work_item_data("Ship it");
    data["flow"] = json!(flow);

    data
}

#[test]
fn it_should_accept_a_work_item_whose_flow_is_absent_roles_or_solo_and_refuse_any_other_value() {
    let rows: [(Option<Value>, bool); 5] = [
        (None, true),
        (Some(json!("roles")), true),
        (Some(json!("solo")), true),
        (Some(Value::Null), false),
        (Some(json!("other")), false),
    ];

    for (flow, accepted) in rows {
        let fixture = Fixture::clean();
        let mut app = fixture.open();
        let mut data = work_item_data("Ship it");
        if let Some(flow) = &flow {
            data["flow"] = flow.clone();
        }
        let item = node_wire(W1, "work-item", &data);

        let outcome = app.dispatch(&Caller::cli(), &append_action(vec![item]));

        if accepted {
            assert_eq!(
                outcome.map(|response| response["records"].as_array().map(Vec::len)),
                Ok(Some(1)),
                "{flow:?}"
            );
        } else {
            let error = outcome.expect_err("the flow is refused");
            assert_eq!(
                error.to_json()["error"]["code"],
                json!("INVALID_RECORD"),
                "{flow:?}"
            );
            assert_eq!(
                detail_paths(&error),
                ["/items/0/body/data/flow"],
                "{flow:?}"
            );
        }
    }
}

#[test]
fn it_should_switch_the_flow_of_an_open_work_item_by_revision_and_keep_its_confirmed_premise() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let appended = run(
        &mut app,
        &append_action(vec![node_wire(
            W1,
            "work-item",
            &work_item_with_flow("roles"),
        )]),
    );
    let mut premise = premise_data("Use WAL", Some(W1));
    premise["status"] = json!("confirmed");
    premise["confirmed_by"] = json!({
        "by": "person:ana",
        "question": "Is this premise right?",
        "answer": "Yes, it is.",
    });
    run(
        &mut app,
        &append_action(vec![node_wire("premises.p1", "premise", &premise)]),
    );
    let confirmed_before = node_of(&mut app, "premises.p1");
    assert_eq!(confirmed_before["data"]["status"], json!("confirmed"));

    let solo = with_base(
        node_wire(W1, "work-item", &work_item_with_flow("solo")),
        &record_id_of(&appended),
    );
    run(&mut app, &append_action(vec![solo]));
    let solo = node_of(&mut app, W1);
    let roles = with_base(
        node_wire(W1, "work-item", &work_item_with_flow("roles")),
        solo["record_id"]
            .as_str()
            .expect("the node carries its record id"),
    );
    run(&mut app, &append_action(vec![roles]));
    let stored = node_of(&mut app, W1);
    let confirmed_after = node_of(&mut app, "premises.p1");

    assert_eq!(solo["data"]["flow"], json!("solo"));
    assert_eq!(stored["data"]["flow"], json!("roles"));
    assert_eq!(stored["data"]["status"], json!("open"));
    assert_eq!(confirmed_after, confirmed_before);
}

#[test]
fn it_should_refuse_a_pull_request_with_an_unknown_strategy() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let mut data = pull_request_data("Ship it");
    data["strategy"] = json!("fast-forward");
    let item = node_wire("work-items.pr-7", "pull-request", &data);

    let error = refuse(&mut app, &append_action(vec![item]));

    assert_eq!(
        error.to_json(),
        json!({
            "error": {
                "code": "INVALID_RECORD",
                "message": "record content is invalid",
                "details": [{
                    "path": "/items/0/body/data/strategy",
                    "code": "enum",
                    "message": "enum",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_a_pull_request_with_a_short_merge_commit() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let mut data = pull_request_data("Ship it");
    data["merge_commit"] = json!("abc");
    let item = node_wire("work-items.pr-7", "pull-request", &data);

    let error = refuse(&mut app, &append_action(vec![item]));

    assert_eq!(
        error.to_json(),
        json!({
            "error": {
                "code": "INVALID_RECORD",
                "message": "record content is invalid",
                "details": [{
                    "path": "/items/0/body/data/merge_commit",
                    "code": "min-length",
                    "message": "min length",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_an_unknown_node_type_with_type_not_found() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let item = node_wire("unknown.x", "unknown-type", &json!({}));

    let error = refuse(&mut app, &append_action(vec![item]));

    assert_eq!(
        error.to_json(),
        json!({
            "error": {
                "code": "TYPE_NOT_FOUND",
                "message": "node type is not in the catalog",
                "details": [{
                    "path": "/items/0/body/type",
                    "code": "type-not-found",
                    "message": "node type is not in the catalog",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_an_unknown_relation_type_with_relation_type_not_found() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    run(
        &mut app,
        &append_action(vec![
            decision_wire(USE_WAL),
            decision_wire("decisions.other"),
        ]),
    );

    let error = refuse(
        &mut app,
        &append_action(vec![relation_wire(
            "unknown-rel",
            USE_WAL,
            "decisions.other",
        )]),
    );

    assert_eq!(
        error.to_json(),
        json!({
            "error": {
                "code": "RELATION_TYPE_NOT_FOUND",
                "message": "relation type is not in the catalog",
                "details": [{
                    "path": "/items/0/body/relation_type",
                    "code": "relation-type-not-found",
                    "message": "relation type is not in the catalog",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_a_write_after_tampering_the_tail_with_chain_broken() {
    let fixture = Fixture::clean();
    {
        let mut app = fixture.open();
        let data = decision_data("TAMPERTARGET1234", None);
        run(
            &mut app,
            &append_action(vec![node_wire(USE_WAL, "decision", &data)]),
        );
    }
    replace_db_bytes(
        &fixture.raw.db_path(),
        b"TAMPERTARGET1234",
        b"TAMPERTARGET9999",
    );
    let mut app = fixture.open();

    let error = refuse(
        &mut app,
        &append_action(vec![decision_wire("decisions.other")]),
    );

    assert_eq!(error.code(), "CHAIN_BROKEN");
}

#[test]
fn it_should_refuse_listing_a_record_with_an_unreadable_body_as_internal() {
    let fixture = Fixture::clean();
    {
        let mut app = fixture.open();
        run(&mut app, &append_action(vec![decision_wire(USE_WAL)]));
    }
    replace_db_bytes(&fixture.raw.db_path(), b"\"author\"", b"\"xxxxxx\"");
    let mut app = fixture.open();

    let error = refuse(&mut app, &list_action(None, None, None));

    assert_eq!(error.code(), "INTERNAL");
}

#[test]
fn it_should_report_tenant_not_found_when_reading_the_chain_head_of_an_unknown_tenant() {
    let fixture = Fixture::clean();
    let mut omhl = fixture.omhl();

    let error = omhl
        .chain_head(&acme())
        .expect_err("reading an uninitialized tenant is refused");

    assert_eq!(error.to_string(), "TENANT_NOT_FOUND: unknown tenant");
}

#[test]
fn it_should_refuse_owner_override_under_claude_code_before_reading_stdin() {
    struct PanicReader;

    impl Read for PanicReader {
        fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
            panic!("stdin must not be read");
        }
    }

    let project = Project::new("acme");
    let env = Env {
        xdg_data_home: Some(project.xdg().as_os_str()),
        home: None,
        git_index_file: None,
        parent_pid: 1,
        claude_code: true,
        role: None,
        plugin_root: None,
        claude: Default::default(),
        session: None,
        gh_repo: None,
    };
    let argv = [
        "omhl",
        "--project-dir",
        project.dir().to_str().expect("utf8 path"),
        "--format",
        "json",
        "append",
        "--owner-override",
    ]
    .into_iter()
    .map(OsString::from);
    let (mut out, mut err) = (Vec::new(), Vec::new());

    cli::run(argv, &mut PanicReader, &mut out, &mut err, &env);

    let parsed = cli_error_json(&out, &err);
    assert_eq!(
        parsed,
        json!({
            "error": {
                "code": "owner-override",
                "message": "--owner-override is for the owner, outside Claude Code; do not pass it in a command",
                "details": [],
            }
        })
    );
    assert!(!project.db_path().exists());
}

#[test]
fn it_should_refuse_append_stdin_above_one_mib_through_the_cli() {
    let project = Project::new("acme");
    let oversized = " ".repeat(1_048_576 + 1);

    let output = run_inproc(&project, &["--format", "json", "append"], &oversized);

    let parsed = cli_error_json(output.stdout.as_bytes(), output.stderr.as_bytes());
    assert_eq!(parsed["error"]["code"], json!("input-too-large"));
}

#[test]
fn it_should_refuse_non_utf8_append_stdin_through_the_cli() {
    let project = Project::new("acme");
    let env = Env {
        xdg_data_home: Some(project.xdg().as_os_str()),
        home: None,
        git_index_file: None,
        parent_pid: 1,
        claude_code: false,
        role: None,
        plugin_root: None,
        claude: Default::default(),
        session: None,
        gh_repo: None,
    };
    let argv = [
        "omhl",
        "--project-dir",
        project.dir().to_str().expect("utf8 path"),
        "--format",
        "json",
        "append",
    ]
    .into_iter()
    .map(OsString::from);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut bytes = &[0xff_u8, 0xfe][..];

    cli::run(argv, &mut bytes, &mut out, &mut err, &env);

    let parsed = cli_error_json(&out, &err);
    assert_eq!(
        parsed,
        json!({
            "error": {
                "code": "input-not-utf8",
                "message": "input is not valid UTF-8",
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_refuse_deeply_nested_append_json_through_the_cli() {
    let project = Project::new("acme");
    let deep = "[".repeat(130);

    let output = run_inproc(&project, &["--format", "json", "append"], &deep);

    let parsed = cli_error_json(output.stdout.as_bytes(), output.stderr.as_bytes());
    assert_eq!(
        parsed,
        json!({
            "error": {
                "code": "input-too-deep",
                "message": "input is nested too deeply",
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_report_invalid_json_position_without_echoing_input_through_the_cli() {
    let project = Project::new("acme");
    let text = r#"{"a": SENTINEL_VALUE}"#;

    let output = run_inproc(&project, &["--format", "json", "append"], text);

    let parsed = cli_error_json(output.stdout.as_bytes(), output.stderr.as_bytes());
    let message = parsed["error"]["message"]
        .as_str()
        .expect("error message is text");
    assert_eq!(parsed["error"]["code"], json!("input-invalid-json"));
    assert!(
        message.starts_with("input is not valid JSON at line 1 column "),
        "unexpected message: {message}"
    );
    assert!(!output.stderr.contains("SENTINEL_VALUE"));
}

#[test]
fn it_should_print_the_record_count_header_for_append_in_default_format() {
    let project = Project::new("acme");
    let body = json!({
        "items": [
            decision_wire("decisions.a"),
            decision_wire("decisions.b"),
        ]
    })
    .to_string();

    let output = run_inproc(&project, &["append"], &body);

    assert_eq!(output.stderr, "");
    assert_eq!(output.stdout.lines().next(), Some("✔ append · 2 records"));
}

#[test]
fn it_should_mark_the_append_header_replayed_when_the_key_already_wrote() {
    let project = Project::new("acme");
    let body = json!({
        "key": "k1",
        "items": [decision_wire(USE_WAL)],
    })
    .to_string();
    run_inproc(&project, &["append"], &body);

    let replayed = run_inproc(&project, &["append"], &body);

    assert_eq!(replayed.stderr, "");
    assert_eq!(
        replayed.stdout.lines().next(),
        Some("✔ append · 1 record · replayed")
    );
}

#[test]
fn it_should_keep_the_append_json_bytes_except_replayed_when_replaying() {
    let project = Project::new("acme");
    let body = json!({
        "key": "k1",
        "items": [decision_wire(USE_WAL)],
    })
    .to_string();
    let first = run_inproc(&project, &["--format", "json", "append"], &body);

    let second = run_inproc(&project, &["--format", "json", "append"], &body);

    assert_eq!(second.stderr, "");
    assert!(first.stdout.contains("\"replayed\":false"));
    assert_eq!(
        second.stdout,
        first
            .stdout
            .replacen("\"replayed\":false", "\"replayed\":true", 1)
    );
}

#[test]
fn it_should_replace_the_storage_error_message() {
    let fixture = Fixture::clean();
    fs::write(fixture.raw.db_path(), [b'x'; 100]).expect("the garbage file is written");

    let error = fixture.open_error();

    let dir = fixture.raw.dir.path().display().to_string();
    assert_eq!(error.code(), "STORE_ERROR");
    assert_eq!(error.message(), "storage error; run the command again");
    assert!(!error.to_json().to_string().contains(&dir));
}

// Trava de escrita e tentativas

#[test]
fn it_should_report_busy_after_the_retries_with_the_run_again_message() {
    let fixture = Fixture::clean();
    let retry = RetryPolicy {
        busy_timeout: Duration::from_millis(50),
        pauses: vec![Duration::from_millis(100), Duration::from_millis(200)],
    };
    let mut app = fixture.open_with(&retry);

    let (error, elapsed) = with_write_lock(&fixture.raw.config(), &acme(), |_release| {
        let started = Instant::now();
        let error = refuse(&mut app, &append_action(vec![decision_wire(USE_WAL)]));

        (error, started.elapsed())
    });

    assert_eq!(error.code(), "BUSY");
    assert_eq!(error.message(), BUSY_MESSAGE);
    assert!(elapsed >= Duration::from_millis(300), "elapsed {elapsed:?}");
}

#[test]
fn it_should_succeed_when_the_lock_is_released_during_the_retries() {
    let fixture = Fixture::clean();
    let retry = RetryPolicy {
        busy_timeout: Duration::from_millis(50),
        pauses: vec![Duration::from_millis(150), Duration::from_millis(300)],
    };
    {
        // o tenant nasce antes: criá-lo leria o `AttemptClock` sem ninguém para responder
        let _created = fixture.open();
    }
    let (clock, attempts) = AttemptClock::new();
    let deps = OmhlDeps {
        clock: &clock,
        ..fixture.deps()
    };
    let mut app = App::open(&fixture.raw.db_path(), &acme(), deps, &retry)
        .unwrap_or_else(|error| panic!("the app opens: {error}"));

    let result = with_write_lock_until_attempt(&fixture.raw.config(), &acme(), attempts, 2, || {
        app.dispatch(&Caller::cli(), &append_action(vec![decision_wire(USE_WAL)]))
    });

    assert!(result.is_ok());
}

#[test]
fn it_should_read_while_another_connection_holds_the_write_lock() {
    let fixture = Fixture::clean();
    {
        let _created = fixture.open();
    }

    let (opened, listed, got) = with_write_lock(&fixture.raw.config(), &acme(), |_release| {
        match fixture.try_open(&no_retry()) {
            Ok(mut app) => (
                true,
                app.dispatch(&Caller::cli(), &list_action(None, None, None))
                    .is_ok(),
                app.dispatch(&Caller::cli(), &get_action(USE_WAL)).is_ok(),
            ),
            Err(_) => (false, false, false),
        }
    });

    assert_eq!((opened, listed, got), (true, true, true));
}

#[test]
fn it_should_create_the_missing_tenant_on_open() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();

    let listed = run(&mut app, &list_action(None, None, None));
    let report = run(&mut app, &Action::Verify);

    assert_eq!(listed, json!({ "items": [] }));
    assert_eq!(report["ok"], json!(true));
}

// Runtime

#[test]
fn it_should_report_no_marker_when_discovering_outside_a_project() {
    let dir = TempDir::new().expect("temp dir");
    let xdg = TempDir::new().expect("temp dir");
    assert!(
        dir.path()
            .ancestors()
            .all(|parent| !parent.join(".omhl.toml").exists()),
        "an ancestor of the temp dir holds a .omhl.toml marker"
    );
    let env = Env {
        xdg_data_home: Some(xdg.path().as_os_str()),
        home: None,
        git_index_file: None,
        parent_pid: 1,
        claude_code: false,
        role: None,
        plugin_root: None,
        claude: Default::default(),
        session: None,
        gh_repo: None,
    };

    let error = match Runtime::discover(dir.path(), None, &env) {
        Ok(_) => panic!("discovery must fail without a marker"),
        Err(error) => error,
    };

    let created = fs::read_dir(xdg.path()).expect("data dir is read").count();
    assert_eq!(error.code(), "no-marker");
    assert_eq!(created, 0);
}

#[test]
fn it_should_open_the_database_from_the_environment_default() {
    let project = Project::new("acme");
    let env = Env {
        xdg_data_home: Some(project.xdg().as_os_str()),
        home: None,
        git_index_file: None,
        parent_pid: 1,
        claude_code: false,
        role: None,
        plugin_root: None,
        claude: Default::default(),
        session: None,
        gh_repo: None,
    };
    let runtime = match Runtime::discover(project.dir(), None, &env) {
        Ok(runtime) => runtime,
        Err(error) => panic!("discovery works: {error}"),
    };
    let mut app = match runtime.app() {
        Ok(app) => app,
        Err(error) => panic!("the app opens: {error}"),
    };

    let listed = app.dispatch(&Caller::cli(), &list_action(None, None, None));

    assert!(listed.is_ok());
    assert!(project.db_path().exists());
}

// Render

#[test]
fn it_should_render_the_action_with_project_nodes_and_the_native_after_relation() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let lint = node_wire(
        "checks.lint",
        "check",
        &check_data("before-commit", "run lint", true),
    );
    run(&mut app, &append_action(vec![lint]));

    let rendered = run(&mut app, &Action::Render);

    let text = rendered["text"].as_str().expect("the render carries text");
    assert!(text.contains("### checks.lint"));
    assert!(text.contains(
        "### checks.ci-green-before-merge\n- event: before-merge\n- blocking: true\n- after: checks.run-tests\n"
    ));
    assert_eq!(rendered["omitted"], json!(0));
}

#[test]
fn it_should_read_every_page_of_nodes_for_the_render_action() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    let ids: Vec<String> = (1..=60).map(|n| format!("guidelines.g{n:02}")).collect();
    let items: Vec<Value> = ids
        .iter()
        .enumerate()
        .map(|(index, id)| {
            let data = json!({
                "text": format!("rule {:02}", index + 1),
                "kind": "business",
                "confirmed_by": { "by": "person:tester", "question": "Adopt it?", "answer": "Yes." },
            });

            node_wire(id, "guideline", &data)
        })
        .collect();
    for batch in items.chunks(50) {
        run(&mut app, &append_action(batch.to_vec()));
    }

    let rendered = run(&mut app, &Action::Render);

    let text = rendered["text"].as_str().expect("the render carries text");
    let missing: Vec<&String> = ids
        .iter()
        .filter(|id| !text.contains(id.as_str()))
        .collect();
    assert!(missing.is_empty(), "missing from the render: {missing:?}");
    assert_eq!(rendered["omitted"], json!(0));
}

#[test]
fn it_should_never_render_work_items_or_attestations() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    open_work_item(&mut app);
    run(&mut app, &attest_action(RUN_TESTS, "passed", None));

    let rendered = run(&mut app, &Action::Render);

    let text = rendered["text"].as_str().expect("the render carries text");
    assert_eq!(
        (text.contains(W1), text.contains("attestations.")),
        (false, false)
    );
}

#[test]
fn it_should_omit_tail_nodes_with_a_notice_when_render_exceeds_the_budget() {
    let fixture = Fixture::clean();
    let empty_native = FakeNative::enabling(&[]);
    let mut app = fixture.open().with_native_resolver(&empty_native);
    open_work_item(&mut app);
    let long_text = "x".repeat(450);
    let decisions: Vec<Value> = (1..=17)
        .map(|n| {
            node_wire(
                &format!("decisions.d{n:02}"),
                "decision",
                &decision_data(&long_text, None),
            )
        })
        .collect();
    run(&mut app, &append_action(decisions));
    run(
        &mut app,
        &append_action(vec![
            node_wire(
                "premises.main",
                "premise",
                &json!({
                    "text": "Main.",
                    "status": "assumed",
                    "kind": "technical",
                    "work_item": W1,
                }),
            ),
            node_wire(
                "premises.late",
                "premise",
                &json!({
                    "text": "x".repeat(500),
                    "status": "assumed",
                    "kind": "business",
                    "origin": "late",
                    "work_item": W1,
                }),
            ),
        ]),
    );

    let rendered = run(&mut app, &Action::Render);

    let text = rendered["text"].as_str().expect("the render carries text");
    assert_eq!(rendered["omitted"], json!(1));
    assert!(
        text.ends_with("\n\n[1 more nodes omitted for size; run `omhl list` to read them]\n"),
        "{text}"
    );
    assert!(text.contains("### premises.main\n"), "{text}");
    assert!(!text.contains("### premises.late"), "{text}");
}

fn run_broken_verify(format: &str) -> (ExitCode, String, String) {
    let project = support::project::Project::new("acme");
    let body = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": USE_WAL,
                "type": "decision",
                "data": decision_data("TAMPERTARGET1234", None),
            }
        }]
    })
    .to_string();
    run_inproc(&project, &["append"], &body);
    replace_db_bytes(&project.db_path(), b"TAMPERTARGET1234", b"TAMPERTARGET9999");
    let env = Env {
        xdg_data_home: Some(project.xdg().as_os_str()),
        home: None,
        git_index_file: None,
        parent_pid: 1,
        claude_code: false,
        role: None,
        plugin_root: None,
        claude: Default::default(),
        session: None,
        gh_repo: None,
    };
    let argv = [
        "omhl",
        "--project-dir",
        project.dir().to_str().expect("utf8 path"),
        "--format",
        format,
        "verify",
    ]
    .into_iter()
    .map(OsString::from);
    let (mut out, mut err) = (Vec::new(), Vec::new());

    let code = cli::run(argv, &mut "".as_bytes(), &mut out, &mut err, &env);

    (
        code,
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
    )
}

#[test]
fn it_should_report_a_broken_chain_on_stdout_and_exit_one_in_agent_verify() {
    let (code, out, err) = run_broken_verify("agent");

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(err, "");
    assert_eq!(
        out,
        "✘ verify · chain broken · 1 record · 1 break
  - hash-mismatch · seq 1
Next: write nothing to the database and trust no attestation; tell the owner the reason and seq of the first break.
"
    );
}

#[test]
fn it_should_report_a_broken_chain_on_stdout_and_exit_one_in_human_verify() {
    let (code, out, err) = run_broken_verify("human");

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(err, "");
    assert_eq!(
        out,
        "✘ verify · chain broken · 1 record · 1 break

  - hash-mismatch · seq 1

Next: write nothing to the database and trust no attestation; tell the owner the reason and seq of the first break.
"
    );
}

#[test]
fn it_should_report_a_broken_chain_on_stdout_and_exit_one_in_json_verify() {
    let (code, out, err) = run_broken_verify("json");

    let parsed: Value = serde_json::from_str(&out).expect("verify prints valid JSON");
    assert_eq!(code, ExitCode::from(1));
    assert_eq!(err, "");
    assert_eq!(out.lines().count(), 1);
    assert!(parsed["chain_head"].is_string(), "{parsed}");
    assert_eq!(
        parsed,
        json!({
            "ok": false,
            "total_records": 1,
            "chain_head": parsed["chain_head"],
            "breaks": [{ "reason": "hash-mismatch", "seq": 1 }],
            "total_breaks": 1,
        })
    );
}

#[test]
fn it_should_keep_the_render_unchanged_when_a_work_item_is_abandoned() {
    let fixture =
        Fixture::new(FakeProbe::clean(snap('a')).with_head_facts(support::wi_head_facts()));
    let mut app = fixture.open();
    open_work_item(&mut app);
    let before = run(&mut app, &Action::Render);
    run(
        &mut app,
        &Action::Abandon {
            work_item: W1.to_owned(),
            reason: "superseded".to_owned(),
            note: "Replaced by a newer work item.".to_owned(),
        },
    );

    let after = run(&mut app, &Action::Render);

    assert_eq!(after, before);
}

#[test]
fn it_should_never_render_pull_requests_gaps_or_divergences() {
    let fixture = Fixture::clean();
    let mut app = fixture.open();
    seed_divergences(&mut app);
    run(
        &mut app,
        &append_action(vec![
            node_wire("work-items.pr1", "pull-request", &pull_request_data("PR")),
            node_wire(
                "gaps.g1",
                "gap",
                &json!({
                    "question": "Which rule?",
                    "context": "Need a rule.",
                    "work_item": W1,
                    "kind": "business",
                }),
            ),
        ]),
    );

    let rendered = run(&mut app, &Action::Render);

    let text = rendered["text"].as_str().expect("the render carries text");
    assert_eq!(
        (
            text.contains("work-items.pr1"),
            text.contains("gaps.g1"),
            text.contains("divergences.d1"),
        ),
        (false, false, false)
    );
}
