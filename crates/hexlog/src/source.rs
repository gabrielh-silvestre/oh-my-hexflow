/// The path and the cited lines written in a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source<'a> {
    pub path: &'a str,
    /// The ranges in the order written; empty when the source cites no line.
    pub lines: Vec<(u32, u32)>,
}

/// Reads the first word of a source as `path` or `path:` and a list of lines and ranges.
pub fn parse_source(text: &str) -> Option<Source<'_>> {
    let word = text.split_whitespace().next()?;
    // A source written inside a sentence or a list ends in its punctuation.
    let word = word.strip_suffix([',', ';']).unwrap_or(word);
    let cited = word.rsplit_once(':').and_then(|(path, suffix)| {
        let lines = suffix.split(',').map(line_range).collect::<Option<_>>()?;
        (!path.is_empty()).then_some(Source { path, lines })
    });

    Some(cited.unwrap_or(Source {
        path: word,
        lines: Vec::new(),
    }))
}

fn line_range(text: &str) -> Option<(u32, u32)> {
    let (first, last) = text.split_once('-').unwrap_or((text, text));

    Some((line_number(first)?, line_number(last)?))
}

fn line_number(text: &str) -> Option<u32> {
    let digits = text.bytes().all(|byte| byte.is_ascii_digit());

    digits.then(|| text.parse().ok()).flatten()
}
