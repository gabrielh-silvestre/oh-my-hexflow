use crate::support::{Harness, TICKET, append, node, relation, stored_data, tenant};
use serde_json::json;

#[test]
fn it_should_write_and_read_back_the_four_types_and_a_relation_in_a_verified_chain() {
    let harness = Harness::new();
    let mut hexcore = harness.open(&TICKET, &[]);
    let premise = json!({"text": "the store is local", "status": "assumed"});
    let guideline = json!({"text": "keep data local", "kind": "architecture"});
    let decision = json!({
        "text": "use a local file",
        "evidence": [{"source": "docs", "summary": "the docs say so"}],
    });
    let gap = json!({"question": "which format?", "context": "not chosen yet"});

    append(
        &mut hexcore,
        vec![
            node("premises.local", "premise", premise.clone()),
            node("guidelines.local", "guideline", guideline.clone()),
            node("decisions.file", "decision", decision.clone()),
            node("gaps.format", "gap", gap.clone()),
            relation("supports", "premises.local", "decisions.file"),
        ],
    )
    .expect("the records are appended");

    assert_eq!(stored_data(&mut hexcore, "premises.local"), premise);
    assert_eq!(stored_data(&mut hexcore, "guidelines.local"), guideline);
    assert_eq!(stored_data(&mut hexcore, "decisions.file"), decision);
    assert_eq!(stored_data(&mut hexcore, "gaps.format"), gap);
    let report = hexcore
        .verify_chain(&tenant(), None)
        .expect("verification runs");
    assert!(report.ok);
    assert_eq!(report.total_breaks, 0);
}
