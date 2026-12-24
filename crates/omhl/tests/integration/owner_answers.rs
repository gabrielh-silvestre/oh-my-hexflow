use crate::support;
use omhl::git_snapshot::SnapshotKind;

use hexcore::RecordId;
use omhl::facade::Omhl;
use omhl::probe::{ProbeOutcome, TreeSource};
use omhl::workflow::nesting::{OwnerAnswerFacts, OwnerRelease};
use serde_json::{Value, json};
use support::delivery_gate::{attest_required, close, snapshots};
use support::omhl::{
    OmhlHarness, PR_7, acme, append_ok, node_item, retirement_item, revision_item,
    seed_pull_request, work_item_data,
};
use support::{FakeProbe, sid, snap};

const W1: &str = "work-items.w1";
const W2: &str = "work-items.w2";

fn answer_data(work_item: &str, question: &str, answer: &str) -> Value {
    json!({
        "work_item": work_item,
        "confirmed_by": {
            "by": "person:gabriel",
            "question": question,
            "answer": answer,
        },
    })
}

fn release_data(work_item: &str, phrase: &str, answers: u32) -> Value {
    json!({
        "work_item": work_item,
        "confirmed_by": {
            "by": "person:gabriel",
            "question": "Release minimum owner answers?",
            "answer": phrase,
        },
        "reason": "Remaining questions are clear.",
        "answers": answers,
        "min_owner_answers": 5,
        "ambiguity": 12,
        "ambiguity_limit": 20,
    })
}

fn record_id(omhl: &mut Omhl<'_>, id: &str) -> RecordId {
    omhl.get(&acme(), &sid(id))
        .expect("read node")
        .expect("node exists")
        .record_id
}

fn seed_two_work_items(omhl: &mut Omhl<'_>) {
    append_ok(
        omhl,
        vec![
            node_item(W1, "work-item", work_item_data("First")),
            node_item(W2, "work-item", work_item_data("Second")),
        ],
    );
}

#[test]
fn it_should_count_distinct_pairs_once_including_revisions_and_ignoring_retirements() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_two_work_items(&mut omhl);
    append_ok(
        &mut omhl,
        vec![
            node_item(
                "interview-answers.a1",
                "interview-answer",
                answer_data(W1, "Q1?", "A1"),
            ),
            node_item(
                "interview-answers.a2",
                "interview-answer",
                answer_data(W1, "Q1?", "A1"),
            ),
            node_item(
                "interview-answers.a3",
                "interview-answer",
                answer_data(W1, "Q2?", "A2"),
            ),
            node_item(
                "interview-answers.a4",
                "interview-answer",
                answer_data(W1, "Q3?", "A3"),
            ),
            node_item(
                "interview-answers.other",
                "interview-answer",
                answer_data(W2, "Q4?", "A4"),
            ),
        ],
    );
    let a3_base = record_id(&mut omhl, "interview-answers.a3");
    let a4_base = record_id(&mut omhl, "interview-answers.a4");
    append_ok(
        &mut omhl,
        vec![
            revision_item(
                "interview-answers.a3",
                "interview-answer",
                answer_data(W1, "Q2?", "Updated A2"),
                &a3_base,
            ),
            retirement_item("interview-answers.a4", &a4_base),
        ],
    );

    let facts = omhl
        .owner_answer_facts(&acme(), &sid(W1))
        .expect("reads owner answer facts");

    assert_eq!(
        facts,
        OwnerAnswerFacts {
            count: 2,
            release: None,
        }
    );
}

#[test]
fn it_should_select_the_latest_live_release_and_ignore_retired_releases() {
    let tree = SnapshotKind::GitTree
        .snapshot(&"c".repeat(40))
        .expect("valid snapshot");
    let harness = OmhlHarness::new(FakeProbe::clean(snap('a')).with_tree(
        TreeSource::Head,
        Ok(ProbeOutcome::Reproducible(tree.clone())),
    ));
    let mut omhl = harness.open();
    seed_pull_request(&mut omhl);
    append_ok(
        &mut omhl,
        vec![node_item(
            "answer-releases.r1",
            "answer-release",
            release_data(PR_7, "First release", 1),
        )],
    );
    append_ok(
        &mut omhl,
        vec![node_item(
            "answer-releases.r2",
            "answer-release",
            release_data(PR_7, "Latest live release", 2),
        )],
    );
    append_ok(
        &mut omhl,
        vec![node_item(
            "answer-releases.r3",
            "answer-release",
            release_data(PR_7, "Withdrawn release", 3),
        )],
    );
    let r3_base = record_id(&mut omhl, "answer-releases.r3");
    append_ok(
        &mut omhl,
        vec![retirement_item("answer-releases.r3", &r3_base)],
    );
    attest_required(&mut omhl, &snap('a'));
    close(&mut omhl, PR_7, &snapshots(&snap('a'), &tree));

    let facts = omhl
        .owner_answer_facts(&acme(), &sid(PR_7))
        .expect("reads closed work item facts");

    assert_eq!(
        facts.release,
        Some(OwnerRelease {
            id: "answer-releases.r2".to_owned(),
            by: "person:gabriel".to_owned(),
            phrase: "Latest live release".to_owned(),
            reason: "Remaining questions are clear.".to_owned(),
            answers: 2,
            min_owner_answers: 5,
            ambiguity: 12,
            ambiguity_limit: 20,
        })
    );
}

#[test]
fn it_should_return_an_error_for_a_missing_work_item() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();

    let result = omhl.owner_answer_facts(&acme(), &sid("work-items.missing"));

    assert!(result.is_err(), "{result:?}");
}

#[test]
fn it_should_evaluate_meets_minimum_for_zero_at_minimum_with_release_and_below_without_release() {
    let harness = OmhlHarness::new(FakeProbe::failing());
    let mut omhl = harness.open();
    seed_two_work_items(&mut omhl);
    append_ok(
        &mut omhl,
        vec![
            node_item(
                "interview-answers.a1",
                "interview-answer",
                answer_data(W1, "Q1?", "A1"),
            ),
            node_item(
                "interview-answers.a2",
                "interview-answer",
                answer_data(W1, "Q2?", "A2"),
            ),
            node_item(
                "interview-answers.b1",
                "interview-answer",
                answer_data(W2, "Q1?", "A1"),
            ),
            node_item(
                "answer-releases.r1",
                "answer-release",
                release_data(W2, "Approved.", 1),
            ),
        ],
    );

    let without_release = omhl
        .owner_answer_facts(&acme(), &sid(W1))
        .expect("reads facts without release");
    let with_release = omhl
        .owner_answer_facts(&acme(), &sid(W2))
        .expect("reads facts with release");

    assert!(without_release.meets_minimum(0));
    assert!(without_release.meets_minimum(2));
    assert!(!without_release.meets_minimum(3));
    assert!(with_release.meets_minimum(3));
}
