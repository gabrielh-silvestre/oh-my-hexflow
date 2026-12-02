//! CA-028: o `abandon` mostra o erro real da sonda de HEAD.

use crate::support;

use omhl::mechanical::branch::HeadFacts;
use serde_json::{Value, json};
use support::FakeProbe;
use support::appfx::AppFixture;
use support::omhl::work_item_data;

const W1: &str = "work-items.w1";
const NO_COMMIT: &str = "HEAD has no commit";

fn with_open_work_item(fixture: AppFixture) -> AppFixture {
    let item = json!({ "body": {
        "kind": "node", "id": W1, "type": "work-item", "data": work_item_data("Ship it"),
    } });
    fixture
        .append_as_user(json!({ "items": [item] }))
        .expect("the work item is opened");
    fixture
}

fn refusal(fixture: &AppFixture) -> Value {
    fixture
        .abandon(W1, "the owner dropped it", "no longer needed")
        .expect_err("the abandon is refused")["error"]
        .clone()
}

#[test]
fn it_should_refuse_the_abandon_with_probe_failed_when_the_head_probe_fails() {
    let fixture = with_open_work_item(AppFixture::new());

    let error = refusal(&fixture);

    assert_eq!(error["code"], json!("probe-failed"), "{error}");
}

#[test]
fn it_should_show_the_real_probe_message_instead_of_head_has_no_commit_when_the_head_probe_fails() {
    let fixture = with_open_work_item(AppFixture::new());

    let error = refusal(&fixture);

    let text = error.to_string();
    assert!(text.contains("head facts probe not configured"), "{text}");
    assert!(!text.contains(NO_COMMIT), "{text}");
}

#[test]
fn it_should_say_head_has_no_commit_only_when_the_probe_answers_without_a_commit() {
    let probe = FakeProbe::dirty().with_head_facts(HeadFacts {
        current: Some("main".to_owned()),
        rebase_head: None,
        containing: Vec::new(),
        head: None,
    });
    let fixture = with_open_work_item(AppFixture::new().with_probe(probe));

    let error = refusal(&fixture);

    assert_eq!(error["code"], json!("probe-failed"), "{error}");
    assert!(error.to_string().contains(NO_COMMIT), "{error}");
}
