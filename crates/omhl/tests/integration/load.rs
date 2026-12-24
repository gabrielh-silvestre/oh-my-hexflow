use crate::support;

use std::fs;

use hexcore::{AppendRequest, ErrorCode, RecordId};
use omhl::error::OmhlError;
use omhl::extensions::loosening::check_loosens;
use omhl::mechanical::spec::{CheckSpec, SpecError};
use omhl::mechanical::spec_digest;
use serde_json::{Value, json};
use support::appfx::AppFixture;
use support::gate::relation_item;
use support::omhl::{OmhlHarness, acme, node_item, revision_item};
use support::{FakeProbe, loader_author, snap};

const SECRET_MARKER: &str = "SECRET-MARKER-9f3";
const INVALID_TOML: &str = "this is = [not valid";
const A_TOML_PATH: &str = ".omhl/checks/a.toml";

// Montagem das extensions

fn check_toml(how: &str, after: &[&str]) -> String {
    let after_line = if after.is_empty() {
        String::new()
    } else {
        let targets: Vec<String> = after.iter().map(|id| format!("\"{id}\"")).collect();
        format!("after = [{}]\n", targets.join(", "))
    };

    format!("blocking = true\nhow = \"{how}\"\n{after_line}\n[when]\nevent = \"before-commit\"\n")
}

fn guideline_toml(text: &str) -> String {
    format!("kind = \"business\"\ntext = \"{text}\"\n")
}

fn loaded_guideline_data(text: &str) -> Value {
    json!({
        "text": text,
        "kind": "business",
        "force": "in-force",
        "transposition": "not-transposed",
    })
}

fn forge_guideline_revision(fx: &AppFixture, id: &str, data: Value) {
    let base = RecordId::parse(
        fx.get(id)["record_id"]
            .as_str()
            .expect("the guideline has a record id"),
    )
    .expect("valid record id");
    fx.forge(
        loader_author(),
        vec![revision_item(id, "guideline", data, &base)],
    );
}

fn check_data(how: &str) -> Value {
    json!({
        "blocking": true,
        "how": how,
        "when": {"vocabulary": "closed", "event": "before-commit"}
    })
}

/// 50 checks `c01..c50`; `c01 after c02` e `c02 after c01` fecham um ciclo no 2º lote.
fn fixture_with_a_cycle() -> AppFixture {
    let fx = AppFixture::new();
    for n in 1..=50 {
        let after: &[&str] = match n {
            1 => &["checks.c02"],
            2 => &["checks.c01"],
            _ => &[],
        };
        fx.ext()
            .check(&format!("c{n:02}"), &check_toml("Run", after));
    }

    fx
}

// Leitura das respostas

fn loaded(fx: &AppFixture, dry_run: bool) -> Value {
    fx.load(dry_run).expect("the load is accepted")
}

fn refused(fx: &AppFixture) -> Value {
    fx.load(false).expect_err("the load is refused")
}

fn ids_of(nodes: &Value) -> Vec<String> {
    nodes
        .as_array()
        .expect("the nodes are an array")
        .iter()
        .map(|node| node["id"].as_str().expect("the node has an id").to_owned())
        .collect()
}

fn details_of(error: &Value) -> &Vec<Value> {
    error["error"]["details"]
        .as_array()
        .expect("the error has details")
}

fn path_and_code(entry: &Value) -> (String, String) {
    (
        entry["path"].as_str().expect("entry has a path").to_owned(),
        entry["code"].as_str().expect("entry has a code").to_owned(),
    )
}

fn detail_keys(error: &Value) -> Vec<(String, String)> {
    details_of(error).iter().map(path_and_code).collect()
}

fn warning_keys(report: &Value) -> Vec<(String, String)> {
    report["warnings"]
        .as_array()
        .expect("the report has warnings")
        .iter()
        .map(path_and_code)
        .collect()
}

fn key(path: &str, code: &str) -> (String, String) {
    (path.to_owned(), code.to_owned())
}

fn numbers_in(text: &str) -> Vec<u32> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter_map(|part| part.parse().ok())
        .collect()
}

fn total_records(fx: &AppFixture) -> u64 {
    fx.verify()["total_records"]
        .as_u64()
        .expect("verify counts the records")
}

fn retirement_request(fx: &AppFixture, id: &str) -> Value {
    let base = fx.get(id)["record_id"].clone();

    json!({
        "items": [{
            "body": {"kind": "retirement", "lineage": {"kind": "node", "id": id}},
            "base": base,
        }]
    })
}

fn retire(fx: &AppFixture, id: &str) {
    fx.append_as_owner(retirement_request(fx, id))
        .expect("the retirement is accepted");
}

/// A guarda só deixa o client do comando retirar uma diretiva; o arquivo segue na árvore, então o comando recusaria.
fn retire_guideline(fx: &AppFixture, id: &str) {
    fx.append_as_guideline_retirer(retirement_request(fx, id))
        .expect("the retirement is accepted");
}

// Criação e autoria

#[test]
fn it_should_create_checks_and_guidelines() {
    let fx = AppFixture::new();
    fx.ext()
        .check("a", &check_toml("Run A", &[]))
        .guideline("tone", &guideline_toml("Be brief"));

    let report = loaded(&fx, false);

    assert_eq!(report["created"], json!(["checks.a", "guidelines.tone"]));
    assert_eq!(ids_of(&fx.list("check")), vec!["checks.a"]);
    assert_eq!(ids_of(&fx.list("guideline")), vec!["guidelines.tone"]);
    assert_eq!(fx.get("checks.a")["data"], check_data("Run A"));
    assert_eq!(
        fx.get("guidelines.tone")["data"],
        loaded_guideline_data("Be brief")
    );
}

#[test]
fn it_should_author_the_nodes_as_the_loader() {
    let fx = AppFixture::new();
    fx.ext()
        .check("a", &check_toml("Run A", &[]))
        .guideline("tone", &guideline_toml("Be brief"));

    loaded(&fx, false);

    let loader = json!({"client": "loader", "agent": "loader"});
    assert_eq!(fx.get("checks.a")["author"], loader);
    assert_eq!(fx.get("guidelines.tone")["author"], loader);
}

// Dry run

#[test]
fn it_should_write_nothing_on_a_dry_run() {
    let fx = AppFixture::new();
    fx.ext()
        .check("a", &check_toml("Run A", &[]))
        .guideline("tone", &guideline_toml("Be brief"));

    let report = loaded(&fx, true);

    assert_eq!(report["dry_run"], json!(true));
    assert_eq!(report["created"], json!(["checks.a", "guidelines.tone"]));
    assert_eq!(total_records(&fx), 0);
}

#[test]
fn it_should_report_on_a_dry_run_what_the_real_run_does() {
    let fx = AppFixture::new();
    fx.ext()
        .check("a", &check_toml("Run A", &[]))
        .check("b", &check_toml("Run B", &["checks.a"]));

    let dry = loaded(&fx, true);
    let real = loaded(&fx, false);

    for field in ["created", "revised", "relations_created"] {
        assert_eq!(dry[field], real[field], "field {field} differs");
    }
}

// Idempotência e revisão

#[test]
fn it_should_report_unchanged_on_a_second_run() {
    let fx = AppFixture::new();
    fx.ext()
        .check("a", &check_toml("Run A", &[]))
        .guideline("tone", &guideline_toml("Be brief"));
    loaded(&fx, false);
    let records_after_first = total_records(&fx);

    let second = loaded(&fx, false);

    assert_eq!(second["created"], json!([]));
    assert_eq!(second["unchanged"], json!(["checks.a", "guidelines.tone"]));
    assert_eq!(total_records(&fx), records_after_first);
}

#[test]
fn it_should_revise_a_node_when_the_file_changes() {
    let fx = AppFixture::new();
    fx.ext().check("a", &check_toml("Run A", &[]));
    loaded(&fx, false);
    fx.ext().check("a", &check_toml("Run A again", &[]));

    let report = loaded(&fx, false);

    assert_eq!(report["revised"], json!(["checks.a"]));
    assert_eq!(fx.get("checks.a")["data"], check_data("Run A again"));
}

#[test]
fn it_should_not_revise_for_a_comment_only_edit() {
    let fx = AppFixture::new();
    let original = check_toml("Run A", &[]);
    fx.ext().check("a", &original);
    loaded(&fx, false);
    let edited = format!(
        "{}\n\n# a comment added later\n",
        original.replace("blocking = true", "blocking    =    true  # still blocking")
    );
    fx.ext().check("a", &edited);

    let report = loaded(&fx, false);

    assert_eq!(report["unchanged"], json!(["checks.a"]));
    assert_eq!(report["revised"], json!([]));
}

#[test]
fn it_should_create_the_after_relation() {
    let fx = AppFixture::new();
    fx.ext()
        .check("a", &check_toml("Run A", &[]))
        .check("b", &check_toml("Run B", &["checks.a"]));

    let report = loaded(&fx, false);

    assert_eq!(
        report["relations_created"],
        json!([{"from": "checks.b", "to": "checks.a"}])
    );
}

// Aposentadas

#[test]
fn it_should_skip_a_retired_check() {
    let fx = AppFixture::new();
    fx.ext().check("a", &check_toml("Run A", &[]));
    loaded(&fx, false);
    retire(&fx, "checks.a");

    let report = loaded(&fx, false);

    assert_eq!(
        report["skipped"],
        json!([{"id": "checks.a", "code": "extension-retired"}])
    );
    assert_eq!(fx.list("check"), json!([]));
}

#[test]
fn it_should_skip_a_retired_guideline() {
    let fx = AppFixture::new();
    fx.ext().guideline("tone", &guideline_toml("Be brief"));
    loaded(&fx, false);
    retire_guideline(&fx, "guidelines.tone");

    let report = loaded(&fx, false);

    assert_eq!(
        report["skipped"],
        json!([{"id": "guidelines.tone", "code": "extension-retired"}])
    );
    assert_eq!(fx.list("guideline"), json!([]));
}

#[test]
fn it_should_warn_and_still_load_the_rest_when_after_points_to_a_retired_check() {
    let fx = AppFixture::new();
    fx.ext().check("a", &check_toml("Run A", &[]));
    loaded(&fx, false);
    retire(&fx, "checks.a");
    fx.ext()
        .check("b", &check_toml("Run B", &["checks.a"]))
        .check("c", &check_toml("Run C", &[]));

    let report = loaded(&fx, false);

    assert_eq!(
        warning_keys(&report),
        vec![key(".omhl/checks/b.toml", "after-target-retired")]
    );
    assert_eq!(report["created"], json!(["checks.b", "checks.c"]));
    assert_eq!(report["relations_created"], json!([]));
}

// Órfãos

#[test]
fn it_should_report_orphans_without_retiring_them() {
    let fx = AppFixture::new();
    fx.ext().check("a", &check_toml("Run A", &[]));
    loaded(&fx, false);
    fs::remove_file(fx.ext().root().join(A_TOML_PATH)).expect("the file is removed");

    let report = loaded(&fx, false);

    assert_eq!(report["orphans"], json!(["checks.a"]));
    assert_eq!(ids_of(&fx.list("check")), vec!["checks.a"]);
}

#[test]
fn it_should_report_orphan_relations_without_retiring_them() {
    let fx = AppFixture::new();
    fx.ext()
        .check("a", &check_toml("Run A", &[]))
        .check("b", &check_toml("Run B", &["checks.a"]));
    loaded(&fx, false);
    let records_before = total_records(&fx);
    fx.ext().check("b", &check_toml("Run B", &[]));

    let report = loaded(&fx, false);

    assert_eq!(
        report["orphan_relations"],
        json!([{"from": "checks.b", "to": "checks.a"}])
    );
    assert_eq!(total_records(&fx), records_before);
}

// Recusas

#[test]
fn it_should_refuse_invalid_extensions_and_write_nothing() {
    let fx = AppFixture::new();
    fx.ext()
        .check("a", &check_toml("Run A", &[]))
        .check("x", INVALID_TOML);

    let error = refused(&fx);

    assert_eq!(error["error"]["code"], json!("extensions-invalid"));
    assert_eq!(
        detail_keys(&error),
        vec![key(".omhl/checks/x.toml", "invalid-toml")]
    );
    assert_eq!(fx.list("check"), json!([]));
}

#[test]
fn it_should_refuse_a_guideline_without_kind_and_write_nothing() {
    let fx = AppFixture::new();
    fx.ext()
        .check("a", &check_toml("Run A", &[]))
        .guideline("tone", "text = \"Be brief\"\n");

    let error = refused(&fx);

    assert_eq!(error["error"]["code"], json!("extensions-invalid"));
    assert_eq!(
        detail_keys(&error),
        vec![key(".omhl/guidelines/tone.toml", "kind-missing")]
    );
    assert!(
        error["error"]["details"][0]["next_step"]
            .as_str()
            .is_some_and(|step| !step.is_empty()),
        "the detail has no next_step: {error}"
    );
    assert_eq!(fx.list("check"), json!([]));
    assert_eq!(fx.list("guideline"), json!([]));
}

#[test]
fn it_should_refuse_a_guideline_with_an_invalid_kind_and_write_nothing() {
    let fx = AppFixture::new();
    fx.ext()
        .check("a", &check_toml("Run A", &[]))
        .guideline("tone", "kind = \"tecnico\"\ntext = \"Be brief\"\n");

    let error = refused(&fx);

    assert_eq!(error["error"]["code"], json!("extensions-invalid"));
    assert_eq!(
        detail_keys(&error),
        vec![key(".omhl/guidelines/tone.toml", "kind-invalid")]
    );
    assert_eq!(fx.list("check"), json!([]));
    assert_eq!(fx.list("guideline"), json!([]));
}

#[test]
fn it_should_not_echo_file_content_in_the_error() {
    let fx = AppFixture::new();
    fx.ext().check(
        "x",
        &format!("blocking = true\nhow = \"Run\"\n{SECRET_MARKER} = 1\n\n[when]\nevent = \"e\"\n"),
    );

    let error = refused(&fx);

    assert_eq!(error["error"]["code"], json!("extensions-invalid"));
    assert!(
        !error.to_string().contains(SECRET_MARKER),
        "the error echoes the file content: {error}"
    );
}

#[test]
fn it_should_cap_error_details_at_20() {
    let fx = AppFixture::new();
    for n in 1..=25 {
        fx.ext().check(&format!("bad{n:02}"), INVALID_TOML);
    }

    let error = refused(&fx);

    assert_eq!(details_of(&error).len(), 20);
    let message = error["error"]["message"]
        .as_str()
        .expect("the error has a message");
    assert!(
        numbers_in(message).contains(&5),
        "the message does not say 5 were omitted: {message}"
    );
}

#[test]
fn it_should_refuse_a_native_check_id() {
    let fx = AppFixture::new();
    fx.ext().check("run-tests", &check_toml("Run tests", &[]));

    let error = refused(&fx);

    assert_eq!(error["error"]["code"], json!("extensions-invalid"));
    assert_eq!(
        detail_keys(&error),
        vec![key(".omhl/checks/run-tests.toml", "reserved-id")]
    );
}

#[test]
fn it_should_refuse_load_without_a_project_root() {
    let fx = AppFixture::without_root();

    let error = refused(&fx);

    assert_eq!(error["error"]["code"], json!("no-project-root"));
}

// Lotes e carga parcial

#[test]
fn it_should_load_more_than_50_changes_in_batches_and_be_idempotent() {
    let fx = AppFixture::new();
    for n in 1..=51 {
        fx.ext()
            .guideline(&format!("g{n:02}"), &guideline_toml(&format!("Rule {n}")));
    }

    let first = loaded(&fx, false);
    let second = loaded(&fx, false);

    assert_eq!(first["created"].as_array().map(Vec::len), Some(51));
    assert_eq!(second["created"], json!([]));
    assert_eq!(second["unchanged"].as_array().map(Vec::len), Some(51));
    assert_eq!(fx.verify()["ok"], json!(true));
}

#[test]
fn it_should_report_a_partial_load_when_a_later_batch_fails() {
    let fx = fixture_with_a_cycle();

    let error = refused(&fx);

    assert_eq!(error["error"]["code"], json!("CYCLE_REJECTED"));
    let last = details_of(&error).last().expect("the error has details");
    assert_eq!(last["code"], json!("load-partial"));
    assert!(
        last["message"]
            .as_str()
            .expect("the detail has a message")
            .contains("50 of 52"),
        "unexpected message: {last}"
    );
    assert_eq!(fx.list("check").as_array().map(Vec::len), Some(50));

    fx.ext().check("c02", &check_toml("Run", &[]));
    let retried = fx.load(false);
    assert!(
        retried.is_ok(),
        "the load after the fix failed: {retried:?}"
    );
}

#[test]
fn it_should_map_engine_errors_to_the_originating_file() {
    let fx = fixture_with_a_cycle();

    let error = refused(&fx);

    let first = details_of(&error).first().expect("the error has details");
    let path = first["path"].as_str().expect("the detail has a path");
    assert!(
        path == ".omhl/checks/c01.toml" || path == ".omhl/checks/c02.toml",
        "unexpected path: {path}"
    );
}

// Relatório

#[test]
fn it_should_include_the_tenant_and_warnings_in_the_report() {
    let fx = AppFixture::new();
    fx.ext().file(".omhl/checks/.gitkeep", "");

    let report = loaded(&fx, false);

    assert_eq!(report["tenant"], json!("acme"));
    assert_eq!(
        warning_keys(&report),
        vec![key(".omhl/checks/.gitkeep", "hidden-file-ignored")]
    );
}

#[test]
fn it_should_not_warn_about_the_notes_directory() {
    let fx = AppFixture::new();
    fx.ext().file(".omhl/notes/x.md", "note\n");

    let report = loaded(&fx, false);

    assert_eq!(report["warnings"], json!([]));
}

#[test]
fn it_should_report_a_malformed_after_target_without_aborting_the_load() {
    let fx = AppFixture::new();
    fx.ext()
        .check("a", &check_toml("Run A", &[]))
        .check("b", &check_toml("Run B", &["checks.Bad Name"]));

    let error = refused(&fx);

    assert_eq!(error["error"]["code"], json!("extensions-invalid"));
    assert_eq!(
        detail_keys(&error),
        vec![key(".omhl/checks/b.toml", "value-not-allowed")]
    );
}

// Campos mecânicos do check

const REPORT_LINT_TOML: &str = r#"concern = "style"
variant = "lint"
when = { event = "before-commit" }
blocking = true
run = ["cargo", "clippy", "--workspace", "--all-targets", "--locked"]
timeout_secs = 600
expect = [
  { exit = 0, stderr = "(?m)^warning", outcome = "passed_with_warning" },
  { exit = 0, outcome = "passed" },
]
"#;
const REPORT_LINT_MD: &str = "Run clippy on the workspace.\n";
const BAD_REGEX_TOML: &str = r#"blocking = true
how = "Run lint"
run = ["true"]
timeout_secs = 60
expect = [{ exit = 0, stdout = "(unclosed", outcome = "passed" }]
[when]
event = "before-push"
"#;

type CatalogVerdict = Result<(), Vec<(String, String)>>;
type SpecVerdict = Result<(), SpecError>;

fn report_lint_data() -> Value {
    let mut data = support::omhl::check_data("before-commit", "Run clippy on the workspace.", true);
    data["concern"] = json!("style");
    data["variant"] = json!("lint");
    data["run"] = json!([
        "cargo",
        "clippy",
        "--workspace",
        "--all-targets",
        "--locked"
    ]);
    data["timeout_secs"] = json!(600);
    data["expect"] = json!([
        {"exit": 0, "stderr": "(?m)^warning", "outcome": "passed_with_warning"},
        {"exit": 0, "outcome": "passed"},
    ]);

    data
}

fn fx_with_report_lint() -> AppFixture {
    let fx = AppFixture::new();
    fx.ext()
        .check("lint", REPORT_LINT_TOML)
        .markdown("checks", "lint", REPORT_LINT_MD);

    fx
}

fn check_ok() -> Value {
    let mut data = support::omhl::check_data("before-commit", "Run the linter", true);
    data["concern"] = json!("style");
    data["variant"] = json!("lint");
    data["run"] = json!(["cargo", "clippy"]);
    data["timeout_secs"] = json!(120);
    data["expect"] = json!([{"exit": 0, "outcome": "passed"}]);

    data
}

fn check_with(key: &str, value: Value) -> Value {
    let mut data = check_ok();
    data[key] = value;

    data
}

/// Veredito do catálogo: `append` no banco real, como o `loader`; `Err` lista (path, code).
fn catalog_verdict(data: &Value) -> CatalogVerdict {
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')));
    let mut omhl = harness.open();
    let request = AppendRequest {
        tenant: acme(),
        author: loader_author(),
        key: None,
        items: vec![node_item("checks.probe", "check", data.clone())],
    };

    match omhl.append(&request) {
        Ok(_) => Ok(()),
        Err(OmhlError::Hexcore(error)) if error.code == ErrorCode::InvalidRecord => Err(error
            .details
            .iter()
            .map(|detail| (detail.path.clone(), detail.code.clone()))
            .collect()),
        Err(other) => panic!("unexpected refusal: {other:?}"),
    }
}

fn spec_verdict(data: &Value) -> SpecVerdict {
    CheckSpec::from_data(data).map(|_| ())
}

fn verdicts(data: &Value) -> (CatalogVerdict, SpecVerdict) {
    (catalog_verdict(data), spec_verdict(data))
}

fn catalog_refusal(path: &str, code: &str) -> CatalogVerdict {
    Err(vec![key(path, code)])
}

fn spec_refusal(path: &str, code: &'static str) -> SpecVerdict {
    Err(SpecError {
        path: path.to_owned(),
        code,
    })
}

#[test]
fn it_should_load_a_mechanical_check_into_the_database_with_all_its_fields() {
    let fx = fx_with_report_lint();

    let report = loaded(&fx, false);

    assert_eq!(report["created"], json!(["checks.lint"]));
    assert_eq!(fx.get("checks.lint")["data"], report_lint_data());
}

const MOVABLE_TOML: &str = r#"blocking = true
how = "Run the suite"
run = ["true"]
timeout_secs = 60
expect = [{ exit = 0, outcome = "passed" }]

[when]
event = "before-commit"
"#;

#[test]
fn it_should_record_a_new_revision_when_a_check_file_moves_to_before_push() {
    let fx = AppFixture::new();
    fx.ext().check("suite", MOVABLE_TOML);
    loaded(&fx, false);
    fx.ext().check(
        "suite",
        &MOVABLE_TOML.replace("before-commit", "before-push"),
    );

    let report = loaded(&fx, false);

    assert_eq!(
        (
            report["revised"].clone(),
            fx.get("checks.suite")["data"]["when"]["event"].clone()
        ),
        (json!(["checks.suite"]), json!("before-push"))
    );
}

#[test]
fn it_should_keep_the_spec_digest_of_a_check_that_only_changes_event() {
    let moved = MOVABLE_TOML.replace("before-commit", "before-push");
    let digests = |toml: &str| {
        let fx = AppFixture::new();
        fx.ext().check("suite", toml);
        loaded(&fx, false);

        spec_digest(&fx.get("checks.suite")["data"])
    };

    let found = (digests(MOVABLE_TOML), digests(&moved));

    assert_eq!(found.0, found.1);
}

#[test]
fn it_should_report_invalid_extensions_for_a_bad_regex_and_write_nothing() {
    let fx = AppFixture::new();
    let records_before = total_records(&fx);
    fx.ext().check("lint", BAD_REGEX_TOML);

    let error = refused(&fx);

    assert_eq!(error["error"]["code"], json!("extensions-invalid"));
    assert_eq!(
        detail_keys(&error),
        vec![key(".omhl/checks/lint.toml", "regex-invalid")]
    );
    assert_eq!(
        error["error"]["details"][0]["message"],
        json!("regex-invalid at /expect/0/stdout")
    );
    assert_eq!(ids_of(&fx.list("check")), Vec::<String>::new());
    assert_eq!(total_records(&fx), records_before);
    assert!(!error.to_string().contains("unclosed"));
}

#[test]
fn it_should_author_the_loaded_mechanical_check_as_the_loader() {
    let fx = fx_with_report_lint();

    loaded(&fx, false);

    assert_eq!(
        fx.get("checks.lint")["author"],
        json!({"client": "loader", "agent": "loader"})
    );
}

#[test]
fn it_should_agree_with_the_catalog_on_the_number_of_run_items() {
    let at_limit = check_with("run", json!(vec!["x"; 64]));
    let over = check_with("run", json!(vec!["x"; 65]));

    let found = (verdicts(&at_limit), verdicts(&over));

    assert_eq!(
        found,
        (
            (Ok(()), Ok(())),
            (
                catalog_refusal("/items/0/body/data/run", "max-items"),
                spec_refusal("/run", "run-too-many-items")
            )
        )
    );
}

#[test]
fn it_should_agree_with_the_catalog_on_the_length_of_a_run_item() {
    let at_limit = check_with("run", json!(["r".repeat(1000)]));
    let over = check_with("run", json!(["r".repeat(1001)]));

    let found = (verdicts(&at_limit), verdicts(&over));

    assert_eq!(
        found,
        (
            (Ok(()), Ok(())),
            (
                catalog_refusal("/items/0/body/data/run/0", "max-length"),
                spec_refusal("/run/0", "run-item-too-long")
            )
        )
    );
}

#[test]
fn it_should_agree_with_the_catalog_on_the_timeout_range() {
    let mut missing = check_ok();
    missing
        .as_object_mut()
        .expect("the check data is an object")
        .remove("timeout_secs");

    let found = (
        verdicts(&check_with("timeout_secs", json!(1))),
        verdicts(&check_with("timeout_secs", json!(7200))),
        verdicts(&check_with("timeout_secs", json!(0))),
        verdicts(&check_with("timeout_secs", json!(7201))),
        verdicts(&missing),
    );

    assert_eq!(
        found,
        (
            (Ok(()), Ok(())),
            (Ok(()), Ok(())),
            (
                catalog_refusal("/items/0/body/data/timeout_secs", "minimum"),
                spec_refusal("/timeout_secs", "timeout-out-of-range")
            ),
            (
                catalog_refusal("/items/0/body/data/timeout_secs", "maximum"),
                spec_refusal("/timeout_secs", "timeout-out-of-range")
            ),
            (
                catalog_refusal("/items/0/body/data", "any-of"),
                spec_refusal("/timeout_secs", "timeout-missing")
            ),
        )
    );
}

#[test]
fn it_should_agree_with_the_catalog_on_the_number_of_expect_rules() {
    let rule = json!({"exit": 0, "outcome": "passed"});
    let at_limit = check_with("expect", json!(vec![rule.clone(); 16]));
    let over = check_with("expect", json!(vec![rule; 17]));

    let found = (verdicts(&at_limit), verdicts(&over));

    assert_eq!(
        found,
        (
            (Ok(()), Ok(())),
            (
                catalog_refusal("/items/0/body/data/expect", "max-items"),
                spec_refusal("/expect", "expect-too-many-rules")
            )
        )
    );
}

// Afrouxamento de check já gravado

const RUN_TOML: &str = r#"blocking = true
how = "Run lint"
run = ["true"]
timeout_secs = 60
expect = [{ exit = 0, outcome = "passed" }]
[when]
event = "before-commit"
"#;
const NON_BLOCKING_TOML: &str =
    "blocking = false\nhow = \"Run A\"\n\n[when]\nevent = \"before-commit\"\n";
const NO_RUN_TOML: &str =
    "blocking = true\nhow = \"Run lint\"\n\n[when]\nevent = \"before-commit\"\n";

fn gate_data(blocking: bool, event: &str, run: Option<Value>) -> Value {
    let mut data = support::omhl::check_data(event, "Run A", blocking);
    if let Some(run) = run {
        data["run"] = run;
    }

    data
}

fn refused_code(error: &Value) -> &str {
    error["error"]["code"]
        .as_str()
        .expect("the error has a code")
}

#[test]
fn it_should_refuse_a_revision_that_turns_blocking_off() {
    let fx = AppFixture::new();
    fx.ext().check("a", &check_toml("Run A", &[]));
    loaded(&fx, false);
    fx.ext().check("a", NON_BLOCKING_TOML);

    let error = refused(&fx);

    assert_eq!(refused_code(&error), "check-loosening-refused");
}

#[test]
fn it_should_refuse_a_revision_that_removes_the_run() {
    let fx = AppFixture::new();
    fx.ext().check("lint", RUN_TOML);
    loaded(&fx, false);
    fx.ext().check("lint", NO_RUN_TOML);

    let error = refused(&fx);

    assert_eq!(refused_code(&error), "check-loosening-refused");
}

#[test]
fn it_should_write_nothing_of_the_batch_when_a_revision_loosens_a_check() {
    let fx = AppFixture::new();
    fx.ext().check("a", &check_toml("Run A", &[]));
    loaded(&fx, false);
    let records_before = total_records(&fx);
    fx.ext()
        .check("a", NON_BLOCKING_TOML)
        .check("b", &check_toml("Run B", &[]));

    refused(&fx);

    assert_eq!(total_records(&fx), records_before);
}

#[test]
fn it_should_keep_the_stored_check_when_the_loosening_is_refused() {
    let fx = AppFixture::new();
    fx.ext().check("a", &check_toml("Run A", &[]));
    loaded(&fx, false);
    fx.ext().check("a", NON_BLOCKING_TOML);

    refused(&fx);

    assert_eq!(fx.get("checks.a")["data"], check_data("Run A"));
}

#[test]
fn it_should_refuse_the_loosening_on_a_dry_run_too() {
    let fx = AppFixture::new();
    fx.ext().check("a", &check_toml("Run A", &[]));
    loaded(&fx, false);
    fx.ext().check("a", NON_BLOCKING_TOML);

    let error = fx.load(true).expect_err("the dry run is refused");

    assert_eq!(refused_code(&error), "check-loosening-refused");
}

#[test]
fn it_should_load_a_new_non_blocking_check() {
    let fx = AppFixture::new();
    fx.ext().check("a", NON_BLOCKING_TOML);

    let report = loaded(&fx, false);

    assert_eq!(report["created"], json!(["checks.a"]));
}

#[test]
fn it_should_accept_a_revision_that_turns_blocking_on() {
    let fx = AppFixture::new();
    fx.ext().check("a", NON_BLOCKING_TOML);
    loaded(&fx, false);
    fx.ext().check("a", &check_toml("Run A", &[]));

    let report = loaded(&fx, false);

    assert_eq!(report["revised"], json!(["checks.a"]));
}

#[test]
fn it_should_accept_a_revision_that_only_changes_the_run() {
    let fx = AppFixture::new();
    fx.ext().check("lint", RUN_TOML);
    loaded(&fx, false);
    fx.ext()
        .check("lint", &RUN_TOML.replace("[\"true\"]", "[\"false\"]"));

    let report = loaded(&fx, false);

    assert_eq!(report["revised"], json!(["checks.lint"]));
}

#[test]
fn it_should_classify_blocking_turned_off_as_a_loosening() {
    let before = gate_data(true, "before-commit", None);
    let after = gate_data(false, "before-commit", None);

    assert!(check_loosens(&before, &after));
}

#[test]
fn it_should_classify_the_run_removal_as_a_loosening() {
    let before = gate_data(true, "before-commit", Some(json!(["true"])));
    let after = gate_data(true, "before-commit", None);

    assert!(check_loosens(&before, &after));
}

#[test]
fn it_should_classify_a_blocking_check_moved_out_of_the_required_events_as_a_loosening() {
    let before = gate_data(true, "before-commit", None);
    let after = gate_data(true, "after-merge", None);

    assert!(check_loosens(&before, &after));
}

#[test]
fn it_should_not_classify_blocking_turned_on_as_a_loosening() {
    let before = gate_data(false, "before-commit", None);
    let after = gate_data(true, "before-commit", None);

    assert!(!check_loosens(&before, &after));
}

#[test]
fn it_should_not_classify_a_move_between_required_events_as_a_loosening() {
    let before = gate_data(true, "before-commit", None);
    let after = gate_data(true, "before-push", None);

    assert!(!check_loosens(&before, &after));
}

#[test]
fn it_should_not_classify_a_non_blocking_check_moved_out_of_the_required_events_as_a_loosening() {
    let before = gate_data(false, "before-commit", None);
    let after = gate_data(false, "after-merge", None);

    assert!(!check_loosens(&before, &after));
}

// Eventos de um check de projeto

const RUNNABLE: [&str; 3] = ["before-commit", "before-push", "before-merge"];
const INSTRUCTION: &str = "before-publishing-review-comments";

fn event_toml(event: &str, blocking: bool, run: bool) -> String {
    let run_lines = if run {
        "run = [\"true\"]\ntimeout_secs = 60\nexpect = [{ exit = 0, outcome = \"passed\" }]\n"
    } else {
        ""
    };

    format!("blocking = {blocking}\nhow = \"Run it\"\n{run_lines}\n[when]\nevent = \"{event}\"\n")
}

fn load_of(event: &str, blocking: bool, run: bool) -> Result<Value, Value> {
    let fx = AppFixture::new();
    fx.ext().check("a", &event_toml(event, blocking, run));

    fx.load(false)
}

#[test]
fn it_should_accept_a_project_check_on_each_runnable_event_with_and_without_run() {
    let refusals: Vec<(&str, bool, bool)> = RUNNABLE
        .iter()
        .flat_map(|event| [(*event, true), (*event, false)])
        .flat_map(|(event, run)| [(event, true, run), (event, false, run)])
        .filter(|(event, blocking, run)| load_of(event, *blocking, *run).is_err())
        .collect();

    assert_eq!(refusals, vec![]);
}

#[test]
fn it_should_accept_an_instruction_event_check_without_run_blocking_or_not() {
    let refusals: Vec<bool> = [true, false]
        .into_iter()
        .filter(|blocking| load_of(INSTRUCTION, *blocking, false).is_err())
        .collect();

    assert_eq!(refusals, Vec::<bool>::new());
}

#[test]
fn it_should_refuse_an_instruction_event_check_with_run_as_not_runnable() {
    let codes: Vec<Vec<(String, String)>> = [true, false]
        .into_iter()
        .map(|blocking| detail_keys(&load_of(INSTRUCTION, blocking, true).expect_err("refused")))
        .collect();

    let expected = vec![key(A_TOML_PATH, "event-not-runnable")];
    assert_eq!(codes, vec![expected.clone(), expected]);
}

#[test]
fn it_should_refuse_an_invented_event_listing_the_four_event_names() {
    let error = load_of("before-lunch", true, false).expect_err("refused");

    let detail = &details_of(&error)[0];

    assert_eq!(detail["code"], json!("event-unsupported"));
    for name in ["before-commit", "before-push", "before-merge", INSTRUCTION] {
        assert!(
            detail["message"].as_str().is_some_and(|m| m.contains(name)),
            "{name} is missing from {detail}"
        );
    }
}

#[test]
fn it_should_refuse_moving_a_blocking_check_from_before_push_to_the_instruction_event() {
    let fx = AppFixture::new();
    fx.ext().check("a", &event_toml("before-push", true, false));
    loaded(&fx, false);
    fx.ext().check("a", &event_toml(INSTRUCTION, true, false));

    let error = refused(&fx);

    assert_eq!(refused_code(&error), "check-loosening-refused");
}

const GUIDELINE_TONE: &str = "guidelines.tone";

#[test]
fn it_should_skip_a_declared_guideline_whose_stored_node_is_force_retired() {
    let fx = AppFixture::new();
    fx.ext().guideline("tone", &guideline_toml("Be brief"));
    loaded(&fx, false);
    fx.guideline_retire(GUIDELINE_TONE, None)
        .expect("the guideline is retired");
    let records_before = total_records(&fx);

    let report = loaded(&fx, false);

    assert_eq!(
        report["skipped"],
        json!([{"id": GUIDELINE_TONE, "code": "extension-retired"}])
    );
    assert_eq!(total_records(&fx), records_before);
}

#[test]
fn it_should_keep_transposition_axes_when_a_guideline_file_changes() {
    let fx = AppFixture::new();
    fx.ext().guideline("tone", &guideline_toml("Be brief"));
    loaded(&fx, false);
    forge_guideline_revision(
        &fx,
        GUIDELINE_TONE,
        json!({
            "text": "Be brief",
            "kind": "business",
            "transposition": "partially-transposed",
            "transposition_confirmed_by": {
                "by": "person:owner",
                "question": "Is it done?",
                "answer": "Yes.",
            },
        }),
    );
    fx.ext().guideline("tone", &guideline_toml("Be brief v2"));

    let report = loaded(&fx, false);

    assert_eq!(report["revised"], json!([GUIDELINE_TONE]));
    assert_eq!(
        fx.get(GUIDELINE_TONE)["data"],
        json!({
            "text": "Be brief v2",
            "kind": "business",
            "force": "in-force",
            "transposition": "partially-transposed",
            "transposition_confirmed_by": {
                "by": "person:owner",
                "question": "Is it done?",
                "answer": "Yes.",
            },
        })
    );
}

#[test]
fn it_should_not_revise_a_guideline_on_load_when_the_file_is_unchanged_but_axes_are_stored() {
    let fx = AppFixture::new();
    fx.ext().guideline("tone", &guideline_toml("Be brief"));
    loaded(&fx, false);
    forge_guideline_revision(
        &fx,
        GUIDELINE_TONE,
        json!({
            "text": "Be brief",
            "kind": "business",
            "transposition": "transposed",
        }),
    );
    let records_before = total_records(&fx);

    let report = loaded(&fx, false);

    assert_eq!(report["unchanged"], json!([GUIDELINE_TONE]));
    assert_eq!(report["revised"], json!([]));
    assert_eq!(total_records(&fx), records_before);
}

#[test]
fn it_should_not_report_a_force_retired_guideline_as_an_orphan_when_its_file_is_gone() {
    let fx = AppFixture::new();
    fx.ext().guideline("tone", &guideline_toml("Be brief"));
    loaded(&fx, false);
    fx.guideline_retire(GUIDELINE_TONE, None)
        .expect("the guideline is retired");
    fs::remove_file(fx.ext().root().join(".omhl/guidelines/tone.toml"))
        .expect("the guideline file is removed");

    let report = loaded(&fx, false);

    assert_eq!(report["orphans"], json!([]));
}

// A relação rests-on declarada no TOML da diretiva

fn rests_on_toml(text: &str, kind: &str, rests_on: &[&str]) -> String {
    let quoted: Vec<String> = rests_on.iter().map(|id| format!("\"{id}\"")).collect();
    let rests_on_line = if rests_on.is_empty() {
        String::new()
    } else {
        format!("rests_on = [{}]\n", quoted.join(", "))
    };

    format!("kind = \"{kind}\"\ntext = \"{text}\"\n{rests_on_line}")
}

/// `guidelines.base` e `guidelines.child`, que declara apoiar-se na base.
fn fixture_with_a_rests_on_edge() -> AppFixture {
    let fx = AppFixture::new();
    fx.ext()
        .guideline("base", &rests_on_toml("Base rule", "business", &[]))
        .guideline(
            "child",
            &rests_on_toml("Child rule", "business", &["guidelines.base"]),
        );

    fx
}

fn has_edge(entries: &Value, from: &str, to: &str) -> bool {
    entries
        .as_array()
        .expect("the entries are an array")
        .iter()
        .any(|entry| entry["from"] == json!(from) && entry["to"] == json!(to))
}

#[test]
fn it_should_create_the_rests_on_relation_declared_in_the_toml() {
    let fx = fixture_with_a_rests_on_edge();

    let report = loaded(&fx, false);

    assert!(
        has_edge(
            &report["relations_created"],
            "guidelines.child",
            "guidelines.base"
        ),
        "{report}"
    );
    assert_eq!(
        fx.relation_edges("rests-on"),
        vec![("guidelines.child".to_owned(), "guidelines.base".to_owned())]
    );
}

#[test]
fn it_should_create_nothing_on_a_second_load_of_the_same_rests_on_files() {
    let fx = fixture_with_a_rests_on_edge();
    loaded(&fx, false);
    let records_after_first = total_records(&fx);

    let second = loaded(&fx, false);

    assert_eq!(second["relations_created"], json!([]));
    assert_eq!(
        second["unchanged"],
        json!(["guidelines.base", "guidelines.child"])
    );
    assert_eq!(total_records(&fx), records_after_first);
}

#[test]
fn it_should_keep_the_rests_on_relation_live_and_list_it_as_an_orphan_when_the_toml_drops_it() {
    let fx = fixture_with_a_rests_on_edge();
    loaded(&fx, false);
    let records_before = total_records(&fx);
    fx.ext()
        .guideline("child", &rests_on_toml("Child rule", "business", &[]));

    let report = loaded(&fx, false);

    assert!(
        has_edge(
            &report["orphan_relations"],
            "guidelines.child",
            "guidelines.base"
        ),
        "{report}"
    );
    assert_eq!(
        fx.relation_edges("rests-on"),
        vec![("guidelines.child".to_owned(), "guidelines.base".to_owned())]
    );
    assert_eq!(total_records(&fx), records_before);
}

#[test]
fn it_should_count_a_hand_made_rests_on_relation_as_a_live_pair() {
    let fx = AppFixture::new();
    fx.ext()
        .guideline("base", &rests_on_toml("Base rule", "business", &[]))
        .guideline("child", &rests_on_toml("Child rule", "business", &[]));
    loaded(&fx, false);
    fx.forge(
        loader_author(),
        vec![relation_item(
            "rests-on",
            "guidelines.child",
            "guidelines.base",
        )],
    );
    let records_before = total_records(&fx);
    fx.ext().guideline(
        "child",
        &rests_on_toml("Child rule", "business", &["guidelines.base"]),
    );

    let report = loaded(&fx, false);

    assert_eq!(report["relations_created"], json!([]));
    assert_eq!(total_records(&fx), records_before);
}

#[test]
fn it_should_refuse_a_rests_on_target_of_kind_architecture_and_load_again_safely() {
    let fx = AppFixture::new();
    fx.ext()
        .guideline("base", &rests_on_toml("Base rule", "architecture", &[]))
        .guideline(
            "child",
            &rests_on_toml("Child rule", "business", &["guidelines.base"]),
        );

    let error = refused(&fx);

    assert!(
        error.to_string().contains("rests-on-architecture"),
        "the refusal is not the architecture rule: {error}"
    );
    assert!(fx.relation_edges("rests-on").is_empty());
    fx.ext()
        .guideline("child", &rests_on_toml("Child rule", "business", &[]));
    let retried = fx.load(false);
    assert!(
        retried.is_ok(),
        "the load after the fix failed: {retried:?}"
    );
}
