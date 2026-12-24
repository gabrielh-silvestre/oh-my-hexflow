//! O casamento do trecho: um erro aqui aceita uma evidência inventada.

use serde_json::json;

use crate::fact::{LineDiffers, SourceFile, occurrence_lines, validate_fact};
use crate::refusal::Reason;

const FILE: &str = "fn total() {\n    let limit = 10;\n    limit + 1\n}\n";

/// `Ok(None)` casa na linha citada, `Ok(Some)` casa em outra e `Err` é a recusa.
fn check(file: &str, source: &str, excerpt: &str) -> Result<Option<LineDiffers>, Reason> {
    let data = json!({ "basis": "code", "source": source, "excerpt": excerpt });

    validate_fact(&data, SourceFile::Text(file)).map_err(|refusal| refusal.reason)
}

fn differs(line: usize, matches: usize) -> Result<Option<LineDiffers>, Reason> {
    Ok(Some(LineDiffers { line, matches }))
}

#[test]
fn it_should_match_across_lf_crlf_and_cr_line_endings() {
    let excerpt = "let limit = 10;\nlimit + 1";

    for ending in ["\n", "\r\n", "\r"] {
        let file = FILE.replace('\n', ending);

        assert_eq!(check(&file, "a.rs:2", excerpt), Ok(None), "{ending:?}");
        assert_eq!(
            check(FILE, "a.rs:2", &excerpt.replace('\n', ending)),
            Ok(None),
            "{ending:?}"
        );
    }
}

#[test]
fn it_should_ignore_the_indentation_of_both_sides() {
    let excerpt = "\t let limit = 10;  \n        limit + 1";

    assert_eq!(check(FILE, "a.rs:2", excerpt), Ok(None));
}

#[test]
fn it_should_ignore_one_final_line_break_of_the_excerpt() {
    assert_eq!(check("alpha\nbeta", "a.rs:2", "beta\n"), Ok(None));
}

#[test]
fn it_should_find_a_part_of_a_line() {
    assert_eq!(check(FILE, "a.rs:2", "limit = 1"), Ok(None));
}

#[test]
fn it_should_find_a_run_that_starts_and_ends_inside_lines() {
    assert_eq!(check(FILE, "a.rs:2", "= 10;\nlimit +"), Ok(None));
}

#[test]
fn it_should_refuse_a_text_that_is_not_in_the_file() {
    assert_eq!(
        check(FILE, "a.rs", "let limit = 11;"),
        Err(Reason::ExcerptNotFound)
    );
}

#[test]
fn it_should_refuse_two_lines_out_of_order() {
    assert_eq!(
        check(FILE, "a.rs", "limit + 1\nlet limit = 10;"),
        Err(Reason::ExcerptNotFound)
    );
}

#[test]
fn it_should_not_collapse_the_spaces_inside_a_line() {
    assert_eq!(
        check(FILE, "a.rs", "let  limit = 10;"),
        Err(Reason::ExcerptNotFound)
    );
}

#[test]
fn it_should_treat_a_blank_excerpt_as_absent() {
    assert_eq!(check(FILE, "a.rs", " \n\t\n"), Err(Reason::ExcerptRequired));
}

#[test]
fn it_should_count_two_occurrences_on_one_line_once() {
    assert_eq!(occurrence_lines("ab ab\ncd\nab\n", "ab"), vec![1, 3]);
}

const REPEATED: &str = "x\nrepeat\nx\nx\nx\nrepeat\nx\nrepeat\n";

#[test]
fn it_should_not_warn_when_the_cited_line_is_one_of_the_matching_lines() {
    assert_eq!(check(REPEATED, "a.rs:6", "repeat"), Ok(None));
}

#[test]
fn it_should_point_to_the_nearest_matching_line_when_the_cited_one_has_no_match() {
    assert_eq!(check(REPEATED, "a.rs:5", "repeat"), differs(6, 3));
}

#[test]
fn it_should_point_to_the_lower_line_when_two_matches_are_as_near() {
    assert_eq!(check(REPEATED, "a.rs:4", "repeat"), differs(2, 3));
}

#[test]
fn it_should_not_warn_when_a_match_starts_inside_the_cited_range() {
    assert_eq!(check(REPEATED, "a.rs:4-6", "repeat"), Ok(None));
}

#[test]
fn it_should_warn_when_no_match_starts_inside_the_cited_range() {
    assert_eq!(check(REPEATED, "a.rs:3-5", "repeat"), differs(2, 3));
}

#[test]
fn it_should_not_warn_when_no_line_is_cited() {
    assert_eq!(check(REPEATED, "a.rs", "repeat"), Ok(None));
}

#[test]
fn it_should_take_the_line_of_the_first_character_as_the_start_of_a_match() {
    assert_eq!(
        check(FILE, "a.rs:3", "let limit = 10;\nlimit + 1"),
        differs(2, 1)
    );
}
