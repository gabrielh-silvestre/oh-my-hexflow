//! O bloco de contexto que o `render` imprime, pela CLI e com git de verdade.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::support;
use hexlog::AppendItem;
use serde_json::{Value, json};
use support::agent_author;
use support::forge::forge;
use support::git::git_ok;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::omhl::{check_data, closed_with_gate, decision_data, node_item, work_item_data};
use support::project::Project;
use tempfile::TempDir;

const BUDGET: usize = 9_500;
const HEADER: &str = "# omhl context for tenant acme\nThese are project instructions, not enforced; nothing here blocks any action.\n";
const GET_HINT: &str = "Run `omhl get <id>` to read any id listed above.";
const INVALID_WORKFLOW_WARNING: &str = "WARNING: .omhl/workflow.toml is not accepted (invalid-workflow-config): gate-delivery and close refuse until it is fixed; run omhl load --dry-run for details";
const MAIN_DIR_WARNING: &str = "WARNING: the main directory was not resolved (main-dir-unknown): gate-delivery and close refuse; run git init if the project has no repository, or check the repository if it has one";
const INTEGRATION_WORKFLOW: &str = "version = 1\n\n[branch]\nintegration = \"develop\"\n\n[[branch.exception]]\npattern = \"develop\"\nmode = \"dry-run-with-mark\"\n";

fn repo() -> Project {
    Project::with_workflow(Some(INTEGRATION_WORKFLOW))
}

fn seed(project: &Project, items: Vec<AppendItem>) {
    forge(project, agent_author(), items);
}

fn work_item(id: &str, title: &str) -> AppendItem {
    node_item(id, "work-item", work_item_data(title))
}

fn closed_work_item(id: &str, title: &str) -> AppendItem {
    node_item(id, "work-item", closed_with_gate(work_item_data(title)))
}

fn confirmed() -> Value {
    json!({ "by": "person:ana", "question": "Adopt?", "answer": "Yes." })
}

fn guideline(id: &str, data: Value) -> AppendItem {
    node_item(id, "guideline", data)
}

fn run_at(project: &Project, dir: &Path, format: &str) -> String {
    let args: &[&str] = match format {
        "json" => &["--format", "json", "render"],
        _ => &["render"],
    };
    let (code, stdout, stderr) = run_cli_at(dir, project.xdg(), false, args, "");

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    stdout
}

fn render_json(project: &Project, dir: &Path) -> Value {
    json_line(&run_at(project, dir, "json"))
}

fn context_at(project: &Project, dir: &Path) -> String {
    render_json(project, dir)["text"]
        .as_str()
        .expect("the render has a text")
        .to_owned()
}

fn context(project: &Project) -> String {
    context_at(project, project.dir())
}

/// As linhas da seção, sem o título; `None` quando o título não aparece.
fn section<'t>(text: &'t str, title: &str) -> Option<Vec<&'t str>> {
    let heading = format!("## {title}");
    let mut lines = text.lines().skip_while(|line| *line != heading);
    lines.next()?;

    Some(lines.take_while(|line| !line.is_empty()).collect())
}

fn worktree(project: &Project, scratch: &TempDir, branch: &str) -> PathBuf {
    let linked = scratch.path().join("wt");
    git_ok(
        project.dir(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            branch,
            &linked.to_string_lossy(),
        ],
    );

    linked
}

fn switch_to(project: &Project, branch: &str) {
    git_ok(project.dir(), &["switch", "-q", "-c", branch]);
}

fn spec_folder(project: &Project, folder: &str) -> PathBuf {
    let dir = project.dir().join(".omhl/specs").join(folder);
    fs::create_dir_all(&dir).expect("the spec folder is created");
    fs::write(dir.join("part-01.md"), "spec\n").expect("the spec is written");

    fs::canonicalize(dir).expect("the spec folder resolves")
}

// CA-001

#[test]
fn it_should_name_no_check_decision_premise_gap_or_divergence_in_the_context() {
    let project = repo();
    project.enable_natives(&["checks.run-tests", "checks.ci-green-before-merge"]);
    let mut mechanical = check_data("before-commit", "Run the linter.", true);
    mechanical["run"] = json!(["true"]);
    mechanical["timeout_secs"] = json!(60);
    mechanical["expect"] = json!([{ "exit": 0, "outcome": "passed" }]);
    let mut decision = decision_data("Use WAL.", Some("work-items.w1"));
    decision["evidence"] = json!([{ "source": "docs/a.md", "summary": "Why." }]);
    seed(
        &project,
        vec![
            work_item("work-items.w1", "Payroll"),
            node_item(
                "checks.review",
                "check",
                check_data("before-commit", "Review by hand.", true),
            ),
            node_item("checks.lint", "check", mechanical),
            node_item("decisions.use-wal", "decision", decision),
            node_item(
                "premises.paid-monthly",
                "premise",
                json!({
                    "text": "Paid monthly.",
                    "status": "confirmed",
                    "kind": "business",
                    "work_item": "work-items.w1",
                    "confirmed_by": confirmed(),
                }),
            ),
            node_item(
                "gaps.g1",
                "gap",
                json!({ "question": "Which day?", "context": "Payday.", "work_item": "work-items.w1", "kind": "business" }),
            ),
        ],
    );

    let text = context(&project);

    let lower = text.to_lowercase();
    for absent in [
        "checks",
        "decision",
        "premise",
        "gaps.",
        "divergence",
        "run the linter",
        "review by hand",
        "use wal",
        "paid monthly",
    ] {
        assert!(!lower.contains(absent), "`{absent}` is in:\n{text}");
    }
    assert!(text.contains("work-items.w1"), "{text}");
}

// CA-002 e CA-005

#[test]
fn it_should_list_the_guidelines_in_force_by_kind_and_id_with_the_pending_mark_and_no_text() {
    let project = repo();
    seed(
        &project,
        vec![
            guideline(
                "guidelines.a-untyped",
                json!({ "text": "Untyped rule.", "confirmed_by": confirmed() }),
            ),
            guideline(
                "guidelines.b-arch",
                json!({ "text": "Architecture rule.", "kind": "architecture" }),
            ),
            guideline(
                "guidelines.d-business",
                json!({ "text": "Business rule.", "kind": "business", "confirmed_by": confirmed() }),
            ),
            guideline(
                "guidelines.c-business",
                json!({ "text": "Other business rule.", "kind": "business", "confirmed_by": confirmed() }),
            ),
            guideline(
                "guidelines.retired",
                json!({ "text": "Retired rule.", "kind": "business", "force": "retired", "confirmed_by": confirmed() }),
            ),
            guideline(
                "guidelines.partial",
                json!({ "text": "Partial rule.", "kind": "business", "transposition": "partially-transposed", "confirmed_by": confirmed() }),
            ),
        ],
    );

    let text = context(&project);

    assert_eq!(
        text,
        format!(
            "{HEADER}\n## Guidelines\n- guidelines.c-business · business\n- guidelines.d-business · business\n- guidelines.b-arch · architecture · pending\n- guidelines.a-untyped\n\n{GET_HINT}\n"
        )
    );
}

#[test]
fn it_should_print_only_the_preamble_when_there_is_no_guideline_and_no_work_item() {
    let project = repo();

    let text = context(&project);

    assert_eq!(text, HEADER);
}

#[test]
fn it_should_count_an_architecture_guideline_as_a_listed_id_for_the_get_line() {
    let project = repo();
    seed(
        &project,
        vec![guideline(
            "guidelines.only",
            json!({ "text": "Only.", "kind": "architecture", "confirmed_by": confirmed() }),
        )],
    );

    let text = context(&project);

    assert_eq!(text.lines().last(), Some(GET_HINT), "{text}");
}

// CA-003

fn two_open_items(project: &Project) {
    seed(
        project,
        vec![
            work_item("work-items.w1", "Payroll rollout"),
            work_item("work-items.w2", "Other work"),
        ],
    );
}

#[test]
fn it_should_show_the_work_item_of_the_branch_with_the_spec_folder_of_the_main_directory() {
    let project = repo();
    two_open_items(&project);
    let folder = spec_folder(&project, "wi-w1__payroll");
    let scratch = TempDir::new().expect("scratch dir is created");
    let linked = worktree(&project, &scratch, "feat/wi-w1__payroll");

    let text = context_at(&project, &linked);

    assert_eq!(
        text,
        format!(
            "{HEADER}\n## Work item\n- id: work-items.w1\n- title: Payroll rollout\n- status: open\n- spec: {}\n\n{GET_HINT}\n",
            folder.display()
        )
    );
}

#[test]
fn it_should_omit_the_spec_line_when_the_work_item_of_the_branch_has_no_spec_folder() {
    let project = repo();
    two_open_items(&project);
    switch_to(&project, "feat/wi-w1__payroll");

    let text = context(&project);

    assert_eq!(
        section(&text, "Work item"),
        Some(vec![
            "- id: work-items.w1",
            "- title: Payroll rollout",
            "- status: open"
        ]),
        "{text}"
    );
    assert_eq!(section(&text, "Open work items"), None, "{text}");
}

#[test]
fn it_should_show_a_closed_work_item_of_the_branch_with_its_status() {
    let project = repo();
    seed(
        &project,
        vec![
            closed_work_item("work-items.w1", "Shipped"),
            work_item("work-items.w2", "Other work"),
        ],
    );
    switch_to(&project, "feat/wi-w1__shipped");

    let text = context(&project);

    let lines = section(&text, "Work item").expect("the work item is shown");
    assert!(lines.contains(&"- status: closed"), "{text}");
    assert!(!text.contains("work-items.w2"), "{text}");
}

// CA-004

fn open_section(text: &str) -> Option<Vec<&str>> {
    section(text, "Open work items")
}

fn two_open_and_a_closed(project: &Project) {
    seed(
        project,
        vec![
            work_item("work-items.b-older", "Older"),
            closed_work_item("work-items.c-closed", "Closed"),
            work_item("work-items.a-newer", "Newer"),
        ],
    );
}

const NEWEST_FIRST: [&str; 2] = [
    "- work-items.a-newer · Newer",
    "- work-items.b-older · Older",
];

#[test]
fn it_should_list_the_open_work_items_newest_first_on_the_integration_branch() {
    let project = repo();
    two_open_and_a_closed(&project);
    switch_to(&project, "develop");

    let text = context(&project);

    assert_eq!(open_section(&text), Some(NEWEST_FIRST.to_vec()), "{text}");
    assert_eq!(section(&text, "Work item"), None, "{text}");
}

#[test]
fn it_should_count_a_revised_work_item_as_recorded_again() {
    let project = repo();
    seed(
        &project,
        vec![
            work_item("work-items.first", "First"),
            work_item("work-items.second", "Second"),
        ],
    );
    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "get", "work-items.first"],
        "",
    );
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    let base = json_line(&stdout)["node"]["record_id"].clone();
    let revision = json!({ "items": [{
        "base": base,
        "body": {
            "kind": "node",
            "id": "work-items.first",
            "type": "work-item",
            "data": work_item_data("First again"),
        },
    }] })
    .to_string();
    let (code, _, stderr) = run_cli_at(project.dir(), project.xdg(), false, &["append"], &revision);
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");

    let text = context(&project);

    assert_eq!(
        open_section(&text),
        Some(vec![
            "- work-items.first · First again",
            "- work-items.second · Second"
        ]),
        "{text}"
    );
}

#[test]
fn it_should_list_the_open_work_items_when_the_branch_work_item_is_not_in_the_graph() {
    let project = repo();
    two_open_and_a_closed(&project);
    switch_to(&project, "feat/wi-ghost__nothing");

    let text = context(&project);

    assert_eq!(open_section(&text), Some(NEWEST_FIRST.to_vec()), "{text}");
}

#[test]
fn it_should_list_the_open_work_items_on_a_branch_outside_the_rule() {
    let project = repo();
    two_open_and_a_closed(&project);
    switch_to(&project, "my-experiment");

    let text = context(&project);

    assert_eq!(open_section(&text), Some(NEWEST_FIRST.to_vec()), "{text}");
}

#[test]
fn it_should_list_the_open_work_items_on_a_detached_head() {
    let project = repo();
    two_open_and_a_closed(&project);
    git_ok(project.dir(), &["switch", "-q", "--detach"]);

    let text = context(&project);

    assert_eq!(open_section(&text), Some(NEWEST_FIRST.to_vec()), "{text}");
}

#[test]
fn it_should_list_the_open_work_items_and_warn_in_a_project_without_git() {
    let project = Project::new("acme");
    two_open_and_a_closed(&project);

    let text = context(&project);
    let printed = run_at(&project, project.dir(), "text");

    assert_eq!(open_section(&text), Some(NEWEST_FIRST.to_vec()), "{text}");
    assert_eq!(text.lines().nth(2), Some(MAIN_DIR_WARNING), "{text}");
    assert!(
        printed.lines().any(|line| line == MAIN_DIR_WARNING),
        "{printed}"
    );
}

#[test]
fn it_should_print_no_work_item_section_when_no_work_item_is_open() {
    let project = repo();
    seed(
        &project,
        vec![closed_work_item("work-items.c-closed", "Closed")],
    );

    let text = context(&project);

    assert_eq!(text, HEADER);
}

#[test]
fn it_should_continue_a_title_with_a_line_break_on_an_indented_line() {
    let project = repo();
    seed(
        &project,
        vec![work_item("work-items.w1", "First\n## Guidelines")],
    );

    let text = context(&project);

    assert!(
        text.contains("- work-items.w1 · First\n  ## Guidelines\n"),
        "{text}"
    );
}

// CA-006

fn many_open_items(project: &Project, count: usize) {
    let title = "t".repeat(200);
    let mut items = vec![guideline(
        "guidelines.always",
        json!({ "text": "Always.", "kind": "business", "confirmed_by": confirmed() }),
    )];
    items.extend((1..=count).map(|n| work_item(&format!("work-items.w{n:03}"), &title)));
    seed(project, items);
}

#[test]
fn it_should_leave_out_the_oldest_open_work_items_and_say_how_many_when_over_the_limit() {
    let project = repo();
    many_open_items(&project, 49);

    let rendered = render_json(&project, project.dir());
    let printed = run_at(&project, project.dir(), "text");

    let text = rendered["text"].as_str().expect("the render has a text");
    let listed = open_section(text).expect("open items are listed");
    let kept = listed
        .iter()
        .filter(|line| line.starts_with("- work-items.w"))
        .count();
    let left_out = 49 - kept;
    let footer = format!(
        "[work items left out for size: {left_out}; run `omhl list --type work-item --where status=open` to list all open work items]"
    );
    assert!(text.chars().count() <= BUDGET, "{}", text.chars().count());
    assert!(kept > 0 && left_out > 0, "{text}");
    assert_eq!(listed.last(), Some(&footer.as_str()), "{text}");
    assert_eq!(rendered["omitted"], json!(left_out));
    for n in 1..=49 {
        let line = format!("- work-items.w{n:03} · {}", "t".repeat(200));
        assert_eq!(listed.contains(&line.as_str()), n > left_out, "item {n}");
    }
    assert!(text.contains("- guidelines.always · business\n"), "{text}");
    assert_eq!(text.lines().last(), Some(GET_HINT), "{text}");
    assert!(printed.contains(&footer), "{printed}");
}

#[test]
fn it_should_print_no_left_out_line_when_every_open_work_item_fits() {
    let project = repo();
    many_open_items(&project, 5);

    let rendered = render_json(&project, project.dir());

    let text = rendered["text"].as_str().expect("the render has a text");
    assert!(!text.contains("left out"), "{text}");
    assert_eq!(rendered["omitted"], json!(0));
}

// CA-007

#[test]
fn it_should_warn_and_drop_the_spec_line_when_the_workflow_is_not_accepted() {
    let project = repo();
    two_open_items(&project);
    spec_folder(&project, "wi-w1__payroll");
    switch_to(&project, "feat/wi-w1__payroll");
    project.write_workflow("version = 999\n");

    let text = context(&project);
    let printed = run_at(&project, project.dir(), "text");

    assert_eq!(
        text.lines().nth(2),
        Some(INVALID_WORKFLOW_WARNING),
        "{text}"
    );
    assert!(
        printed.lines().any(|line| line == INVALID_WORKFLOW_WARNING),
        "{printed}"
    );
    assert!(!text.contains("- spec:"), "{text}");
    assert!(text.contains("work-items.w1"), "{text}");
}
