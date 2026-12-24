use std::path::PathBuf;
use std::time::Duration;

use crate::support;

use hexcore::{
    AppendItem, Catalog, Config, ErrorCode, IdGenerator, NodeHistory, Policy, RelationHistory,
    RelationTypeDef, TypeDef, Version,
};
use serde_json::{Value, json};
use support::catalog::{note_history, reference_catalog};
use support::tamper::{InsertRow, Raw};
use support::{
    DEFINITIONS, Harness, all, append_one, assert_refusal, node, node_lineage, page, relation,
    relation_lineage, request, retire, retire_relation, revise, rty, sid, tenant, ty,
};

const DEFINITION: &str = "type-definition";
const FULL_BATCH: u64 = 50;
const EARLIER_RULE: &str = "1111111111111111111111111111111111111111111111111111111111111111";

const V1_0: Version = Version { major: 1, minor: 0 };
const V1_1: Version = Version { major: 1, minor: 1 };

/// Ids e versões das definições, na ordem em que foram gravadas.
fn stored_definitions(harness: &Harness, catalog: Catalog, project: &str) -> Vec<String> {
    let mut found = Vec::new();
    harness
        .open_with(&harness.config(), catalog)
        .scan_records(&tenant(project), |record| {
            if record.type_name.as_str() == DEFINITION {
                let data = record.data.expect("a definition has data");
                let name = data["name"].as_str().expect("name");
                let version = data["version"].as_str().expect("version");
                found.push(format!("{name} {version}"));
            }
        })
        .expect("the scan runs");

    found
}

fn head_seq(harness: &Harness) -> u64 {
    harness
        .open()
        .chain_head(&tenant("acme"))
        .expect("chain head")
        .seq
}

/// `def_hash` do record de `seq` do tenant `acme`.
fn def_hash_at(harness: &Harness, seq: u64) -> String {
    Raw::open(&harness.db_path())
        .record_row("acme", i64::try_from(seq).expect("seq fits"))
        .1
}

#[test]
fn it_should_store_every_type_at_1_0_with_the_program_fingerprint_on_the_first_write() {
    let harness = Harness::new();
    let catalog = reference_catalog();
    let mut hexcore = harness.open_acme();

    append_one(&mut hexcore, node("a.one", "note", json!({})));

    let node_types = ["note", "strict-note", "task"].map(|name| {
        let hash = catalog.type_hash(&ty(name)).expect("type exists");
        (format!("type-definitions.{name}"), name, "node", hash)
    });
    let relation_types = ["after", "owned-by"].map(|name| {
        let hash = catalog.relation_type_hash(&rty(name)).expect("type exists");
        (
            format!("relation-definitions.{name}"),
            name,
            "relation",
            hash,
        )
    });
    for (id, name, kind, hash) in node_types.into_iter().chain(relation_types) {
        let view = hexcore
            .get(&tenant("acme"), &sid(&id))
            .unwrap()
            .expect("the definition is stored");
        let stored = json!({
            "name": view.data["name"],
            "kind": view.data["kind"],
            "version": view.data["version"],
            "policy": view.data["policy"],
            "def_hash": view.data["def_hash"],
        });
        let expected = json!({
            "name": name,
            "kind": kind,
            "version": "1.0",
            "policy": "grows",
            "def_hash": hash.as_str(),
        });
        assert_eq!(view.type_name.as_str(), DEFINITION, "{id}");
        assert_eq!(stored, expected, "{id}");
    }
}

#[test]
fn it_should_store_node_types_before_relation_types_by_name() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();

    append_one(&mut hexcore, node("a.one", "note", json!({})));

    drop(hexcore);
    assert_eq!(
        stored_definitions(&harness, reference_catalog(), "acme"),
        [
            "note 1.0",
            "strict-note 1.0",
            "task 1.0",
            "after 1.0",
            "owned-by 1.0"
        ]
    );
}

#[test]
fn it_should_store_every_missing_version_in_version_order() {
    let harness = Harness::new();
    let grown = || note_history(&["text", "extra"]);
    let mut hexcore = harness.open_acme_with(&harness.config(), grown());

    append_one(&mut hexcore, node("a.one", "note", json!({})));

    drop(hexcore);
    assert_eq!(
        stored_definitions(&harness, grown(), "acme"),
        ["note 1.0", "note 1.1"]
    );
}

#[test]
fn it_should_answer_the_first_write_and_its_replay_with_the_callers_records_only() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let write = request(
        "acme",
        Some("k1"),
        vec![
            node("a.one", "note", json!({})),
            node("a.two", "note", json!({})),
        ],
    );

    let first = hexcore.append(&write).unwrap();
    let replay = hexcore.append(&write).unwrap();

    let report = hexcore.verify_chain(&tenant("acme"), None).unwrap();
    let seqs: Vec<u64> = first.records.iter().map(|record| record.seq).collect();
    assert_eq!(seqs, [DEFINITIONS + 1, DEFINITIONS + 2]);
    assert!(replay.replayed);
    assert_eq!(replay.records, first.records);
    assert!(report.ok);
    assert_eq!(report.total_records, DEFINITIONS + 2);
    assert_eq!(report.type_definitions, DEFINITIONS);
}

#[test]
fn it_should_accept_a_full_batch_on_the_first_write() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let items = (0..FULL_BATCH)
        .map(|n| node(&format!("a.n{n}"), "note", json!({})))
        .collect();

    let outcome = hexcore.append(&request("acme", None, items)).unwrap();

    assert_eq!(outcome.records.len() as u64, FULL_BATCH);
}

#[test]
fn it_should_leave_no_definition_and_no_trigger_when_the_first_write_is_refused() {
    let harness = Harness::new();
    drop(harness.open_acme());
    let triggers_before = Raw::open(&harness.db_path()).trigger_names();
    let mut hexcore = harness.open();

    hexcore
        .append(&request(
            "acme",
            None,
            vec![
                node("a.one", "note", json!({})),
                node("a.two", "note", json!({"count": -1})),
            ],
        ))
        .unwrap_err();

    drop(hexcore);
    assert_eq!(head_seq(&harness), 0);
    assert_eq!(
        Raw::open(&harness.db_path()).trigger_names(),
        triggers_before
    );
}

fn legacy_database(harness: &Harness) {
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/git_references_only.dbfix");
    std::fs::copy(fixture, harness.db_path()).expect("fixture is copied");
}

#[test]
fn it_should_add_nothing_to_a_database_without_definitions_when_only_reading() {
    let harness = Harness::new();
    legacy_database(&harness);
    let triggers_before = Raw::open(&harness.db_path()).trigger_names();
    let mut hexcore = harness.open();
    let acme = tenant("acme");

    hexcore.get(&acme, &sid("a.one")).unwrap();
    hexcore.list(&acme, &all(), &page(10)).unwrap();
    hexcore
        .lineage_records(&acme, &node_lineage("a.one"))
        .unwrap();
    let report = hexcore.verify_chain(&acme, None).unwrap();

    drop(hexcore);
    assert!(report.ok);
    assert_eq!(report.total_records, 2);
    assert_eq!(report.type_definitions, 0);
    assert_eq!(
        Raw::open(&harness.db_path()).trigger_names(),
        triggers_before
    );
}

#[test]
fn it_should_report_no_version_for_a_record_written_before_versioning() {
    let harness = Harness::new();
    legacy_database(&harness);
    // Os ids sequenciais recomeçariam nos que o banco já tem.
    for _ in 0..100 {
        harness.ids.next();
    }
    let mut hexcore = harness.open();
    append_one(&mut hexcore, node("a.three", "note", json!({})));
    let acme = tenant("acme");

    let old = hexcore.get(&acme, &sid("a.one")).unwrap().unwrap();
    let new = hexcore.get(&acme, &sid("a.three")).unwrap().unwrap();

    assert_eq!(old.version, None);
    assert_eq!(new.version, Some(V1_0));
}

#[test]
fn it_should_report_the_version_on_get_and_not_on_list() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    append_one(&mut hexcore, node("a.one", "note", json!({})));
    let acme = tenant("acme");

    let view = hexcore.get(&acme, &sid("a.one")).unwrap().unwrap();
    let listed = hexcore.list(&acme, &all(), &page(10)).unwrap();

    assert_eq!(view.version, Some(V1_0));
    assert_eq!(listed.items.len(), 1);
    assert_eq!(listed.items[0].version, None);
}

#[test]
fn it_should_give_a_revision_the_newer_version_and_keep_the_older_record_in_its_own() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme_with(&harness.config(), note_history(&["text"]));
    let first = append_one(&mut hexcore, node("a.one", "note", json!({})));
    append_one(&mut hexcore, node("a.old", "note", json!({})));
    drop(hexcore);
    let grown = note_history(&["text", "extra"]);
    let mut hexcore = harness.open_with(&harness.config(), grown);

    append_one(
        &mut hexcore,
        revise(node("a.one", "note", json!({"extra": "x"})), &first),
    );

    let acme = tenant("acme");
    let revised = hexcore.get(&acme, &sid("a.one")).unwrap().unwrap();
    let untouched = hexcore.get(&acme, &sid("a.old")).unwrap().unwrap();
    assert_eq!(revised.version, Some(V1_1));
    assert_eq!(untouched.version, Some(V1_0));
}

#[test]
fn it_should_state_the_newer_version_when_retiring_a_record_of_an_older_one() {
    let harness = Harness::new();
    let grown = note_history(&["text", "extra"]);
    let grown_hash = grown.type_hash(&ty("note")).unwrap().as_str().to_owned();
    let mut hexcore = harness.open_acme_with(&harness.config(), note_history(&["text"]));
    let first = append_one(&mut hexcore, node("a.one", "note", json!({})));
    drop(hexcore);
    let mut hexcore = harness.open_with(&harness.config(), grown);

    append_one(&mut hexcore, retire("a.one", &first));

    drop(hexcore);
    assert_eq!(def_hash_at(&harness, head_seq(&harness)), grown_hash);
}

/// `link` de `task` para `note` na 1.0; a 1.1, quando pedida, aceita também `task` como destino.
fn link_history(grown: bool) -> Catalog {
    let types = ["note", "task"]
        .map(|name| NodeHistory {
            policy: Policy::Grows,
            versions: vec![(
                V1_0,
                TypeDef {
                    name: ty(name),
                    schema: json!({"type": "object"}),
                    requires_snapshot: false,
                    equivalent: None,
                },
            )],
        })
        .into_iter()
        .collect();
    let link = |to: &[&str]| -> RelationTypeDef {
        serde_json::from_value(json!({"name": "link", "from": ["task"], "to": to}))
            .expect("the relation type decodes")
    };
    let mut versions = vec![(V1_0, link(&["note"]))];
    if grown {
        versions.push((V1_1, link(&["note", "task"])));
    }

    Catalog::with_history(
        types,
        vec![RelationHistory {
            policy: Policy::Grows,
            versions,
        }],
    )
    .expect("the history is accepted")
}

#[test]
fn it_should_state_the_newer_version_when_retiring_a_relation_of_an_older_one() {
    let harness = Harness::new();
    let grown_hash = link_history(true)
        .relation_type_hash(&rty("link"))
        .unwrap()
        .as_str()
        .to_owned();
    let mut hexcore = harness.open_acme_with(&harness.config(), link_history(false));
    append_one(&mut hexcore, node("a.note", "note", json!({})));
    append_one(&mut hexcore, node("a.task", "task", json!({})));
    let created = append_one(&mut hexcore, relation("link", "a.task", "a.note"));
    drop(hexcore);
    let mut hexcore = harness.open_with(&harness.config(), link_history(true));

    append_one(
        &mut hexcore,
        retire_relation("link", "a.task", "a.note", &created),
    );

    let retired_at = hexcore
        .lineage_records(
            &tenant("acme"),
            &relation_lineage("link", "a.task", "a.note"),
        )
        .unwrap()
        .last()
        .expect("the retirement")
        .seq;
    drop(hexcore);
    assert_eq!(def_hash_at(&harness, retired_at), grown_hash);
}

#[test]
fn it_should_give_each_project_of_one_database_its_own_definitions() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    hexcore.ensure_tenant(&tenant("beta")).unwrap();
    append_one(&mut hexcore, node("a.one", "note", json!({})));

    hexcore
        .append(&request(
            "beta",
            None,
            vec![node("b.one", "note", json!({}))],
        ))
        .unwrap();

    let acme = hexcore.verify_chain(&tenant("acme"), None).unwrap();
    let beta = hexcore.verify_chain(&tenant("beta"), None).unwrap();
    assert_eq!(
        (acme.total_records, acme.type_definitions),
        (DEFINITIONS + 1, DEFINITIONS)
    );
    assert_eq!(
        (beta.total_records, beta.type_definitions),
        (DEFINITIONS + 1, DEFINITIONS)
    );
}

#[test]
fn it_should_store_each_version_once_when_first_writes_race() {
    const WRITERS: u64 = 8;
    let harness = Harness::new();
    let config = Config {
        busy_timeout: Duration::from_secs(30),
        ..harness.config()
    };
    drop(harness.open_acme_with(&config, reference_catalog()));
    let writers: Vec<_> = (0..WRITERS)
        .map(|_| harness.open_with(&config, reference_catalog()))
        .collect();
    let start = std::sync::Barrier::new(writers.len());

    std::thread::scope(|scope| {
        for (number, mut writer) in writers.into_iter().enumerate() {
            let start = &start;
            scope.spawn(move || {
                start.wait();
                let item = node(&format!("a.n{number}"), "note", json!({}));
                writer
                    .append(&request("acme", None, vec![item]))
                    .expect("every first write succeeds");
            });
        }
    });

    let report = harness.open().verify_chain(&tenant("acme"), None).unwrap();
    assert!(report.ok, "breaks: {:?}", report.breaks);
    assert_eq!(report.type_definitions, DEFINITIONS);
    assert_eq!(report.total_records, DEFINITIONS + WRITERS);
}

fn node_row<'a>(type_name: &'a str, id: &'a str, def_hash: &'a str) -> InsertRow<'a> {
    InsertRow {
        type_name,
        lineage_kind: "node",
        lineage_key: id,
        retired: 0,
        revises: None,
        def_hash,
    }
}

fn database_code(error: &sqlx::Error) -> String {
    error
        .as_database_error()
        .and_then(|database| database.code().map(|code| code.into_owned()))
        .unwrap_or_else(|| panic!("expected a database error, got {error:?}"))
}

/// `SQLITE_CONSTRAINT_TRIGGER`.
const REFUSED_BY_TRIGGER: &str = "1811";

#[test]
fn it_should_refuse_a_direct_insert_of_a_node_record_under_a_superseded_rule() {
    let harness = Harness::new();
    let current = reference_catalog()
        .type_hash(&ty("note"))
        .unwrap()
        .as_str()
        .to_owned();
    append_one(&mut harness.open_acme(), node("a.one", "note", json!({})));
    let mut raw = Raw::open(&harness.db_path());

    let superseded = raw.append_row("acme", &node_row("note", "a.two", EARLIER_RULE));
    let in_force = raw.append_row("acme", &node_row("note", "a.two", &current));

    assert_eq!(database_code(&superseded.unwrap_err()), REFUSED_BY_TRIGGER);
    in_force.expect("the rule in force is accepted");
}

#[test]
fn it_should_refuse_a_direct_insert_of_a_relation_record_under_a_superseded_rule() {
    let harness = Harness::new();
    let current = reference_catalog()
        .relation_type_hash(&rty("after"))
        .unwrap()
        .as_str()
        .to_owned();
    append_one(&mut harness.open_acme(), node("a.one", "note", json!({})));
    let mut raw = Raw::open(&harness.db_path());
    let row = |def_hash| InsertRow {
        type_name: "after",
        lineage_kind: "relation",
        lineage_key: "after|a.one|a.two",
        retired: 0,
        revises: None,
        def_hash,
    };

    let superseded = raw.append_row("acme", &row(EARLIER_RULE));
    let in_force = raw.append_row("acme", &row(&current));

    assert_eq!(database_code(&superseded.unwrap_err()), REFUSED_BY_TRIGGER);
    in_force.expect("the rule in force is accepted");
}

#[test]
fn it_should_refuse_a_direct_retirement_that_states_an_earlier_rule() {
    let harness = Harness::new();
    let current = reference_catalog()
        .type_hash(&ty("note"))
        .unwrap()
        .as_str()
        .to_owned();
    let first = append_one(&mut harness.open_acme(), node("a.one", "note", json!({})));
    let mut raw = Raw::open(&harness.db_path());
    let row = |def_hash| InsertRow {
        retired: 1,
        revises: Some(first.as_str()),
        ..node_row("note", "a.one", def_hash)
    };

    let superseded = raw.append_row("acme", &row(EARLIER_RULE));
    let in_force = raw.append_row("acme", &row(&current));

    assert_eq!(database_code(&superseded.unwrap_err()), REFUSED_BY_TRIGGER);
    in_force.expect("the rule in force is accepted");
}

#[test]
fn it_should_refuse_a_direct_retirement_of_a_definition_record() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    append_one(&mut hexcore, node("a.one", "note", json!({})));
    let definition = hexcore
        .get(&tenant("acme"), &sid("type-definitions.note"))
        .unwrap()
        .unwrap();
    drop(hexcore);
    let column = def_hash_at(&harness, definition.seq);
    let row = InsertRow {
        retired: 1,
        revises: Some(definition.record_id.as_str()),
        ..node_row(DEFINITION, "type-definitions.note", &column)
    };

    let refused = Raw::open(&harness.db_path()).append_row("acme", &row);

    assert_eq!(database_code(&refused.unwrap_err()), REFUSED_BY_TRIGGER);
}

#[test]
fn it_should_accept_a_direct_insert_of_a_type_without_a_stored_definition() {
    let harness = Harness::new();
    append_one(&mut harness.open_acme(), node("a.one", "note", json!({})));

    let inserted = Raw::open(&harness.db_path())
        .append_row("acme", &node_row("ghost", "a.ghost", EARLIER_RULE));

    inserted.expect("a type without definition is not restricted");
}

#[test]
fn it_should_keep_a_node_type_and_a_relation_type_of_the_same_name_apart() {
    let harness = Harness::new();
    let catalog = || {
        let node_type = TypeDef {
            name: ty("after"),
            schema: json!({"type": "object"}),
            requires_snapshot: false,
            equivalent: None,
        };
        let relation_type: RelationTypeDef =
            serde_json::from_value(json!({"name": "after"})).expect("the relation type decodes");
        Catalog::new(vec![node_type], vec![relation_type]).expect("the catalog is accepted")
    };
    let node_hash = catalog()
        .type_hash(&ty("after"))
        .unwrap()
        .as_str()
        .to_owned();
    let relation_hash = catalog()
        .relation_type_hash(&rty("after"))
        .unwrap()
        .as_str()
        .to_owned();
    append_one(
        &mut harness.open_acme_with(&harness.config(), catalog()),
        node("a.one", "after", json!({})),
    );
    let mut raw = Raw::open(&harness.db_path());
    let relation_row = |def_hash| InsertRow {
        type_name: "after",
        lineage_kind: "relation",
        lineage_key: "after|a.one|a.two",
        retired: 0,
        revises: None,
        def_hash,
    };

    let node_under_relation_rule =
        raw.append_row("acme", &node_row("after", "a.two", &relation_hash));
    let relation_under_node_rule = raw.append_row("acme", &relation_row(&node_hash));
    let node_row_in_force = raw.append_row("acme", &node_row("after", "a.two", &node_hash));
    let relation_in_force = raw.append_row("acme", &relation_row(&relation_hash));

    assert_ne!(&node_hash, &relation_hash);
    assert_eq!(
        database_code(&node_under_relation_rule.unwrap_err()),
        REFUSED_BY_TRIGGER
    );
    assert_eq!(
        database_code(&relation_under_node_rule.unwrap_err()),
        REFUSED_BY_TRIGGER
    );
    node_row_in_force.expect("the node rule is accepted");
    relation_in_force.expect("the relation rule is accepted");
}

#[test]
fn it_should_refuse_every_request_item_that_touches_a_definition() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    append_one(&mut hexcore, node("a.one", "note", json!({})));
    let definition = hexcore
        .get(&tenant("acme"), &sid("type-definitions.note"))
        .unwrap()
        .unwrap()
        .record_id;
    let head = hexcore.chain_head(&tenant("acme")).unwrap();
    let data = json!({});
    let cases: Vec<(AppendItem, &str)> = vec![
        (
            node("a.two", DEFINITION, data.clone()),
            "/items/0/body/type",
        ),
        (
            node("type-definitions.mine", "note", data.clone()),
            "/items/0/body/id",
        ),
        (
            node("relation-definitions.mine", "note", data.clone()),
            "/items/0/body/id",
        ),
        (
            revise(node("type-definitions.note", DEFINITION, data), &definition),
            "/items/0/body/type",
        ),
        (
            retire("type-definitions.note", &definition),
            "/items/0/body/lineage",
        ),
        (
            relation("after", "type-definitions.note", "a.one"),
            "/items/0/body/from",
        ),
        (
            relation("after", "a.one", "relation-definitions.after"),
            "/items/0/body/to",
        ),
    ];

    for (item, path) in cases {
        let error = hexcore
            .append(&request("acme", None, vec![item]))
            .unwrap_err();

        assert_refusal(
            &error,
            ErrorCode::ReservedId,
            "reserved-definition-id",
            path,
        );
    }
    assert_eq!(hexcore.chain_head(&tenant("acme")).unwrap(), head);
}

#[test]
fn it_should_refuse_a_catalog_that_declares_the_definition_type() {
    let node_type: TypeDef =
        serde_json::from_value::<Value>(json!({"name": DEFINITION, "schema": {"type": "object"}}))
            .and_then(serde_json::from_value)
            .expect("the type decodes");
    let relation_type: RelationTypeDef =
        serde_json::from_value(json!({"name": DEFINITION})).expect("the relation type decodes");

    let as_node = Catalog::new(vec![node_type], Vec::new()).err().unwrap();
    let as_relation = Catalog::new(Vec::new(), vec![relation_type]).err().unwrap();

    assert_refusal(
        &as_node,
        ErrorCode::InvalidSchema,
        "reserved-type-name",
        "/types/type-definition",
    );
    assert_refusal(
        &as_relation,
        ErrorCode::InvalidSchema,
        "reserved-type-name",
        "/relations/type-definition",
    );
}
