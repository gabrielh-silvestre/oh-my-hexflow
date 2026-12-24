//! Só o corte do orçamento: a fronteira exata não se alcança barato pela CLI.

use std::collections::HashSet;

use crate::render::{RenderInput, Rendered, WorkItems, render};
use crate::test_support::gate::node_view_with;
use hexcore::NodeView;
use serde_json::json;

fn item(id: &str, seq: u64, title: &str) -> NodeView {
    NodeView {
        seq,
        ..node_view_with(id, json!({ "title": title, "status": "open" }))
    }
}

/// Títulos com caracteres de dois bytes: o limite conta caracteres, não bytes.
fn items() -> Vec<NodeView> {
    vec![
        item("work-items.old", 1, &"é".repeat(200)),
        item("work-items.new", 2, &"é".repeat(200)),
    ]
}

fn render_items(items: &[NodeView], budget: usize) -> Rendered {
    let loader_guidelines = HashSet::new();
    let input = RenderInput {
        tenant: "acme",
        notice: None,
        guidelines: &[],
        loader_guidelines: &loader_guidelines,
        work_items: WorkItems::Open(items),
    };

    render(&input, budget)
}

#[test]
fn it_should_keep_every_item_when_the_block_has_exactly_the_budget_in_characters() {
    let full = render_items(&items(), usize::MAX);

    let rendered = render_items(&items(), full.text.chars().count());

    assert_eq!(rendered, full);
    assert_eq!(rendered.omitted, 0);
}

#[test]
fn it_should_drop_the_oldest_item_whole_when_the_block_is_one_character_over_the_budget() {
    let budget = render_items(&items(), usize::MAX).text.chars().count() - 1;

    let rendered = render_items(&items(), budget);

    assert_eq!(rendered.omitted, 1);
    assert!(rendered.text.chars().count() <= budget, "{}", rendered.text);
    assert!(
        rendered.text.contains("work-items.new"),
        "{}",
        rendered.text
    );
    assert!(
        !rendered.text.contains("work-items.old"),
        "{}",
        rendered.text
    );
}

#[test]
fn it_should_keep_the_heading_and_the_left_out_line_when_no_open_item_fits() {
    let budget = 400;

    let rendered = render_items(&items(), budget);

    assert_eq!(rendered.omitted, 2);
    assert!(
        rendered.text.contains(
            "## Open work items\n[work items left out for size: 2; run `omhl list --type work-item --where status=open` to list all open work items]\n"
        ),
        "{}",
        rendered.text
    );
    assert!(!rendered.text.contains("omhl get"), "{}", rendered.text);
}
