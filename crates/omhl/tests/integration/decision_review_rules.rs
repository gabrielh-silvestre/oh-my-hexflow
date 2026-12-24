//! O parecer sobre uma decisão: o que ele aceita, o que o `omhl` preenche e quem pode gravar.

use serde_json::{Value, json};

use crate::support::agent_author;
use crate::support::forge::forge;
use crate::support::knowledge::*;
use crate::support::omhl::{node_item, work_item_data};
use crate::support::project::Project;

const DECISION: &str = "decisions.limit";
const REVIEW: &str = "decision-reviews.limit";
const VERIFIER: Who = Who::Role("omhl:verifier");
const FORBIDDEN_AUTHOR: &str = "review-author-forbidden";
const FACT_ROLES: [Who; 7] = [
    Who::Role("omhl:analyst"),
    Who::Role("omhl:architect"),
    Who::Role("omhl:critic"),
    Who::Role("omhl:code-reviewer"),
    Who::Role("omhl:security-reviewer"),
    Who::Claude,
    Who::User,
];

fn project_with_decision_by(who: Who) -> Project {
    let project = ledger_project();
    accept(
        &project,
        who,
        &[node(DECISION, "decision", decision(&["docs"]))],
    );

    project
}

fn project_with_decision() -> Project {
    project_with_decision_by(Who::Claude)
}

fn supported() -> Value {
    review(DECISION, "supported", &[])
}

fn record_review(project: &Project, who: Who) {
    accept(
        project,
        who,
        &[node(REVIEW, "decision-review", supported())],
    );
}

fn refused_review(project: &Project, who: Who, data: Value) -> Refused {
    refuse(project, who, &[node(REVIEW, "decision-review", data)])
}

fn assert_target_invalid(project: &Project) {
    let refused = refused_review(project, VERIFIER, supported());

    assert_refused(
        &refused,
        "review-target-invalid",
        "/items/0/body/data/decision",
    );
}

// ---------------------------------------------------------------- campos

#[test]
fn it_should_fill_the_judged_record_and_the_work_item_of_a_review() {
    let project = project_with_decision();
    let judged = record_id(&project, DECISION);

    record_review(&project, VERIFIER);

    assert_eq!(
        stored(&project, REVIEW)["data"],
        json!({
            "decision": DECISION,
            "verdict": "supported",
            "failed": [],
            "reason": "read the sources again",
            "judged": judged,
            "work_item": WORK_ITEM,
        })
    );
    let text = text_of(&project, REVIEW);
    assert!(
        text.contains(&format!("judged: {judged}"))
            && text.contains(&format!("work_item: {WORK_ITEM}")),
        "{text}"
    );
}

#[test]
fn it_should_accept_an_unsupported_verdict_that_lists_the_failed_sources() {
    let project = project_with_decision();
    let mut data = review(DECISION, "unsupported", &["docs"]);
    data["blind"] = json!(true);

    accept(&project, VERIFIER, &[node(REVIEW, "decision-review", data)]);

    let stored = stored(&project, REVIEW);
    assert_eq!(
        (&stored["data"]["failed"], &stored["data"]["blind"]),
        (&json!(["docs"]), &json!(true))
    );
    let text = text_of(&project, REVIEW);
    for line in [
        "blind: true",
        "decision: decisions.limit",
        "failed: docs",
        "reason: read the sources again",
        "verdict: unsupported",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
}

#[test]
fn it_should_refuse_the_fields_that_omhl_fills() {
    let project = project_with_decision();

    for (field, value) in [
        ("judged", record_id(&project, DECISION)),
        ("work_item", WORK_ITEM.to_owned()),
    ] {
        let mut data = supported();
        data[field] = json!(value);

        let refused = refused_review(&project, VERIFIER, data);

        assert_refused(
            &refused,
            "field-set-by-omhl",
            &format!("/items/0/body/data/{field}"),
        );
    }
}

// ---------------------------------------------------------------- alvo

#[test]
fn it_should_refuse_a_review_of_a_decision_that_does_not_exist() {
    let project = ledger_project();

    assert_target_invalid(&project);
}

#[test]
fn it_should_refuse_a_review_of_a_retired_decision() {
    let project = project_with_decision();
    let base = record_id(&project, DECISION);
    accept(&project, Who::User, &[retirement(DECISION, &base)]);

    assert_target_invalid(&project);
}

#[test]
fn it_should_refuse_a_review_of_a_decision_without_the_discarded_option() {
    let project = ledger_project();
    forge(
        &project,
        agent_author(),
        vec![node_item(DECISION, "decision", legacy_decision(&["docs"]))],
    );
    assert_eq!(stored(&project, DECISION)["data"]["work_item"], WORK_ITEM);

    assert_target_invalid(&project);
}

#[test]
fn it_should_ask_for_a_work_item_before_the_review_of_a_decision_without_one() {
    let project = ledger_project();
    let mut data = decision(&["docs"]);
    data.as_object_mut()
        .expect("the data is an object")
        .remove("work_item");
    accept(&project, Who::Claude, &[node(DECISION, "decision", data)]);

    let refused = refused_review(&project, VERIFIER, supported());

    assert_refused(
        &refused,
        "review-target-invalid",
        "/items/0/body/data/decision",
    );
    assert!(refused.text.contains("work_item"), "{}", refused.text);
}

#[test]
fn it_should_refuse_a_failed_list_that_does_not_fit_the_evidence_or_the_verdict() {
    let project = project_with_decision();

    for data in [
        review(DECISION, "unsupported", &["docs/other.md"]),
        review(DECISION, "supported", &["docs"]),
        review(DECISION, "unsupported", &[]),
    ] {
        let refused = refused_review(&project, VERIFIER, data);

        assert_refused(
            &refused,
            "review-failed-sources-invalid",
            "/items/0/body/data/failed",
        );
        assert!(refused.text.contains("docs"), "{}", refused.text);
    }
}

// ---------------------------------------------------------------- imutável

#[test]
fn it_should_refuse_to_revise_a_review() {
    let project = project_with_decision();
    record_review(&project, VERIFIER);
    let base = record_id(&project, REVIEW);

    let refused = refuse(
        &project,
        Who::User,
        &[revision(REVIEW, "decision-review", supported(), &base)],
    );

    assert_refused(&refused, "review-immutable", "/items/0/base");
}

#[test]
fn it_should_refuse_to_retire_a_review() {
    let project = project_with_decision();
    record_review(&project, VERIFIER);
    let base = record_id(&project, REVIEW);

    let refused = refuse(&project, Who::User, &[retirement(REVIEW, &base)]);

    assert_refused(&refused, "review-immutable", "/items/0/base");
}

#[test]
fn it_should_replay_a_review_request_sent_again_with_its_key() {
    let project = project_with_decision();
    let request = json!({
        "key": "review-limit",
        "items": [node(REVIEW, "decision-review", supported())],
    })
    .to_string();
    let send = || {
        let (_, stdout, stderr) = run(
            project.dir(),
            project.xdg(),
            VERIFIER,
            &["--format", "json", "append"],
            &request,
        );

        serde_json::from_str::<Value>(stdout.trim_end()).expect(&stderr)
    };
    let first = send();

    let second = send();

    assert_eq!(second["replayed"], json!(true));
    assert_eq!(second["records"], first["records"]);
    assert_eq!(second["chain_head"], first["chain_head"]);
}

// ---------------------------------------------------------------- papéis

#[test]
fn it_should_let_each_listed_author_record_a_fact() {
    let project = ledger_project();

    for (index, who) in FACT_ROLES.into_iter().enumerate() {
        accept(
            &project,
            who,
            &[node(&format!("facts.n{index}"), "fact", limit_fact())],
        );
    }
}

#[test]
fn it_should_record_the_fact_of_a_solo_work_item_as_the_solo_author() {
    let project = ledger_project();
    let mut work_item = work_item_data("Solo");
    work_item["flow"] = json!("solo");
    accept(
        &project,
        Who::Claude,
        &[node("work-items.solo", "work-item", work_item)],
    );
    let mut data = limit_fact();
    data["work_item"] = json!("work-items.solo");

    accept(&project, Who::Claude, &[node("facts.solo", "fact", data)]);

    assert_eq!(
        stored(&project, "facts.solo")["author"]["agent"],
        json!("omhl:solo")
    );
}

#[test]
fn it_should_not_let_the_planner_or_the_verifier_record_a_fact() {
    let project = ledger_project();

    for who in [Who::Role("omhl:planner"), VERIFIER] {
        let refused = refuse(&project, who, &[node("facts.limit", "fact", limit_fact())]);

        assert_eq!(
            refused.code, "role-record-forbidden",
            "{who:?}: {refused:?}"
        );
    }
}

#[test]
fn it_should_not_let_an_omhl_role_retire_a_fact() {
    let project = ledger_project();
    for (index, who) in FACT_ROLES.into_iter().take(5).chain([VERIFIER]).enumerate() {
        let id = format!("facts.n{index}");
        let author = if index < 5 { who } else { Who::User };
        accept(&project, author, &[node(&id, "fact", limit_fact())]);
        let base = record_id(&project, &id);

        let refused = refuse(&project, who, &[retirement(&id, &base)]);

        assert_eq!(
            refused.code, "role-retirement-forbidden",
            "{who:?}: {refused:?}"
        );
    }
}

#[test]
fn it_should_not_let_the_solo_author_retire_a_fact() {
    let project = ledger_project();
    let mut work_item = work_item_data("Solo");
    work_item["flow"] = json!("solo");
    accept(
        &project,
        Who::Claude,
        &[node("work-items.solo", "work-item", work_item)],
    );
    let mut data = limit_fact();
    data["work_item"] = json!("work-items.solo");
    accept(&project, Who::Claude, &[node("facts.solo", "fact", data)]);
    let base = record_id(&project, "facts.solo");

    let refused = refuse(&project, Who::Claude, &[retirement("facts.solo", &base)]);

    assert_eq!(refused.code, "role-retirement-forbidden", "{refused:?}");
}

#[test]
fn it_should_not_let_claude_the_architect_or_the_critic_record_a_review() {
    let project = project_with_decision();

    for who in [
        Who::Claude,
        Who::Role("omhl:architect"),
        Who::Role("omhl:critic"),
    ] {
        let refused = refused_review(&project, who, supported());

        assert_eq!(
            refused.code, "role-record-forbidden",
            "{who:?}: {refused:?}"
        );
        assert!(
            refused.text.contains("omhl:verifier") && refused.text.contains("user"),
            "{who:?}: {refused:?}"
        );
    }
}

#[test]
fn it_should_let_the_verifier_record_a_review() {
    let project = project_with_decision();

    record_review(&project, VERIFIER);

    assert_eq!(
        stored(&project, REVIEW)["author"]["agent"],
        json!("omhl:verifier")
    );
}

#[test]
fn it_should_let_the_user_record_a_review_of_another_author() {
    let project = project_with_decision();

    record_review(&project, Who::User);

    assert_eq!(stored(&project, REVIEW)["author"]["agent"], json!("user"));
}

#[test]
fn it_should_not_let_the_user_review_its_own_decision() {
    let project = project_with_decision_by(Who::User);

    let refused = refused_review(&project, Who::User, supported());

    assert_eq!(refused.code, FORBIDDEN_AUTHOR, "{refused:?}");
    assert!(refused.text.contains(FORBIDDEN_AUTHOR), "{}", refused.text);
    assert!(refused.text.contains("verifier"), "{}", refused.text);
}

#[test]
fn it_should_not_let_the_first_author_review_a_decision_another_author_revised() {
    let project = project_with_decision_by(Who::User);
    let base = record_id(&project, DECISION);
    accept(
        &project,
        Who::Claude,
        &[revision(DECISION, "decision", decision(&["docs"]), &base)],
    );
    assert_eq!(
        stored(&project, DECISION)["author"]["agent"],
        json!("claude")
    );

    let refused = refused_review(&project, Who::User, supported());

    assert_eq!(refused.code, FORBIDDEN_AUTHOR, "{refused:?}");
}

#[test]
fn it_should_let_the_verifier_review_a_solo_decision() {
    let project = ledger_project();
    let mut work_item = work_item_data("Solo");
    work_item["flow"] = json!("solo");
    accept(
        &project,
        Who::Claude,
        &[node("work-items.solo", "work-item", work_item)],
    );
    let mut data = decision(&["docs"]);
    data["work_item"] = json!("work-items.solo");
    accept(&project, Who::Claude, &[node(DECISION, "decision", data)]);
    assert_eq!(
        stored(&project, DECISION)["author"]["agent"],
        json!("omhl:solo")
    );

    record_review(&project, VERIFIER);

    assert_eq!(
        stored(&project, REVIEW)["data"]["work_item"],
        json!("work-items.solo")
    );
}
