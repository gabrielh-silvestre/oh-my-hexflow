/// The path and the cited lines written in a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source<'a> {
    pub path: &'a str,
    pub lines: Option<(u32, u32)>,
}

/// Reads the first word of a source as `path`, `path:line` or `path:first-last`.
pub fn parse_source(text: &str) -> Option<Source<'_>> {
    let word = text.split_whitespace().next()?;
    let cited = word.rsplit_once(':').and_then(|(path, suffix)| {
        let (first, last) = suffix.split_once('-').unwrap_or((suffix, suffix));
        let lines = (line_number(first)?, line_number(last)?);
        (!path.is_empty()).then_some(Source {
            path,
            lines: Some(lines),
        })
    });

    Some(cited.unwrap_or(Source {
        path: word,
        lines: None,
    }))
}

fn line_number(text: &str) -> Option<u32> {
    let digits = text.bytes().all(|byte| byte.is_ascii_digit());

    digits.then(|| text.parse().ok()).flatten()
}
