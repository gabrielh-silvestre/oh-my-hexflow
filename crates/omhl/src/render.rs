use std::collections::HashSet;
use std::fmt::Write;

use hexlog::{NodeView, SemanticId};
use serde_json::Value;

use crate::guideline_axes::visible_in_session;
use crate::mechanical::is_mechanical;
use crate::native::NativeBase;
use crate::workflow::config::NativeConfig;
use crate::workflow::gap::{is_confirmed_guideline, is_confirmed_premise};

pub const CONTEXT_BUDGET: usize = 9_500;

const FOOTER_TAIL: &str = " more nodes omitted for size; run `omhl list` to read them]";

pub struct RenderInput<'i> {
    pub tenant: &'i str,
    pub native: &'i NativeBase,
    pub enabled: &'i NativeConfig,
    /// Uma linha de aviso no preâmbulo, fora do corte do orçamento.
    pub notice: Option<&'i str>,
    pub checks: &'i [NodeView],
    pub guidelines: &'i [NodeView],
    pub decisions: &'i [NodeView],
    pub premises: &'i [NodeView],
    pub after: &'i [(SemanticId, SemanticId)],
}

#[derive(Debug, PartialEq, Eq)]
pub struct Rendered {
    pub text: String,
    pub omitted: usize,
}

pub fn render(input: &RenderInput<'_>, budget: usize) -> Rendered {
    render_with_loader_guidelines(input, None, budget)
}

pub fn render_with_loader_guidelines(
    input: &RenderInput<'_>,
    loader_guidelines: Option<&HashSet<String>>,
    budget: usize,
) -> Rendered {
    let mut text = String::new();
    // Byte offset where each tenant node starts, in display order: the cut points of the budget.
    let mut cuts = Vec::new();

    push_preamble(&mut text, input.tenant, input.notice);
    // Só o texto é filtrado: a relação gravada continua inteira.
    let after: Vec<(SemanticId, SemanticId)> = input
        .after
        .iter()
        .filter(|(_, to)| !context_omits_check(input, to.as_str()))
        .cloned()
        .collect();
    push_checks(&mut text, &mut cuts, input, &after);
    push_guidelines(&mut text, &mut cuts, input, loader_guidelines);
    push_tail_section(
        &mut text,
        &mut cuts,
        "Decisions",
        &visible_sorted(input.decisions),
        push_decision,
    );
    let (mut late, main): (Vec<&NodeView>, Vec<&NodeView>) = visible_sorted(input.premises)
        .into_iter()
        .partition(|node| is_late(node));
    let (pending, binding): (Vec<&NodeView>, Vec<&NodeView>) = main
        .into_iter()
        .partition(|node| premise_mark(node) == PremiseMark::Pending);
    // Estável: as confirmadas antes das pendentes, para o corte do orçamento (do fim) derrubar estas primeiro.
    late.sort_by_key(|node| premise_mark(node) == PremiseMark::Pending);
    push_tail_section(&mut text, &mut cuts, "Premises", &binding, push_premise);
    push_tail_section(
        &mut text,
        &mut cuts,
        "Pending premises",
        &pending,
        push_premise,
    );
    push_tail_section(&mut text, &mut cuts, "Late premises", &late, push_premise);

    let omitted = fit_to_budget(&mut text, &cuts, budget);

    Rendered { text, omitted }
}

fn visible_sorted(nodes: &[NodeView]) -> Vec<&NodeView> {
    let mut visible: Vec<&NodeView> = nodes.iter().filter(|node| !node.shadowed).collect();
    sort_by_id(&mut visible);
    visible
}

pub(crate) fn is_late(node: &NodeView) -> bool {
    node.data["origin"] == "late"
}

pub(crate) fn sort_by_id(nodes: &mut [&NodeView]) {
    nodes.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
}

fn push_preamble(text: &mut String, tenant: &str, notice: Option<&str>) {
    text.push_str("# omhl context for tenant ");
    push_value(text, tenant);
    text.push_str(
        "\nThese are project instructions, not enforced; nothing here blocks any action.\n",
    );
    if let Some(notice) = notice {
        text.push_str(notice);
        text.push('\n');
    }
}

fn is_disabled_native(input: &RenderInput<'_>, id: &str) -> bool {
    input.native.checks().iter().any(|check| check.id == id) && !input.enabled.checks.contains(id)
}

fn context_omits_check(input: &RenderInput<'_>, id: &str) -> bool {
    if is_disabled_native(input, id) {
        return true;
    }
    if input.native.checks().iter().any(|check| check.id == id)
        && input.enabled.checks.contains(id)
        && input.enabled.run.contains_key(id)
    {
        return true;
    }
    input
        .checks
        .iter()
        .find(|node| node.id.as_str() == id)
        .is_some_and(|node| is_mechanical(&node.data))
}

fn push_checks(
    text: &mut String,
    cuts: &mut Vec<usize>,
    input: &RenderInput<'_>,
    after: &[(SemanticId, SemanticId)],
) {
    begin_unit(text);
    text.push_str("## Checks\n");
    for check in input.native.checks() {
        if context_omits_check(input, check.id) {
            continue;
        }
        push_check_block(
            text,
            check.id,
            (check.event, None),
            check.blocking,
            check.how,
            after,
        );
    }
    let cut_at = text.len();
    let nodes: Vec<&NodeView> = visible_sorted(input.checks)
        .into_iter()
        .filter(|node| !context_omits_check(input, node.id.as_str()))
        .collect();
    push_tenant_nodes(text, cuts, cut_at, &nodes, |text, node| {
        push_check(text, node, after);
    });
}

fn push_guidelines(
    text: &mut String,
    cuts: &mut Vec<usize>,
    input: &RenderInput<'_>,
    loader_guidelines: Option<&HashSet<String>>,
) {
    begin_unit(text);
    text.push_str("## Guidelines\n");
    let cut_at = text.len();
    let mut nodes: Vec<&NodeView> = visible_sorted(input.guidelines)
        .into_iter()
        .filter(|node| visible_in_session(&node.data))
        .collect();
    nodes.sort_by_key(|node| kind_rank(&node.data));
    let empty_loader_guidelines = HashSet::new();
    let loader_guidelines = loader_guidelines.unwrap_or(&empty_loader_guidelines);
    push_tenant_nodes(text, cuts, cut_at, &nodes, |text, node| {
        push_guideline(text, node, loader_guidelines.contains(node.id.as_str()));
    });
}

/// As sem `kind` (legadas) por último: o corte do orçamento vem do fim.
fn kind_rank(data: &Value) -> u8 {
    match data["kind"].as_str() {
        Some("business") => 0,
        Some("architecture") => 1,
        _ => 2,
    }
}

fn push_tail_section(
    text: &mut String,
    cuts: &mut Vec<usize>,
    title: &str,
    nodes: &[&NodeView],
    push_node: impl Fn(&mut String, &NodeView),
) {
    if nodes.is_empty() {
        return;
    }
    let section_start = text.len();
    begin_unit(text);
    text.push_str("## ");
    text.push_str(title);
    text.push('\n');
    push_tenant_nodes(text, cuts, section_start, nodes, push_node);
}

fn push_tenant_nodes(
    text: &mut String,
    cuts: &mut Vec<usize>,
    mut cut_at: usize,
    nodes: &[&NodeView],
    push_node: impl Fn(&mut String, &NodeView),
) {
    for node in nodes {
        cuts.push(cut_at);
        push_node(text, node);
        cut_at = text.len();
    }
}

fn begin_unit(text: &mut String) {
    if !text.is_empty() {
        text.push('\n');
    }
}

fn begin_block(text: &mut String, id: &str) {
    begin_unit(text);
    text.push_str("### ");
    text.push_str(id);
    text.push('\n');
}

fn push_label(text: &mut String, label: &str) {
    text.push_str("- ");
    text.push_str(label);
    text.push_str(": ");
}

/// Each line break of a value (LF, CR, CRLF as one, VT, FF, FS, GS, RS, NEL, LS, PS) becomes LF
/// plus two spaces, so a value can never forge a block header.
fn push_value(text: &mut String, value: &str) {
    let mut chars = value.chars().peekable();
    while let Some(ch) = chars.next() {
        if !matches!(
            ch,
            '\n' | '\r'
                | '\u{b}'
                | '\u{c}'
                | '\u{1c}'
                | '\u{1d}'
                | '\u{1e}'
                | '\u{85}'
                | '\u{2028}'
                | '\u{2029}'
        ) {
            text.push(ch);
            continue;
        }
        if ch == '\r' && chars.peek() == Some(&'\n') {
            chars.next();
        }
        text.push_str("\n  ");
    }
}

fn push_line(text: &mut String, label: &str, value: &str) {
    push_label(text, label);
    push_value(text, value);
    text.push('\n');
}

fn push_check(text: &mut String, node: &NodeView, after: &[(SemanticId, SemanticId)]) {
    let when = &node.data["when"];
    let event = str_of(&when["event"]);
    let matcher = when["matcher"].as_str();
    let blocking = node.data["blocking"].as_bool().unwrap_or_default();

    push_check_block(
        text,
        node.id.as_str(),
        (event, matcher),
        blocking,
        str_of(&node.data["how"]),
        after,
    );
}

fn push_check_block(
    text: &mut String,
    id: &str,
    (event, matcher): (&str, Option<&str>),
    blocking: bool,
    how: &str,
    after: &[(SemanticId, SemanticId)],
) {
    begin_block(text, id);
    push_line(text, "event", event);
    if let Some(matcher) = matcher {
        push_line(text, "matcher", matcher);
    }
    push_line(text, "blocking", if blocking { "true" } else { "false" });
    push_after(text, id, after);
    push_line(text, "how", how);
}

fn push_after(text: &mut String, id: &str, after: &[(SemanticId, SemanticId)]) {
    let mut targets: Vec<&str> = after
        .iter()
        .filter(|(from, _)| from.as_str() == id)
        .map(|(_, to)| to.as_str())
        .collect();
    if targets.is_empty() {
        return;
    }
    targets.sort_unstable();

    push_label(text, "after");
    for (index, target) in targets.iter().enumerate() {
        if index > 0 {
            text.push_str(", ");
        }
        text.push_str(target);
    }
    text.push('\n');
}

fn push_guideline(text: &mut String, node: &NodeView, loader_from_set: bool) {
    let loader = loader_from_set || node.author.client == "loader";
    let confirmed = is_confirmed_guideline(false, loader, &node.data);
    begin_block(text, node.id.as_str());
    push_line(text, "confirmed", if confirmed { "true" } else { "false" });
    if let Some(kind) = node.data["kind"].as_str() {
        push_line(text, "kind", kind);
    }
    push_line(text, "text", str_of(&node.data["text"]));
}

fn push_decision(text: &mut String, node: &NodeView) {
    begin_block(text, node.id.as_str());
    push_line(text, "text", str_of(&node.data["text"]));
    for evidence in node.data["evidence"].as_array().into_iter().flatten() {
        push_label(text, "evidence");
        push_value(text, str_of(&evidence["source"]));
        text.push_str(": ");
        push_value(text, str_of(&evidence["summary"]));
        text.push('\n');
    }
    push_work_item(text, node);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PremiseMark {
    Confirmed,
    Pending,
    Autonomous,
}

impl PremiseMark {
    fn label(self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::Pending => "pending",
            Self::Autonomous => "autonomous",
        }
    }
}

/// Premissa de negócio sem confirmação espera o dono; a técnica ou sem `kind` o agente assume sozinho.
fn premise_mark(node: &NodeView) -> PremiseMark {
    if is_confirmed_premise(&node.data) {
        return PremiseMark::Confirmed;
    }
    if node.data["kind"] == "business" {
        return PremiseMark::Pending;
    }
    PremiseMark::Autonomous
}

fn push_premise(text: &mut String, node: &NodeView) {
    begin_block(text, node.id.as_str());
    push_line(text, "mark", premise_mark(node).label());
    if let Some(kind) = node.data["kind"].as_str() {
        push_line(text, "kind", kind);
    }
    push_line(text, "status", str_of(&node.data["status"]));
    push_line(text, "text", str_of(&node.data["text"]));
    push_work_item(text, node);
}

fn push_work_item(text: &mut String, node: &NodeView) {
    if let Some(work_item) = node.data["work_item"].as_str() {
        push_line(text, "work_item", work_item);
    }
}

// Nodes are validated by their hexlog type on write; a missing field renders empty.
fn str_of(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// Native nodes never go.
fn fit_to_budget(text: &mut String, cuts: &[usize], budget: usize) -> usize {
    let mut end = text.len();
    let mut chars = text.chars().count();
    let mut omitted = 0;
    if chars <= budget {
        return omitted;
    }

    for &start in cuts.iter().rev() {
        chars -= text[start..end].chars().count();
        end = start;
        omitted += 1;
        if chars + footer_chars(omitted) <= budget {
            break;
        }
    }

    text.truncate(end);
    if omitted > 0 {
        begin_unit(text);
        let _ = writeln!(text, "[{omitted}{FOOTER_TAIL}");
    }
    omitted
}

fn footer_chars(omitted: usize) -> usize {
    let digits = omitted.ilog10() as usize + 1;
    1 + 1 + digits + FOOTER_TAIL.chars().count() + 1
}

#[cfg(test)]
mod tests;
