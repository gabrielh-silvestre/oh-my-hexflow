use hexlog::RecordId;
use serde_json::{Value, json};

use super::{batch_author, is_owner_divergence_outcome};
use crate::error::{OmhlError, RuleCode};
use crate::guard::{CLAUDE, SOLO};
use crate::test_support::views::node_view;

fn evidence(source: &str, summary: &str) -> Value {
    json!({ "source": source, "summary": summary })
}

fn divergence(resolution: &str, text: &str, evidence: &[Value]) -> Value {
    json!({
        "source_ref": "CMP-001",
        "kind": "partial",
        "text": text,
        "evidence": evidence,
        "resolution": resolution,
        "work_item": "work-items.solo",
    })
}

#[test]
fn it_should_return_the_single_author_when_a_batch_has_one_author() {
    let cases = [
        ("solo batch", vec![SOLO], SOLO),
        ("claude batch", vec![CLAUDE, CLAUDE], CLAUDE),
    ];

    let results: Vec<_> = cases
        .into_iter()
        .map(|(name, authors, expected)| (name, batch_author(&authors), Ok(expected)))
        .collect();

    for (name, actual, expected) in results {
        assert_eq!(actual, expected, "{name}");
    }
}

#[test]
fn it_should_refuse_a_mixed_batch_at_the_first_item_of_another_author() {
    let cases = [
        ("claude then solo", vec![CLAUDE, SOLO], "/items/1/body"),
        (
            "two solo then claude",
            vec![SOLO, SOLO, CLAUDE],
            "/items/2/body",
        ),
    ];

    let results: Vec<_> = cases
        .into_iter()
        .map(|(name, authors, pointer)| {
            (
                name,
                batch_author(&authors),
                Err(OmhlError::rule(RuleCode::MixedAuthors, pointer)),
            )
        })
        .collect();

    for (name, actual, expected) in results {
        assert_eq!(actual, expected, "{name}");
    }
}

#[test]
fn it_should_classify_an_owner_divergence_outcome_by_resolution_base_and_finding() {
    let ev1 = evidence("src/lib.rs", "differs");
    let ev2 = evidence("src/app.rs", "confirmed by owner");
    let one = [ev1.clone()];
    let two = [ev1, ev2];
    let stored = node_view(
        "divergences.d1",
        "divergence",
        divergence("open", "the code differs", &one),
    );
    let settled = node_view(
        "divergences.d2",
        "divergence",
        divergence("accepted", "the code differs", &one),
    );
    let stale_base = RecordId::parse("test:0192a000-0000-7000-8000-999999999999")
        .expect("valid stale record id");
    let cases = [
        (
            "accepted with one more evidence",
            &stored,
            &stored.record_id,
            divergence("accepted", "the code differs", &two),
            true,
        ),
        (
            "spec-stale with one more evidence",
            &stored,
            &stored.record_id,
            divergence("spec-stale", "the code differs", &two),
            true,
        ),
        (
            "code-fixed outcome is refused",
            &stored,
            &stored.record_id,
            divergence("code-fixed", "the code differs", &one),
            false,
        ),
        (
            "stale base is refused",
            &stored,
            &stale_base,
            divergence("accepted", "the code differs", &one),
            false,
        ),
        (
            "already settled divergence is refused",
            &settled,
            &settled.record_id,
            divergence("spec-stale", "the code differs", &one),
            false,
        ),
        (
            "changed finding text is refused",
            &stored,
            &stored.record_id,
            divergence("accepted", "edited finding text", &one),
            false,
        ),
        (
            "removed evidence is refused",
            &stored,
            &stored.record_id,
            divergence("accepted", "the code differs", &[]),
            false,
        ),
    ];

    let results: Vec<_> = cases
        .into_iter()
        .map(|(name, current, base, revised, expected)| {
            (
                name,
                is_owner_divergence_outcome(current, base, &revised),
                expected,
            )
        })
        .collect();

    for (name, actual, expected) in results {
        assert_eq!(actual, expected, "{name}");
    }
}
