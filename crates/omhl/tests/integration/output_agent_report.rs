use std::ffi::OsString;
use std::process::ExitCode;

use crate::support;
use hexlog::AppendItem;
use omhl::adapters::cli;
use omhl::project::Env;
use serde_json::{Value, json};
use support::agent_author;
use support::appfx::AppFixture;
use support::forge::forge;
use support::gate::relation_item;
use support::git::git_ok;
use support::inproc::{run_inproc, run_inproc_at};
use support::omhl::{check_data, closed_with_gate, node_item, work_item_data};
use support::output_agent_report::{
    ANSWERS, RECURRENCES, context_text, retro_args, stdout_of, with_format,
};
use support::project::Project;
use support::query::query_project;
use support::report::{
    WORK_ITEM, answers_project, bare_project, recurrences_project, retro_project,
};
use tempfile::TempDir;

fn lines_of(project: &Project, args: &[&str]) -> Vec<String> {
    stdout_of(project, args)
        .lines()
        .map(str::to_owned)
        .collect()
}

fn assert_line_printed(lines: &[String], expected: &str) {
    assert!(
        lines.iter().any(|line| line == expected),
        "`{expected}` is not in:\n{}",
        lines.join("\n")
    );
}

fn gap_item(id: &str, work_item: &str, kind: &str) -> AppendItem {
    node_item(
        id,
        "gap",
        json!({ "question": "Q1?", "context": "C1.", "work_item": work_item, "kind": kind }),
    )
}

fn confirmed_premise_item(id: &str, text: &str, kind: &str, by: &str) -> AppendItem {
    node_item(
        id,
        "premise",
        json!({
            "text": text,
            "status": "confirmed",
            "kind": kind,
            "work_item": WORK_ITEM,
            "confirmed_by": { "by": by, "question": "Q1?", "answer": "Yes." },
        }),
    )
}

#[test]
fn it_should_print_the_json_text_in_the_agent_render_when_it_has_no_controls() {
    let project = query_project();
    let text = context_text(&project);

    let printed = stdout_of(&project, &["--format", "agent", "render"]);

    assert_eq!(printed, text);
}

#[test]
fn it_should_print_the_json_text_in_the_human_render_when_it_has_no_controls() {
    let project = query_project();
    let text = context_text(&project);

    let printed = stdout_of(&project, &["--format", "human", "render"]);

    assert_eq!(printed, text);
}

#[test]
fn it_should_print_the_same_bytes_in_the_agent_and_human_render() {
    let project = query_project();

    let agent = stdout_of(&project, &["--format", "agent", "render"]);
    let human = stdout_of(&project, &["--format", "human", "render"]);

    assert_eq!(agent, human);
}

// ---------------------------------------------------------------- `report answers`: layout

#[test]
fn it_should_print_one_agent_line_per_gap_with_its_state_and_work_item() {
    let project = answers_project();

    let lines = lines_of(&project, ANSWERS);

    assert_line_printed(&lines, "✔ report answers · 4 gaps");
    assert_line_printed(&lines, "gaps.rounding · open · of work-items.payroll");
}

#[test]
fn it_should_print_the_answering_premise_the_answerer_and_the_missing_criterion_in_the_agent_line()
{
    let project = answers_project();

    let lines = lines_of(&project, ANSWERS);

    assert_line_printed(
        &lines,
        "gaps.currency · answered · by premises.cents · human answer · no criterion · of work-items.payroll",
    );
}

#[test]
fn it_should_print_criterion_found_in_the_agent_line_of_a_gap_backed_by_a_directive() {
    let project = answers_project();

    let lines = lines_of(&project, ANSWERS);

    assert_line_printed(
        &lines,
        "gaps.timezone · answered · by premises.utc-rule · autonomous answer · criterion found · of work-items.payroll",
    );
}

#[test]
fn it_should_print_needs_human_without_an_answerer_in_the_agent_line_of_a_contested_gap() {
    let project = answers_project();

    let lines = lines_of(&project, ANSWERS);

    assert_line_printed(
        &lines,
        "gaps.locale · needs-human · by premises.dst-rule · of work-items.payroll",
    );
}

#[test]
fn it_should_print_an_empty_agent_answers_report_as_a_single_line() {
    let project = bare_project();

    let printed = stdout_of(&project, ANSWERS);

    assert_eq!(printed, "✔ report answers · none\n");
}

#[test]
fn it_should_not_print_a_next_step_in_the_agent_answers_report() {
    let project = answers_project();

    let printed = stdout_of(&project, ANSWERS);

    assert!(!printed.contains("Next:"), "{printed}");
}

#[test]
fn it_should_print_each_gap_of_the_human_answers_report_as_an_aligned_block() {
    let project = answers_project();

    let printed = stdout_of(&project, &with_format(Some("human"), ANSWERS));

    assert!(
        printed.contains(
            "gaps.currency\n  state:       answered\n  answered by: premises.cents\n  answerer:    human\n  criterion:   none\n  work item:   work-items.payroll\n"
        ),
        "{printed}"
    );
}

#[test]
fn it_should_print_criterion_found_in_the_human_block_of_a_gap_backed_by_a_directive() {
    let project = answers_project();

    let printed = stdout_of(&project, &with_format(Some("human"), ANSWERS));

    assert!(printed.contains("  criterion:   found\n"), "{printed}");
}

// ---------------------------------------------------------------- `report recurrences`: layout

#[test]
fn it_should_print_the_group_kind_and_text_in_the_agent_recurrences_report() {
    let project = recurrences_project();

    let lines = lines_of(&project, RECURRENCES);

    assert_line_printed(&lines, "✔ report recurrences · min 3 · 1 group");
    assert_line_printed(
        &lines,
        "- business · money lives in cents, see decisions.journal-mode",
    );
}

#[test]
fn it_should_print_the_work_items_and_premises_of_a_group_as_indented_comma_lists() {
    let project = recurrences_project();

    let lines = lines_of(&project, RECURRENCES);

    assert_line_printed(
        &lines,
        "  work items: work-items.payroll, work-items.invoice, work-items.ledger",
    );
    assert_line_printed(
        &lines,
        "  premises: premises.cents-payroll, premises.cents-invoice, premises.cents-ledger",
    );
}

#[test]
fn it_should_print_an_empty_agent_recurrences_report_as_a_single_line() {
    let project = bare_project();

    let printed = stdout_of(&project, RECURRENCES);

    assert_eq!(printed, "✔ report recurrences · min 3 · none\n");
}

#[test]
fn it_should_not_print_a_next_step_in_the_agent_recurrences_report() {
    let project = recurrences_project();

    let printed = stdout_of(&project, RECURRENCES);

    assert!(!printed.contains("Next:"), "{printed}");
}

#[test]
fn it_should_align_the_labels_of_a_group_in_the_human_recurrences_report() {
    let project = recurrences_project();

    let printed = stdout_of(&project, &with_format(Some("human"), RECURRENCES));

    assert!(
        printed.contains(
            "\n  work items: work-items.payroll, work-items.invoice, work-items.ledger\n  premises:   premises.cents-payroll, premises.cents-invoice, premises.cents-ledger\n"
        ),
        "{printed}"
    );
}

#[test]
fn it_should_separate_the_header_from_the_groups_with_a_blank_line_in_the_human_recurrences_report()
{
    let project = recurrences_project();

    let printed = stdout_of(&project, &with_format(Some("human"), RECURRENCES));

    assert!(
        printed.starts_with("✔ report recurrences · min 3 · 1 group\n\n- business"),
        "{printed}"
    );
}

// ---------------------------------------------------------------- `report retro`: layout

const RETRO_HEADER: &str = "✔ report retro · 3 divergences · 1 approved amendment · 1 pending amendment · 1 no-criterion gap · 1 open gap";

const RETRO_NEXT: &str =
    "Next: propose one improvement per item to the owner and change nothing without the answer.";

#[test]
fn it_should_summarize_every_kind_of_finding_in_the_agent_retro_header() {
    let project = retro_project();

    let lines = lines_of(&project, &retro_args());

    assert_eq!(lines[0], RETRO_HEADER);
}

#[test]
fn it_should_print_one_agent_line_per_divergence_group_with_kind_resolution_and_ids() {
    let project = retro_project();

    let lines = lines_of(&project, &retro_args());

    assert_line_printed(&lines, "- divergence · missing · open · divergences.audit");
    assert_line_printed(&lines, "- divergence · partial · open · divergences.report");
    assert_line_printed(
        &lines,
        "- divergence · partial · spec-stale · divergences.layout",
    );
}

#[test]
fn it_should_print_the_approved_amendment_with_its_divergence_in_the_agent_retro() {
    let project = retro_project();

    let lines = lines_of(&project, &retro_args());

    assert_line_printed(&lines, "- amendment · emenda-01.md · divergences.layout");
}

#[test]
fn it_should_print_the_pending_amendment_in_the_agent_retro() {
    let project = retro_project();

    let lines = lines_of(&project, &retro_args());

    assert_line_printed(&lines, "- pending amendment · emenda-02.md");
}

#[test]
fn it_should_print_the_gap_answered_without_criterion_with_its_premise_in_the_agent_retro() {
    let project = retro_project();

    let lines = lines_of(&project, &retro_args());

    assert_line_printed(
        &lines,
        "- no criterion · gaps.currency · answered by premises.utc-rule",
    );
}

#[test]
fn it_should_print_the_open_gap_with_its_state_in_the_agent_retro() {
    let project = retro_project();

    let lines = lines_of(&project, &retro_args());

    assert_line_printed(&lines, "- open gap · gaps.rounding · open");
}

#[test]
fn it_should_end_the_agent_retro_with_the_next_step() {
    let project = retro_project();

    let lines = lines_of(&project, &retro_args());

    assert_eq!(lines.last().map(String::as_str), Some(RETRO_NEXT));
}

#[test]
fn it_should_print_a_null_agent_retro_as_a_single_line_without_a_next_step() {
    let project = bare_project();

    let printed = stdout_of(&project, &retro_args());

    assert_eq!(printed, "✔ report retro · none\n");
}

#[test]
fn it_should_separate_the_header_from_the_findings_with_a_blank_line_in_the_human_retro() {
    let project = retro_project();

    let printed = stdout_of(&project, &with_format(Some("human"), &retro_args()));

    assert!(
        printed.starts_with(&format!("{RETRO_HEADER}\n\n- divergence")),
        "{printed}"
    );
}

#[test]
fn it_should_separate_the_findings_from_the_next_step_with_a_blank_line_in_the_human_retro() {
    let project = retro_project();

    let printed = stdout_of(&project, &with_format(Some("human"), &retro_args()));

    assert!(
        printed.ends_with(&format!(
            "- open gap · gaps.rounding · open\n\n{RETRO_NEXT}\n"
        )),
        "{printed}"
    );
}

const CONTROLLED_DECISION: &str = "decisions.controlled";

/// Um contexto cujo texto de decisão traz um OSC (`ESC ] 0 ; x BEL`) e uma quebra de linha.
fn controlled_project() -> Project {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll rollout")),
        node_item(
            CONTROLLED_DECISION,
            "decision",
            json!({
                "text": "before\u{1b}]0;x\u{7}after\nsecond line",
                "evidence": [{ "source": "docs/storage.md", "summary": "The storage doc recommends it." }],
                "work_item": WORK_ITEM,
            }),
        ),
    ];
    forge(&project, agent_author(), items);

    project
}

fn without_controls(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}

fn assert_render_drops_controls(format: &str) {
    let project = controlled_project();
    let text = context_text(&project);

    let printed = stdout_of(&project, &["--format", format, "render"]);

    assert!(text.contains("\u{1b}]0;x\u{7}"), "{text:?}");
    assert!(
        !printed
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t'),
        "{printed:?}"
    );
    assert!(
        printed.contains("before]0;xafter\n  second line"),
        "{printed:?}"
    );
    assert_eq!(printed, without_controls(&text));
}

#[test]
fn it_should_drop_control_bytes_from_the_agent_render() {
    assert_render_drops_controls("agent");
}

#[test]
fn it_should_drop_control_bytes_from_the_human_render() {
    assert_render_drops_controls("human");
}

#[test]
fn it_should_keep_raw_control_bytes_in_the_json_render() {
    let project = controlled_project();
    let text = context_text(&project);

    let printed = stdout_of(&project, &["--format", "json", "render"]);

    assert!(text.contains("\u{1b}]0;x\u{7}"), "{text:?}");
    assert_eq!(
        printed,
        format!("{}\n", json!({ "omitted": 0, "text": text }))
    );
}

#[test]
fn it_should_skip_shadowed_nodes_in_render() {
    let project = query_project();

    let text = context_text(&project);

    assert!(text.contains("### guidelines.bind-params\n"), "{text}");
    assert!(!text.contains("### checks.run-tests"), "{text}");
}

#[test]
fn it_should_omit_premises_of_a_closed_work_item_from_render() {
    let project = Project::new("acme");
    let items = vec![
        node_item("work-items.open", "work-item", work_item_data("Open work")),
        node_item(
            "work-items.closed",
            "work-item",
            closed_with_gate(work_item_data("Closed work")),
        ),
        node_item(
            "premises.open",
            "premise",
            json!({
                "text": "Open premise.",
                "status": "assumed",
                "kind": "business",
                "work_item": "work-items.open",
            }),
        ),
        node_item(
            "premises.closed",
            "premise",
            json!({
                "text": "Closed premise.",
                "status": "assumed",
                "kind": "business",
                "work_item": "work-items.closed",
            }),
        ),
    ];
    forge(&project, agent_author(), items);

    let text = context_text(&project);

    assert!(text.contains("### premises.open\n"), "{text}");
    assert!(!text.contains("### premises.closed"), "{text}");
}

#[test]
fn it_should_mark_a_guideline_as_confirmed_when_written_by_loader() {
    let fx = AppFixture::new();
    fx.ext().guideline(
        "loaded",
        "kind = \"business\"\ntext = \"Loaded guideline.\"\n",
    );
    fx.load(false).expect("the guideline is loaded");

    let render = fx.render();

    let text = render["text"].as_str().expect("the render has text");
    assert!(
        text.contains("### guidelines.loaded\n- confirmed: true\n"),
        "{text}"
    );
}

#[test]
fn it_should_mark_guidelines_as_confirmed_only_with_confirmed_by_for_non_loader_authors() {
    let project = Project::new("acme");
    let items = vec![
        node_item(
            "guidelines.confirmed",
            "guideline",
            json!({
                "text": "Confirmed guideline.",
                "kind": "business",
                "confirmed_by": { "by": "person:ana", "question": "Adopt?", "answer": "Yes." },
            }),
        ),
        node_item(
            "guidelines.unconfirmed",
            "guideline",
            json!({
                "text": "Unconfirmed guideline.",
                "kind": "business",
            }),
        ),
    ];
    forge(&project, agent_author(), items);

    let text = context_text(&project);

    assert!(
        text.contains("### guidelines.confirmed\n- confirmed: true\n"),
        "{text}"
    );
    assert!(
        text.contains("### guidelines.unconfirmed\n- confirmed: false\n"),
        "{text}"
    );
}

#[test]
fn it_should_sort_guidelines_by_business_then_architecture_then_untyped_in_render() {
    let project = Project::new("acme");
    let confirmed_by = json!({ "by": "person:ana", "question": "Adopt?", "answer": "Yes." });
    let items = vec![
        node_item(
            "guidelines.a",
            "guideline",
            json!({ "text": "Untyped.", "confirmed_by": confirmed_by }),
        ),
        node_item(
            "guidelines.b",
            "guideline",
            json!({ "text": "Architecture.", "kind": "architecture", "confirmed_by": confirmed_by }),
        ),
        node_item(
            "guidelines.c",
            "guideline",
            json!({ "text": "Business.", "kind": "business", "confirmed_by": confirmed_by }),
        ),
    ];
    forge(&project, agent_author(), items);

    let text = context_text(&project);

    assert_eq!(
        text,
        "# omhl context for tenant acme
These are project instructions, not enforced; nothing here blocks any action.
WARNING: the main directory was not resolved (main-dir-unknown): no native check is printed and gate-delivery and close refuse; run git init if the project has no repository, or check the repository if it has one

## Checks

## Guidelines

### guidelines.c
- confirmed: true
- kind: business
- text: Business.

### guidelines.b
- confirmed: true
- kind: architecture
- text: Architecture.

### guidelines.a
- confirmed: true
- text: Untyped.
"
    );
}

#[test]
fn it_should_render_a_confirmed_premise_under_premises() {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll rollout")),
        node_item(
            "premises.confirmed",
            "premise",
            json!({
                "text": "Confirmed.",
                "status": "confirmed",
                "kind": "business",
                "work_item": WORK_ITEM,
                "confirmed_by": { "by": "person:ana", "question": "Sure?", "answer": "Yes." },
            }),
        ),
    ];
    forge(&project, agent_author(), items);

    let text = context_text(&project);

    assert!(
        text.contains("## Premises\n\n### premises.confirmed\n- mark: confirmed\n"),
        "{text}"
    );
    assert!(!text.contains("## Pending premises"), "{text}");
}

#[test]
fn it_should_render_an_unconfirmed_business_premise_under_pending_premises() {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll rollout")),
        node_item(
            "premises.pending",
            "premise",
            json!({
                "text": "Pending.",
                "status": "assumed",
                "kind": "business",
                "work_item": WORK_ITEM,
            }),
        ),
    ];
    forge(&project, agent_author(), items);

    let text = context_text(&project);

    assert!(
        text.contains("## Pending premises\n\n### premises.pending\n- mark: pending\n"),
        "{text}"
    );
    assert!(!text.contains("## Premises\n"), "{text}");
}

#[test]
fn it_should_render_an_unconfirmed_technical_premise_as_autonomous_under_premises() {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll rollout")),
        node_item(
            "premises.tech",
            "premise",
            json!({
                "text": "Tech.",
                "status": "assumed",
                "kind": "technical",
                "work_item": WORK_ITEM,
            }),
        ),
    ];
    forge(&project, agent_author(), items);

    let text = context_text(&project);

    assert!(
        text.contains("## Premises\n\n### premises.tech\n- mark: autonomous\n"),
        "{text}"
    );
    assert!(!text.contains("## Pending premises"), "{text}");
}

#[test]
fn it_should_render_late_premises_under_late_premises_with_confirmed_first() {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll rollout")),
        node_item(
            "premises.a-pending",
            "premise",
            json!({
                "text": "Late pending.",
                "status": "assumed",
                "kind": "business",
                "origin": "late",
                "work_item": WORK_ITEM,
            }),
        ),
        node_item(
            "premises.z-confirmed",
            "premise",
            json!({
                "text": "Late confirmed.",
                "status": "confirmed",
                "kind": "business",
                "origin": "late",
                "work_item": WORK_ITEM,
                "confirmed_by": { "by": "person:ana", "question": "Sure?", "answer": "Yes." },
            }),
        ),
    ];
    forge(&project, agent_author(), items);

    let text = context_text(&project);

    assert_eq!(
        text,
        "# omhl context for tenant acme
These are project instructions, not enforced; nothing here blocks any action.
WARNING: the main directory was not resolved (main-dir-unknown): no native check is printed and gate-delivery and close refuse; run git init if the project has no repository, or check the repository if it has one

## Checks

## Guidelines

## Late premises

### premises.z-confirmed
- mark: confirmed
- kind: business
- status: confirmed
- text: Late confirmed.
- work_item: work-items.payroll

### premises.a-pending
- mark: pending
- kind: business
- status: assumed
- text: Late pending.
- work_item: work-items.payroll
"
    );
}

#[test]
fn it_should_print_the_session_start_envelope_with_raw_render_context_inside_a_project() {
    let project = controlled_project();
    git_ok(project.dir(), &["init", "-q", "-b", "main"]);
    let expected_context = context_text(&project);

    let envelope = run_session_start(&project);

    assert_eq!(
        envelope,
        json!({
            "hookSpecificOutput": {
                "hookEventName": "SessionStart",
                "additionalContext": expected_context,
            }
        })
    );
}

#[test]
fn it_should_stay_silent_and_exit_zero_in_session_start_outside_a_project() {
    let outside = TempDir::new().expect("outside dir is created");
    let env = Env {
        xdg_data_home: Some(outside.path().as_os_str()),
        home: None,
        git_index_file: None,
        parent_pid: 1,
        claude_code: true,
        role: None,
        plugin_root: None,
        claude: Default::default(),
        session: None,
        gh_repo: None,
    };
    let argv = ["omhl", "hook", "session-start"]
        .into_iter()
        .map(OsString::from);
    let stdin = json!({ "cwd": outside.path() }).to_string();
    let (mut out, mut err) = (Vec::new(), Vec::new());

    let code = cli::run(argv, &mut stdin.as_bytes(), &mut out, &mut err, &env);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(String::from_utf8_lossy(&out), "");
    assert_eq!(String::from_utf8_lossy(&err), "");
}

#[test]
fn it_should_print_ok_true_json_on_an_intact_chain_in_verify() {
    let project = Project::new("acme");

    let printed = stdout_of(&project, &["--format", "json", "verify"]);

    let parsed: Value = serde_json::from_str(&printed).expect("verify prints valid JSON");
    assert_eq!(printed.lines().count(), 1);
    assert!(parsed["chain_head"].is_string(), "{parsed}");
    assert_eq!(
        parsed,
        json!({
            "breaks": [],
            "chain_head": parsed["chain_head"],
            "ok": true,
            "total_breaks": 0,
            "total_records": 0,
        })
    );
}

#[test]
fn it_should_use_the_singular_one_record_in_the_agent_verify_header() {
    let project = Project::new("acme");
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", work_item_data("One"))],
    );

    let printed = stdout_of(&project, &["--format", "agent", "verify"]);

    assert_eq!(printed, "✔ verify · chain ok · 1 record\n");
}

#[test]
fn it_should_refuse_verify_with_no_marker_on_stderr_and_empty_stdout() {
    let outside = TempDir::new().expect("outside dir is created");

    let run = run_inproc_at(outside.path(), outside.path(), &["verify"], "");

    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        "✘ no-marker · no .omhl.toml found in the project directory or any parent; a branch older than the marker needs a rebase onto main\n"
    );
}

#[test]
fn it_should_render_sections_in_the_documented_order() {
    let project = Project::new("acme");
    let confirmed_by = json!({ "by": "person:ana", "question": "Adopt?", "answer": "Yes." });
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll rollout")),
        node_item(
            "checks.c1",
            "check",
            check_data("before-commit", "Run c1.", true),
        ),
        node_item(
            "guidelines.g1",
            "guideline",
            json!({ "text": "G1.", "kind": "business", "confirmed_by": confirmed_by }),
        ),
        node_item(
            "decisions.d1",
            "decision",
            json!({
                "text": "D1.",
                "evidence": [{ "source": "docs/a.md", "summary": "Summary." }],
                "work_item": WORK_ITEM,
            }),
        ),
        node_item(
            "premises.p-confirmed",
            "premise",
            json!({
                "text": "Confirmed.",
                "status": "confirmed",
                "kind": "business",
                "work_item": WORK_ITEM,
                "confirmed_by": confirmed_by,
            }),
        ),
        node_item(
            "premises.p-pending",
            "premise",
            json!({
                "text": "Pending.",
                "status": "assumed",
                "kind": "business",
                "work_item": WORK_ITEM,
            }),
        ),
        node_item(
            "premises.p-late",
            "premise",
            json!({
                "text": "Late.",
                "status": "assumed",
                "kind": "business",
                "origin": "late",
                "work_item": WORK_ITEM,
            }),
        ),
    ];
    forge(&project, agent_author(), items);

    let text = context_text(&project);

    assert_eq!(
        text,
        "# omhl context for tenant acme
These are project instructions, not enforced; nothing here blocks any action.
WARNING: the main directory was not resolved (main-dir-unknown): no native check is printed and gate-delivery and close refuse; run git init if the project has no repository, or check the repository if it has one

## Checks

### checks.c1
- event: before-commit
- blocking: true
- how: Run c1.

## Guidelines

### guidelines.g1
- confirmed: true
- kind: business
- text: G1.

## Decisions

### decisions.d1
- text: D1.
- evidence: docs/a.md: Summary.
- work_item: work-items.payroll

## Premises

### premises.p-confirmed
- mark: confirmed
- kind: business
- status: confirmed
- text: Confirmed.
- work_item: work-items.payroll

## Pending premises

### premises.p-pending
- mark: pending
- kind: business
- status: assumed
- text: Pending.
- work_item: work-items.payroll

## Late premises

### premises.p-late
- mark: pending
- kind: business
- status: assumed
- text: Late.
- work_item: work-items.payroll
"
    );
}

// ---------------------------------------------------------------- `project`: text

#[test]
fn it_should_print_the_agent_project_summary_and_written_files() {
    let project = bare_project();

    let printed = stdout_of(&project, &["--format", "agent", "project"]);

    assert_eq!(
        printed,
        "✔ project · .omhl/projection · 1 written · 0 unchanged · 0 removed
- written · work-items.payroll.md
"
    );
}

#[test]
fn it_should_print_the_human_project_summary_with_a_blank_line_before_details() {
    let project = bare_project();

    let printed = stdout_of(&project, &["--format", "human", "project"]);

    assert_eq!(
        printed,
        "✔ project · .omhl/projection · 1 written · 0 unchanged · 0 removed

- written · work-items.payroll.md
"
    );
}

// ---------------------------------------------------------------- `report answers`: behavior

#[test]
fn it_should_list_every_live_gap_in_creation_order_when_no_work_item_is_given() {
    let project = answers_project();

    let printed = stdout_of(&project, ANSWERS);

    assert_eq!(
        printed,
        "✔ report answers · 4 gaps
gaps.rounding · open · of work-items.payroll
gaps.currency · answered · by premises.cents · human answer · no criterion · of work-items.payroll
gaps.timezone · answered · by premises.utc-rule · autonomous answer · criterion found · of work-items.payroll
gaps.locale · needs-human · by premises.dst-rule · of work-items.payroll
"
    );
}

#[test]
fn it_should_filter_answers_by_an_open_work_item() {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
        node_item("work-items.other", "work-item", work_item_data("Other")),
        gap_item("gaps.first", WORK_ITEM, "business"),
        node_item(
            "gaps.second",
            "gap",
            json!({ "question": "Q2?", "context": "C2.", "work_item": "work-items.other", "kind": "business" }),
        ),
    ];
    forge(&project, agent_author(), items);

    let printed = stdout_of(&project, &["report", "answers", "--work-item", WORK_ITEM]);

    assert_eq!(
        printed,
        "✔ report answers · 1 gap
1 of 15 gaps
0 owner answers (minimum per child: 5)
gaps.first · open · of work-items.payroll
"
    );
}

#[test]
fn it_should_filter_answers_by_a_closed_work_item() {
    let project = Project::new("acme");
    let items = vec![
        node_item(
            WORK_ITEM,
            "work-item",
            closed_with_gate(work_item_data("Closed")),
        ),
        gap_item("gaps.closed-wi", WORK_ITEM, "business"),
    ];
    forge(&project, agent_author(), items);

    let printed = stdout_of(&project, &["report", "answers", "--work-item", WORK_ITEM]);

    assert_eq!(
        printed,
        "✔ report answers · 1 gap
1 of 15 gaps
0 owner answers (minimum per child: 5)
gaps.closed-wi · open · of work-items.payroll
"
    );
}

#[test]
fn it_should_print_empty_gaps_json_when_no_gap_exists() {
    let project = bare_project();

    let printed = stdout_of(&project, &["--format", "json", "report", "answers"]);

    assert_eq!(printed, "{\"gaps\":[]}\n");
}

#[test]
fn it_should_refuse_report_answers_for_a_missing_work_item() {
    let project = bare_project();

    let run = run_inproc(
        &project,
        &["report", "answers", "--work-item", "work-items.missing"],
        "",
    );

    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        "✘ work-item-not-found · work-item-not-found at /work_item
  - /work_item · work-item-not-found
"
    );
}

#[test]
fn it_should_refuse_report_answers_for_a_malformed_work_item() {
    let project = bare_project();

    let run = run_inproc(
        &project,
        &["report", "answers", "--work-item", "Bad_Id"],
        "",
    );

    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        "✘ INVALID_INPUT · invalid semantic id
  - /work_item · semantic-id-format
"
    );
}

#[test]
fn it_should_keep_a_gap_open_when_answered_only_by_a_decision() {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
        gap_item("gaps.g1", WORK_ITEM, "business"),
        node_item(
            "decisions.d1",
            "decision",
            json!({
                "text": "Decided.",
                "evidence": [{ "source": "docs/a.md", "summary": "Doc." }],
                "work_item": WORK_ITEM,
            }),
        ),
        relation_item("answers", "decisions.d1", "gaps.g1"),
    ];
    forge(&project, agent_author(), items);

    let printed = stdout_of(&project, ANSWERS);

    assert_eq!(
        printed,
        "✔ report answers · 1 gap
gaps.g1 · open · of work-items.payroll
"
    );
}

#[test]
fn it_should_report_critic_answerer_for_a_gap_answered_by_a_critic_confirmed_premise() {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
        gap_item("gaps.g1", WORK_ITEM, "technical"),
        confirmed_premise_item("premises.p1", "Use UTC.", "technical", "critic"),
        relation_item("answers", "premises.p1", "gaps.g1"),
    ];
    forge(&project, agent_author(), items);

    let printed = stdout_of(&project, ANSWERS);

    assert_eq!(
        printed,
        "✔ report answers · 1 gap
gaps.g1 · answered · by premises.p1 · critic answer · no criterion · of work-items.payroll
"
    );
}

#[test]
fn it_should_count_a_person_confirmer_shorter_than_three_characters_as_autonomous() {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
        gap_item("gaps.g1", WORK_ITEM, "business"),
        confirmed_premise_item("premises.p1", "Short.", "business", "person:ab"),
        relation_item("answers", "premises.p1", "gaps.g1"),
    ];
    forge(&project, agent_author(), items);

    let printed = stdout_of(&project, ANSWERS);

    assert_eq!(
        printed,
        "✔ report answers · 1 gap
gaps.g1 · answered · by premises.p1 · autonomous answer · no criterion · of work-items.payroll
"
    );
}

#[test]
fn it_should_prefer_a_human_answer_over_an_earlier_autonomous_answer() {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
        gap_item("gaps.g1", WORK_ITEM, "business"),
        node_item(
            "premises.auto",
            "premise",
            json!({ "text": "Auto.", "status": "assumed", "kind": "business", "work_item": WORK_ITEM }),
        ),
        confirmed_premise_item("premises.human", "Human.", "business", "person:ana"),
        relation_item("answers", "premises.auto", "gaps.g1"),
        relation_item("answers", "premises.human", "gaps.g1"),
    ];
    forge(&project, agent_author(), items);

    let printed = stdout_of(&project, ANSWERS);

    assert_eq!(
        printed,
        "✔ report answers · 1 gap
gaps.g1 · answered · by premises.human · human answer · no criterion · of work-items.payroll
"
    );
}

#[test]
fn it_should_prefer_a_human_answer_over_a_later_critic_answer() {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
        gap_item("gaps.g1", WORK_ITEM, "technical"),
        confirmed_premise_item("premises.human", "Human.", "technical", "person:ana"),
        confirmed_premise_item("premises.critic", "Critic.", "technical", "critic"),
        relation_item("answers", "premises.human", "gaps.g1"),
        relation_item("answers", "premises.critic", "gaps.g1"),
    ];
    forge(&project, agent_author(), items);

    let printed = stdout_of(&project, ANSWERS);

    assert_eq!(
        printed,
        "✔ report answers · 1 gap
gaps.g1 · answered · by premises.human · human answer · no criterion · of work-items.payroll
"
    );
}

#[test]
fn it_should_prefer_a_critic_answer_over_an_earlier_autonomous_answer() {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
        gap_item("gaps.g1", WORK_ITEM, "technical"),
        node_item(
            "premises.auto",
            "premise",
            json!({ "text": "Auto.", "status": "assumed", "kind": "technical", "work_item": WORK_ITEM }),
        ),
        confirmed_premise_item("premises.critic", "Critic.", "technical", "critic"),
        relation_item("answers", "premises.auto", "gaps.g1"),
        relation_item("answers", "premises.critic", "gaps.g1"),
    ];
    forge(&project, agent_author(), items);

    let printed = stdout_of(&project, ANSWERS);

    assert_eq!(
        printed,
        "✔ report answers · 1 gap
gaps.g1 · answered · by premises.critic · critic answer · no criterion · of work-items.payroll
"
    );
}

#[test]
fn it_should_prefer_a_human_answer_over_an_earlier_critic_answer() {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
        gap_item("gaps.g1", WORK_ITEM, "technical"),
        confirmed_premise_item("premises.critic", "Critic.", "technical", "critic"),
        confirmed_premise_item("premises.human", "Human.", "technical", "person:ana"),
        relation_item("answers", "premises.critic", "gaps.g1"),
        relation_item("answers", "premises.human", "gaps.g1"),
    ];
    forge(&project, agent_author(), items);

    let printed = stdout_of(&project, ANSWERS);

    assert_eq!(
        printed,
        "✔ report answers · 1 gap
gaps.g1 · answered · by premises.human · human answer · no criterion · of work-items.payroll
"
    );
}

#[test]
fn it_should_prefer_a_critic_answer_over_an_earlier_confirmed_answer_of_a_short_person_name() {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
        gap_item("gaps.g1", WORK_ITEM, "technical"),
        confirmed_premise_item("premises.short", "Short.", "technical", "person:ab"),
        confirmed_premise_item("premises.critic", "Critic.", "technical", "critic"),
        relation_item("answers", "premises.short", "gaps.g1"),
        relation_item("answers", "premises.critic", "gaps.g1"),
    ];
    forge(&project, agent_author(), items);

    let printed = stdout_of(&project, ANSWERS);

    assert_eq!(
        printed,
        "✔ report answers · 1 gap
gaps.g1 · answered · by premises.critic · critic answer · no criterion · of work-items.payroll
"
    );
}

#[test]
fn it_should_mark_a_critic_confirmed_answer_contradicting_a_guideline_as_needs_human() {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
        node_item(
            "guidelines.g1",
            "guideline",
            json!({
                "text": "Guideline.",
                "kind": "architecture",
                "confirmed_by": { "by": "person:ana", "question": "Adopt?", "answer": "Yes." },
            }),
        ),
        gap_item("gaps.g1", WORK_ITEM, "technical"),
        confirmed_premise_item("premises.critic", "Critic.", "technical", "critic"),
        relation_item("answers", "premises.critic", "gaps.g1"),
        relation_item("contradicts", "premises.critic", "guidelines.g1"),
    ];
    forge(&project, agent_author(), items);

    let printed = stdout_of(&project, ANSWERS);

    assert_eq!(
        printed,
        "✔ report answers · 1 gap
gaps.g1 · needs-human · by premises.critic · of work-items.payroll
"
    );
}

#[test]
fn it_should_keep_a_human_confirmed_answer_contradicting_a_guideline_as_answered() {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
        node_item(
            "guidelines.g1",
            "guideline",
            json!({
                "text": "Guideline.",
                "kind": "architecture",
                "confirmed_by": { "by": "person:ana", "question": "Adopt?", "answer": "Yes." },
            }),
        ),
        gap_item("gaps.g1", WORK_ITEM, "technical"),
        confirmed_premise_item("premises.human", "Human.", "technical", "person:ana"),
        relation_item("answers", "premises.human", "gaps.g1"),
        relation_item("contradicts", "premises.human", "guidelines.g1"),
    ];
    forge(&project, agent_author(), items);

    let printed = stdout_of(&project, ANSWERS);

    assert_eq!(
        printed,
        "✔ report answers · 1 gap
gaps.g1 · answered · by premises.human · human answer · no criterion · of work-items.payroll
"
    );
}

// ---------------------------------------------------------------- `report recurrences`: behavior

#[test]
fn it_should_use_the_workflow_promotion_min_work_items_when_min_is_omitted() {
    let project = bare_project();
    project.write_workflow("version = 1\n\n[promotion]\nmin_work_items = 5\n");

    let printed = stdout_of(&project, RECURRENCES);

    assert_eq!(printed, "✔ report recurrences · min 5 · none\n");
}

#[test]
fn it_should_prefer_the_cli_min_flag_over_the_workflow_promotion_min() {
    let project = bare_project();
    project.write_workflow("version = 1\n\n[promotion]\nmin_work_items = 5\n");

    let printed = stdout_of(&project, &["report", "recurrences", "--min", "2"]);

    assert_eq!(printed, "✔ report recurrences · min 2 · none\n");
}

#[test]
fn it_should_refuse_report_recurrences_when_workflow_is_invalid_and_min_is_omitted() {
    let project = bare_project();
    project.write_workflow("not valid toml [");

    let run = run_inproc(&project, RECURRENCES, "");

    assert_eq!(run.stdout, "");
    assert!(
        run.stderr.starts_with("✘ invalid-workflow-config · "),
        "{}",
        run.stderr
    );
}

#[test]
fn it_should_list_every_group_when_min_is_zero() {
    let project = bare_project();
    forge(
        &project,
        agent_author(),
        vec![node_item(
            "premises.p1",
            "premise",
            json!({ "text": "One.", "status": "assumed", "kind": "business", "work_item": WORK_ITEM }),
        )],
    );

    let printed = stdout_of(&project, &["report", "recurrences", "--min", "0"]);

    assert_eq!(
        printed,
        "✔ report recurrences · min 0 · 1 group
- business · one
  work items: work-items.payroll
  premises: premises.p1
"
    );
}

#[test]
fn it_should_list_every_group_when_min_is_one() {
    let project = bare_project();
    forge(
        &project,
        agent_author(),
        vec![node_item(
            "premises.p1",
            "premise",
            json!({ "text": "One.", "status": "assumed", "kind": "business", "work_item": WORK_ITEM }),
        )],
    );

    let printed = stdout_of(&project, &["report", "recurrences", "--min", "1"]);

    assert_eq!(
        printed,
        "✔ report recurrences · min 1 · 1 group
- business · one
  work items: work-items.payroll
  premises: premises.p1
"
    );
}

#[test]
fn it_should_group_recurrences_over_distinct_open_and_closed_work_items_with_normalized_text() {
    let project = Project::new("acme");
    let items = vec![
        node_item("work-items.w1", "work-item", work_item_data("W1")),
        node_item(
            "work-items.w2",
            "work-item",
            closed_with_gate(work_item_data("W2")),
        ),
        node_item(
            "premises.p1",
            "premise",
            json!({ "text": "  Money lives in cents. ", "status": "assumed", "kind": "business", "work_item": "work-items.w1" }),
        ),
        node_item(
            "premises.p1-dup",
            "premise",
            json!({ "text": "money  lives in cents", "status": "assumed", "kind": "business", "work_item": "work-items.w1" }),
        ),
        node_item(
            "premises.p2",
            "premise",
            json!({ "text": "MONEY LIVES IN CENTS!", "status": "assumed", "kind": "business", "work_item": "work-items.w2" }),
        ),
    ];
    forge(&project, agent_author(), items);

    let printed = stdout_of(&project, &["report", "recurrences", "--min", "2"]);

    assert_eq!(
        printed,
        "✔ report recurrences · min 2 · 1 group
- business · money lives in cents
  work items: work-items.w1, work-items.w2
  premises: premises.p1, premises.p1-dup, premises.p2
"
    );
}

#[test]
fn it_should_ignore_a_premise_without_kind_in_report_recurrences() {
    let project = Project::new("acme");
    let items = vec![
        node_item("work-items.w1", "work-item", work_item_data("W1")),
        node_item(
            "premises.p1",
            "premise",
            json!({ "text": "No kind.", "status": "assumed", "work_item": "work-items.w1" }),
        ),
    ];
    forge(&project, agent_author(), items);

    let printed = stdout_of(&project, &["report", "recurrences", "--min", "1"]);

    assert_eq!(printed, "✔ report recurrences · min 1 · none\n");
}

#[test]
fn it_should_never_merge_recurrence_groups_of_different_kinds() {
    let project = Project::new("acme");
    let items = vec![
        node_item("work-items.w1", "work-item", work_item_data("W1")),
        node_item("work-items.w2", "work-item", work_item_data("W2")),
        node_item(
            "premises.p1",
            "premise",
            json!({ "text": "Same text.", "status": "assumed", "kind": "business", "work_item": "work-items.w1" }),
        ),
        node_item(
            "premises.p2",
            "premise",
            json!({ "text": "Same text.", "status": "assumed", "kind": "technical", "work_item": "work-items.w2" }),
        ),
    ];
    forge(&project, agent_author(), items);

    let printed = stdout_of(&project, &["report", "recurrences", "--min", "2"]);

    assert_eq!(printed, "✔ report recurrences · min 2 · none\n");
}

#[test]
fn it_should_drop_a_recurrence_group_whose_text_equals_a_recorded_guideline() {
    let project = Project::new("acme");
    let items = vec![
        node_item("work-items.w1", "work-item", work_item_data("W1")),
        node_item("work-items.w2", "work-item", work_item_data("W2")),
        node_item(
            "guidelines.g1",
            "guideline",
            json!({
                "text": "Money lives in cents.",
                "kind": "business",
                "confirmed_by": { "by": "person:ana", "question": "Adopt?", "answer": "Yes." },
            }),
        ),
        node_item(
            "premises.p1",
            "premise",
            json!({ "text": "Money lives in cents.", "status": "assumed", "kind": "business", "work_item": "work-items.w1" }),
        ),
        node_item(
            "premises.p2",
            "premise",
            json!({ "text": "Money lives in cents.", "status": "assumed", "kind": "business", "work_item": "work-items.w2" }),
        ),
    ];
    forge(&project, agent_author(), items);

    let printed = stdout_of(&project, &["report", "recurrences", "--min", "2"]);

    assert_eq!(printed, "✔ report recurrences · min 2 · none\n");
}

#[test]
fn it_should_print_one_json_line_with_min_and_recurrences_in_json_report_recurrences() {
    let project = recurrences_project();

    let printed = stdout_of(&project, &["--format", "json", "report", "recurrences"]);

    let expected = json!({
        "min": 3,
        "recurrences": [{
            "kind": "business",
            "text": "money lives in cents, see decisions.journal-mode",
            "work_items": [
                "work-items.payroll",
                "work-items.invoice",
                "work-items.ledger",
            ],
            "premises": [
                "premises.cents-payroll",
                "premises.cents-invoice",
                "premises.cents-ledger",
            ],
        }],
    });
    assert_eq!(printed, format!("{expected}\n"));
}

fn run_session_start(project: &Project) -> Value {
    let env = Env {
        xdg_data_home: Some(project.xdg().as_os_str()),
        home: None,
        git_index_file: None,
        parent_pid: 1,
        claude_code: true,
        role: None,
        plugin_root: None,
        claude: Default::default(),
        session: None,
        gh_repo: None,
    };
    let argv = ["omhl", "hook", "session-start"]
        .into_iter()
        .map(OsString::from);
    let stdin = json!({ "cwd": project.dir() }).to_string();
    let (mut out, mut err) = (Vec::new(), Vec::new());

    let code = cli::run(argv, &mut stdin.as_bytes(), &mut out, &mut err, &env);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(String::from_utf8_lossy(&err), "");
    serde_json::from_slice(&out).expect("session-start prints valid JSON")
}

fn session_start_context(project: &Project) -> String {
    run_session_start(project)["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .expect("additionalContext is a string")
        .to_owned()
}

#[test]
fn it_should_include_the_pending_load_notice_in_session_start_context() {
    let project = bare_project();
    git_ok(project.dir(), &["init", "-q", "-b", "main"]);
    std::fs::create_dir_all(project.dir().join(".omhl/guidelines"))
        .expect("guidelines dir is created");
    std::fs::write(
        project.dir().join(".omhl/guidelines/tone.toml"),
        "kind = \"business\"\ntext = \"Keep tone brief.\"\n",
    )
    .expect("guideline file is written");

    let context = session_start_context(&project);

    assert!(
        context.contains("NOTE: 1 extension change(s) not loaded into tenant acme; run omhl load"),
        "{context}"
    );
}

#[test]
fn it_should_include_the_orphan_check_notice_in_session_start_context() {
    let project = bare_project();
    git_ok(project.dir(), &["init", "-q", "-b", "main"]);
    std::fs::create_dir_all(project.dir().join(".omhl/checks")).expect("checks dir is created");
    let check_file = project.dir().join(".omhl/checks/lint.toml");
    std::fs::write(
        &check_file,
        "blocking = true\nhow = \"Run lint\"\n\n[when]\nevent = \"before-commit\"\n",
    )
    .expect("check file is written");
    run_inproc(&project, &["load"], "");
    std::fs::remove_file(&check_file).expect("check file is removed");

    let context = session_start_context(&project);

    assert!(
        context.contains("NOTE: 1 check(s) have no file in this working tree: checks.lint;"),
        "{context}"
    );
}

#[test]
fn it_should_include_the_extension_warning_in_session_start_context() {
    let project = bare_project();
    git_ok(project.dir(), &["init", "-q", "-b", "main"]);
    std::fs::create_dir_all(project.dir().join(".omhl/guidelines"))
        .expect("guidelines dir is created");
    std::fs::write(
        project.dir().join(".omhl/guidelines/bad.toml"),
        "not valid toml [",
    )
    .expect("bad guideline file is written");

    let context = session_start_context(&project);

    assert!(
        context.contains("WARNING: extensions not checked (")
            && context.contains("); run omhl load --dry-run for details"),
        "{context}"
    );
}

const GIT_HOOKS_MISSING_NOTICE: &str = "git-hooks-missing: this project declares [git] hooks = true but the clone has no omhl git hooks; installing the git hooks is an action of the person: the agent runs omhl hooks install only when the person asks";

#[test]
fn it_should_include_the_git_hooks_notice_in_session_start_context_and_system_message() {
    let project = bare_project();
    git_ok(project.dir(), &["init", "-q", "-b", "main"]);
    project.write_workflow("version = 1\n\n[git]\nhooks = true\n");

    let envelope = run_session_start(&project);

    let context = envelope["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .expect("additionalContext is a string");
    let system_message = envelope["systemMessage"]
        .as_str()
        .expect("systemMessage is a string");
    assert!(context.contains(GIT_HOOKS_MISSING_NOTICE), "{context}");
    assert_eq!(system_message, GIT_HOOKS_MISSING_NOTICE);
}

fn interview_answer_item(id: &str, work_item: &str, question: &str, answer: &str) -> AppendItem {
    node_item(
        id,
        "interview-answer",
        json!({
            "work_item": work_item,
            "confirmed_by": {
                "by": "person:gabriel",
                "question": question,
                "answer": answer,
            },
        }),
    )
}

fn answer_release_item(
    id: &str,
    work_item: &str,
    phrase: &str,
    answers: u32,
    min_owner_answers: u32,
    ambiguity: u32,
    ambiguity_limit: u32,
) -> AppendItem {
    node_item(
        id,
        "answer-release",
        json!({
            "work_item": work_item,
            "confirmed_by": {
                "by": "person:gabriel",
                "question": "Release minimum owner answers?",
                "answer": phrase,
            },
            "reason": "Remaining questions are clear.",
            "answers": answers,
            "min_owner_answers": min_owner_answers,
            "ambiguity": ambiguity,
            "ambiguity_limit": ambiguity_limit,
        }),
    )
}

fn scoped_answers_json(project: &Project, work_item: &str) -> Value {
    let raw = stdout_of(
        project,
        &[
            "--format",
            "json",
            "report",
            "answers",
            "--work-item",
            work_item,
        ],
    );
    serde_json::from_str(raw.trim_end()).expect("valid JSON output")
}

fn seed_work_item_with_gaps(project: &Project, gap_count: usize) {
    let mut items = vec![node_item(WORK_ITEM, "work-item", work_item_data("Payroll"))];
    for idx in 1..=gap_count {
        items.push(gap_item(&format!("gaps.g{idx}"), WORK_ITEM, "business"));
    }
    forge(project, agent_author(), items);
}

#[test]
fn it_should_show_both_summaries_in_scoped_answers_text_and_json() {
    let project = Project::new("acme");
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", work_item_data("Payroll"))],
    );

    let json_out = scoped_answers_json(&project, WORK_ITEM);
    let agent = stdout_of(&project, &["report", "answers", "--work-item", WORK_ITEM]);
    let human = stdout_of(
        &project,
        &[
            "--format",
            "human",
            "report",
            "answers",
            "--work-item",
            WORK_ITEM,
        ],
    );

    assert_eq!(json_out["gaps"], json!([]));
    assert_eq!(
        json_out["gap_limit"],
        json!({ "count": 0, "max_gaps": 15, "enabled": true, "exceeded": false })
    );
    assert_eq!(
        json_out["owner_answers"],
        json!({ "count": 0, "min_owner_answers": 5, "enabled": true, "release": null })
    );
    assert!(json_out["owner_answers"].get("missing").is_none());
    assert!(
        agent.contains("0 of 15 gaps\n0 owner answers (minimum per child: 5)\n"),
        "{agent}"
    );
    assert!(
        human.contains("0 of 15 gaps\n\n0 owner answers (minimum per child: 5)\n"),
        "{human}"
    );
}

#[test]
fn it_should_show_fifteen_gaps_inside_and_sixteen_above_the_limit_in_json_and_text() {
    let at_limit = Project::new("acme");
    seed_work_item_with_gaps(&at_limit, 15);
    let over_limit = Project::new("acme");
    seed_work_item_with_gaps(&over_limit, 16);

    let at_json = scoped_answers_json(&at_limit, WORK_ITEM);
    let at_text = stdout_of(&at_limit, &["report", "answers", "--work-item", WORK_ITEM]);
    let over_json = scoped_answers_json(&over_limit, WORK_ITEM);
    let over_text = stdout_of(
        &over_limit,
        &["report", "answers", "--work-item", WORK_ITEM],
    );

    assert_eq!(
        at_json["gap_limit"],
        json!({ "count": 15, "max_gaps": 15, "enabled": true, "exceeded": false })
    );
    assert!(at_text.contains("15 of 15 gaps\n"), "{at_text}");
    assert!(
        at_text.contains("gaps.g15 · open · of work-items.payroll\n"),
        "{at_text}"
    );
    assert_eq!(
        over_json["gap_limit"],
        json!({ "count": 16, "max_gaps": 15, "enabled": true, "exceeded": true })
    );
    assert!(
        over_text.contains("16 gaps, over the limit of 15\n"),
        "{over_text}"
    );
}

#[test]
fn it_should_show_zero_limits_as_off_in_scoped_answers_json_and_text() {
    let gaps_off = Project::with_workflow(Some("version = 1\n\n[nesting]\nmax_gaps = 0\n"));
    seed_work_item_with_gaps(&gaps_off, 16);
    let min_off = Project::with_workflow(Some("version = 1\n\n[nesting]\nmin_owner_answers = 0\n"));
    forge(
        &min_off,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
            interview_answer_item("interview-answers.a1", WORK_ITEM, "Q1?", "A1"),
        ],
    );

    let gaps_json = scoped_answers_json(&gaps_off, WORK_ITEM);
    let gaps_text = stdout_of(&gaps_off, &["report", "answers", "--work-item", WORK_ITEM]);
    let min_json = scoped_answers_json(&min_off, WORK_ITEM);
    let min_text = stdout_of(&min_off, &["report", "answers", "--work-item", WORK_ITEM]);

    assert_eq!(
        gaps_json["gap_limit"],
        json!({ "count": 16, "max_gaps": 0, "enabled": false, "exceeded": false })
    );
    assert!(gaps_text.contains("16 gaps, limit off\n"), "{gaps_text}");
    assert_eq!(
        min_json["owner_answers"],
        json!({ "count": 1, "min_owner_answers": 0, "enabled": false, "release": null })
    );
    assert!(
        min_text.contains("1 owner answers, minimum off\n"),
        "{min_text}"
    );
}

#[test]
fn it_should_show_a_stored_release_in_scoped_answers_json_and_text() {
    let with_min = Project::new("acme");
    forge(
        &with_min,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
            interview_answer_item("interview-answers.a1", WORK_ITEM, "Q1?", "A1"),
            interview_answer_item("interview-answers.a2", WORK_ITEM, "Q2?", "A2"),
            answer_release_item(
                "answer-releases.r1",
                WORK_ITEM,
                "Proceed anyway",
                2,
                5,
                35,
                20,
            ),
        ],
    );
    let min_off = Project::with_workflow(Some("version = 1\n\n[nesting]\nmin_owner_answers = 0\n"));
    forge(
        &min_off,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
            answer_release_item(
                "answer-releases.r1",
                WORK_ITEM,
                "Proceed anyway",
                2,
                5,
                35,
                20,
            ),
        ],
    );

    let with_min_json = scoped_answers_json(&with_min, WORK_ITEM);
    let with_min_text = stdout_of(&with_min, &["report", "answers", "--work-item", WORK_ITEM]);
    let min_off_json = scoped_answers_json(&min_off, WORK_ITEM);
    let min_off_text = stdout_of(&min_off, &["report", "answers", "--work-item", WORK_ITEM]);

    assert_eq!(
        with_min_json["owner_answers"],
        json!({
            "count": 2,
            "min_owner_answers": 5,
            "enabled": true,
            "release": {
                "id": "answer-releases.r1",
                "by": "person:gabriel",
                "phrase": "Proceed anyway",
                "reason": "Remaining questions are clear.",
                "answers": 2,
                "min_owner_answers": 5,
                "ambiguity": 35,
                "ambiguity_limit": 20,
            }
        })
    );
    assert!(
        with_min_text.contains("2 of 5, released by the owner, ambiguity 35% (limit 20%)\n"),
        "{with_min_text}"
    );
    assert_eq!(min_off_json["owner_answers"]["enabled"], json!(false));
    assert_eq!(
        min_off_json["owner_answers"]["release"]["id"],
        json!("answer-releases.r1")
    );
    assert!(
        min_off_text.contains(
            "2 of 5, released by the owner, ambiguity 35% (limit 20%) · current minimum off\n"
        ),
        "{min_off_text}"
    );
}

#[test]
fn it_should_refuse_invalid_nesting_policy_only_in_the_scoped_answers_report() {
    let project =
        Project::with_workflow(Some("version = 1\n\n[nesting]\nmin_owner_answers = -1\n"));
    forge(
        &project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
            gap_item("gaps.g1", WORK_ITEM, "business"),
        ],
    );

    let scoped_text = run_inproc(
        &project,
        &["report", "answers", "--work-item", WORK_ITEM],
        "",
    );
    let scoped_json = run_inproc(
        &project,
        &[
            "--format",
            "json",
            "report",
            "answers",
            "--work-item",
            WORK_ITEM,
        ],
        "",
    );
    let unscoped_text = stdout_of(&project, ANSWERS);
    let unscoped_json: Value = serde_json::from_str(
        stdout_of(&project, &["--format", "json", "report", "answers"]).trim_end(),
    )
    .expect("valid unscoped JSON");

    assert_eq!(scoped_text.stdout, "");
    assert!(
        scoped_text.stderr.contains("invalid-workflow-config")
            && scoped_text.stderr.contains("nesting.min_owner_answers"),
        "{}",
        scoped_text.stderr
    );
    assert_eq!(scoped_json.stdout, "");
    let json_err: Value =
        serde_json::from_str(scoped_json.stderr.trim_end()).expect("valid JSON error");
    assert_eq!(json_err["error"]["code"], json!("invalid-workflow-config"));
    assert!(
        json_err["error"]["message"]
            .as_str()
            .expect("message")
            .contains("nesting.min_owner_answers"),
        "{json_err}"
    );
    assert_eq!(
        unscoped_text,
        "✔ report answers · 1 gap\ngaps.g1 · open · of work-items.payroll\n"
    );
    assert!(unscoped_json.get("gap_limit").is_none());
    assert!(unscoped_json.get("owner_answers").is_none());
}

// ---------------------------------------------------------------- `report answers`: technical fact

fn fact_premise_item(id: &str, by: &str, basis: Option<&str>) -> AppendItem {
    let mut data = json!({
        "text": "Use UTC.",
        "status": "confirmed",
        "kind": "technical",
        "work_item": WORK_ITEM,
        "confirmed_by": { "by": by, "question": "Q1?", "answer": "Yes." },
    });
    if let Some(basis) = basis {
        data["basis"] = json!(basis);
    }

    node_item(id, "premise", data)
}

/// Um gap técnico respondido por `premises.p1`, mais os `extra` itens do cenário.
fn answered_gap_project(premise: AppendItem, extra: Vec<AppendItem>) -> Project {
    let project = Project::new("acme");
    let mut items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
        gap_item("gaps.g1", WORK_ITEM, "technical"),
        premise,
        relation_item("answers", "premises.p1", "gaps.g1"),
    ];
    items.extend(extra);
    forge(&project, agent_author(), items);

    project
}

fn supporting_directive_items() -> Vec<AppendItem> {
    vec![
        node_item(
            "guidelines.g1",
            "guideline",
            json!({
                "text": "Guideline.",
                "kind": "architecture",
                "confirmed_by": { "by": "person:ana", "question": "Adopt?", "answer": "Yes." },
            }),
        ),
        relation_item("supports", "guidelines.g1", "premises.p1"),
    ]
}

fn answers_entry(project: &Project) -> Value {
    let printed = stdout_of(project, &["--format", "json", "report", "answers"]);
    let report: Value = serde_json::from_str(printed.trim_end()).expect("the output is JSON");

    report["gaps"]
        .as_array()
        .expect("gaps is an array")
        .iter()
        .find(|gap| gap["id"] == json!("gaps.g1"))
        .expect("the report has gaps.g1")
        .clone()
}

fn has_no_fact(entry: &Value) -> bool {
    entry["fact"].is_null()
}

#[test]
fn it_should_print_technical_fact_code_in_the_agent_line_of_a_critic_premise_with_basis_code() {
    let project = answered_gap_project(
        fact_premise_item("premises.p1", "critic", Some("code")),
        vec![],
    );

    let printed = stdout_of(&project, ANSWERS);

    assert_eq!(
        printed,
        "✔ report answers · 1 gap
gaps.g1 · answered · by premises.p1 · critic answer · technical fact (code) · of work-items.payroll
"
    );
}

#[test]
fn it_should_print_technical_fact_measurement_in_the_agent_line_of_a_critic_premise_with_basis_measurement()
 {
    let project = answered_gap_project(
        fact_premise_item("premises.p1", "critic", Some("measurement")),
        vec![],
    );

    let printed = stdout_of(&project, ANSWERS);

    assert_eq!(
        printed,
        "✔ report answers · 1 gap
gaps.g1 · answered · by premises.p1 · critic answer · technical fact (measurement) · of work-items.payroll
"
    );
}

#[test]
fn it_should_carry_the_fact_code_and_no_criterion_false_in_the_json_answers() {
    let project = answered_gap_project(
        fact_premise_item("premises.p1", "critic", Some("code")),
        vec![],
    );

    let entry = answers_entry(&project);

    assert_eq!(entry["fact"], json!("code"));
    assert_eq!(entry["no_criterion"], json!(false));
}

#[test]
fn it_should_carry_the_fact_measurement_and_no_criterion_false_in_the_json_answers() {
    let project = answered_gap_project(
        fact_premise_item("premises.p1", "critic", Some("measurement")),
        vec![],
    );

    let entry = answers_entry(&project);

    assert_eq!(entry["fact"], json!("measurement"));
    assert_eq!(entry["no_criterion"], json!(false));
}

#[test]
fn it_should_keep_no_criterion_in_the_agent_line_of_a_premise_without_basis() {
    let project = answered_gap_project(fact_premise_item("premises.p1", "critic", None), vec![]);

    let printed = stdout_of(&project, ANSWERS);

    assert_eq!(
        printed,
        "✔ report answers · 1 gap
gaps.g1 · answered · by premises.p1 · critic answer · no criterion · of work-items.payroll
"
    );
}

#[test]
fn it_should_keep_no_criterion_true_and_no_fact_in_the_json_answers_of_a_premise_without_basis() {
    let project = answered_gap_project(fact_premise_item("premises.p1", "critic", None), vec![]);

    let entry = answers_entry(&project);

    assert_eq!(entry["no_criterion"], json!(true));
    assert!(has_no_fact(&entry), "{entry}");
}

#[test]
fn it_should_print_criterion_found_in_the_agent_line_when_a_directive_and_a_basis_both_back_the_answer()
 {
    let project = answered_gap_project(
        fact_premise_item("premises.p1", "critic", Some("code")),
        supporting_directive_items(),
    );

    let printed = stdout_of(&project, ANSWERS);

    assert_eq!(
        printed,
        "✔ report answers · 1 gap
gaps.g1 · answered · by premises.p1 · critic answer · criterion found · of work-items.payroll
"
    );
}

#[test]
fn it_should_prefer_the_directive_over_the_basis_in_the_json_answers() {
    let project = answered_gap_project(
        fact_premise_item("premises.p1", "critic", Some("code")),
        supporting_directive_items(),
    );

    let entry = answers_entry(&project);

    assert_eq!(entry["no_criterion"], json!(false));
    assert!(has_no_fact(&entry), "{entry}");
}

#[test]
fn it_should_keep_no_criterion_for_a_basis_on_a_premise_confirmed_by_a_person() {
    let project = answered_gap_project(
        fact_premise_item("premises.p1", "person:ana", Some("code")),
        vec![],
    );

    let printed = stdout_of(&project, ANSWERS);

    assert_eq!(
        printed,
        "✔ report answers · 1 gap
gaps.g1 · answered · by premises.p1 · human answer · no criterion · of work-items.payroll
"
    );
}
