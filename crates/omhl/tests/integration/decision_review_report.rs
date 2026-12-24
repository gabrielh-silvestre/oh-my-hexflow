//! O `report decision-reviews`: as contagens, o que conta como tratado, o rigor, a amostra, os
//! avisos ao dono e o que foi mostrado.

use std::collections::BTreeSet;
use std::fs;
use std::process::ExitCode;

use serde_json::{Value, json};

use crate::support::agent_author;
use crate::support::forge::forge;
use crate::support::git::git_ok;
use crate::support::hook::json_line;
use crate::support::knowledge::*;
use crate::support::nesting::commit_all;
use crate::support::omhl::{node_item, typed_work_item_data, work_item_data};
use crate::support::project::Project;

const DECISION: &str = "decisions.limit";
const FACT: &str = "facts.limit";
const RIGOR: &str = "premises.decision-review-rigor-loosened";
const ANSWER: &str = "premises.owner-answer";
const OTHER: &str = "work-items.other";
const BRANCH: &str = "chore/wi-ledger__work";
const VERIFIER: Who = Who::Role("omhl:verifier");
const ARCHITECT: Who = Who::Role("omhl:architect");
const CRITIC: Who = Who::Role("omhl:critic");
const MISSING: &str = "decision-review-missing";
const STALE: &str = "decision-review-stale";
const UNSUPPORTED: &str = "decision-review-unsupported";
const CAN_LOOSEN: &str = "review-rigor-can-loosen";
const BELOW_TARGET: &str = "review-handling-below-target";
const TELEMETRY_OFF: &str = "version = 1\n\n[telemetry]\nenabled = false\n";

// ---------------------------------------------------------------- preparo

/// Projeto sem git, com um fact de código no work item.
fn project() -> Project {
    let project = ledger_project();
    accept(&project, Who::Claude, &[node(FACT, "fact", limit_fact())]);

    project
}

fn decide_as(project: &Project, who: Who, id: &str, sources: &[&str]) {
    accept(project, who, &[node(id, "decision", decision(sources))]);
}

fn decide(project: &Project, id: &str, sources: &[&str]) {
    decide_as(project, Who::Claude, id, sources);
}

fn revise_decision(project: &Project, who: Who, id: &str, sources: &[&str]) {
    let mut data = decision(sources);
    data["text"] = json!("Keep the limit at eleven");
    let base = record_id(project, id);
    accept(project, who, &[revision(id, "decision", data, &base)]);
}

fn revise_fact(project: &Project) {
    let mut data = limit_fact();
    data["text"] = json!("the limit is still ten");
    let base = record_id(project, FACT);
    accept(project, Who::Claude, &[revision(FACT, "fact", data, &base)]);
}

fn retire(project: &Project, id: &str) {
    let base = record_id(project, id);
    accept(project, Who::User, &[retirement(id, &base)]);
}

fn review_item(id: &str, decision: &str, verdict: &str, failed: &[&str]) -> Value {
    node(id, "decision-review", review(decision, verdict, failed))
}

fn blind_item(id: &str, decision: &str, verdict: &str, failed: &[&str]) -> Value {
    let mut item = review_item(id, decision, verdict, failed);
    item["body"]["data"]["blind"] = json!(true);

    item
}

fn judge(project: &Project, id: &str, decision: &str, verdict: &str, failed: &[&str]) {
    accept(
        project,
        VERIFIER,
        &[review_item(id, decision, verdict, failed)],
    );
}

fn read_blind(project: &Project, id: &str, decision: &str, verdict: &str, failed: &[&str]) {
    accept(
        project,
        VERIFIER,
        &[blind_item(id, decision, verdict, failed)],
    );
}

/// Uma decisão reprovada pela fonte que cita.
fn rejected() -> Project {
    let project = project();
    decide(&project, DECISION, &[FACT]);
    judge(
        &project,
        "decision-reviews.bad",
        DECISION,
        "unsupported",
        &[FACT],
    );

    project
}

fn owner_data(confirmed_by: Option<&str>, answer: &str) -> Value {
    let mut data = json!({
        "text": "the owner answered",
        "kind": "business",
        "work_item": WORK_ITEM,
        "status": "assumed",
        "origin": "late",
    });
    if let Some(by) = confirmed_by {
        data["status"] = json!("confirmed");
        data["confirmed_by"] = json!({ "by": by, "question": "Keep it?", "answer": answer });
    }

    data
}

fn premise(project: &Project, id: &str, confirmed_by: Option<&str>) {
    accept(
        project,
        Who::Claude,
        &[node(id, "premise", owner_data(confirmed_by, "Yes."))],
    );
}

fn loosen(project: &Project) {
    premise(project, RIGOR, Some("person:ana"));
}

fn answer_of_the_owner(project: &Project, relation_type: &str, confirmed_by: Option<&str>) {
    let relation = json!({ "body": {
        "kind": "relation",
        "relation_type": relation_type,
        "from": ANSWER,
        "to": DECISION,
    } });
    accept(
        project,
        Who::Claude,
        &[
            node(ANSWER, "premise", owner_data(confirmed_by, "Keep it.")),
            relation,
        ],
    );
}

/// Dez work items, cada um com uma decisão e os pareceres dados.
fn ten_work_items(reviews: impl Fn(usize, &str) -> Vec<Value>) -> Project {
    let project = Project::new("acme");
    let mut work_items = Vec::new();
    let mut decisions = Vec::new();
    let mut recorded = Vec::new();
    for index in 0..10 {
        let work_item = format!("work-items.w{index}");
        let id = format!("decisions.d{index}");
        work_items.push(node(&work_item, "work-item", work_item_data("Ledger")));
        let mut data = decision(&["docs"]);
        data["work_item"] = json!(work_item);
        decisions.push(node(&id, "decision", data));
        recorded.extend(reviews(index, &id));
    }
    accept(&project, Who::Claude, &work_items);
    accept(&project, Who::Claude, &decisions);
    accept(&project, VERIFIER, &recorded);

    project
}

fn read_twice(index: usize, decision: &str) -> Vec<Value> {
    vec![
        review_item(
            &format!("decision-reviews.r{index}"),
            decision,
            "supported",
            &[],
        ),
        blind_item(
            &format!("decision-reviews.b{index}"),
            decision,
            "supported",
            &[],
        ),
    ]
}

fn repository() -> Project {
    let project = Project::new("acme");
    write_source(project.dir(), SOURCE_FILE, SOURCE_TEXT);
    git_ok(project.dir(), &["init", "-q", "-b", "main"]);
    git_ok(project.dir(), &["config", "user.name", "Test Author"]);
    git_ok(
        project.dir(),
        &["config", "user.email", "author@example.com"],
    );
    commit_all(&project, "base");
    accept(
        &project,
        Who::Claude,
        &[node(WORK_ITEM, "work-item", typed_work_item_data("Ledger"))],
    );
    accept(&project, Who::Claude, &[node(FACT, "fact", limit_fact())]);

    project
}

// ---------------------------------------------------------------- leitura

fn printed(project: &Project, args: &[&str]) -> String {
    let (code, stdout, stderr) = run(project.dir(), project.xdg(), Who::User, args, "");
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");

    stdout
}

fn report(project: &Project) -> Value {
    json_line(&printed(
        project,
        &["--format", "json", "report", "decision-reviews"],
    ))
}

fn handled(corrected: u64, retired: u64, taken_to_owner: u64) -> Value {
    json!({ "corrected": corrected, "retired": retired, "taken_to_owner": taken_to_owner })
}

/// Quantas decisões foram avisadas e como foram tratadas.
fn warned_and_handled(project: &Project) -> (Value, Value) {
    let totals = report(project)["totals"].clone();

    (totals["warnings"].clone(), totals["handled"].clone())
}

/// Julgadas, reprovadas, lidas às cegas e discordâncias, no projeto.
fn source_totals(project: &Project) -> [u64; 4] {
    let totals = report(project)["totals"].clone();

    [
        "judged_sources",
        "failed_sources",
        "blind_sources",
        "blind_disagreements",
    ]
    .map(|key| totals[key].as_u64().expect("the count is a number"))
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| entry.as_str().expect("the entry is text").to_owned())
        .collect()
}

fn to_review(project: &Project) -> Vec<String> {
    strings(&report(project)["work_items"][0]["to_review"])
}

fn rigor_of(project: &Project) -> String {
    report(project)["rigor"]
        .as_str()
        .expect("the rigor is text")
        .to_owned()
}

fn notice_codes(project: &Project) -> Vec<String> {
    report(project)["notices"]
        .as_array()
        .expect("the notices are a list")
        .iter()
        .map(|notice| {
            notice["code"]
                .as_str()
                .expect("the code is text")
                .to_owned()
        })
        .collect()
}

fn shown(project: &Project) -> Value {
    report(project)["totals"]["shown"].clone()
}

fn shown_of(missing: u64, stale: u64, unsupported: u64, line_differs: u64) -> Value {
    json!({
        MISSING: missing,
        STALE: stale,
        UNSUPPORTED: unsupported,
        "excerpt-line-differs": line_differs,
    })
}

fn wrong_line_fact() -> Value {
    fact("code", &format!("{SOURCE_FILE}:4"), Some("let limit = 10;"))
}

/// Um work item com uma decisão em cada estado e outro com uma sem parecer.
fn every_state() -> Project {
    let project = project();
    for id in ["decisions.ok", "decisions.stale", "decisions.new"] {
        decide(&project, id, &[FACT]);
    }
    decide(&project, "decisions.bad", &[FACT, "docs"]);
    judge(
        &project,
        "decision-reviews.ok",
        "decisions.ok",
        "supported",
        &[],
    );
    judge(
        &project,
        "decision-reviews.stale",
        "decisions.stale",
        "supported",
        &[],
    );
    judge(
        &project,
        "decision-reviews.bad",
        "decisions.bad",
        "unsupported",
        &["docs"],
    );
    revise_decision(&project, Who::Claude, "decisions.stale", &[FACT]);
    forge(
        &project,
        agent_author(),
        vec![node_item(
            "decisions.old",
            "decision",
            legacy_decision(&["docs"]),
        )],
    );
    let mut other = decision(&["docs"]);
    other["work_item"] = json!(OTHER);
    accept(
        &project,
        Who::Claude,
        &[node(OTHER, "work-item", work_item_data("Other"))],
    );
    accept(
        &project,
        Who::Claude,
        &[node("decisions.other", "decision", other)],
    );

    project
}

fn ledger_entry() -> Value {
    json!({
        "work_item": WORK_ITEM,
        "decisions": 5,
        "supported": 1,
        "unsupported": 1,
        "stale": 1,
        "missing": 1,
        "not_reviewable": 1,
        "to_review": ["decisions.new", "decisions.stale"],
        "judged_sources": 4,
        "failed_sources": 1,
    })
}

// ---------------------------------------------------------------- relatório

#[test]
fn it_should_count_the_decisions_of_each_work_item_by_state() {
    let project = every_state();

    let work_items = report(&project)["work_items"].clone();

    assert_eq!(
        work_items,
        json!([
            ledger_entry(),
            {
                "work_item": OTHER,
                "decisions": 1,
                "supported": 0,
                "unsupported": 0,
                "stale": 0,
                "missing": 1,
                "not_reviewable": 0,
                "to_review": ["decisions.other"],
                "judged_sources": 0,
                "failed_sources": 0,
            },
        ])
    );
}

#[test]
fn it_should_sum_the_work_items_in_the_totals() {
    let project = every_state();

    let totals = report(&project)["totals"].clone();

    assert_eq!(
        totals,
        json!({
            "decisions": 6,
            "supported": 1,
            "unsupported": 1,
            "stale": 1,
            "missing": 2,
            "not_reviewable": 1,
            "judged_sources": 4,
            "failed_sources": 1,
            "facts": 1,
            "warnings": 1,
            "handled": handled(0, 0, 0),
            "blind_sources": 0,
            "blind_disagreements": 0,
            "shown": shown_of(0, 0, 0, 0),
        })
    );
}

#[test]
fn it_should_print_each_work_item_and_the_totals_in_the_default_output() {
    let project = every_state();

    let text = printed(&project, &["report", "decision-reviews"]);

    assert_eq!(
        text.lines().collect::<Vec<_>>(),
        [
            "✔ report decision-reviews · rigor full · 2 work items",
            "work-items.ledger · decisions 5 · supported 1 · unsupported 1 · stale 1 · missing 1 · not reviewable 1 · judged sources 4 · failed sources 1 · to review decisions.new, decisions.stale",
            "work-items.other · decisions 1 · supported 0 · unsupported 0 · stale 0 · missing 1 · not reviewable 0 · judged sources 0 · failed sources 0 · to review decisions.other",
            "totals · decisions 6 · supported 1 · unsupported 1 · stale 1 · missing 2 · not reviewable 1 · judged sources 4 · failed sources 1 · facts 1 · warned decisions 1 · blind sources 0 · blind disagreements 0 · handled by correction 0 · handled by retirement 0 · handled by the owner 0 · shown decision-review-missing 0 · shown decision-review-stale 0 · shown decision-review-unsupported 0 · shown excerpt-line-differs 0",
        ]
    );
}

#[test]
fn it_should_print_the_counts_in_the_human_output() {
    let project = every_state();

    let text = printed(
        &project,
        &["--format", "human", "report", "decision-reviews"],
    );

    for part in [
        "rigor full",
        "work-items.ledger",
        "work-items.other",
        "totals",
        "decisions.new, decisions.stale",
        "shown",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
}

#[test]
fn it_should_show_only_the_named_work_item_and_keep_the_totals_of_the_project() {
    let project = every_state();
    let whole = report(&project);

    let filtered = json_line(&printed(
        &project,
        &[
            "--format",
            "json",
            "report",
            "decision-reviews",
            "--work-item",
            WORK_ITEM,
        ],
    ));

    assert_eq!(
        filtered,
        json!({
            "rigor": "full",
            "work_items": [ledger_entry()],
            "totals": whole["totals"],
            "notices": [],
        })
    );
}

#[test]
fn it_should_measure_the_sources_on_the_first_review_of_each_decision() {
    let project = project();
    decide(&project, DECISION, &[FACT, "docs"]);
    read_blind(
        &project,
        "decision-reviews.early",
        DECISION,
        "unsupported",
        &[FACT, "docs"],
    );
    judge(
        &project,
        "decision-reviews.first",
        DECISION,
        "unsupported",
        &["docs"],
    );
    revise_decision(&project, Who::Claude, DECISION, &[FACT]);
    judge(
        &project,
        "decision-reviews.second",
        DECISION,
        "supported",
        &[],
    );

    let [judged, failed, ..] = source_totals(&project);

    assert_eq!((judged, failed), (2, 1));
}

#[test]
fn it_should_keep_measuring_the_sources_of_a_reviewed_decision_that_was_retired() {
    let project = rejected();
    retire(&project, DECISION);

    let [judged, failed, ..] = source_totals(&project);

    assert_eq!((judged, failed), (1, 1));
}

#[test]
fn it_should_count_the_sources_of_one_record_read_blind_only_once() {
    let project = project();
    decide(&project, DECISION, &[FACT, "docs"]);
    judge(&project, "decision-reviews.ok", DECISION, "supported", &[]);
    read_blind(&project, "decision-reviews.b1", DECISION, "supported", &[]);
    read_blind(&project, "decision-reviews.b2", DECISION, "supported", &[]);

    let [.., sources, disagreements] = source_totals(&project);

    assert_eq!((sources, disagreements), (2, 0));
}

#[test]
fn it_should_count_a_blind_reading_with_another_verdict_as_a_disagreement() {
    let project = project();
    decide(&project, DECISION, &[FACT]);
    judge(&project, "decision-reviews.ok", DECISION, "supported", &[]);
    read_blind(
        &project,
        "decision-reviews.blind",
        DECISION,
        "unsupported",
        &[FACT],
    );

    let [.., disagreements] = source_totals(&project);

    assert_eq!(disagreements, 1);
}

#[test]
fn it_should_count_a_blind_reading_that_fails_other_sources_as_a_disagreement() {
    let project = project();
    decide(&project, DECISION, &[FACT, "docs"]);
    judge(
        &project,
        "decision-reviews.bad",
        DECISION,
        "unsupported",
        &[FACT],
    );
    read_blind(
        &project,
        "decision-reviews.blind",
        DECISION,
        "unsupported",
        &["docs"],
    );

    let [.., disagreements] = source_totals(&project);

    assert_eq!(disagreements, 1);
}

#[test]
fn it_should_compare_a_blind_reading_with_the_first_review_of_the_same_record() {
    let project = project();
    decide(&project, DECISION, &[FACT]);
    judge(&project, "decision-reviews.ok", DECISION, "supported", &[]);
    revise_decision(&project, Who::Claude, DECISION, &[FACT]);
    judge(
        &project,
        "decision-reviews.bad",
        DECISION,
        "unsupported",
        &[FACT],
    );
    read_blind(
        &project,
        "decision-reviews.blind",
        DECISION,
        "unsupported",
        &[FACT],
    );

    let [.., sources, disagreements] = source_totals(&project);

    assert_eq!((sources, disagreements), (1, 0));
}

// ---------------------------------------------------------------- tratada

#[test]
fn it_should_count_a_warned_decision_approved_after_a_new_revision_as_corrected() {
    let project = rejected();
    revise_decision(&project, Who::Claude, DECISION, &[FACT]);
    judge(&project, "decision-reviews.ok", DECISION, "supported", &[]);

    let counted = warned_and_handled(&project);

    assert_eq!(counted, (json!(1), handled(1, 0, 0)));
}

#[test]
fn it_should_count_a_warned_decision_approved_after_a_cited_fact_changed_as_corrected() {
    let project = rejected();
    revise_fact(&project);
    judge(&project, "decision-reviews.ok", DECISION, "supported", &[]);

    let counted = warned_and_handled(&project);

    assert_eq!(counted, (json!(1), handled(1, 0, 0)));
}

#[test]
fn it_should_not_count_an_approval_of_the_unchanged_decision_and_facts_as_handled() {
    let project = rejected();
    judge(&project, "decision-reviews.ok", DECISION, "supported", &[]);

    let counted = warned_and_handled(&project);

    assert_eq!(counted, (json!(1), handled(0, 0, 0)));
}

#[test]
fn it_should_count_a_retired_warned_decision_as_handled() {
    let project = rejected();
    retire(&project, DECISION);

    let counted = warned_and_handled(&project);

    assert_eq!(counted, (json!(1), handled(0, 1, 0)));
}

#[test]
fn it_should_count_a_decision_the_owner_supports_as_taken_to_the_owner() {
    let project = rejected();
    answer_of_the_owner(&project, "supports", Some("person:ana"));

    let counted = warned_and_handled(&project);

    assert_eq!(counted, (json!(1), handled(0, 0, 1)));
}

#[test]
fn it_should_count_a_decision_the_owner_contradicts_as_taken_to_the_owner() {
    let project = rejected();
    answer_of_the_owner(&project, "contradicts", Some("person:ana"));

    let counted = warned_and_handled(&project);

    assert_eq!(counted, (json!(1), handled(0, 0, 1)));
}

#[test]
fn it_should_not_count_an_unconfirmed_premise_as_taken_to_the_owner() {
    let project = rejected();
    answer_of_the_owner(&project, "supports", None);

    let counted = warned_and_handled(&project);

    assert_eq!(counted, (json!(1), handled(0, 0, 0)));
}

#[test]
fn it_should_not_count_an_answer_earlier_than_the_negative_review_as_taken_to_the_owner() {
    let project = project();
    decide(&project, DECISION, &[FACT]);
    answer_of_the_owner(&project, "supports", Some("person:ana"));
    judge(
        &project,
        "decision-reviews.bad",
        DECISION,
        "unsupported",
        &[FACT],
    );

    let counted = warned_and_handled(&project);

    assert_eq!(counted, (json!(1), handled(0, 0, 0)));
}

#[test]
fn it_should_count_a_corrected_and_later_retired_decision_only_once() {
    let project = rejected();
    revise_decision(&project, Who::Claude, DECISION, &[FACT]);
    judge(&project, "decision-reviews.ok", DECISION, "supported", &[]);
    retire(&project, DECISION);

    let (warned, ways) = warned_and_handled(&project);

    let times: u64 = ["corrected", "retired", "taken_to_owner"]
        .iter()
        .filter_map(|way| ways[way].as_u64())
        .sum();
    assert_eq!((warned, times), (json!(1), 1), "{ways}");
}

#[test]
fn it_should_not_count_a_decision_failed_only_by_a_blind_reading_as_warned() {
    let project = project();
    decide(&project, DECISION, &[FACT]);
    read_blind(
        &project,
        "decision-reviews.blind",
        DECISION,
        "unsupported",
        &[FACT],
    );

    let counted = warned_and_handled(&project);

    assert_eq!(counted, (json!(0), handled(0, 0, 0)));
}

// ---------------------------------------------------------------- rigor

#[test]
fn it_should_be_full_while_nobody_loosened_the_rigor() {
    let project = project();
    decide(&project, DECISION, &[FACT]);

    let rigor = rigor_of(&project);

    assert_eq!(rigor, "full");
}

#[test]
fn it_should_sample_after_the_main_session_records_the_premise_a_person_confirmed() {
    let project = project();
    decide(&project, DECISION, &[FACT]);
    loosen(&project);

    let text = printed(&project, &["report", "decision-reviews"]);

    assert_eq!(rigor_of(&project), "sample");
    assert!(text.contains("rigor sample"), "{text}");
}

#[test]
fn it_should_stay_full_while_the_premise_is_not_confirmed() {
    let project = project();
    premise(&project, RIGOR, None);

    let rigor = rigor_of(&project);

    assert_eq!(rigor, "full");
}

#[test]
fn it_should_stay_full_when_the_premise_is_not_confirmed_by_a_person() {
    let project = project();
    // The command refuses this confirmation, so it is stored as an older omhl could have left it.
    forge(
        &project,
        agent_author(),
        vec![node_item(
            RIGOR,
            "premise",
            owner_data(Some("agent:critic"), "Yes."),
        )],
    );
    assert_eq!(
        stored(&project, RIGOR)["data"]["confirmed_by"]["by"],
        json!("agent:critic")
    );

    let rigor = rigor_of(&project);

    assert_eq!(rigor, "full");
}

#[test]
fn it_should_go_back_to_full_after_a_source_fails_later() {
    let project = project();
    decide(&project, DECISION, &[FACT]);
    loosen(&project);
    assert_eq!(rigor_of(&project), "sample");

    judge(
        &project,
        "decision-reviews.bad",
        DECISION,
        "unsupported",
        &[FACT],
    );

    assert_eq!(rigor_of(&project), "full");
}

#[test]
fn it_should_keep_sampling_after_a_blind_reading_fails_a_source() {
    let project = project();
    decide(&project, DECISION, &[FACT]);
    loosen(&project);

    read_blind(
        &project,
        "decision-reviews.blind",
        DECISION,
        "unsupported",
        &[FACT],
    );

    assert_eq!(rigor_of(&project), "sample");
}

#[test]
fn it_should_loosen_again_only_with_a_new_revision_of_the_premise() {
    let project = project();
    decide(&project, DECISION, &[FACT]);
    loosen(&project);
    judge(
        &project,
        "decision-reviews.bad",
        DECISION,
        "unsupported",
        &[FACT],
    );
    assert_eq!(rigor_of(&project), "full");
    let base = record_id(&project, RIGOR);

    accept(
        &project,
        Who::Claude,
        &[revision(
            RIGOR,
            "premise",
            owner_data(Some("person:ana"), "Yes, again."),
            &base,
        )],
    );

    assert_eq!(rigor_of(&project), "sample");
}

#[test]
fn it_should_go_back_to_full_after_the_premise_is_retired() {
    let project = project();
    loosen(&project);
    assert_eq!(rigor_of(&project), "sample");

    retire(&project, RIGOR);

    assert_eq!(rigor_of(&project), "full");
}

#[test]
fn it_should_refuse_an_omhl_role_creating_the_rigor_premise() {
    let project = project();
    let item = node(RIGOR, "premise", owner_data(Some("person:ana"), "Yes."));

    let refused = refuse(&project, ARCHITECT, &[item]);

    assert_refused(&refused, "role-record-forbidden", "/items/0/body/id");
}

#[test]
fn it_should_refuse_an_omhl_role_revising_the_rigor_premise() {
    let project = project();
    loosen(&project);
    let base = record_id(&project, RIGOR);
    let item = revision(
        RIGOR,
        "premise",
        owner_data(Some("person:ana"), "Yes, again."),
        &base,
    );

    let refused = refuse(&project, ARCHITECT, &[item]);

    assert_eq!(refused.code, "role-record-forbidden", "{refused:?}");
    assert!(
        refused.text.contains("role-record-forbidden"),
        "{}",
        refused.text
    );
}

#[test]
fn it_should_refuse_an_omhl_role_retiring_the_rigor_premise() {
    let project = project();
    loosen(&project);
    let base = record_id(&project, RIGOR);

    let refused = refuse(&project, ARCHITECT, &[retirement(RIGOR, &base)]);

    assert_eq!(refused.code, "role-record-forbidden", "{refused:?}");
    assert!(
        refused.text.contains("role-record-forbidden"),
        "{}",
        refused.text
    );
    let next_step = refused.text.lines().find(|line| line.starts_with("Next: "));
    assert!(
        next_step.is_some_and(|line| line.contains("owner")),
        "{}",
        refused.text
    );
}

// ---------------------------------------------------------------- amostra

#[test]
fn it_should_ask_in_a_sample_only_for_the_reviews_of_the_sampled_decisions() {
    let project = repository();
    for index in 0..5 {
        decide(&project, &format!("decisions.d{index}"), &[FACT]);
    }
    loosen(&project);

    let asked = to_review(&project);
    let gate = json_line(&printed(
        &project,
        &["--format", "json", "gate-worktree", "--branch", BRANCH],
    ));

    let warned: BTreeSet<(String, String)> = gate["warnings"]
        .as_array()
        .expect("the gate warns")
        .iter()
        .map(|entry| (entry["code"].to_string(), entry["decision"].to_string()))
        .collect();
    let expected: BTreeSet<(String, String)> = asked
        .iter()
        .map(|id| (json!(MISSING).to_string(), json!(id).to_string()))
        .collect();
    assert_eq!((asked.len(), warned), (3, expected));
}

#[test]
fn it_should_ask_for_every_decision_in_a_sample_of_fewer_than_four() {
    let project = project();
    for id in ["decisions.a", "decisions.b", "decisions.c"] {
        decide(&project, id, &[FACT]);
    }
    loosen(&project);
    assert_eq!(rigor_of(&project), "sample");

    let asked = to_review(&project);

    assert_eq!(asked, ["decisions.a", "decisions.b", "decisions.c"]);
}

#[test]
fn it_should_sample_at_least_one_decision_of_each_first_author() {
    let project = project();
    let authors = [Who::Claude, Who::User, ARCHITECT, CRITIC];
    for (index, author) in authors.into_iter().enumerate() {
        decide_as(&project, author, &format!("decisions.d{index}"), &[FACT]);
    }
    for index in 1..4 {
        revise_decision(
            &project,
            Who::Claude,
            &format!("decisions.d{index}"),
            &[FACT],
        );
    }
    loosen(&project);

    let asked = to_review(&project);

    assert_eq!(asked.len(), 4, "{asked:?}");
}

#[test]
fn it_should_sample_at_least_one_decision_of_each_area_of_the_cited_files() {
    let project = project();
    for (index, folder) in ["crates/a", "crates/b", "docs", "tools"].iter().enumerate() {
        let path = format!("{folder}/limit.rs");
        write_source(project.dir(), &path, SOURCE_TEXT);
        let source = format!("facts.f{index}");
        accept(
            &project,
            Who::Claude,
            &[node(
                &source,
                "fact",
                fact("code", &path, Some("let limit = 10;")),
            )],
        );
        decide(&project, &format!("decisions.d{index}"), &[&source]);
    }
    loosen(&project);

    let asked = to_review(&project);

    assert_eq!(asked.len(), 4, "{asked:?}");
}

// ---------------------------------------------------------------- avisos ao dono

#[test]
fn it_should_offer_to_loosen_after_ten_clean_work_items_in_text_and_json() {
    let project = ten_work_items(read_twice);

    let notices = report(&project)["notices"].clone();
    let text = printed(&project, &["report", "decision-reviews"]);

    let hint = notices[0]["hint"].as_str().unwrap_or_default();
    assert_eq!(notices, json!([{ "code": CAN_LOOSEN, "hint": hint }]));
    assert!(hint.contains(RIGOR), "{hint}");
    assert!(text.contains(&format!("⚠ {CAN_LOOSEN}: {hint}")), "{text}");
}

#[test]
fn it_should_not_offer_to_loosen_while_one_of_the_ten_work_items_has_an_unreviewed_decision() {
    let project = ten_work_items(read_twice);
    assert_eq!(notice_codes(&project), [CAN_LOOSEN]);
    let mut data = decision(&["docs"]);
    data["work_item"] = json!("work-items.w3");

    accept(
        &project,
        Who::Claude,
        &[node("decisions.late", "decision", data)],
    );

    assert_eq!(notice_codes(&project), Vec::<String>::new());
}

#[test]
fn it_should_not_offer_to_loosen_a_rigor_already_loosened() {
    let project = ten_work_items(read_twice);
    accept(
        &project,
        Who::Claude,
        &[node(WORK_ITEM, "work-item", work_item_data("Ledger"))],
    );

    loosen(&project);

    assert_eq!(rigor_of(&project), "sample");
    assert_eq!(notice_codes(&project), Vec::<String>::new());
}

#[test]
fn it_should_tell_in_text_and_json_that_the_handling_is_below_the_target() {
    let project = ten_work_items(|index, decision| {
        vec![review_item(
            &format!("decision-reviews.r{index}"),
            decision,
            "unsupported",
            &["docs"],
        )]
    });

    let notices = report(&project)["notices"].clone();
    let text = printed(&project, &["report", "decision-reviews"]);

    let hint = notices[0]["hint"].as_str().unwrap_or_default();
    assert_eq!(notices, json!([{ "code": BELOW_TARGET, "hint": hint }]));
    assert!(hint.contains("owner"), "{hint}");
    assert!(
        text.contains(&format!("⚠ {BELOW_TARGET}: {hint}")),
        "{text}"
    );
}

// ---------------------------------------------------------------- mostrados

#[test]
fn it_should_count_how_many_times_each_warning_was_shown() {
    let project = repository();
    for id in ["decisions.new", "decisions.stale", "decisions.bad"] {
        decide(&project, id, &[FACT]);
    }
    judge(
        &project,
        "decision-reviews.stale",
        "decisions.stale",
        "supported",
        &[],
    );
    judge(
        &project,
        "decision-reviews.bad",
        "decisions.bad",
        "unsupported",
        &[FACT],
    );
    revise_decision(&project, Who::Claude, "decisions.stale", &[FACT]);
    for _ in 0..2 {
        printed(&project, &["gate-worktree", "--branch", BRANCH]);
    }
    accept(
        &project,
        Who::Claude,
        &[node("facts.wrong", "fact", wrong_line_fact())],
    );

    let counted = shown(&project);

    assert_eq!(counted, shown_of(2, 2, 2, 1));
}

#[test]
fn it_should_not_count_the_warnings_shown_in_another_project() {
    let project = project();
    let other = Project::new("beta");
    write_source(other.dir(), SOURCE_FILE, SOURCE_TEXT);
    accept_in(
        other.dir(),
        project.xdg(),
        Who::Claude,
        &[node(WORK_ITEM, "work-item", work_item_data("Ledger"))],
    );
    let output = accept_in(
        other.dir(),
        project.xdg(),
        Who::Claude,
        &[node("facts.wrong", "fact", wrong_line_fact())],
    );
    assert_eq!(output["warnings"][0]["code"], json!("excerpt-line-differs"));

    let counted = shown(&project);

    assert_eq!(counted, shown_of(0, 0, 0, 0));
}

#[test]
fn it_should_say_the_shown_count_is_unavailable_with_the_telemetry_off() {
    let project = project();
    project.write_workflow(TELEMETRY_OFF);

    let text = printed(&project, &["report", "decision-reviews"]);

    assert_eq!(shown(&project), json!("unavailable"));
    assert!(text.contains("shown unavailable"), "{text}");
}

#[test]
fn it_should_say_the_shown_count_is_unavailable_when_the_telemetry_cannot_be_read() {
    let project = project();
    let file = project.xdg().join("omhl").join("telemetry.jsonl");
    fs::remove_file(&file).expect("the runs so far were recorded");
    fs::create_dir(&file).expect("a folder takes the place of the file");

    let counted = shown(&project);

    assert_eq!(counted, json!("unavailable"));
}
