use std::collections::HashSet;
use std::fmt::Write;
use std::path::Path;

use hexcore::NodeView;
use serde_json::Value;

use crate::guideline_axes::visible_in_session;
use crate::workflow::gap::is_confirmed_guideline;

pub const CONTEXT_BUDGET: usize = 9_500;

const GET_LINE: &str = "Run `omhl get <id>` to read any id listed above.";

pub struct RenderInput<'i> {
    pub tenant: &'i str,
    /// Uma linha de aviso no preâmbulo, que sempre entra.
    pub notice: Option<&'i str>,
    pub guidelines: &'i [NodeView],
    /// Ids gravados pelo loader, que já nascem confirmados.
    pub loader_guidelines: &'i HashSet<String>,
    pub work_items: WorkItems<'i>,
}

pub enum WorkItems<'i> {
    /// O work item da branch da sessão.
    Session {
        item: &'i NodeView,
        spec_dir: Option<&'i Path>,
    },
    /// Todos os work items; só os abertos entram.
    Open(&'i [NodeView]),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Rendered {
    pub text: String,
    pub omitted: usize,
}

pub fn render(input: &RenderInput<'_>, budget: usize) -> Rendered {
    let mut text = String::new();
    push_preamble(&mut text, input.tenant, input.notice);
    let listed_guidelines = push_guidelines(&mut text, input);
    let (listed_items, omitted) = match &input.work_items {
        WorkItems::Session { item, spec_dir } => {
            push_session_work_item(&mut text, item, *spec_dir);
            (true, 0)
        }
        WorkItems::Open(nodes) => push_open_work_items(&mut text, nodes, listed_guidelines, budget),
    };
    if listed_guidelines || listed_items {
        let _ = writeln!(text, "\n{GET_LINE}");
    }

    Rendered { text, omitted }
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

fn push_heading(text: &mut String, title: &str) {
    text.push_str("\n## ");
    text.push_str(title);
    text.push('\n');
}

fn push_guidelines(text: &mut String, input: &RenderInput<'_>) -> bool {
    let mut nodes: Vec<&NodeView> = input
        .guidelines
        .iter()
        .filter(|node| !node.shadowed && visible_in_session(&node.data))
        .collect();
    if nodes.is_empty() {
        return false;
    }
    sort_by_id(&mut nodes);
    nodes.sort_by_key(|node| kind_rank(&node.data));
    push_heading(text, "Guidelines");
    for node in nodes {
        let loader =
            input.loader_guidelines.contains(node.id.as_str()) || node.author.client == "loader";
        text.push_str("- ");
        text.push_str(node.id.as_str());
        if let Some(kind) = node.data["kind"].as_str() {
            text.push_str(" \u{b7} ");
            push_value(text, kind);
        }
        if !is_confirmed_guideline(false, loader, &node.data) {
            text.push_str(" \u{b7} pending");
        }
        text.push('\n');
    }

    true
}

/// As sem `kind` (legadas) por último.
fn kind_rank(data: &Value) -> u8 {
    match data["kind"].as_str() {
        Some("business") => 0,
        Some("architecture") => 1,
        _ => 2,
    }
}

fn push_session_work_item(text: &mut String, item: &NodeView, spec_dir: Option<&Path>) {
    push_heading(text, "Work item");
    push_line(text, "id", item.id.as_str());
    push_line(text, "title", str_of(&item.data["title"]));
    push_line(text, "status", str_of(&item.data["status"]));
    if let Some(spec_dir) = spec_dir {
        push_line(text, "spec", &spec_dir.to_string_lossy());
    }
}

/// Os mais recentes entram primeiro e cada um entra inteiro. Devolve se algum id foi listado e
/// quantos ficaram de fora.
fn push_open_work_items(
    text: &mut String,
    nodes: &[NodeView],
    has_ids: bool,
    budget: usize,
) -> (bool, usize) {
    let mut open: Vec<&NodeView> = nodes
        .iter()
        .filter(|node| !node.shadowed && node.data["status"] == "open")
        .collect();
    if open.is_empty() {
        return (false, 0);
    }
    open.sort_by_key(|node| std::cmp::Reverse(node.seq));
    push_heading(text, "Open work items");
    let lines: Vec<String> = open.iter().map(|node| work_item_line(node)).collect();
    let used = text.chars().count();
    let fits = |kept: usize| {
        let mut size = used
            + lines[..kept]
                .iter()
                .map(|line| line.chars().count())
                .sum::<usize>();
        if kept < lines.len() {
            size += left_out_line(lines.len() - kept).chars().count();
        }
        if has_ids || kept > 0 {
            // A linha, a quebra dela e a linha em branco antes.
            size += GET_LINE.chars().count() + 2;
        }
        size <= budget
    };
    // A linha de corte ocupa espaço: caber tudo se testa à parte de caber uma parte.
    let kept = if fits(lines.len()) {
        lines.len()
    } else {
        (0..lines.len()).rev().find(|kept| fits(*kept)).unwrap_or(0)
    };
    text.extend(lines[..kept].iter().map(String::as_str));
    let omitted = lines.len() - kept;
    if omitted > 0 {
        text.push_str(&left_out_line(omitted));
    }

    (kept > 0, omitted)
}

fn work_item_line(node: &NodeView) -> String {
    let mut line = format!("- {} \u{b7} ", node.id.as_str());
    push_value(&mut line, str_of(&node.data["title"]));
    line.push('\n');
    line
}

fn left_out_line(omitted: usize) -> String {
    format!(
        "[work items left out for size: {omitted}; run `omhl list --type work-item --where status=open` to list all open work items]\n"
    )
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

// Nodes are validated by their hexcore type on write; a missing field renders empty.
fn str_of(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

#[cfg(test)]
mod tests;
