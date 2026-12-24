use crate::support::{Harness, TICKET, append, node, relation, sid, stored_data, tenant};
use hexcore::Version;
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

#[test]
fn it_should_keep_the_first_decision_rule_beside_the_current_one_with_the_optional_discarded_option()
 {
    let harness = Harness::new();
    let mut hexcore = harness.open(&TICKET, &[]);
    let evidence = json!([{"source": "docs", "summary": "the docs say so"}]);
    let without = json!({"text": "use a local file", "evidence": evidence});
    let mut with = without.clone();
    with["discarded"] = json!({"option": "a server", "reason": "nothing to run it"});
    let (types, _) = hexlog::histories(&TICKET).expect("the histories build");

    append(
        &mut hexcore,
        vec![
            node("decisions.without", "decision", without),
            node("decisions.with", "decision", with),
        ],
    )
    .expect("the decisions are appended");

    let history: Vec<_> = types
        .iter()
        .flat_map(|found| &found.versions)
        .filter(|(_, definition)| definition.name.as_str() == "decision")
        .map(|(version, definition)| {
            let declares = definition.schema["properties"].get("discarded").is_some();
            (*version, declares, definition.schema["required"].clone())
        })
        .collect();
    let required = json!(["text", "evidence"]);
    let first = Version { major: 1, minor: 0 };
    let current = Version { major: 1, minor: 1 };
    assert_eq!(
        history,
        [(first, false, required.clone()), (current, true, required)]
    );
    for id in ["decisions.without", "decisions.with"] {
        let stored = hexcore.get(&tenant(), &sid(id)).expect("the node is read");
        let version = stored.expect("the node exists").version;
        assert_eq!(version, Some(current), "{id}");
    }
}
