use serde_json::Value;

use crate::refusal::{Reason, Refusal};
use crate::source::parse_source;

pub const FILE_SOURCE_MAX_BYTES: u64 = 1024 * 1024;

/// What the caller found where the source of a fact points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceFile<'a> {
    /// Not a file of the project.
    NotAFile,
    /// A project file cited in a way that does not identify it in its own tree.
    Unreachable,
    Unreadable,
    Text(&'a str),
}

/// The excerpt exists, but none of its occurrences starts at the cited line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineDiffers {
    /// Start line of the nearest occurrence.
    pub line: usize,
    /// Distinct lines where an occurrence starts.
    pub matches: usize,
}

/// A record without a source is left to its schema.
pub fn validate_fact(data: &Value, file: SourceFile<'_>) -> Result<Option<LineDiffers>, Refusal> {
    let Some(source) = data.get("source").and_then(Value::as_str) else {
        return Ok(None);
    };
    let excerpt = data
        .get("excerpt")
        .and_then(Value::as_str)
        .filter(|excerpt| !excerpt.trim().is_empty());
    let from_code = data.get("basis").and_then(Value::as_str) == Some("code");
    let refused = |reason, field: &str| Err(Refusal::new(reason, format!("body/data/{field}")));
    let (text, excerpt) = match (file, excerpt) {
        (SourceFile::NotAFile, None) if !from_code => return Ok(None),
        (SourceFile::NotAFile | SourceFile::Unreachable, _) => {
            return refused(Reason::FileSourceRequired, "source");
        }
        (_, None) => return refused(Reason::ExcerptRequired, "excerpt"),
        (SourceFile::Unreadable, _) => return refused(Reason::FileSourceUnreadable, "source"),
        (SourceFile::Text(text), Some(excerpt)) => (text, excerpt),
    };
    let lines = occurrence_lines(text, excerpt);
    if lines.is_empty() {
        return refused(Reason::ExcerptNotFound, "excerpt");
    }

    Ok(parse_source(source).and_then(|source| line_differs(&lines, &source.lines)))
}

/// The distinct lines, counted from 1, where an excerpt that is not blank starts.
pub fn occurrence_lines(text: &str, excerpt: &str) -> Vec<usize> {
    let text = normalize(text);
    let excerpt = normalize(excerpt);
    let excerpt = excerpt.strip_suffix('\n').unwrap_or(&excerpt);
    let mut lines = Vec::new();
    let (mut from, mut counted, mut line) = (0, 0, 1);
    while let Some(found) = text[from..].find(excerpt) {
        let start = from + found;
        line += text[counted..start].matches('\n').count();
        counted = start;
        lines.push(line);
        // Only one occurrence per line counts, so the search resumes at the next line break.
        let next = text[start..]
            .char_indices()
            .skip(1)
            .find(|(_, c)| *c == '\n');
        let Some((offset, _)) = next else {
            break;
        };
        from = start + offset;
    }

    lines
}

fn normalize(text: &str) -> String {
    let unified = text.replace("\r\n", "\n").replace('\r', "\n");

    unified
        .split('\n')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("\n")
}

fn line_differs(lines: &[usize], cited: &[(u32, u32)]) -> Option<LineDiffers> {
    let distance = |line: usize, (first, last): (u32, u32)| {
        (first as usize)
            .saturating_sub(line)
            .max(line.saturating_sub(last as usize))
    };
    let &written_first = cited.first()?;
    if lines
        .iter()
        .any(|&line| cited.iter().any(|&range| distance(line, range) == 0))
    {
        return None;
    }
    // On a tie `min_by_key` keeps the first, which is the lower line.
    let line = lines
        .iter()
        .copied()
        .min_by_key(|&line| distance(line, written_first))?;

    Some(LineDiffers {
        line,
        matches: lines.len(),
    })
}

#[cfg(test)]
mod tests;
