use std::path::PathBuf;

use crate::support;

use hexcore::{
    AppendItem, Catalog, Config, ErrorCode, IdGenerator, NodeHistory, PendingMove, Policy,
    RelationHistory, RelationTypeDef, TypeDef, TypeName, Version,
};
use serde_json::json;
use support::tamper::Tamper;
use support::{
    Harness, append_one, assert_refusal, node, relation, request, retire, revise, rty, sid, tenant,
    ty,
};

const V1_0: Version = Version { major: 1, minor: 0 };
const V1_1: Version = Version { major: 1, minor: 1 };
const V2_0: Version = Version { major: 2, minor: 0 };
const BATCH_LIMIT: usize = 2;

fn rule(name: &str, required: &[&str]) -> TypeDef {
    TypeDef {
        name: ty(name),
        schema: json!({"type": "object", "required": required}),
        requires_snapshot: false,
        equivalent: None,
    }
}

fn history(policy: Policy, versions: Vec<(Version, TypeDef)>) -> NodeHistory {
    NodeHistory { policy, versions }
}

fn plain(name: &str) -> NodeHistory {
    history(Policy::Grows, vec![(V1_0, rule(name, &[]))])
}

fn catalog(nodes: Vec<NodeHistory>) -> Catalog {
    Catalog::with_history(nodes, Vec::new()).expect("the history is accepted")
}

/// `gate` que anda junto, na 1.0 ou também na 2.0 (que exige `owner`), ao lado de `note`.
fn gates(broken: bool) -> Catalog {
    let mut versions = vec![(V1_0, rule("strict-note", &[]))];
    if broken {
        versions.push((V2_0, rule("strict-note", &["owner"])));
    }

    catalog(vec![
        plain("note"),
        history(Policy::MovesTogether, versions),
    ])
}

fn gate(id: &str) -> AppendItem {
    node(id, "strict-note", json!({}))
}

fn moved_gate(id: &str) -> AppendItem {
    node(id, "strict-note", json!({"owner": "me"}))
}

fn small_batches(harness: &Harness) -> Config {
    let mut config = harness.config();
    config.limits.batch_items = BATCH_LIMIT;

    config
}

fn head_seq(harness: &Harness) -> u64 {
    harness
        .open()
        .chain_head(&tenant("acme"))
        .expect("chain head")
        .seq
}

/// `a.one` e `a.two` vêm de antes das versões, `a.three` é gravado na 1.0. Devolve a troca de
/// cada um, na ordem dos ids dados.
fn three_gates(harness: &Harness) -> [AppendItem; 3] {
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/git_references_only.dbfix");
    std::fs::copy(fixture, harness.db_path()).expect("fixture is copied");
    // Os ids sequenciais recomeçariam nos que o banco já tem.
    for _ in 0..100 {
        harness.ids.next();
    }
    let mut older = harness.open_with(&harness.config(), gates(false));
    append_one(&mut older, gate("a.three"));

    ["a.one", "a.two", "a.three"].map(|id| {
        let view = older
            .get(&tenant("acme"), &sid(id))
            .expect("the record is read")
            .expect("the record exists");
        revise(moved_gate(id), &view.record_id)
    })
}

#[test]
fn it_should_write_a_move_larger_than_the_batch_limit_whole() {
    let harness = Harness::new();
    let moves = three_gates(&harness);
    let mut newer = harness.open_with(&small_batches(&harness), gates(true));
    let acme = tenant("acme");
    let mut pending = newer.pending_moves(&acme).unwrap();
    pending
        .iter_mut()
        .for_each(|found| found.records.sort_by_key(|id| id.as_str().to_owned()));

    let outcome = newer
        .append(&request("acme", None, moves.to_vec()))
        .unwrap();

    let versions = ["a.one", "a.two", "a.three"]
        .map(|id| newer.get(&acme, &sid(id)).unwrap().unwrap().version);
    let expected = PendingMove {
        type_name: ty("strict-note"),
        version: V2_0,
        records: vec![sid("a.one"), sid("a.three"), sid("a.two")],
    };
    assert_eq!(pending, [expected]);
    assert_eq!(outcome.records.len(), 3);
    assert_eq!(versions, [Some(V2_0); 3]);
    assert_eq!(newer.pending_moves(&acme).unwrap(), []);
}

#[test]
fn it_should_write_nothing_and_list_the_record_a_move_leaves_out() {
    let harness = Harness::new();
    let [one, _, three] = three_gates(&harness);
    let head = head_seq(&harness);
    let mut newer = harness.open_with(&harness.config(), gates(true));

    let error = newer
        .append(&request("acme", None, vec![one, three]))
        .unwrap_err();

    assert_refusal(
        &error,
        ErrorCode::InvalidRecord,
        "move-incomplete",
        "/items/0/body",
    );
    assert!(error.message.contains("a.two"), "{}", error.message);
    assert!(!error.message.contains("a.one"), "{}", error.message);
    assert_eq!(head_seq(&harness), head);
}

#[test]
fn it_should_refuse_a_move_above_the_batch_limit_that_carries_a_key() {
    let harness = Harness::new();
    let moves = three_gates(&harness);
    let head = head_seq(&harness);
    let mut newer = harness.open_with(&small_batches(&harness), gates(true));

    let error = newer
        .append(&request("acme", Some("move"), moves.to_vec()))
        .unwrap_err();

    assert_refusal(&error, ErrorCode::InvalidInput, "move-takes-no-key", "/key");
    assert_eq!(head_seq(&harness), head);
}

#[test]
fn it_should_write_other_types_and_retire_the_moving_one_while_a_move_is_pending() {
    let harness = Harness::new();
    three_gates(&harness);
    let mut newer = harness.open_with(&harness.config(), gates(true));
    let acme = tenant("acme");
    let base = newer.get(&acme, &sid("a.one")).unwrap().unwrap().record_id;

    append_one(&mut newer, node("n.one", "note", json!({})));
    append_one(&mut newer, retire("a.one", &base));
    let error = newer
        .append(&request("acme", None, vec![moved_gate("a.four")]))
        .unwrap_err();

    assert_refusal(
        &error,
        ErrorCode::InvalidRecord,
        "move-incomplete",
        "/items/0/body",
    );
}

#[test]
fn it_should_store_the_breaking_version_on_the_first_write_without_records_in_force() {
    let harness = Harness::new();
    let mut newer = harness.open_acme_with(&harness.config(), gates(true));
    let acme = tenant("acme");

    append_one(&mut newer, moved_gate("a.one"));

    let view = newer.get(&acme, &sid("a.one")).unwrap().unwrap();
    assert_eq!(view.version, Some(V2_0));
    assert_eq!(newer.pending_moves(&acme).unwrap(), []);
}

#[test]
fn it_should_refuse_every_type_when_an_unreadable_newer_version_is_stored() {
    let harness = Harness::new();
    let mut newer = harness.open_acme_with(&harness.config(), gates(true));
    let base = append_one(&mut newer, moved_gate("a.one"));
    drop(newer);
    let tampered = Tamper::open(&harness.db_path()).execute(
        "UPDATE records SET body = replace(body, '\"schema\":', '\"surprise\":1,\"schema\":') \
         WHERE type = 'type-definition' AND lineage_key LIKE '%strict-note' \
         AND body LIKE '%\"2.0\"%'",
        &[],
    );
    let mut older = harness.open_with(&harness.config(), gates(false));
    let acme = tenant("acme");

    let error = older
        .append(&request(
            "acme",
            None,
            vec![node("n.one", "note", json!({}))],
        ))
        .unwrap_err();

    assert_eq!(tampered, 1);
    assert_refusal(
        &error,
        ErrorCode::InvalidRecord,
        "newer-program-required",
        "/items/0/body",
    );
    assert!(older.get(&acme, &sid("a.one")).unwrap().is_some());
    append_one(&mut older, retire("a.one", &base));
}

#[test]
fn it_should_refuse_a_major_step_of_a_type_that_only_grows_and_write_nothing() {
    let harness = Harness::new();
    let grown = || {
        history(
            Policy::Grows,
            vec![(V1_0, rule("note", &[])), (V2_0, rule("note", &["owner"]))],
        )
    };
    let mut older = harness.open_acme_with(&harness.config(), catalog(vec![plain("note")]));
    append_one(&mut older, node("a.one", "note", json!({})));
    drop(older);
    let head = head_seq(&harness);
    let mut newer = harness.open_with(&harness.config(), catalog(vec![grown()]));

    let error = newer
        .append(&request(
            "acme",
            None,
            vec![node("a.two", "note", json!({"owner": "me"}))],
        ))
        .unwrap_err();

    assert_refusal(
        &error,
        ErrorCode::InvalidSchema,
        "breaking-version-not-allowed",
        "/types/note",
    );
    assert_eq!(head_seq(&harness), head);
}

#[test]
fn it_should_refuse_a_later_version_that_changes_a_grows_forever_policy() {
    for (next, policy) in [
        (V1_1, Policy::Grows),
        (V2_0, Policy::Grows),
        (V2_0, Policy::MovesTogether),
    ] {
        let harness = Harness::new();
        let first = history(Policy::GrowsForever, vec![(V1_0, rule("note", &[]))]);
        let mut older = harness.open_acme_with(&harness.config(), catalog(vec![first]));
        append_one(&mut older, node("a.one", "note", json!({})));
        drop(older);
        let head = head_seq(&harness);
        let changed = history(
            policy,
            vec![(V1_0, rule("note", &[])), (next, rule("note", &["owner"]))],
        );
        let mut newer = harness.open_with(&harness.config(), catalog(vec![changed]));

        let error = newer
            .append(&request(
                "acme",
                None,
                vec![node("a.two", "note", json!({"owner": "me"}))],
            ))
            .unwrap_err();

        assert_refusal(
            &error,
            ErrorCode::InvalidSchema,
            "policy-cannot-change",
            "/types/note",
        );
        assert_eq!(head_seq(&harness), head, "{next:?}");
    }
}

fn owns(from: &[&str]) -> RelationTypeDef {
    let names = |list: &[&str]| -> Vec<TypeName> { list.iter().map(|name| ty(name)).collect() };

    RelationTypeDef {
        name: rty("owned-by"),
        from: Some(names(from)),
        to: Some(names(&["note"])),
        acyclic: false,
        equivalent: None,
    }
}

fn ownership(policy: Policy, versions: Vec<(Version, RelationTypeDef)>) -> Catalog {
    Catalog::with_history(
        vec![plain("note"), plain("task")],
        vec![RelationHistory { policy, versions }],
    )
    .expect("the history is accepted")
}

#[test]
fn it_should_let_the_older_program_link_an_endpoint_type_added_by_a_newer_one() {
    let harness = Harness::new();
    let grown = ownership(
        Policy::Grows,
        vec![(V1_0, owns(&["task"])), (V1_1, owns(&["task", "note"]))],
    );
    let mut newer = harness.open_acme_with(&harness.config(), grown);
    append_one(&mut newer, node("a.one", "note", json!({})));
    append_one(&mut newer, node("a.two", "note", json!({})));
    drop(newer);
    let first = ownership(Policy::Grows, vec![(V1_0, owns(&["task"]))]);
    let mut older = harness.open_with(&harness.config(), first);

    let outcome = older
        .append(&request(
            "acme",
            None,
            vec![relation("owned-by", "a.one", "a.two")],
        ))
        .unwrap();

    assert_eq!(outcome.records.len(), 1);
}

#[test]
fn it_should_refuse_a_relation_type_that_moves_together() {
    let history = RelationHistory {
        policy: Policy::MovesTogether,
        versions: vec![(V1_0, owns(&["note"]))],
    };

    let error = Catalog::with_history(vec![plain("note")], vec![history])
        .map(drop)
        .unwrap_err();

    assert_refusal(
        &error,
        ErrorCode::InvalidSchema,
        "policy-not-allowed",
        "/relations/owned-by",
    );
}
