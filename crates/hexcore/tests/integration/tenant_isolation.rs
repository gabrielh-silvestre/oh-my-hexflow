use crate::support;

use hexcore::{Config, ErrorCode, Hexcore, VerifyPolicy};
use serde_json::json;
use support::catalog::reference_catalog;
use support::tamper::Tamper;
use support::{DEFINITIONS, Harness, assert_refusal, node, node_lineage, request, sid, tenant};

/// Grava um node `note` no tenant `name`, sem `key`.
fn write_note(hexcore: &mut Hexcore<'_>, name: &str, id: &str, text: &str) {
    hexcore
        .append(&request(
            name,
            None,
            vec![node(id, "note", json!({ "text": text }))],
        ))
        .expect("the note is appended");
}

/// Banco com os tenants `acme` e `beta`, cada um com dois nodes.
fn two_tenants(harness: &Harness) {
    let mut hexcore = harness.open_acme();
    hexcore
        .ensure_tenant(&tenant("beta"))
        .expect("tenant beta is created");
    for name in ["acme", "beta"] {
        write_note(&mut hexcore, name, "a.one", "one");
        write_note(&mut hexcore, name, "a.two", "two");
    }
}

fn is_ok(harness: &Harness, name: &str) -> bool {
    harness
        .open()
        .verify_chain(&tenant(name), None)
        .expect("verification runs")
        .ok
}

#[test]
fn it_should_keep_tenant_a_valid_when_tenant_b_is_tampered() {
    let harness = Harness::new();
    two_tenants(&harness);
    let changed = Tamper::open(&harness.db_path()).execute(
        "UPDATE records SET hash = ? WHERE tenant = ? AND seq = 1",
        &[&"f".repeat(64), "beta"],
    );

    let (acme_ok, beta_ok) = (is_ok(&harness, "acme"), is_ok(&harness, "beta"));

    assert_eq!(changed, 1);
    assert!(acme_ok);
    assert!(!beta_ok);
}

#[test]
fn it_should_keep_tenant_a_valid_when_every_row_of_tenant_b_is_removed() {
    let harness = Harness::new();
    two_tenants(&harness);
    let removed =
        Tamper::open(&harness.db_path()).execute("DELETE FROM records WHERE tenant = ?", &["beta"]);

    let acme_ok = is_ok(&harness, "acme");

    assert_eq!(removed, DEFINITIONS + 2);
    assert!(acme_ok);
}

#[test]
fn it_should_derive_different_anchors_for_different_tenants() {
    let harness = Harness::new();
    let mut hexcore = harness.open();

    let acme = hexcore
        .ensure_tenant(&tenant("acme"))
        .expect("acme is created");
    let beta = hexcore
        .ensure_tenant(&tenant("beta"))
        .expect("beta is created");

    assert_ne!(acme.anchor, beta.anchor);
}

#[test]
fn it_should_give_different_hashes_to_identical_content_in_different_tenants() {
    let harness = Harness::new();
    two_tenants(&harness);
    let mut hexcore = harness.open();

    let acme = hexcore
        .chain_head(&tenant("acme"))
        .expect("acme chain head");
    let beta = hexcore
        .chain_head(&tenant("beta"))
        .expect("beta chain head");

    assert_eq!(acme.seq, beta.seq);
    assert_ne!(acme.hash, beta.hash);
}

#[test]
fn it_should_scope_semantic_ids_per_tenant() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    hexcore
        .ensure_tenant(&tenant("beta"))
        .expect("tenant beta is created");
    write_note(&mut hexcore, "acme", "a.one", "from acme");

    write_note(&mut hexcore, "beta", "a.one", "from beta");

    let acme = hexcore
        .get(&tenant("acme"), &sid("a.one"))
        .unwrap()
        .unwrap();
    let beta = hexcore
        .get(&tenant("beta"), &sid("a.one"))
        .unwrap()
        .unwrap();
    assert_eq!(acme.data, json!({"text": "from acme"}));
    assert_eq!(beta.data, json!({"text": "from beta"}));
    assert_ne!(acme.record_id, beta.record_id);
}

#[test]
fn it_should_report_tenant_not_found_when_verifying_an_unknown_tenant() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();

    let result = hexcore.verify_chain(&tenant("ghost"), None);

    let Err(error) = result else {
        panic!("an unknown tenant is refused");
    };

    assert_refusal(
        &error,
        ErrorCode::TenantNotFound,
        "tenant-not-found",
        "/tenant",
    );
}

#[test]
fn it_should_refuse_a_write_to_an_unknown_tenant_the_same_way_under_both_policies() {
    for verify_policy in [VerifyPolicy::Tail, VerifyPolicy::Full] {
        let harness = Harness::new();
        let config = Config {
            verify_policy,
            ..harness.config()
        };
        let mut hexcore = harness.open_with(&config, reference_catalog());

        let malformed = hexcore
            .append(&request("ghost", None, Vec::new()))
            .unwrap_err();
        let well_formed = hexcore
            .append(&request(
                "ghost",
                None,
                vec![node("a.one", "note", json!({}))],
            ))
            .unwrap_err();
        let head = hexcore.chain_head(&tenant("ghost")).unwrap_err();

        assert_refusal(&malformed, ErrorCode::InvalidInput, "batch-size", "/items");
        assert_refusal(
            &well_formed,
            ErrorCode::TenantNotFound,
            "tenant-not-found",
            "/tenant",
        );
        assert_eq!(head.code, ErrorCode::TenantNotFound);
    }
}

#[test]
fn it_should_isolate_get_and_lineage_reads_by_tenant() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    hexcore
        .ensure_tenant(&tenant("beta"))
        .expect("tenant beta is created");
    let beta_outcome = hexcore
        .append(&request(
            "beta",
            None,
            vec![node("b.one", "note", json!({}))],
        ))
        .unwrap();
    let beta_id = beta_outcome.records[0].id.clone();

    let foreign_node = hexcore.get(&tenant("acme"), &sid("b.one")).unwrap();
    let foreign_revisions = hexcore
        .lineage_records(&tenant("acme"), &node_lineage("b.one"))
        .unwrap();
    let own_node = hexcore.get(&tenant("beta"), &sid("b.one")).unwrap();

    assert_eq!(foreign_node, None);
    assert_eq!(foreign_revisions, Vec::new());
    assert_eq!(own_node.unwrap().record_id, beta_id);
}

#[test]
fn it_should_verify_each_tenant_against_only_its_own_batches() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    hexcore.ensure_tenant(&tenant("beta")).unwrap();
    hexcore
        .append(&request(
            "acme",
            Some("k1"),
            vec![
                node("a.one", "note", json!({})),
                node("a.two", "note", json!({})),
            ],
        ))
        .unwrap();
    hexcore
        .append(&request(
            "acme",
            Some("k2"),
            vec![node("a.three", "note", json!({}))],
        ))
        .unwrap();
    hexcore
        .append(&request(
            "acme",
            Some("k3"),
            vec![node("a.four", "note", json!({}))],
        ))
        .unwrap();
    hexcore
        .append(&request(
            "beta",
            Some("k1"),
            vec![node("b.one", "note", json!({}))],
        ))
        .unwrap();
    hexcore
        .append(&request(
            "beta",
            Some("k2"),
            vec![
                node("b.two", "note", json!({})),
                node("b.three", "note", json!({})),
            ],
        ))
        .unwrap();

    let acme_report = hexcore.verify_chain(&tenant("acme"), None).unwrap();
    let beta_report = hexcore.verify_chain(&tenant("beta"), None).unwrap();

    assert!(acme_report.ok);
    assert_eq!(acme_report.total_records, DEFINITIONS + 4);
    assert!(beta_report.ok);
    assert_eq!(beta_report.total_records, DEFINITIONS + 3);
}
