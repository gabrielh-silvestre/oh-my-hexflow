use serde_json::{Value, json};

use super::{CLAUDE, Revision, SOLO, revision_allowed};

fn technical_premise(status: &str) -> Value {
    json!({
        "text": "the queue is durable",
        "kind": "technical",
        "status": status,
        "work_item": "work-items.w1",
    })
}

fn business_premise(status: &str, origin: Option<&str>) -> Value {
    let mut data = json!({
        "text": "users must log in",
        "kind": "business",
        "status": status,
        "work_item": "work-items.w1",
    });
    if let Some(origin) = origin {
        data["origin"] = json!(origin);
    }
    data
}

fn confirmed_premise(mut data: Value, by: &str) -> Value {
    data["status"] = json!("confirmed");
    data["confirmed_by"] = json!({
        "by": by,
        "question": "Is this right?",
        "answer": "Yes, it is.",
    });
    data
}

fn gap(kind: &str, question: &str) -> Value {
    json!({
        "question": question,
        "context": "the spec does not say",
        "kind": kind,
        "work_item": "work-items.w1",
    })
}

fn decision(text: &str) -> Value {
    json!({
        "text": text,
        "work_item": "work-items.w1",
        "evidence": [{ "source": "docs", "summary": "the docs say so" }],
    })
}

fn divergence(resolution: &str, text: &str) -> Value {
    json!({
        "source_ref": "CMP-001",
        "kind": "partial",
        "text": text,
        "evidence": [{ "source": "src/lib.rs", "summary": "differs" }],
        "resolution": resolution,
        "work_item": "work-items.w1",
    })
}

#[test]
fn it_should_allow_or_refuse_omhl_solo_revisions() {
    let cases = [
        (
            "own assumed premise text edit",
            "premise",
            SOLO,
            technical_premise("assumed"),
            json!({
                "text": "the queue is durable and fsynced",
                "kind": "technical",
                "status": "assumed",
                "work_item": "work-items.w1",
            }),
            true,
        ),
        (
            "own gap question edit",
            "gap",
            SOLO,
            gap("technical", "Who deploys?"),
            gap("technical", "Which job deploys?"),
            true,
        ),
        (
            "own decision text edit",
            "decision",
            SOLO,
            decision("Use WAL"),
            decision("Use WAL with fsync"),
            true,
        ),
        (
            "own open divergence text edit",
            "divergence",
            SOLO,
            divergence("open", "the code differs"),
            divergence("open", "the code differs on retry"),
            true,
        ),
        (
            "cross-author technical premise confirmed by solo",
            "premise",
            "omhl:analyst",
            technical_premise("assumed"),
            confirmed_premise(technical_premise("assumed"), "solo"),
            true,
        ),
        (
            "cross-author technical premise confirmed by person",
            "premise",
            "omhl:analyst",
            technical_premise("assumed"),
            confirmed_premise(technical_premise("assumed"), "person:ana"),
            true,
        ),
        (
            "cross-author business premise confirmed by person",
            "premise",
            "omhl:analyst",
            business_premise("assumed", Some("late")),
            confirmed_premise(business_premise("assumed", Some("late")), "person:ana"),
            true,
        ),
        (
            "own confirmed premise cannot be revised",
            "premise",
            SOLO,
            confirmed_premise(technical_premise("assumed"), "solo"),
            confirmed_premise(technical_premise("assumed"), "person:ana"),
            false,
        ),
        (
            "own settled divergence cannot be revised",
            "divergence",
            SOLO,
            divergence("accepted", "the code differs"),
            divergence("accepted", "edited"),
            false,
        ),
        (
            "own premise cannot change kind",
            "premise",
            SOLO,
            technical_premise("assumed"),
            business_premise("assumed", None),
            false,
        ),
        (
            "own premise cannot change origin",
            "premise",
            SOLO,
            business_premise("assumed", Some("late")),
            business_premise("assumed", None),
            false,
        ),
        (
            "own gap cannot change kind",
            "gap",
            SOLO,
            gap("technical", "Who deploys?"),
            gap("business", "Who deploys?"),
            false,
        ),
        (
            "own open divergence cannot close to accepted",
            "divergence",
            SOLO,
            divergence("open", "the code differs"),
            divergence("accepted", "the code differs"),
            false,
        ),
        (
            "own open divergence cannot close to code-fixed",
            "divergence",
            SOLO,
            divergence("open", "the code differs"),
            divergence("code-fixed", "the code differs"),
            false,
        ),
        (
            "another author decision cannot be revised",
            "decision",
            CLAUDE,
            decision("Use WAL"),
            decision("Use WAL with fsync"),
            false,
        ),
        (
            "cross-author business premise cannot be confirmed by solo",
            "premise",
            "omhl:analyst",
            business_premise("assumed", Some("late")),
            confirmed_premise(business_premise("assumed", Some("late")), "solo"),
            false,
        ),
        (
            "cross-author confirmation cannot change other fields",
            "premise",
            "omhl:analyst",
            business_premise("assumed", Some("late")),
            json!({
                "text": "edited text",
                "kind": "business",
                "origin": "late",
                "status": "confirmed",
                "confirmed_by": {
                    "by": "person:ana",
                    "question": "Is this right?",
                    "answer": "Yes, it is.",
                },
                "work_item": "work-items.w1",
            }),
            false,
        ),
        (
            "cross-author technical premise cannot be confirmed as critic",
            "premise",
            "omhl:analyst",
            technical_premise("assumed"),
            confirmed_premise(technical_premise("assumed"), "critic"),
            false,
        ),
    ];

    for (name, type_name, current_author, current, revised, expected) in cases {
        let revision = Revision {
            role: SOLO,
            type_name,
            current_author,
            current: &current,
            revised: &revised,
        };

        assert_eq!(revision_allowed(&revision), expected, "{name}");
    }
}
