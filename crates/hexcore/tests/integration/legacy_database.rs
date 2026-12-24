use std::path::PathBuf;

use crate::support;

use hexcore::IdGenerator;
use serde_json::json;
use support::{DEFINITIONS, Harness, append_one, commit, node, sid, tenant, tree, with_snapshot};

// Banco gravado enquanto o motor só conhecia referências de git. Não regenerar: o valor do
// arquivo é ter sido escrito pelo código antigo.
fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/git_references_only.dbfix")
}

#[test]
fn it_should_open_verify_and_extend_a_database_written_with_git_references_only() {
    let harness = Harness::new();
    std::fs::copy(fixture(), harness.db_path()).expect("fixture is copied");
    // Os ids sequenciais recomeçariam nos que o banco já tem.
    for _ in 0..100 {
        harness.ids.next();
    }

    let mut hexcore = harness.open();
    let before = hexcore.verify_chain(&tenant("acme"), None).unwrap();
    let commit_view = hexcore
        .get(&tenant("acme"), &sid("a.one"))
        .unwrap()
        .unwrap();
    let tree_view = hexcore
        .get(&tenant("acme"), &sid("a.two"))
        .unwrap()
        .unwrap();
    append_one(
        &mut hexcore,
        with_snapshot(node("a.three", "strict-note", json!({})), commit('c')),
    );
    let after = hexcore.verify_chain(&tenant("acme"), None).unwrap();

    assert!(before.ok);
    assert_eq!(before.total_records, 2);
    assert_eq!(commit_view.snapshot, Some(commit('a')));
    assert_eq!(tree_view.snapshot, Some(tree('b')));
    assert!(after.ok);
    // Os três records mais as cinco definições do catálogo de referência, gravadas na primeira escrita.
    assert_eq!(after.total_records, DEFINITIONS + 3);
}
