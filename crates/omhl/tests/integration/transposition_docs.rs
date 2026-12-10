use std::fs;
use std::path::Path;

use crate::support::repo_checks::repo_root;

const TRANSPOSITION_DOC: &str = "plugin/skills/directives-flow/references/transposition.md";
const HARNESS_LOCATIONS_DOC: &str = "plugin/skills/directives-flow/references/harness-locations.md";
const DIRECTIVES_FLOW_SKILL: &str = "plugin/skills/directives-flow/SKILL.md";
const BOUNDARY_DOC: &str = "docs/plugin-and-project-boundary.md";
const GLOSSARY: &str = "GLOSSARY.md";

const TRANSPOSITION_STEPS: [&str; 5] = [
    "1. **Work item.**",
    "2. **One commit per adjustment.**",
    "3. **Record the adjustment.**",
    "4. **Commit pinned at close.**",
    "5. **Overview and declaration.**",
];

const STEP_TITLES: [&str; 5] = [
    "**Work item.**",
    "**One commit per adjustment.**",
    "**Record the adjustment.**",
    "**Commit pinned at close.**",
    "**Overview and declaration.**",
];

const HARNESS_SECTIONS: [&str; 7] = [
    "Instruction files",
    "Rules",
    "Skills",
    "Agents",
    "Hooks",
    "Settings",
    "Checks",
];

const FORBIDDEN_RANKING_WORDS: [&str; 3] = ["cheapest", "cost ranking", "ranked by context"];

const GLOSSARY_ENTRIES: [&str; 5] = [
    "**Harness**:",
    "**Harness adjustment**:",
    "**Transposition**:",
    "**Force**:",
    "**Transposition state**:",
];

const HIDDEN_REF_FRAGMENTS: [&str; 6] = [
    "refs/pull/<n>/head",
    "git fetch origin pull/<n>/head",
    "a default clone does not fetch it",
    "sensitive-data removal",
    "merge_commit",
    "pull-request",
];

const TRANSPOSITION_EXTRA_LINE_FRAGMENTS: [&str; 8] = [
    "squash or rebase",
    "its own branch commit",
    "already integrated squash commit",
    "not a separate rule",
    "read-only",
    "after the branch is deleted",
    "`pull-request` node",
    "merged with the other adjustments",
];

fn read_repo_file(relative: &str) -> String {
    fs::read_to_string(repo_root().join(relative))
        .unwrap_or_else(|error| panic!("{relative} is readable: {error}"))
}

fn transposition_page() -> String {
    read_repo_file(TRANSPOSITION_DOC)
}

fn transposition_step_order_offenders() -> Vec<String> {
    let page = transposition_page();
    let mut positions = Vec::new();
    let mut missing = Vec::new();

    for step in TRANSPOSITION_STEPS {
        match page.lines().find(|line| line.starts_with(step)) {
            Some(_) => {
                let index = page
                    .lines()
                    .position(|line| line.starts_with(step))
                    .expect("line was just found");
                positions.push((step, index));
            }
            None => missing.push(step.to_owned()),
        }
    }

    if !missing.is_empty() {
        return missing
            .into_iter()
            .map(|step| format!("{TRANSPOSITION_DOC}: missing step line {step:?}"))
            .collect();
    }

    let mut offenders = Vec::new();
    for window in positions.windows(2) {
        let (left, left_index) = window[0];
        let (right, right_index) = window[1];
        if left_index >= right_index {
            offenders.push(format!(
                "{TRANSPOSITION_DOC}: step {left:?} must precede {right:?}"
            ));
        }
    }

    offenders
}

fn transposition_line_offenders(fragment: &str) -> Vec<String> {
    let page = transposition_page();
    let on_one_line = page.lines().any(|line| line.contains(fragment));
    if on_one_line {
        Vec::new()
    } else {
        vec![format!(
            "{TRANSPOSITION_DOC}: missing fragment {fragment:?} on a line"
        )]
    }
}

fn paragraph_with_anchor(text: &str, anchor: &str) -> Option<String> {
    text.split("\n\n")
        .find(|paragraph| paragraph.contains(anchor))
        .map(str::to_owned)
}

fn transposition_abandon_paragraph_offenders() -> Vec<String> {
    let page = transposition_page();
    let paragraph = match paragraph_with_anchor(&page, "omhl close --abandon") {
        Some(text) => text,
        None => {
            return vec![format!(
                "{TRANSPOSITION_DOC}: no paragraph contains {:?}",
                "omhl close --abandon"
            )];
        }
    };

    let mut missing = Vec::new();
    for fragment in ["does not hold", "an ancestor of its own HEAD"] {
        if !paragraph.contains(fragment) {
            missing.push(fragment.to_owned());
        }
    }

    missing
        .into_iter()
        .map(|fragment| {
            format!("{TRANSPOSITION_DOC}: abandon paragraph missing fragment {fragment:?}")
        })
        .collect()
}

fn transposition_hidden_ref_offenders() -> Vec<String> {
    HIDDEN_REF_FRAGMENTS
        .iter()
        .flat_map(|fragment| transposition_line_offenders(fragment))
        .collect()
}

fn transposition_overview_command_offenders() -> Vec<String> {
    let page = transposition_page();
    let mut offenders = Vec::new();

    for fragment in ["omhl get", "omhl list --type harness-adjustment"] {
        if !page.contains(fragment) {
            offenders.push(format!(
                "{TRANSPOSITION_DOC}: missing overview fragment {fragment:?}"
            ));
        }
    }

    offenders
}

fn directives_flow_reference_offenders() -> Vec<String> {
    let page = read_repo_file(DIRECTIVES_FLOW_SKILL);
    let mut offenders = Vec::new();

    for link in [
        "references/transposition.md",
        "references/harness-locations.md",
    ] {
        if !page.contains(link) {
            offenders.push(format!("{DIRECTIVES_FLOW_SKILL}: missing link to {link}"));
        }
    }

    offenders
}

fn collect_markdown_files(dir: &Path, prefix: &str, sink: &mut Vec<String>) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return,
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path
                .file_name()
                .map(|segment| segment.to_string_lossy().into_owned())
                .unwrap_or_default();
            let nested = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            collect_markdown_files(&path, &nested, sink);
            continue;
        }

        if path.extension().is_some_and(|extension| extension == "md") {
            let name = path
                .file_name()
                .map(|segment| segment.to_string_lossy().into_owned())
                .unwrap_or_default();
            let relative = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            sink.push(relative);
        }
    }
}

fn step_title_owner_offenders() -> Vec<String> {
    let root = repo_root();
    let mut files = Vec::new();
    collect_markdown_files(&root.join("plugin"), "plugin", &mut files);
    collect_markdown_files(&root.join("docs"), "docs", &mut files);
    files.sort();

    let mut offenders = Vec::new();
    for relative in files {
        if relative == TRANSPOSITION_DOC {
            continue;
        }
        let text = read_repo_file(&relative);
        let found: Vec<&str> = STEP_TITLES
            .iter()
            .copied()
            .filter(|title| text.contains(title))
            .collect();
        if found.len() >= 2 {
            offenders.push(format!(
                "{relative}: repeats step titles {}",
                found.join(", ")
            ));
        }
    }

    offenders
}

fn harness_locations_section_offenders() -> Vec<String> {
    let page = read_repo_file(HARNESS_LOCATIONS_DOC);
    HARNESS_SECTIONS
        .iter()
        .filter(|heading| {
            let marker = format!("## {heading}");
            !page.lines().any(|line| line == marker)
        })
        .map(|heading| format!("{HARNESS_LOCATIONS_DOC}: missing section heading {heading:?}"))
        .collect()
}

fn harness_locations_block_only_offenders() -> Vec<String> {
    transposition_line_offenders_in(
        HARNESS_LOCATIONS_DOC,
        &read_repo_file(HARNESS_LOCATIONS_DOC),
        "block-only-without-judgment",
    )
}

fn transposition_line_offenders_in(doc: &str, page: &str, fragment: &str) -> Vec<String> {
    let on_one_line = page.lines().any(|line| line.contains(fragment));
    if on_one_line {
        Vec::new()
    } else {
        vec![format!("{doc}: missing fragment {fragment:?} on a line")]
    }
}

fn harness_locations_forbidden_word_offenders() -> Vec<String> {
    let page = read_repo_file(HARNESS_LOCATIONS_DOC).to_lowercase();
    FORBIDDEN_RANKING_WORDS
        .iter()
        .filter(|word| page.contains(**word))
        .map(|word| format!("{HARNESS_LOCATIONS_DOC}: forbidden ranking phrase {word:?}"))
        .collect()
}

fn glossary_entry_offenders() -> Vec<String> {
    let glossary = read_repo_file(GLOSSARY);
    GLOSSARY_ENTRIES
        .iter()
        .filter(|prefix| {
            !glossary
                .split("\n\n")
                .any(|block| block.starts_with(**prefix))
        })
        .map(|prefix| format!("{GLOSSARY}: missing entry starting with {prefix}"))
        .collect()
}

fn boundary_row_cells(row: &str) -> Vec<String> {
    row.trim()
        .trim_matches('|')
        .split('|')
        .map(|cell| cell.trim().to_owned())
        .collect()
}

fn guideline_transposition_boundary_offenders() -> Vec<String> {
    let page = read_repo_file(BOUNDARY_DOC);
    let row = page.lines().find(|line| {
        line.starts_with('|')
            && line.contains("Guideline transposition")
            && line.contains("| Method |")
    });

    match row {
        Some(line) => {
            let cells = boundary_row_cells(line);
            if cells.len() > 1 && cells[1] == "Method" {
                Vec::new()
            } else {
                vec![format!(
                    "{BOUNDARY_DOC}: Guideline transposition row class is not Method"
                )]
            }
        }
        None => vec![format!(
            "{BOUNDARY_DOC}: missing Guideline transposition row with class Method"
        )],
    }
}

#[test]
fn it_should_list_the_five_transposition_steps_in_order() {
    let offenders = transposition_step_order_offenders();

    assert_eq!(offenders, Vec::<String>::new());
}

#[test]
fn it_should_say_no_merge_strategy_is_required_in_the_transposition_reference() {
    let offenders = transposition_line_offenders("No merge strategy is required.");

    assert_eq!(offenders, Vec::<String>::new());
}

#[test]
fn it_should_describe_abandon_and_commit_ancestry_in_one_transposition_paragraph() {
    let offenders = transposition_abandon_paragraph_offenders();

    assert_eq!(offenders, Vec::<String>::new());
}

#[test]
fn it_should_name_hidden_refs_and_removal_in_the_transposition_reference() {
    let offenders = transposition_hidden_ref_offenders();

    assert_eq!(offenders, Vec::<String>::new());
}

#[test]
fn it_should_carry_the_remaining_transposition_literals_from_contract_section_nine() {
    let offenders = TRANSPOSITION_EXTRA_LINE_FRAGMENTS
        .iter()
        .flat_map(|fragment| transposition_line_offenders(fragment))
        .collect::<Vec<_>>();

    assert_eq!(offenders, Vec::<String>::new());
}

#[test]
fn it_should_name_the_overview_commands_in_the_transposition_reference() {
    let offenders = transposition_overview_command_offenders();

    assert_eq!(offenders, Vec::<String>::new());
}

#[test]
fn it_should_link_the_transposition_and_harness_location_references_from_directives_flow() {
    let offenders = directives_flow_reference_offenders();

    assert_eq!(offenders, Vec::<String>::new());
}

#[test]
fn it_should_keep_the_five_transposition_step_titles_only_in_the_transposition_reference() {
    let offenders = step_title_owner_offenders();

    assert_eq!(offenders, Vec::<String>::new());
}

#[test]
fn it_should_give_harness_locations_one_section_per_location_kind() {
    let offenders = harness_locations_section_offenders();

    assert_eq!(offenders, Vec::<String>::new());
}

#[test]
fn it_should_name_block_only_without_judgment_in_harness_locations() {
    let offenders = harness_locations_block_only_offenders();

    assert_eq!(offenders, Vec::<String>::new());
}

#[test]
fn it_should_keep_cost_ranking_language_out_of_harness_locations() {
    let offenders = harness_locations_forbidden_word_offenders();

    assert_eq!(offenders, Vec::<String>::new());
}

#[test]
fn it_should_define_the_transposition_terms_in_the_glossary() {
    let offenders = glossary_entry_offenders();

    assert_eq!(offenders, Vec::<String>::new());
}

#[test]
fn it_should_classify_guideline_transposition_as_method_in_the_boundary_table() {
    let offenders = guideline_transposition_boundary_offenders();

    assert_eq!(offenders, Vec::<String>::new());
}
