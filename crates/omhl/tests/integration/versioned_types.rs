//! Regra de cada tipo gravada no banco. Os `.dbfix` e o que há em cada um estão em
//! `tests/fixtures/generate_before_versioning.py`.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::process::ExitCode;

use crate::support;

use hexcore::{
    AppendItem, AppendRequest, Catalog, Config, Deps, Hexcore, NodeHistory, Policy, TypeDef,
    Version, chain,
};
use omhl::graphs;
use omhl::native::NativeBase;
use serde_json::{Value, json};
use support::ext::ExtTree;
use support::inproc::{base_env, run_cli_at, run_cli_with_env};
use support::omhl::node_item;
use support::project::Project;
use support::session::{chain_head, with_hexcore_at};
use support::{FixedClock, SeqIds, loader_author, rty, sid, tenant, tname};

/// Banco anterior às definições: 8 registros do `omhl` 0.6.0 e 3 sob uma regra anterior.
const BEFORE: &str = "before_versioning.dbfix";
const BEFORE_RECORDS: u64 = 11;
/// Banco do último programa que só conhecia a decision 1.0: ver `generate_decision_1_0.py`.
const DECISION_1_0: &str = "decision_1_0.dbfix";
const DECISION_1_0_RECORDS: u64 = 21;
const DECISION_1_0_HASH: &str = "21d1b961b3c7bc6e3f81c826d194db82cce1580abcb4197958ec794bdfe98cbd";
/// Regras que aquele banco não tem: fact, decision-review e a decision 1.1.
const ADDED_DEFINITIONS: u64 = 3;
const V1_0: Version = Version { major: 1, minor: 0 };
const SESSION: &str = "5b1c0f3e-77a2-4c1e-9d0b-2f6a8e41c9aa";

/// `def_hash` de cada tipo dos catálogos embutidos antes das versões.
const NODE_HASHES: [(&str, &str); 14] = [
    (
        "premise",
        "e8170e1f4479d8a8c75fa9609206133175fd532cfd7800e2d5474c740e7ec6c1",
    ),
    (
        "guideline",
        "85695a3c1394d44166a4e680e6c979a9aa8b3167ade43ebe7b953d6bfa651fe3",
    ),
    (
        "harness-adjustment",
        "7b474320df871bf347b3cdd06081a2ab99cdb4234909918360113fd218ca024e",
    ),
    (
        "decision",
        "c36b56d9e281763c20516b971e3da2b13933ca0997a615198f5f0442f9157a6d",
    ),
    (
        "gap",
        "3fd991069c65994f0d45d24c00cb8a0264b96ec59f9e20935a9d32a1e20f39ac",
    ),
    (
        "divergence",
        "2858b12757199b7192670c2d882403425ea77fc781ad8b20ecc2b57dff75447b",
    ),
    (
        "interview-answer",
        "3c460d51b32081c1c13cef1fc88b5be69f5b81e1f686fca16f4761c962d92f4e",
    ),
    (
        "answer-release",
        "2cd9c03b3df2a1f86ad19d30636c44fb76c564deae1152151948456b022cca45",
    ),
    (
        "check",
        "1b533ea7244504fe7fbbb27e58659666af4b6abe2f210efc8d5c875060304a9e",
    ),
    (
        "attestation",
        "ca41d775c09b09c47f2fc2856470c3d56e269d0452a4e18c067cf95eb985d5e2",
    ),
    (
        "work-item",
        "51f60886f623b2d68d83d398d5e74d99897d561e4758b499727856068e879900",
    ),
    (
        "pull-request",
        "bb78a6eab8647993c498c87503b34f3a67900717c2789e37c583e7b6ca4261b0",
    ),
    (
        "fact",
        "23bb42f922ce75e45aeaff8bb6ad82c61c638fb805813481a28f96bcf3943cb5",
    ),
    (
        "decision-review",
        "eec1468c4b2651abd45c77d2e2f65241b3e21c552a694af28bcc1a101b60018f",
    ),
];

const RELATION_HASHES: [(&str, &str); 7] = [
    (
        "supports",
        "ffd00388db2eb75b8c3089e16c64197ce5ddb6bacf302af7fa53ff7577945ff9",
    ),
    (
        "contradicts",
        "20eda5f3f102e934c48728251ad3b6596cec426b92bcf27ea0837db00bf20993",
    ),
    (
        "answers",
        "6c750a6d1a8ec63fa146bfc47589b56d36a7c2f838bf397de2116a02050c33a5",
    ),
    (
        "rests-on",
        "70c2cd2357fc04063c6881608edac93f79f342e233accc36fcbdd289a01c769f",
    ),
    (
        "supersedes",
        "cc0ec9661e2802a31a4281831575f633071a9111d37bc9783fb6adf03a197b9b",
    ),
    (
        "transposes",
        "bd914deab43ec78127fe5265182ac352d35a1e1cc12c987c6cc533792497b6d0",
    ),
    (
        "after",
        "acec2041fe75a3dc43a27222f5a3f909652b9167538115d1c477e66bea7f7c2e",
    ),
];

fn omhl(project: &Project, args: &[&str], stdin: &str) -> (ExitCode, String, String) {
    run_cli_at(project.dir(), project.xdg(), false, args, stdin)
}

/// Stdout de um comando que tem de dar certo.
fn printed(project: &Project, args: &[&str]) -> String {
    let (code, out, err) = omhl(project, args, "");
    assert_eq!(code, ExitCode::SUCCESS, "{args:?}: {err}");

    out
}

fn printed_json(project: &Project, args: &[&str]) -> Value {
    let args: Vec<&str> = ["--format", "json"].iter().chain(args).copied().collect();

    serde_json::from_str(&printed(project, &args)).expect("the output is JSON")
}

fn request(items: &[Value]) -> String {
    json!({ "items": items }).to_string()
}

fn node(id: &str, type_name: &str, data: &Value) -> Value {
    json!({ "body": { "kind": "node", "id": id, "type": type_name, "data": data } })
}

fn premise(id: &str, text: &str) -> Value {
    node(id, "premise", &json!({ "text": text, "status": "assumed" }))
}

fn with_base(mut item: Value, base: &str) -> Value {
    item["base"] = json!(base);

    item
}

fn retirement(id: &str, base: &str) -> Value {
    with_base(
        json!({ "body": { "kind": "retirement", "lineage": { "kind": "node", "id": id } } }),
        base,
    )
}

fn append(project: &Project, items: &[Value]) {
    let (code, _, err) = omhl(project, &["append"], &request(items));
    assert_eq!(code, ExitCode::SUCCESS, "{err}");
}

fn get(project: &Project, id: &str) -> Value {
    printed_json(project, &["get", id])["node"].clone()
}

fn record_id(project: &Project, id: &str) -> String {
    get(project, id)["record_id"]
        .as_str()
        .expect("the node has a record id")
        .to_owned()
}

fn version_of(project: &Project, id: &str) -> Option<Version> {
    with_hexcore_at(
        &project.db_path(),
        &FixedClock::default(),
        &SeqIds::new(),
        |hexcore| {
            hexcore
                .get(&tenant("acme"), &sid(id))
                .expect("the node is read")
                .expect("the node exists")
                .version
        },
    )
}

/// A recusa de um `append`: a saída texto e a JSON, do mesmo banco.
fn refusal(project: &Project, items: &[Value]) -> (String, Value) {
    let head = chain_head(&project.db_path());
    let (text_code, text_out, text) = omhl(project, &["append"], &request(items));
    let (json_code, json_out, json) =
        omhl(project, &["--format", "json", "append"], &request(items));

    assert_eq!(
        (text_code, json_code),
        (ExitCode::from(1), ExitCode::from(1))
    );
    assert_eq!((text_out, json_out), (String::new(), String::new()));
    assert_eq!(chain_head(&project.db_path()), head, "nothing is written");

    (
        text,
        serde_json::from_str(&json).expect("the refusal is JSON"),
    )
}

fn refusal_of(code: &str, detail: &str, message: &str, path: &str) -> Value {
    json!({
        "error": {
            "code": code,
            "message": message,
            "details": [{ "path": path, "code": detail, "message": message }],
        }
    })
}

#[test]
fn it_should_add_the_current_decision_rule_beside_the_first_one_without_touching_old_records() {
    let project = Project::from_fixture(DECISION_1_0);
    let old = get(&project, "decisions.old");
    let old_rule = get(&project, "type-definitions.decision")["data"].clone();
    let head = with_hexcore_at(
        &project.db_path(),
        &FixedClock::default(),
        &SeqIds::new(),
        |hexcore| {
            hexcore
                .chain_head(&tenant("acme"))
                .expect("the head is read")
        },
    );
    let decision = json!({
        "text": "drop the limit",
        "evidence": [{ "source": "docs/limit.md", "summary": "no caller reaches it" }],
        "discarded": { "option": "raise it", "reason": "same problem later" },
        "work_item": "work-items.demo",
    });

    // Gravar uma decisão é o que faz o programa conferir a 1.0 gravada contra a dele.
    append(&project, &[node("decisions.new", "decision", &decision)]);

    let total = DECISION_1_0_RECORDS + ADDED_DEFINITIONS + 1;
    let chain = with_hexcore_at(
        &project.db_path(),
        &FixedClock::default(),
        &SeqIds::new(),
        |hexcore| {
            hexcore
                .verify_chain(&tenant("acme"), Some(&head.hash))
                .expect("the chain is verified")
        },
    );
    let report = printed_json(&project, &["verify"]);
    let rule = get(&project, "type-definitions.decision")["data"].clone();
    assert_eq!(
        (&old["version"], &old_rule["version"], &old_rule["def_hash"]),
        (&json!("1.0"), &json!("1.0"), &json!(DECISION_1_0_HASH))
    );
    assert_eq!(get(&project, "decisions.old"), old);
    assert_eq!(version_of(&project, "decisions.old"), Some(V1_0));
    assert_eq!(rule["version"], json!("1.1"));
    assert_eq!(get(&project, "decisions.new")["version"], json!("1.1"));
    assert_eq!((chain.ok, chain.total_records), (true, total));
    assert_eq!(
        (
            &report["ok"],
            &report["total_records"],
            &report["type_definitions"]
        ),
        (&json!(true), &json!(total), &json!(support::DEFINITIONS))
    );
}

#[test]
fn it_should_keep_the_fingerprint_of_every_built_in_type() {
    let catalog = graphs::catalog().expect("the embedded catalogs build");

    let nodes = NODE_HASHES.map(|(name, _)| {
        let hash = catalog.type_hash(&tname(name)).expect("type exists");
        (name, hash.as_str().to_owned())
    });
    let relations = RELATION_HASHES.map(|(name, _)| {
        let hash = catalog.relation_type_hash(&rty(name)).expect("type exists");
        (name, hash.as_str().to_owned())
    });

    assert_eq!(
        nodes,
        NODE_HASHES.map(|(name, hash)| (name, hash.to_owned()))
    );
    assert_eq!(
        relations,
        RELATION_HASHES.map(|(name, hash)| (name, hash.to_owned()))
    );
}

#[test]
fn it_should_store_each_built_in_type_at_its_version_with_its_policy() {
    let project = Project::new("acme");
    append(&project, &[premise("premises.new", "New")]);

    let nodes = NODE_HASHES.map(|(name, hash)| (format!("type-definitions.{name}"), name, hash));
    let relations =
        RELATION_HASHES.map(|(name, hash)| (format!("relation-definitions.{name}"), name, hash));

    for (id, name, hash) in nodes.into_iter().chain(relations) {
        let data = get(&project, &id)["data"].clone();
        let policy = match name {
            "guideline" => "grows-forever",
            "check" => "moves-together",
            _ => "grows",
        };

        let version = if name == "decision" { "1.1" } else { "1.0" };

        assert_eq!(
            (&data["version"], &data["policy"], &data["def_hash"]),
            (&json!(version), &json!(policy), &json!(hash)),
            "{id}"
        );
    }
}

#[test]
fn it_should_report_no_break_and_no_type_definitions_before_the_first_write() {
    let project = Project::from_fixture(BEFORE);

    let text = printed(&project, &["verify"]);
    let report = printed_json(&project, &["verify"]);

    assert_eq!(
        text,
        format!("✔ verify · chain ok · {BEFORE_RECORDS} records\n")
    );
    assert_eq!(
        report,
        json!({
            "ok": true,
            "total_records": BEFORE_RECORDS,
            "total_breaks": 0,
            "breaks": [],
            "chain_head": report["chain_head"],
        })
    );
}

/// Ids de cada `list`, sem e com filtro de tipo.
fn listed(project: &Project) -> (Vec<String>, Vec<String>) {
    let ids = |args: &[&str]| {
        let mut ids: Vec<String> = printed_json(project, args)["items"]
            .as_array()
            .expect("the list has items")
            .iter()
            .map(|item| item["id"].as_str().expect("id").to_owned())
            .collect();
        ids.sort();

        ids
    };

    (ids(&["list"]), ids(&["list", "--type", "premise"]))
}

fn projection(project: &Project) -> BTreeMap<OsString, String> {
    printed(project, &["project"]);

    fs::read_dir(project.dir().join(".omhl/projection"))
        .expect("the projection is written")
        .map(|entry| {
            let entry = entry.expect("the entry is read");
            let text = fs::read_to_string(entry.path()).expect("the file is read");

            (entry.file_name(), text)
        })
        .collect()
}

#[test]
fn it_should_show_the_same_items_plus_the_callers_own_after_the_first_write() {
    let project = Project::from_fixture(BEFORE);
    let (mut all, mut premises) = listed(&project);
    let tree = printed(&project, &["tree"]);
    let context = printed(&project, &["render"]);
    let projected = projection(&project);

    append(&project, &[premise("premises.new", "New")]);

    all.push("premises.new".to_owned());
    all.sort();
    premises.push("premises.new".to_owned());
    premises.sort();
    assert_eq!(listed(&project), (all, premises));
    assert_eq!(printed(&project, &["tree"]), tree);
    assert_eq!(printed(&project, &["render"]), context);
    assert_eq!(projection(&project), projected);
}

#[test]
fn it_should_not_count_definition_records_in_report_sessions() {
    let project = Project::new("acme");
    let mut env = base_env(project.xdg(), false);
    env.session = Some(OsString::from(SESSION));
    let (code, _, err) = run_cli_with_env(
        project.dir(),
        &env,
        &["append"],
        &request(&[premise("premises.new", "New")]),
    );
    assert_eq!(code, ExitCode::SUCCESS, "{err}");

    let text = printed(&project, &["report", "sessions"]);

    assert!(text.contains(&format!("session {SESSION} ·")), "{text}");
    assert!(text.contains(" · 1 node · 0 relations"), "{text}");
}

#[test]
fn it_should_return_the_stored_rule_by_get_and_refuse_it_as_a_list_filter() {
    let project = Project::from_fixture(BEFORE);
    append(&project, &[premise("premises.new", "New")]);

    let definition = get(&project, "type-definitions.premise");
    let (code, _, err) = omhl(&project, &["list", "--type", "type-definition"], "");

    let data = &definition["data"];
    assert_eq!(definition["type"], json!("type-definition"));
    assert_eq!(
        (&data["name"], &data["kind"], &data["definition"]["name"]),
        (&json!("premise"), &json!("node"), &json!("premise"))
    );
    let stored = chain::canonical(&data["definition"]).expect("the definition is canonical");
    assert_eq!(data["def_hash"], json!(chain::sha256hex(&stored).as_str()));
    assert_eq!(code, ExitCode::from(1));
    assert!(err.contains("type is not defined in the catalog"), "{err}");
}

#[test]
fn it_should_give_a_revision_of_a_record_of_an_earlier_rule_the_version_in_force() {
    let project = Project::from_fixture(BEFORE);
    let base = record_id(&project, "premises.earlier-fits");
    assert_eq!(version_of(&project, "premises.earlier-fits"), None);

    append(
        &project,
        &[with_base(
            premise("premises.earlier-fits", "Totals are stored once"),
            &base,
        )],
    );

    assert_eq!(version_of(&project, "premises.earlier-fits"), Some(V1_0));
}

#[test]
fn it_should_refuse_a_revision_that_keeps_data_the_rule_in_force_does_not_take() {
    let project = Project::from_fixture(BEFORE);
    let base = record_id(&project, "premises.earlier-unfit");
    let kept = get(&project, "premises.earlier-unfit")["data"].clone();

    let (_, error) = refusal(
        &project,
        &[with_base(
            node("premises.earlier-unfit", "premise", &kept),
            &base,
        )],
    );

    assert_eq!(error["error"]["code"], json!("INVALID_RECORD"), "{error}");
}

#[test]
fn it_should_state_the_version_in_force_when_retiring_a_record_of_an_earlier_rule() {
    let project = Project::from_fixture(BEFORE);
    let base = record_id(&project, "premises.earlier-unfit");

    append(&project, &[retirement("premises.earlier-unfit", &base)]);

    // `verify` acusaria `superseded-version` se a retirada repetisse a regra anterior.
    assert_eq!(printed_json(&project, &["verify"])["ok"], json!(true));
}

#[test]
fn it_should_refuse_a_definition_id_in_both_formats() {
    let project = Project::from_fixture(BEFORE);
    let message = "type definitions are written by the program alone";

    let next_step = "leave definitions to the program: give the record the type and the id \
                     namespace of what it is, not `type-definitions.` or `relation-definitions.`";

    let (text, error) = refusal(
        &project,
        &[premise("type-definitions.premise", "Not yours")],
    );

    assert_eq!(
        text,
        format!(
            "✘ RESERVED_ID · {message}\n  - /items/0/body/id · reserved-definition-id\nNext: {next_step}.\n"
        )
    );
    let mut expected = refusal_of(
        "RESERVED_ID",
        "reserved-definition-id",
        message,
        "/items/0/body/id",
    );
    expected["error"]["details"][0]["next_step"] = json!(next_step);
    assert_eq!(error, expected);
}

fn assert_refuses_premise_and_keeps_reads(project: &Project, detail: &str, message: &str) {
    let base = record_id(project, "premises.cents");

    let (text, error) = refusal(project, &[premise("premises.new", "New")]);
    let (_, revision) = refusal(
        project,
        &[with_base(premise("premises.cents", "Cents"), &base)],
    );

    let expected = refusal_of("INVALID_SCHEMA", detail, message, "/items/0/body/type");
    assert_eq!(
        text,
        format!("✘ INVALID_SCHEMA · {message}\n  - /items/0/body/type · {detail}\n")
    );
    assert_eq!(error, expected);
    assert_eq!(revision, expected);
    assert_eq!(printed_json(project, &["verify"])["ok"], json!(true));
    assert!(printed(project, &["list"]).contains("premises.cents"));
}

#[test]
fn it_should_read_but_not_write_a_type_whose_stored_content_differs() {
    let project = Project::from_fixture("version_content_differs.dbfix");

    assert_refuses_premise_and_keeps_reads(
        &project,
        "version-content-differs",
        "the stored definition of type premise differs from the one of this program for the same version; update the program",
    );
    append(
        &project,
        &[node(
            "work-items.other",
            "work-item",
            &json!({ "title": "Other", "status": "open" }),
        )],
    );
}

#[test]
fn it_should_refuse_to_retire_a_record_of_a_type_whose_stored_content_differs() {
    let project = Project::from_fixture("version_content_differs.dbfix");
    let base = record_id(&project, "premises.cents");

    let (_, error) = refusal(&project, &[retirement("premises.cents", &base)]);

    assert_eq!(
        error,
        refusal_of(
            "INVALID_SCHEMA",
            "version-content-differs",
            "the stored definition of type premise differs from the one of this program for the same version; update the program",
            "/items/0/body/lineage",
        )
    );
}

#[test]
fn it_should_retire_but_not_write_a_type_whose_stored_definition_cannot_be_read() {
    let project = Project::from_fixture("version_unreadable.dbfix");
    assert_refuses_premise_and_keeps_reads(
        &project,
        "version-unreadable",
        "the stored definition of type premise cannot be read by this program; update the program",
    );
    let base = record_id(&project, "premises.cents");

    append(&project, &[retirement("premises.cents", &base)]);

    // A retirada tem de repetir o `def_hash` do envelope, ou o `verify` acusa `superseded-version`.
    assert_eq!(printed_json(&project, &["verify"])["ok"], json!(true));
}

fn assert_broken(fixture: &str, reason: &str, records: u64) {
    let project = Project::from_fixture(fixture);

    let (text_code, text, _) = omhl(&project, &["verify"], "");
    let (json_code, report, _) = omhl(&project, &["--format", "json", "verify"], "");

    let report: Value = serde_json::from_str(&report).expect("the report is JSON");
    assert_eq!(
        (text_code, json_code),
        (ExitCode::from(1), ExitCode::from(1))
    );
    assert_eq!(
        text,
        format!(
            "✘ verify · chain broken · {records} records (1 type definition) · 1 break\n  \
             - {reason} · seq {records}\n\
             Next: write nothing to the database and trust no attestation; tell the owner the reason and seq of the first break.\n"
        )
    );
    assert_eq!(
        report,
        json!({
            "ok": false,
            "total_records": records,
            "type_definitions": 1,
            "total_breaks": 1,
            "breaks": [{ "reason": reason, "seq": records }],
            "chain_head": report["chain_head"],
        })
    );
}

#[test]
fn it_should_report_a_definition_whose_fingerprint_is_not_its_own() {
    assert_broken(
        "definition_mismatch.dbfix",
        "definition-mismatch",
        BEFORE_RECORDS + 1,
    );
}

#[test]
fn it_should_report_a_record_written_under_a_superseded_version() {
    assert_broken(
        "superseded_version.dbfix",
        "superseded-version",
        BEFORE_RECORDS + 2,
    );
}

/// Writes one node as a program with another rule of its type would.
fn store_under(
    project: &Project,
    type_name: &str,
    policy: Policy,
    version: Version,
    schema: Value,
    item: AppendItem,
) {
    let definition = TypeDef {
        name: tname(type_name),
        schema,
        requires_snapshot: false,
        equivalent: None,
    };
    let history = NodeHistory {
        policy,
        versions: vec![(version, definition)],
    };
    let clock = FixedClock::default();
    let ids = SeqIds::new();
    let database = project.db_path();
    fs::create_dir_all(database.parent().expect("the database has a directory"))
        .expect("the data directory is created");
    let deps = Deps {
        clock: &clock,
        ids: &ids,
        catalog: Catalog::with_history(vec![history], Vec::new()).expect("the catalog builds"),
        native: &NativeBase,
    };
    let mut hexcore = Hexcore::open(&Config::new(database), deps).expect("hexcore opens");
    hexcore
        .ensure_tenant(&tenant("acme"))
        .expect("the tenant exists");
    hexcore
        .append(&AppendRequest {
            tenant: tenant("acme"),
            author: loader_author(),
            key: None,
            items: vec![item],
        })
        .expect("the other program writes");
}

fn store_newer_premise(project: &Project) {
    store_under(
        project,
        "premise",
        Policy::MovesTogether,
        Version { major: 2, minor: 0 },
        json!({ "type": "object" }),
        node_item("premises.newer", "premise", json!({})),
    );
}

fn store_other_check_rule(project: &Project) {
    let data = json!({
        "blocking": true,
        "how": "Run it.",
        "when": { "vocabulary": "closed", "event": "before-commit" },
    });
    store_under(
        project,
        "check",
        Policy::MovesTogether,
        V1_0,
        json!({ "type": "object" }),
        node_item("checks.lint", "check", data),
    );
}

fn store_guideline_with_a_newer_field(project: &Project) {
    let properties: serde_json::Map<String, Value> =
        ["text", "kind", "force", "transposition", "note"]
            .into_iter()
            .map(|name| (name.to_owned(), json!({ "type": "string" })))
            .collect();
    let data = json!({
        "text": "first text",
        "kind": "architecture",
        "force": "in-force",
        "transposition": "not-transposed",
        "note": "kept",
    });
    store_under(
        project,
        "guideline",
        Policy::GrowsForever,
        Version { major: 1, minor: 1 },
        json!({ "type": "object", "properties": properties }),
        node_item("guidelines.money", "guideline", data),
    );
}

fn check_file(project: &Project, slug: &str) {
    ExtTree::at(project.dir()).check(
        slug,
        "blocking = true\nhow = \"Run it.\"\n\n[when]\nevent = \"before-commit\"\n",
    );
}

fn guideline_file(project: &Project) {
    ExtTree::at(project.dir())
        .guideline("money", "kind = \"architecture\"\ntext = \"second text\"\n");
}

/// Exit code, standard output and standard error of one `load`.
fn load(project: &Project, dry_run: bool) -> (ExitCode, String, String) {
    let mut args = vec!["--format", "json", "load"];
    if dry_run {
        args.push("--dry-run");
    }

    omhl(project, &args, "")
}

#[test]
fn it_should_refuse_a_load_in_the_dry_run_as_in_the_real_one_when_a_type_version_bars_it() {
    type Arrange = fn(&Project);
    let cases: [(Arrange, Arrange, [&str; 3]); 3] = [
        (
            store_newer_premise,
            |project| check_file(project, "fmt"),
            [
                "INVALID_RECORD",
                "newer-program-required",
                ".omhl/checks/fmt.toml",
            ],
        ),
        (
            store_other_check_rule,
            |project| {
                check_file(project, "lint");
                check_file(project, "fmt");
            },
            [
                "INVALID_SCHEMA",
                "version-content-differs",
                ".omhl/checks/fmt.toml",
            ],
        ),
        (
            store_guideline_with_a_newer_field,
            guideline_file,
            [
                "INVALID_RECORD",
                "revision-erases-unknown-field",
                ".omhl/guidelines/money.toml",
            ],
        ),
    ];

    for (store, write_files, [code, detail, path]) in cases {
        let project = Project::with_git("acme");
        store(&project);
        write_files(&project);
        let head = chain_head(&project.db_path());

        let (dry_code, dry_out, dry_err) = load(&project, true);
        let dry_head = chain_head(&project.db_path());
        let (real_code, real_out, real_err) = load(&project, false);

        assert_eq!(
            (dry_code, real_code),
            (ExitCode::from(1), ExitCode::from(1)),
            "{detail}: dry run {dry_out}{dry_err} real {real_out}{real_err}"
        );
        let real: Value = serde_json::from_str(&real_err).expect("the refusal is JSON");
        let dry: Value = serde_json::from_str(&dry_err).expect("the refusal is JSON");
        let answered = |refusal: &Value| {
            let error = &refusal["error"];
            [
                error["code"].clone(),
                error["details"][0]["code"].clone(),
                error["details"][0]["path"].clone(),
            ]
        };
        assert_eq!(answered(&real), [code, detail, path], "{real}");
        assert_eq!(answered(&dry), answered(&real), "{detail}");
        assert_eq!((dry_out, real_out), (String::new(), String::new()));
        assert_eq!(
            (dry_head, chain_head(&project.db_path())),
            (head.clone(), head),
            "{detail}: nothing is written"
        );
    }
}

#[test]
fn it_should_pass_a_load_with_no_change_on_a_database_of_a_newer_program() {
    let project = Project::with_git("acme");
    check_file(&project, "fmt");
    let (code, _, err) = load(&project, false);
    assert_eq!(code, ExitCode::SUCCESS, "{err}");
    store_newer_premise(&project);
    let head = chain_head(&project.db_path());

    let (dry_code, _, dry_err) = load(&project, true);
    let (real_code, _, real_err) = load(&project, false);

    assert_eq!(dry_code, ExitCode::SUCCESS, "{dry_err}");
    assert_eq!(real_code, ExitCode::SUCCESS, "{real_err}");
    assert_eq!(chain_head(&project.db_path()), head);
}

#[test]
fn it_should_pass_the_dry_run_of_more_changes_than_one_batch_takes() {
    let project = Project::with_git("acme");
    for index in 0..51 {
        check_file(&project, &format!("c{index:02}"));
    }

    let (dry_code, _, dry_err) = load(&project, true);
    let (real_code, _, real_err) = load(&project, false);

    assert_eq!(dry_code, ExitCode::SUCCESS, "{dry_err}");
    assert_eq!(real_code, ExitCode::SUCCESS, "{real_err}");
}
