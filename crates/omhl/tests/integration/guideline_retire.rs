use crate::support;

use hexcore::{Author, Lineage};
use serde_json::{Value, json};
use support::appfx::{AppFixture, RETIRE_SLUG_MARK};
use support::guideline_retire::{BRIEF, REASON, TONE, no_destination_warning};
use support::loader_author;
use support::omhl::{acme, check_data, decision_data, node_item, work_item_data};
use support::sid;

/// Um work item com tipo sem átomo: o `close` não procura o branch, e a fixture não tem repositório.
fn typed_work_item(title: &str) -> serde_json::Value {
    let mut data = work_item_data(title);
    data["type"] = serde_json::json!("chore");
    data
}

const OLD: &str = "guidelines.old";
const MID: &str = "guidelines.mid";
const NEW: &str = "guidelines.new";
const GHOST: &str = "guidelines.ghost";
const FORMER_NATIVE_GUIDELINE: &str = "guidelines.commit-policy";
const W1: &str = "work-items.w1";
const DECISION: &str = "decisions.d1";
const DECISIONS_ANCHORED: &str = "decisions-anchored";
const ANCHORS_CONFIRMED: &str = "anchors-confirmed";
const RETIRE_ADJ: &str = "harness-adjustments.retire-adj";
const RETIRE_WI: &str = "work-items.retire-adj";

// Apoio

fn refused(result: Result<Value, Value>) -> Value {
    result.expect_err("the retirement is refused")
}

fn code_and_pointer(error: &Value) -> (Value, Value) {
    (
        error["error"]["code"].clone(),
        error["error"]["details"][0]["path"].clone(),
    )
}

fn total_records(fx: &AppFixture) -> u64 {
    fx.verify()["total_records"]
        .as_u64()
        .expect("verify counts the records")
}

fn context_has(fx: &AppFixture, id: &str) -> bool {
    fx.render()["text"]
        .as_str()
        .expect("the render has a text")
        .contains(id)
}

fn question_passed(gate: &Value, label: &str) -> bool {
    gate["questions"]
        .as_array()
        .expect("the gate lists its questions")
        .iter()
        .find(|question| question["label"] == label)
        .unwrap_or_else(|| panic!("the gate asks {label}: {gate}"))["passed"]
        .as_bool()
        .expect("the question has a verdict")
}

fn node_wire(id: &str, type_name: &str, data: &Value) -> Value {
    json!({ "body": { "kind": "node", "id": id, "type": type_name, "data": data } })
}

#[test]
fn it_should_refuse_a_former_native_guideline_as_not_found_when_not_loaded() {
    let fx = AppFixture::new();

    let error = refused(fx.guideline_retire(FORMER_NATIVE_GUIDELINE, None));

    assert_eq!(
        code_and_pointer(&error),
        (json!("guideline-not-found"), json!("/id"))
    );
}

#[test]
fn it_should_refuse_a_nonexistent_guideline_as_not_found() {
    let fx = AppFixture::new();

    let error = refused(fx.guideline_retire(GHOST, None));

    assert_eq!(
        code_and_pointer(&error),
        (json!("guideline-not-found"), json!("/id"))
    );
}

#[test]
fn it_should_refuse_an_already_retired_guideline_as_not_found() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone"]);
    fx.guideline_retire(TONE, None)
        .expect("the guideline is retired");

    let error = refused(fx.guideline_retire(TONE, None));

    assert_eq!(
        code_and_pointer(&error),
        (json!("guideline-retired"), json!("/id"))
    );
}

#[test]
fn it_should_refuse_a_node_that_is_not_a_guideline_as_not_found() {
    let fx = AppFixture::new();
    let decision = node_wire(DECISION, "decision", &decision_data("use sqlite", None));
    fx.append_as_user(json!({ "items": [decision] }))
        .expect("the decision is accepted");

    let error = refused(fx.guideline_retire(DECISION, None));

    assert_eq!(
        code_and_pointer(&error),
        (json!("guideline-not-found"), json!("/id"))
    );
}

// Sucessora

#[test]
fn it_should_refuse_a_successor_that_is_not_current() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone", "brief"]);
    fx.guideline_retire(BRIEF, None)
        .expect("the successor is retired");

    let error = refused(fx.guideline_retire(TONE, Some(BRIEF)));

    assert_eq!(
        code_and_pointer(&error),
        (json!("successor-not-current"), json!("/by"))
    );
}

#[test]
fn it_should_refuse_a_successor_that_does_not_exist() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone"]);

    let error = refused(fx.guideline_retire(TONE, Some(GHOST)));

    assert_eq!(
        code_and_pointer(&error),
        (json!("successor-not-current"), json!("/by"))
    );
}

#[test]
fn it_should_refuse_a_successor_that_is_not_a_guideline() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone"]);
    let decision = node_wire(DECISION, "decision", &decision_data("use sqlite", None));
    fx.append_as_user(json!({ "items": [decision] }))
        .expect("the decision is accepted");

    let error = refused(fx.guideline_retire(TONE, Some(DECISION)));

    assert_eq!(
        code_and_pointer(&error),
        (json!("successor-not-current"), json!("/by"))
    );
}

#[test]
fn it_should_refuse_a_successor_equal_to_the_retired_id() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone"]);

    let error = refused(fx.guideline_retire(TONE, Some(TONE)));

    assert_eq!(
        code_and_pointer(&error),
        (json!("successor-is-self"), json!("/by"))
    );
}

#[test]
fn it_should_refuse_a_supersedes_cycle() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["old", "mid", "new"]);
    fx.append_supersedes(OLD, MID).expect("old supersedes mid");
    fx.append_supersedes(MID, NEW).expect("mid supersedes new");

    let error = refused(fx.guideline_retire(OLD, Some(NEW)));

    assert_eq!(
        code_and_pointer(&error),
        (json!("supersedes-cycle"), json!("/by"))
    );
}

#[test]
fn it_should_write_nothing_when_the_supersedes_cycle_is_refused() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["old", "mid", "new"]);
    fx.append_supersedes(OLD, MID).expect("old supersedes mid");
    fx.append_supersedes(MID, NEW).expect("mid supersedes new");
    let before = (total_records(&fx), fx.relation_edges("supersedes"));

    let _ = fx.guideline_retire(OLD, Some(NEW));

    assert_eq!(
        (total_records(&fx), fx.relation_edges("supersedes")),
        before
    );
    assert_eq!(fx.get(OLD)["id"], json!(OLD));
}

// Recusas com causa e próximo passo

#[test]
fn it_should_refuse_a_guideline_retirement_with_cause_and_next_step_without_echoing_the_slug() {
    let fx = AppFixture::new();
    fx.write_guideline_file("tone");
    fx.write_guideline_file("brief");
    fx.load(false).expect("the guidelines load");
    fx.guideline_retire(TONE, None)
        .expect("the guideline is retired");
    fx.remove_guideline_file("tone");

    let not_found = refused(fx.guideline_retire(GHOST, None));
    let already_retired = refused(fx.guideline_retire(TONE, None));
    let successor_missing = refused(fx.guideline_retire(BRIEF, Some(GHOST)));
    let successor_self = refused(fx.guideline_retire(BRIEF, Some(BRIEF)));

    assert_eq!(
        code_and_pointer(&not_found),
        (json!("guideline-not-found"), json!("/id"))
    );
    assert_eq!(
        code_and_pointer(&already_retired),
        (json!("guideline-retired"), json!("/id"))
    );
    assert_eq!(
        code_and_pointer(&successor_missing),
        (json!("successor-not-current"), json!("/by"))
    );
    assert_eq!(
        code_and_pointer(&successor_self),
        (json!("successor-is-self"), json!("/by"))
    );
    assert!(
        !not_found["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .is_empty()
    );
    assert!(
        !not_found["error"]["details"][0]["next_step"]
            .as_str()
            .unwrap_or_default()
            .is_empty()
    );
    assert!(!not_found.to_string().contains(RETIRE_SLUG_MARK));
    assert!(
        !already_retired["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .is_empty()
    );
    assert!(
        !already_retired["error"]["details"][0]["next_step"]
            .as_str()
            .unwrap_or_default()
            .is_empty()
    );
    assert!(!already_retired.to_string().contains(RETIRE_SLUG_MARK));
    assert!(
        !successor_missing["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .is_empty()
    );
    assert!(
        !successor_missing["error"]["details"][0]["next_step"]
            .as_str()
            .unwrap_or_default()
            .is_empty()
    );
    assert!(!successor_missing.to_string().contains(RETIRE_SLUG_MARK));
    assert!(
        !successor_self["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .is_empty()
    );
    assert!(
        !successor_self["error"]["details"][0]["next_step"]
            .as_str()
            .unwrap_or_default()
            .is_empty()
    );
    assert!(!successor_self.to_string().contains(RETIRE_SLUG_MARK));
}

// Retirada

#[test]
fn it_should_retire_a_guideline_recorded_without_a_toml_file() {
    let fx = AppFixture::new();
    let guideline = node_wire(
        TONE,
        "guideline",
        &json!({
            "kind": "business",
            "text": "Keep answers concise.",
            "confirmed_by": {
                "by": "person:owner",
                "question": "Keep answers concise?",
                "answer": "Yes, keep them concise.",
            },
        }),
    );
    fx.append_as_user(json!({ "items": [guideline] }))
        .expect("the guideline is accepted");

    let report = fx.guideline_retire(TONE, None);

    assert_eq!(
        report,
        Ok(json!({
            "retired": TONE,
            "superseded_by": null,
            "reason": REASON,
            "warnings": no_destination_warning(),
        }))
    );
    assert_eq!(fx.get(TONE)["data"]["force"], json!("retired"));
}

#[test]
fn it_should_retire_and_drop_the_guideline_from_the_context() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone"]);
    let before = context_has(&fx, TONE);

    fx.guideline_retire(TONE, None)
        .expect("the guideline is retired");
    let after = context_has(&fx, TONE);

    assert_eq!((before, after), (true, false));
}

#[test]
fn it_should_report_the_retired_id_and_no_successor() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone"]);

    let report = fx.guideline_retire(TONE, None);

    assert_eq!(
        report,
        Ok(json!({
            "retired": TONE,
            "superseded_by": null,
            "reason": REASON,
            "warnings": no_destination_warning(),
        }))
    );
}

#[test]
fn it_should_report_the_retired_id_and_its_successor() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone", "brief"]);

    let report = fx.guideline_retire(TONE, Some(BRIEF));

    assert_eq!(
        report,
        Ok(json!({ "retired": TONE, "superseded_by": BRIEF, "reason": REASON }))
    );
}

#[test]
fn it_should_skip_the_retired_id_on_the_next_load() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone"]);
    fx.guideline_retire(TONE, None)
        .expect("the guideline is retired");
    fx.write_guideline_file("tone");

    let report = fx.load(false).expect("the load is accepted");

    assert_eq!(
        report["skipped"],
        json!([{"id": TONE, "code": "extension-retired"}])
    );
    assert_eq!(fx.get(TONE)["data"]["force"], json!("retired"));
}

#[test]
fn it_should_write_supersedes_and_the_retirement_in_one_batch() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone", "brief"]);
    let before = total_records(&fx);

    fx.guideline_retire(TONE, Some(BRIEF))
        .expect("the guideline is retired");

    assert_eq!(
        (fx.relation_edges("supersedes"), total_records(&fx)),
        (vec![(BRIEF.to_owned(), TONE.to_owned())], before + 2)
    );
    assert_eq!(fx.get(TONE)["data"]["force"], json!("retired"));
}

#[test]
fn it_should_write_only_the_retirement_without_a_successor() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone"]);
    let before = total_records(&fx);

    fx.guideline_retire(TONE, None)
        .expect("the guideline is retired");

    assert_eq!(
        (fx.relation_edges("supersedes"), total_records(&fx)),
        (Vec::new(), before + 1)
    );
}

#[test]
fn it_should_author_the_retirement_with_the_retire_client_and_the_real_agent() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone"]);
    fx.guideline_retire(TONE, None)
        .expect("the guideline is retired");

    let mut omhl = fx.omhl();
    let revisions = omhl
        .lineage_records(&acme(), &Lineage::Node(sid(TONE)))
        .expect("the lineage is read");

    let revision = revisions.last().expect("the lineage has a retire revision");
    assert!(!revision.retired);
    assert_eq!(
        revision.author,
        Author {
            agent: "user".to_owned(),
            model: None,
            client: "guideline-retire".to_owned(),
        }
    );
}

#[test]
fn it_should_keep_the_chain_valid_after_retiring_a_guideline() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone"]);
    let before = total_records(&fx);

    fx.guideline_retire(TONE, None)
        .expect("the guideline is retired");
    let report = fx.verify();

    assert_eq!(report["ok"], json!(true));
    assert_eq!(report["total_records"], json!(before + 1));
}

#[test]
fn it_should_retire_a_guideline_that_decisions_rest_on_and_then_fail_anchors_confirmed() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone"]);
    let work_item = node_wire(W1, "work-item", &typed_work_item("Ship it"));
    fx.append_as_user(json!({ "items": [work_item] }))
        .expect("the work item is accepted");
    let decision = node_wire(DECISION, "decision", &decision_data("use sqlite", Some(W1)));
    let rests_on = json!({
        "body": { "kind": "relation", "relation_type": "rests-on", "from": DECISION, "to": TONE }
    });
    fx.append_as_user(json!({ "items": [decision, rests_on] }))
        .expect("the decision resting on the guideline is accepted");
    let gate_before = fx.gate_delivery(W1);
    assert!(question_passed(&gate_before, DECISIONS_ANCHORED));
    let anchors_before = question_passed(&gate_before, ANCHORS_CONFIRMED);

    fx.guideline_retire(TONE, None)
        .expect("the engine accepts retiring a guideline with decisions resting on it");
    let gate_after = fx.gate_delivery(W1);
    assert!(question_passed(&gate_after, DECISIONS_ANCHORED));
    let anchors_after = question_passed(&gate_after, ANCHORS_CONFIRMED);

    assert_eq!((anchors_before, anchors_after), (true, false));
}

#[test]
fn it_should_retire_a_toml_backed_guideline_while_the_file_exists_on_origin_main() {
    let fx = AppFixture::new();
    fx.write_guideline_file("brief");
    fx.write_guideline_file("tone");
    fx.load(false).expect("the guidelines load");
    fx.publish_origin_main();

    let report = fx.guideline_retire(TONE, Some(BRIEF));

    assert_eq!(
        report,
        Ok(json!({ "retired": TONE, "superseded_by": BRIEF, "reason": REASON }))
    );
    assert_eq!(fx.get(TONE)["data"]["force"], json!("retired"));
    assert_eq!(fx.get(TONE)["id"], json!(TONE));
}

#[test]
fn it_should_keep_transposes_after_retiring_a_guideline() {
    let fx = AppFixture::new();
    fx.write_guideline_file("tone");
    fx.load(false).expect("the guideline loads");
    let work_item = node_wire(RETIRE_WI, "work-item", &typed_work_item("Retire adj"));
    let adjustment = node_wire(
        RETIRE_ADJ,
        "harness-adjustment",
        &json!({
            "text": "Adjustment before retire.",
            "work_item": RETIRE_WI,
        }),
    );
    let transposes = json!({
        "body": {
            "kind": "relation",
            "relation_type": "transposes",
            "from": RETIRE_ADJ,
            "to": TONE,
        }
    });
    fx.append_as_user(json!({ "items": [work_item] }))
        .expect("the work item is accepted");
    fx.append_as_user(json!({ "items": [adjustment, transposes] }))
        .expect("the adjustment is accepted");

    fx.guideline_retire(TONE, None)
        .expect("the guideline is retired");

    assert_eq!(
        fx.relation_edges("transposes"),
        vec![(RETIRE_ADJ.to_owned(), TONE.to_owned())]
    );
    assert_eq!(fx.get(TONE)["data"]["force"], json!("retired"));
}

#[test]
fn it_should_refuse_changing_force_to_retired_through_append_from_the_main_session() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone"]);
    let base = fx.get(TONE)["record_id"].clone();

    let error = refused(fx.append_as_user(json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": TONE,
                "type": "guideline",
                "base": base,
                "data": {
                    "text": "Be brief (tone)",
                    "kind": "business",
                    "force": "retired",
                },
            }
        }]
    })));

    assert_eq!(error["error"]["code"], json!("guideline-retire-by-command"));
}

#[test]
fn it_should_refuse_reactivating_a_force_retired_guideline_through_append() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone"]);
    fx.guideline_retire(TONE, None)
        .expect("the guideline is retired");
    let base = fx.get(TONE)["record_id"].clone();

    let error = refused(fx.append_as_user(json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": TONE,
                "type": "guideline",
                "base": base,
                "data": {
                    "text": "Be brief (tone)",
                    "kind": "business",
                    "force": "in-force",
                },
            }
        }]
    })));

    assert_eq!(error["error"]["code"], json!("reactivation-unsupported"));
}

// Motivo e destino

const CHECK: &str = "checks.lint";

fn fixture_with_check() -> AppFixture {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone"]);
    fx.forge(
        loader_author(),
        vec![node_item(
            CHECK,
            "check",
            check_data("before-commit", "Run lint", true),
        )],
    );

    fx
}

fn revision_of_tone(fx: &AppFixture, data: &Value) -> Value {
    json!({
        "items": [{
            "base": fx.get(TONE)["record_id"],
            "body": { "kind": "node", "id": TONE, "type": "guideline", "data": data },
        }]
    })
}

#[test]
fn it_should_refuse_a_retirement_without_a_reason_and_write_nothing() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone"]);
    let before = total_records(&fx);

    let error = refused(fx.guideline_retire_with(TONE, None, None));

    assert_eq!(
        (code_and_pointer(&error), total_records(&fx)),
        (
            (json!("retirement-reason-required"), json!("/reason")),
            before
        )
    );
}

#[test]
fn it_should_refuse_a_blank_or_oversized_reason_and_write_nothing() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone"]);
    let before = total_records(&fx);

    let blank = refused(fx.guideline_retire_with(TONE, None, Some("   ")));
    let oversized = refused(fx.guideline_retire_with(TONE, None, Some(&"a".repeat(501))));

    let invalid = (json!("INVALID_INPUT"), json!("/reason"));
    assert_eq!(
        (
            code_and_pointer(&blank),
            code_and_pointer(&oversized),
            total_records(&fx)
        ),
        (invalid.clone(), invalid, before)
    );
}

#[test]
fn it_should_store_a_reason_of_the_maximum_length_in_the_retired_guideline() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone"]);
    let reason = "é".repeat(500);

    fx.guideline_retire_with(TONE, None, Some(&reason))
        .expect("the guideline is retired");

    assert_eq!(fx.get(TONE)["data"]["retirement_reason"], json!(reason));
}

#[test]
fn it_should_accept_a_current_check_as_the_destination() {
    let fx = fixture_with_check();

    let report = fx.guideline_retire(TONE, Some(CHECK));

    assert_eq!(
        report,
        Ok(json!({ "retired": TONE, "superseded_by": CHECK, "reason": REASON }))
    );
    assert_eq!(
        fx.relation_edges("supersedes"),
        vec![(CHECK.to_owned(), TONE.to_owned())]
    );
}

#[test]
fn it_should_refuse_a_destination_check_that_does_not_exist() {
    let fx = fixture_with_check();

    let error = refused(fx.guideline_retire(TONE, Some("checks.ghost")));

    assert_eq!(
        code_and_pointer(&error),
        (json!("successor-not-current"), json!("/by"))
    );
}

#[test]
fn it_should_read_the_destination_from_the_retired_guideline_only() {
    let fx = fixture_with_check();
    fx.load_orphaned_guidelines(&["brief"]);
    fx.guideline_retire(TONE, Some(CHECK))
        .expect("the guideline is retired");

    let retired = fx.get_response(TONE);
    let in_force = fx.get_response(BRIEF);

    assert_eq!(retired["superseded_by"], json!(CHECK));
    assert_eq!(in_force.get("superseded_by"), None);
}

#[test]
fn it_should_read_a_guideline_retired_before_the_reason_existed() {
    let fx = AppFixture::new();
    fx.forge(
        loader_author(),
        vec![node_item(
            TONE,
            "guideline",
            json!({ "text": "Be brief", "kind": "business", "force": "retired" }),
        )],
    );

    let response = fx.get_response(TONE);

    assert_eq!(response["node"]["data"]["force"], json!("retired"));
    assert_eq!(response["node"]["data"].get("retirement_reason"), None);
    assert_eq!(response.get("superseded_by"), None);
}

#[test]
fn it_should_refuse_writing_the_reason_through_append() {
    let fx = AppFixture::new();
    fx.load_orphaned_guidelines(&["tone", "brief"]);
    let mut in_force = fx.get(TONE)["data"].clone();
    in_force["retirement_reason"] = json!("written by hand");

    let on_in_force = refused(fx.append_as_user(revision_of_tone(&fx, &in_force)));
    fx.guideline_retire(TONE, None)
        .expect("the guideline is retired");
    let mut changed = fx.get(TONE)["data"].clone();
    changed["retirement_reason"] = json!("another reason");
    let on_retired = refused(fx.append_as_user(revision_of_tone(&fx, &changed)));
    let mut removed = fx.get(TONE)["data"].clone();
    removed
        .as_object_mut()
        .expect("the data is an object")
        .remove("retirement_reason");
    let on_removal = refused(fx.append_as_user(revision_of_tone(&fx, &removed)));
    let on_creation = refused(fx.append_as_user(json!({
        "items": [node_wire(NEW, "guideline", &json!({
            "text": "Be kind",
            "kind": "business",
            "retirement_reason": "written by hand",
        }))]
    })));

    let refusals = [on_in_force, on_retired, on_removal, on_creation];
    let by_command = (
        json!("guideline-retire-by-command"),
        json!("/items/0/body/data/retirement_reason"),
    );
    assert_eq!(
        refusals.each_ref().map(code_and_pointer),
        [(); 4].map(|()| by_command.clone())
    );
}
