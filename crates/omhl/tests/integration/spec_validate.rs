use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::support;
use serde_json::json;
use support::agent_author;
use support::forge::forge;
use support::gate::relation_item;
use support::git::git_ok;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::omhl::{node_item, work_item_data};
use support::project::Project;
use support::spec::VALID_PART;
use support::unreadable::Unreadable;
use tempfile::TempDir;

const WORK_ITEM: &str = "work-items.w1";
const OTHER_WORK_ITEM: &str = "work-items.w2";
const BRANCH: &str = "feat/wi-w1__login";
const DEFAULT_SPECS: &str = ".omhl/specs";
const PART_DIR: &str = "wi-w1__login";
const PREMISE: &str = "premises.login-rule";
const DIVERGENCE: &str = "divergences.login-cmp-001";
const GAP: &str = "gaps.login-gap";

struct SpecValidateFixture {
    project: Project,
    _scratch: TempDir,
    linked: PathBuf,
}

impl SpecValidateFixture {
    fn new() -> SpecValidateFixture {
        SpecValidateFixture::with_items(vec![])
    }

    fn with_items(extra: Vec<hexcore::AppendItem>) -> SpecValidateFixture {
        let mut items = vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
            confirmed_premise(PREMISE, WORK_ITEM, false),
        ];
        items.extend(extra);
        SpecValidateFixture::with_workflow_and_items(None, items)
    }

    fn with_workflow(workflow: Option<&str>) -> SpecValidateFixture {
        SpecValidateFixture::with_workflow_and_items(
            workflow,
            vec![
                node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
                confirmed_premise(PREMISE, WORK_ITEM, false),
            ],
        )
    }

    fn with_workflow_and_items(
        workflow: Option<&str>,
        items: Vec<hexcore::AppendItem>,
    ) -> SpecValidateFixture {
        let project = Project::with_workflow(workflow);
        let scratch = TempDir::new().expect("scratch directory is created");
        let linked = scratch.path().join("wt");
        git_ok(
            project.dir(),
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                BRANCH,
                &linked.to_string_lossy(),
            ],
        );
        forge(&project, agent_author(), items);

        SpecValidateFixture {
            project,
            _scratch: scratch,
            linked,
        }
    }

    fn main_dir(&self) -> &Path {
        self.project.dir()
    }

    fn spec_dir(&self) -> PathBuf {
        self.main_dir().join(DEFAULT_SPECS).join(PART_DIR)
    }

    fn write(&self, name: &str, text: &str) {
        let dir = self.spec_dir();
        fs::create_dir_all(&dir).expect("spec dir is created");
        fs::write(dir.join(name), text).expect("spec file is written");
    }

    fn run_at(&self, cwd: &Path, args: &[&str], stdin: &str) -> (ExitCode, String, String) {
        run_cli_at(cwd, self.project.xdg(), false, args, stdin)
    }

    fn validate(&self) -> (ExitCode, String, String) {
        self.run_at(&self.linked, &["spec", "validate", WORK_ITEM], "")
    }

    fn validate_json(&self) -> (ExitCode, String, String) {
        self.run_at(
            &self.linked,
            &["--format", "json", "spec", "validate", WORK_ITEM],
            "",
        )
    }

    fn seed_oversized_parts(&self) {
        let payload = format!("{}\n", "a".repeat(65_535));
        for index in 1..=257 {
            self.write(&format!("part-{index:02}.md"), &payload);
        }
    }
}

fn confirmed_premise(id: &str, work_item: &str, late: bool) -> hexcore::AppendItem {
    let mut data = json!({
        "text": "The login rule.",
        "kind": "business",
        "work_item": work_item,
        "status": "confirmed",
        "confirmed_by": { "by": "person:ana", "question": "Adopt?", "answer": "Yes." },
    });
    if late {
        data["origin"] = json!("late");
    }

    node_item(id, "premise", data)
}

fn divergence_item(
    id: &str,
    work_item: &str,
    resolution: &str,
    amendment: Option<&str>,
) -> hexcore::AppendItem {
    divergence_with_source_ref(id, work_item, "CMP-001", resolution, amendment)
}

fn divergence_with_source_ref(
    id: &str,
    work_item: &str,
    source_ref: &str,
    resolution: &str,
    amendment: Option<&str>,
) -> hexcore::AppendItem {
    let mut data = json!({
        "source_ref": source_ref,
        "kind": "partial",
        "text": "Logs access.",
        "evidence": [{ "source": "docs", "summary": "Docs say so." }],
        "resolution": resolution,
        "work_item": work_item,
    });
    if let Some(amendment) = amendment {
        data["confirmed_by"] =
            json!({ "by": "person:ana", "question": "Approve?", "answer": "Yes." });
        data["amendment"] = json!(amendment);
    }

    node_item(id, "divergence", data)
}

fn valid_amendment(divergence: &str) -> String {
    format!(
        "## Divergence\n\n{divergence}\n\n## Corrections\n\n- EMD-001 CMP-001: authenticates user and logs access.\n\n## Reason\n\nSpec omitted logging.\n"
    )
}

fn assert_single_violation(
    result: (ExitCode, String, String),
    expected_path: &str,
    expected_rule: &str,
) {
    let (code, stdout, stderr) = result;
    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        format!(
            "✘ spec-invalid · the spec is invalid: 1 violation(s) shown, 0 omitted\n  - {expected_path} · {expected_rule} · the spec breaks the rule {expected_rule}\n"
        )
    );
}

#[test]
fn it_should_validate_a_valid_spec_with_sorted_parts_ignoring_unrelated_and_frozen_files() {
    let fixture = SpecValidateFixture::new();
    fixture.write(
        "part-02.md",
        "## Objective\n\nSecond part.\n\n## Applicable directives and premises\n\n- premises.login-rule\n\n## Behaviors\n\n- CMP-002: refreshes session.\n\n## Acceptance criteria\n\n- CA-002: expired session is rejected.\n\n## Out of scope\n\nSSO.\n",
    );
    fixture.write("part-01.md", VALID_PART);
    fixture.write("notes.md", "ignored\n");
    fixture.write(".frozen", "");

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "ok": true,
            "parts": ["part-01.md", "part-02.md"],
            "amendments": [],
        })
    );
}

#[test]
fn it_should_validate_a_valid_spec_from_the_main_directory() {
    let fixture = SpecValidateFixture::new();
    fixture.write("part-01.md", VALID_PART);

    let (code, stdout, stderr) = fixture.run_at(
        fixture.main_dir(),
        &["--format", "json", "spec", "validate", WORK_ITEM],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "ok": true,
            "parts": ["part-01.md"],
            "amendments": [],
        })
    );
}

#[test]
fn it_should_refuse_spec_validate_when_no_spec_folder_exists() {
    let fixture = SpecValidateFixture::new();

    let (code, stdout, stderr) = fixture.validate();

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "✘ spec-not-found · the work item has no spec folder with a part\n  - /work_item\n"
    );
}

#[test]
fn it_should_refuse_spec_validate_when_the_spec_folder_has_no_part() {
    let fixture = SpecValidateFixture::new();
    fixture.write("notes.md", "not a part\n");

    let (code, stdout, stderr) = fixture.validate();

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "✘ spec-not-found · the work item has no spec folder with a part\n  - /work_item\n"
    );
}

#[test]
fn it_should_refuse_spec_validate_when_a_part_is_a_directory() {
    let fixture = SpecValidateFixture::new();
    fs::create_dir_all(fixture.spec_dir().join("part-01.md")).expect("part dir is created");

    let (code, stdout, stderr) = fixture.validate();

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "✘ spec-store-unusable · a spec file cannot be read\n  - /work_item\n"
    );
}

#[test]
fn it_should_refuse_spec_validate_when_the_spec_folder_is_unreadable() {
    let fixture = SpecValidateFixture::new();
    fixture.write("part-01.md", VALID_PART);
    let _unreadable = Unreadable::new(&fixture.spec_dir());

    let (code, stdout, stderr) = fixture.validate();

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "✘ spec-store-unusable · the specs folder cannot be read\n  - /work_item\n"
    );
}

#[test]
fn it_should_refuse_spec_validate_when_the_work_item_has_two_spec_folders() {
    let fixture = SpecValidateFixture::new();
    fixture.write("part-01.md", VALID_PART);
    fs::create_dir_all(fixture.main_dir().join(DEFAULT_SPECS).join("wi-w1__other"))
        .expect("second folder is created");

    let (code, stdout, stderr) = fixture.validate();

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "✘ spec-store-unusable · the work item has more than one spec folder\n  - /work_item\n"
    );
}

#[test]
fn it_should_refuse_spec_validate_when_the_spec_folder_exceeds_sixteen_mib() {
    let fixture = SpecValidateFixture::new();
    fixture.seed_oversized_parts();

    let (code, stdout, stderr) = fixture.validate();

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "✘ spec-store-unusable · the spec folder is too large\n  - /work_item\n"
    );
}

#[test]
fn it_should_refuse_a_part_over_the_byte_limit_without_echoing_its_content() {
    let fixture = SpecValidateFixture::new();
    let canary = "SECRET-CANARY-VALUE";
    let huge = format!("{canary}{}\n", "a".repeat(66_000));
    fixture.write("part-01.md", &huge);

    let (code, stdout, stderr) = fixture.validate();

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "✘ spec-invalid · the spec is invalid: 1 violation(s) shown, 0 omitted\n  - part-01.md:1 · file-too-large · the spec breaks the rule file-too-large\n"
    );
    assert!(!stderr.contains(canary), "{stderr}");
}

#[test]
fn it_should_refuse_a_part_over_configured_max_lines_from_a_linked_worktree() {
    let fixture =
        SpecValidateFixture::with_workflow(Some("version = 1\n\n[specs]\nmax_lines = 10\n"));
    let part = format!("{}extra\n", VALID_PART);
    fixture.write("part-01.md", &part);

    let result = fixture.validate();

    assert_single_violation(result, "part-01.md:11", "file-too-long");
}

#[test]
fn it_should_refuse_a_part_with_sections_out_of_order() {
    let fixture = SpecValidateFixture::new();
    fixture.write(
        "part-01.md",
        "## Objective\n\nAllow login.\n\n## Behaviors\n\n- CMP-001: ok.\n\n## Applicable directives and premises\n\n- premises.login-rule\n\n## Acceptance criteria\n\n- CA-001: ok.\n\n## Out of scope\n\nLogout.\n",
    );

    let result = fixture.validate();

    assert_single_violation(result, "part-01.md:5", "sections-invalid");
}

#[test]
fn it_should_refuse_a_part_with_an_empty_section() {
    let fixture = SpecValidateFixture::new();
    fixture.write(
        "part-01.md",
        "## Objective\n\n## Applicable directives and premises\n\n- premises.login-rule\n\n## Behaviors\n\n- CMP-001: ok.\n\n## Acceptance criteria\n\n- CA-001: ok.\n\n## Out of scope\n\nLogout.\n",
    );

    let result = fixture.validate();

    assert_single_violation(result, "part-01.md:1", "section-empty");
}

#[test]
fn it_should_report_one_section_empty_per_section_for_a_spec_init_skeleton() {
    let fixture = SpecValidateFixture::new();
    fixture.write(
        "part-01.md",
        "## Objective\n\n## Applicable directives and premises\n\n## Behaviors\n\n## Acceptance criteria\n\n## Out of scope\n",
    );

    let (code, stdout, stderr) = fixture.run_at(
        &fixture.linked,
        &["--format", "json", "spec", "validate", WORK_ITEM],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "spec-invalid",
                "message": "the spec is invalid: 6 violation(s) shown, 0 omitted",
                "details": [
                    { "path": "part-01.md:1", "code": "section-empty", "message": "the spec breaks the rule section-empty" },
                    { "path": "part-01.md:3", "code": "section-empty", "message": "the spec breaks the rule section-empty" },
                    { "path": "part-01.md:3", "code": "business-premise-missing", "message": "the spec breaks the rule business-premise-missing" },
                    { "path": "part-01.md:5", "code": "section-empty", "message": "the spec breaks the rule section-empty" },
                    { "path": "part-01.md:7", "code": "section-empty", "message": "the spec breaks the rule section-empty" },
                    { "path": "part-01.md:9", "code": "section-empty", "message": "the spec breaks the rule section-empty" },
                ],
            }
        })
    );
}

#[test]
fn it_should_refuse_a_behaviors_section_with_prose_and_no_items() {
    let fixture = SpecValidateFixture::new();
    fixture.write(
        "part-01.md",
        "## Objective\n\nAllow login.\n\n## Applicable directives and premises\n\n- premises.login-rule\n\n## Behaviors\n\nJust prose.\n\n## Acceptance criteria\n\n- CA-001: ok.\n\n## Out of scope\n\nLogout.\n",
    );

    let result = fixture.validate();

    assert_single_violation(result, "part-01.md:9", "section-without-items");
}

#[test]
fn it_should_refuse_a_behavior_item_whose_id_is_not_cmp_three_digits() {
    let fixture = SpecValidateFixture::new();
    fixture.write(
        "part-01.md",
        "## Objective\n\nAllow login.\n\n## Applicable directives and premises\n\n- premises.login-rule\n\n## Behaviors\n\n- CMP-1: ok.\n\n## Acceptance criteria\n\n- CA-001: ok.\n\n## Out of scope\n\nLogout.\n",
    );

    let result = fixture.validate();

    assert_single_violation(result, "part-01.md:11", "item-id-invalid");
}

#[test]
fn it_should_refuse_a_cmp_id_repeated_across_parts() {
    let fixture = SpecValidateFixture::new();
    fixture.write("part-01.md", VALID_PART);
    fixture.write(
        "part-02.md",
        "## Objective\n\nMore.\n\n## Applicable directives and premises\n\n- premises.login-rule\n\n## Behaviors\n\n- CMP-001: duplicate.\n\n## Acceptance criteria\n\n- CA-002: ok.\n\n## Out of scope\n\nNone.\n",
    );

    let result = fixture.validate();

    assert_single_violation(result, "part-02.md:11", "item-id-duplicate");
}

#[test]
fn it_should_refuse_a_part_containing_a_configured_placeholder() {
    let fixture = SpecValidateFixture::new();
    fixture.write(
        "part-01.md",
        "## Objective\n\nAllow login.\n\n## Applicable directives and premises\n\n- premises.login-rule\n\n## Behaviors\n\n- CMP-001: TBD.\n\n## Acceptance criteria\n\n- CA-001: ok.\n\n## Out of scope\n\nLogout.\n",
    );

    let result = fixture.validate();

    assert_single_violation(result, "part-01.md:11", "placeholder-found");
}

#[test]
fn it_should_refuse_a_malformed_pending_marker() {
    let fixture = SpecValidateFixture::new();
    fixture.write(
        "part-01.md",
        "## Objective\n\nAllow login.\n\n## Applicable directives and premises\n\n- premises.login-rule\n\n## Behaviors\n\n- CMP-001: [PENDING: not-a-gap].\n\n## Acceptance criteria\n\n- CA-001: ok.\n\n## Out of scope\n\nLogout.\n",
    );

    let result = fixture.validate();

    assert_single_violation(result, "part-01.md:11", "pending-marker-invalid");
}

#[test]
fn it_should_refuse_a_pending_marker_for_an_open_gap() {
    let fixture = SpecValidateFixture::with_items(vec![node_item(
        GAP,
        "gap",
        json!({
            "question": "Which timeout?",
            "context": "Login timeout.",
            "work_item": WORK_ITEM,
            "kind": "business",
        }),
    )]);
    fixture.write(
        "part-01.md",
        "## Objective\n\nAllow login.\n\n## Applicable directives and premises\n\n- premises.login-rule\n\n## Behaviors\n\n- CMP-001: [PENDING: gaps.login-gap].\n\n## Acceptance criteria\n\n- CA-001: ok.\n\n## Out of scope\n\nLogout.\n",
    );

    let result = fixture.validate();

    assert_single_violation(result, "part-01.md:11", "pending-gap-unresolved");
}

#[test]
fn it_should_refuse_a_pending_marker_for_a_needs_human_gap() {
    let fixture = SpecValidateFixture::with_items(vec![
        node_item(
            "guidelines.g1",
            "guideline",
            json!({
                "text": "Guideline.",
                "kind": "architecture",
                "confirmed_by": { "by": "person:ana", "question": "Adopt?", "answer": "Yes." },
            }),
        ),
        node_item(
            GAP,
            "gap",
            json!({
                "question": "Which timeout?",
                "context": "Login timeout.",
                "work_item": WORK_ITEM,
                "kind": "technical",
            }),
        ),
        node_item(
            "premises.critic",
            "premise",
            json!({
                "text": "Critic.",
                "status": "confirmed",
                "kind": "technical",
                "work_item": WORK_ITEM,
                "confirmed_by": { "by": "critic", "question": "Which timeout?", "answer": "30s." },
            }),
        ),
        relation_item("answers", "premises.critic", GAP),
        relation_item("contradicts", "premises.critic", "guidelines.g1"),
    ]);
    fixture.write(
        "part-01.md",
        "## Objective\n\nAllow login.\n\n## Applicable directives and premises\n\n- premises.login-rule\n\n## Behaviors\n\n- CMP-001: [PENDING: gaps.login-gap].\n\n## Acceptance criteria\n\n- CA-001: ok.\n\n## Out of scope\n\nLogout.\n",
    );

    let result = fixture.validate();

    assert_single_violation(result, "part-01.md:11", "pending-gap-unresolved");
}

#[test]
fn it_should_refuse_a_cited_premise_that_is_not_in_the_graph() {
    let fixture = SpecValidateFixture::new();
    fixture.write(
        "part-01.md",
        "## Objective\n\nAllow login.\n\n## Applicable directives and premises\n\n- premises.login-rule\n- premises.unknown\n\n## Behaviors\n\n- CMP-001: ok.\n\n## Acceptance criteria\n\n- CA-001: ok.\n\n## Out of scope\n\nLogout.\n",
    );

    let result = fixture.validate();

    assert_single_violation(result, "part-01.md:8", "cited-id-unknown");
}

#[test]
fn it_should_refuse_a_cited_guideline_that_is_not_in_the_graph() {
    let fixture = SpecValidateFixture::new();
    fixture.write(
        "part-01.md",
        "## Objective\n\nAllow login.\n\n## Applicable directives and premises\n\n- premises.login-rule\n- guidelines.unknown\n\n## Behaviors\n\n- CMP-001: ok.\n\n## Acceptance criteria\n\n- CA-001: ok.\n\n## Out of scope\n\nLogout.\n",
    );

    let result = fixture.validate();

    assert_single_violation(result, "part-01.md:8", "cited-id-unknown");
}

#[test]
fn it_should_refuse_a_cited_premise_that_is_not_confirmed() {
    let fixture = SpecValidateFixture::with_items(vec![node_item(
        "premises.unconfirmed",
        "premise",
        json!({
            "text": "Unconfirmed.",
            "kind": "business",
            "work_item": WORK_ITEM,
            "status": "assumed",
        }),
    )]);
    fixture.write(
        "part-01.md",
        "## Objective\n\nAllow login.\n\n## Applicable directives and premises\n\n- premises.login-rule\n- premises.unconfirmed\n\n## Behaviors\n\n- CMP-001: ok.\n\n## Acceptance criteria\n\n- CA-001: ok.\n\n## Out of scope\n\nLogout.\n",
    );

    let result = fixture.validate();

    assert_single_violation(result, "part-01.md:8", "cited-id-unconfirmed");
}

#[test]
fn it_should_refuse_a_cited_guideline_that_is_not_confirmed() {
    let fixture = SpecValidateFixture::with_items(vec![node_item(
        "guidelines.unconfirmed",
        "guideline",
        json!({
            "text": "Unconfirmed.",
            "kind": "architecture",
        }),
    )]);
    fixture.write(
        "part-01.md",
        "## Objective\n\nAllow login.\n\n## Applicable directives and premises\n\n- premises.login-rule\n- guidelines.unconfirmed\n\n## Behaviors\n\n- CMP-001: ok.\n\n## Acceptance criteria\n\n- CA-001: ok.\n\n## Out of scope\n\nLogout.\n",
    );

    let result = fixture.validate();

    assert_single_violation(result, "part-01.md:8", "cited-id-unconfirmed");
}

#[test]
fn it_should_refuse_a_cited_premise_with_a_legacy_confirmation() {
    let fixture = SpecValidateFixture::with_items(vec![node_item(
        "premises.legacy-rule",
        "premise",
        json!({
            "text": "Legacy.",
            "kind": "technical",
            "work_item": WORK_ITEM,
            "status": "confirmed",
        }),
    )]);
    fixture.write(
        "part-01.md",
        "## Objective\n\nAllow login.\n\n## Applicable directives and premises\n\n- premises.login-rule\n- premises.legacy-rule\n\n## Behaviors\n\n- CMP-001: ok.\n\n## Acceptance criteria\n\n- CA-001: ok.\n\n## Out of scope\n\nLogout.\n",
    );

    let result = fixture.validate();

    assert_single_violation(result, "part-01.md:8", "cited-id-unconfirmed");
}

#[test]
fn it_should_refuse_a_cited_id_that_extends_a_confirmed_one() {
    let fixture = SpecValidateFixture::with_items(vec![node_item(
        "premises.login-rule-extra",
        "premise",
        json!({
            "text": "Extended id.",
            "kind": "business",
            "work_item": WORK_ITEM,
            "status": "assumed",
        }),
    )]);
    fixture.write(
        "part-01.md",
        "## Objective\n\nAllow login.\n\n## Applicable directives and premises\n\n- premises.login-rule\n- premises.login-rule-extra\n\n## Behaviors\n\n- CMP-001: ok.\n\n## Acceptance criteria\n\n- CA-001: ok.\n\n## Out of scope\n\nLogout.\n",
    );

    let result = fixture.validate();

    assert_single_violation(result, "part-01.md:8", "cited-id-unconfirmed");
}

#[test]
fn it_should_refuse_when_cite_business_premise_is_on_and_no_business_premise_is_cited() {
    let fixture = SpecValidateFixture::new();
    fixture.write(
        "part-01.md",
        "## Objective\n\nAllow login.\n\n## Applicable directives and premises\n\nNone.\n\n## Behaviors\n\n- CMP-001: ok.\n\n## Acceptance criteria\n\n- CA-001: ok.\n\n## Out of scope\n\nLogout.\n",
    );

    let result = fixture.validate();

    assert_single_violation(result, "part-01.md:5", "business-premise-missing");
}

#[test]
fn it_should_refuse_with_main_business_premise_missing_when_only_a_late_premise_is_cited() {
    let fixture = SpecValidateFixture::with_items(vec![confirmed_premise(
        "premises.late-rule",
        WORK_ITEM,
        true,
    )]);
    fixture.write(
        "part-01.md",
        "## Objective\n\nAllow login.\n\n## Applicable directives and premises\n\n- premises.late-rule\n\n## Behaviors\n\n- CMP-001: ok.\n\n## Acceptance criteria\n\n- CA-001: ok.\n\n## Out of scope\n\nLogout.\n",
    );

    let result = fixture.validate();

    assert_single_violation(result, "part-01.md:5", "main-business-premise-missing");
}

#[test]
fn it_should_pass_without_a_business_premise_when_cite_business_premise_is_off() {
    let fixture = SpecValidateFixture::with_workflow(Some(
        "version = 1\n\n[specs]\ncite_business_premise = false\n",
    ));
    fixture.write(
        "part-01.md",
        "## Objective\n\nAllow login.\n\n## Applicable directives and premises\n\nNone.\n\n## Behaviors\n\n- CMP-001: ok.\n\n## Acceptance criteria\n\n- CA-001: ok.\n\n## Out of scope\n\nLogout.\n",
    );

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "ok": true,
            "parts": ["part-01.md"],
            "amendments": [],
        })
    );
}

#[test]
fn it_should_accept_valid_parts_and_list_violations_of_a_pending_amendment() {
    let fixture = SpecValidateFixture::new();
    fixture.write("part-01.md", VALID_PART);
    fixture.write(
        "amendment-01.md",
        "## Divergence\n\ndivergences.missing\n\n## Corrections\n\n- EMD-001 CMP-001: updated.\n\n## Reason\n\nTBD.\n",
    );

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "ok": true,
            "parts": ["part-01.md"],
            "amendments": [{
                "name": "amendment-01.md",
                "state": "pending",
                "violations": [
                    { "path": "amendment-01.md:3", "code": "amendment-divergence-unknown" },
                    { "path": "amendment-01.md:11", "code": "placeholder-found" },
                ],
            }],
        })
    );
}

#[test]
fn it_should_refuse_when_an_approved_amendment_has_a_violation() {
    let fixture = SpecValidateFixture::with_items(vec![divergence_item(
        DIVERGENCE,
        WORK_ITEM,
        "spec-stale",
        Some("amendment-01"),
    )]);
    fixture.write("part-01.md", VALID_PART);
    fixture.write(
        "amendment-01.md",
        &format!(
            "## Divergence\n\n{DIVERGENCE}\n\n## Corrections\n\n- EMD-001 CMP-001: TBD.\n\n## Reason\n\nUpdated.\n"
        ),
    );

    let result = fixture.validate();

    assert_single_violation(result, "amendment-01.md:7", "placeholder-found");
}

#[test]
fn it_should_report_amendment_name_invalid_when_number_is_not_two_digits() {
    let fixture = SpecValidateFixture::new();
    fixture.write("part-01.md", VALID_PART);
    fixture.write("amendment-1.md", &valid_amendment(DIVERGENCE));

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "ok": true,
            "parts": ["part-01.md"],
            "amendments": [{
                "name": "amendment-1.md",
                "state": "pending",
                "violations": [
                    { "path": "amendment-1.md:1", "code": "amendment-name-invalid" },
                    { "path": "amendment-1.md:3", "code": "amendment-divergence-unknown" },
                ],
            }],
        })
    );
}

#[test]
fn it_should_allow_amendment_100_in_spec_lock_when_amendment_99_exists() {
    let fixture =
        SpecValidateFixture::with_items(vec![divergence_item(DIVERGENCE, WORK_ITEM, "open", None)]);
    fixture.write("part-01.md", VALID_PART);
    fixture.write("amendment-99.md", &valid_amendment(DIVERGENCE));
    let payload = json!({
        "tool_name": "Write",
        "tool_input": {
            "file_path": fixture.spec_dir().join("amendment-100.md").to_string_lossy()
        }
    });

    let (lock_code, lock_stdout, lock_stderr) = fixture.run_at(
        &fixture.linked,
        &["hook", "spec-lock"],
        &payload.to_string(),
    );

    assert_eq!(lock_code, ExitCode::SUCCESS);
    assert_eq!(lock_stdout, "");
    assert_eq!(lock_stderr, "");
}

#[test]
fn it_should_report_amendment_name_invalid_for_amendment_100_in_spec_validate() {
    let fixture =
        SpecValidateFixture::with_items(vec![divergence_item(DIVERGENCE, WORK_ITEM, "open", None)]);
    fixture.write("part-01.md", VALID_PART);
    fixture.write("amendment-100.md", &valid_amendment(DIVERGENCE));

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "ok": true,
            "parts": ["part-01.md"],
            "amendments": [{
                "name": "amendment-100.md",
                "state": "pending",
                "violations": [
                    { "path": "amendment-100.md:1", "code": "amendment-name-invalid" },
                ],
            }],
        })
    );
}

#[test]
fn it_should_report_amendment_number_duplicate_across_amendments() {
    let fixture =
        SpecValidateFixture::with_items(vec![divergence_item(DIVERGENCE, WORK_ITEM, "open", None)]);
    fixture.write("part-01.md", VALID_PART);
    fixture.write("amendment-01.md", &valid_amendment(DIVERGENCE));
    fixture.write(
        "emenda-01.md",
        &format!(
            "## Divergence\n\n{DIVERGENCE}\n\n## Corrections\n\n- EMD-002 CMP-001: second.\n\n## Reason\n\nSecond reason.\n"
        ),
    );

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "ok": true,
            "parts": ["part-01.md"],
            "amendments": [
                {
                    "name": "amendment-01.md",
                    "state": "pending",
                    "violations": [],
                },
                {
                    "name": "emenda-01.md",
                    "state": "pending",
                    "violations": [
                        { "path": "emenda-01.md:1", "code": "amendment-number-duplicate" },
                    ],
                },
            ],
        })
    );
}

#[test]
fn it_should_report_divergence_ref_invalid_when_divergence_section_has_no_id() {
    let fixture = SpecValidateFixture::new();
    fixture.write("part-01.md", VALID_PART);
    fixture.write(
        "amendment-01.md",
        "## Divergence\n\nNo divergence id.\n\n## Corrections\n\n- EMD-001 CMP-001: updated.\n\n## Reason\n\nReason.\n",
    );

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "ok": true,
            "parts": ["part-01.md"],
            "amendments": [{
                "name": "amendment-01.md",
                "state": "pending",
                "violations": [
                    { "path": "amendment-01.md:1", "code": "divergence-ref-invalid" },
                ],
            }],
        })
    );
}

#[test]
fn it_should_report_amendment_defines_item_when_amendment_defines_a_cmp() {
    let fixture =
        SpecValidateFixture::with_items(vec![divergence_item(DIVERGENCE, WORK_ITEM, "open", None)]);
    fixture.write("part-01.md", VALID_PART);
    fixture.write(
        "amendment-01.md",
        &format!(
            "## Divergence\n\n{DIVERGENCE}\n\n## Corrections\n\n- EMD-001 CMP-001: updated.\n- CMP-002: new item.\n\n## Reason\n\nReason.\n"
        ),
    );

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "ok": true,
            "parts": ["part-01.md"],
            "amendments": [{
                "name": "amendment-01.md",
                "state": "pending",
                "violations": [
                    { "path": "amendment-01.md:8", "code": "amendment-defines-item" },
                ],
            }],
        })
    );
}

#[test]
fn it_should_report_item_id_invalid_when_correction_item_is_not_emd_three_digits() {
    let fixture = SpecValidateFixture::with_items(vec![divergence_with_source_ref(
        DIVERGENCE, WORK_ITEM, PREMISE, "open", None,
    )]);
    fixture.write("part-01.md", VALID_PART);
    fixture.write(
        "amendment-01.md",
        &format!(
            "## Divergence\n\n{DIVERGENCE}\n\n## Corrections\n\n- EMD-1 CMP-001: updated.\n\n## Reason\n\nReason.\n"
        ),
    );

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "ok": true,
            "parts": ["part-01.md"],
            "amendments": [{
                "name": "amendment-01.md",
                "state": "pending",
                "violations": [
                    { "path": "amendment-01.md:7", "code": "item-id-invalid" },
                ],
            }],
        })
    );
}

#[test]
fn it_should_report_item_id_duplicate_when_emd_id_repeats_across_amendments() {
    let fixture =
        SpecValidateFixture::with_items(vec![divergence_item(DIVERGENCE, WORK_ITEM, "open", None)]);
    fixture.write("part-01.md", VALID_PART);
    fixture.write("amendment-01.md", &valid_amendment(DIVERGENCE));
    fixture.write("amendment-02.md", &valid_amendment(DIVERGENCE));

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "ok": true,
            "parts": ["part-01.md"],
            "amendments": [
                {
                    "name": "amendment-01.md",
                    "state": "pending",
                    "violations": [],
                },
                {
                    "name": "amendment-02.md",
                    "state": "pending",
                    "violations": [
                        { "path": "amendment-02.md:7", "code": "item-id-duplicate" },
                    ],
                },
            ],
        })
    );
}

#[test]
fn it_should_report_correction_invalid_when_emd_has_no_target_colon_value() {
    let fixture = SpecValidateFixture::with_items(vec![divergence_with_source_ref(
        DIVERGENCE, WORK_ITEM, PREMISE, "open", None,
    )]);
    fixture.write("part-01.md", VALID_PART);
    fixture.write(
        "amendment-01.md",
        &format!(
            "## Divergence\n\n{DIVERGENCE}\n\n## Corrections\n\n- EMD-001 missing colon\n\n## Reason\n\nReason.\n"
        ),
    );

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "ok": true,
            "parts": ["part-01.md"],
            "amendments": [{
                "name": "amendment-01.md",
                "state": "pending",
                "violations": [
                    { "path": "amendment-01.md:7", "code": "correction-invalid" },
                ],
            }],
        })
    );
}

#[test]
fn it_should_report_correction_target_unknown_for_missing_cmp() {
    let fixture = SpecValidateFixture::with_items(vec![divergence_with_source_ref(
        DIVERGENCE, WORK_ITEM, PREMISE, "open", None,
    )]);
    fixture.write("part-01.md", VALID_PART);
    fixture.write(
        "amendment-01.md",
        &format!(
            "## Divergence\n\n{DIVERGENCE}\n\n## Corrections\n\n- EMD-001 CMP-999: unknown.\n\n## Reason\n\nReason.\n"
        ),
    );

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "ok": true,
            "parts": ["part-01.md"],
            "amendments": [{
                "name": "amendment-01.md",
                "state": "pending",
                "violations": [
                    { "path": "amendment-01.md:7", "code": "correction-target-unknown" },
                ],
            }],
        })
    );
}

#[test]
fn it_should_report_correction_target_unknown_for_future_emd() {
    let fixture = SpecValidateFixture::with_items(vec![divergence_with_source_ref(
        DIVERGENCE, WORK_ITEM, PREMISE, "open", None,
    )]);
    fixture.write("part-01.md", VALID_PART);
    fixture.write(
        "amendment-01.md",
        &format!(
            "## Divergence\n\n{DIVERGENCE}\n\n## Corrections\n\n- EMD-001 EMD-002: future.\n\n## Reason\n\nReason.\n"
        ),
    );
    fixture.write(
        "amendment-02.md",
        &format!(
            "## Divergence\n\n{DIVERGENCE}\n\n## Corrections\n\n- EMD-002 CMP-001: later.\n\n## Reason\n\nReason.\n"
        ),
    );

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "ok": true,
            "parts": ["part-01.md"],
            "amendments": [
                {
                    "name": "amendment-01.md",
                    "state": "pending",
                    "violations": [
                        { "path": "amendment-01.md:7", "code": "correction-target-unknown" },
                    ],
                },
                {
                    "name": "amendment-02.md",
                    "state": "pending",
                    "violations": [],
                },
            ],
        })
    );
}

#[test]
fn it_should_report_amendment_divergence_unknown_when_absent_from_graph() {
    let fixture = SpecValidateFixture::new();
    fixture.write("part-01.md", VALID_PART);
    fixture.write("amendment-01.md", &valid_amendment("divergences.missing"));

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "ok": true,
            "parts": ["part-01.md"],
            "amendments": [{
                "name": "amendment-01.md",
                "state": "pending",
                "violations": [
                    { "path": "amendment-01.md:3", "code": "amendment-divergence-unknown" },
                ],
            }],
        })
    );
}

#[test]
fn it_should_report_amendment_divergence_foreign_when_from_another_work_item() {
    let fixture = SpecValidateFixture::with_items(vec![
        node_item(OTHER_WORK_ITEM, "work-item", work_item_data("Other")),
        divergence_item(DIVERGENCE, OTHER_WORK_ITEM, "open", None),
    ]);
    fixture.write("part-01.md", VALID_PART);
    fixture.write("amendment-01.md", &valid_amendment(DIVERGENCE));

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "ok": true,
            "parts": ["part-01.md"],
            "amendments": [{
                "name": "amendment-01.md",
                "state": "pending",
                "violations": [
                    { "path": "amendment-01.md:3", "code": "amendment-divergence-foreign" },
                ],
            }],
        })
    );
}

#[test]
fn it_should_report_amendment_divergence_closed_for_code_fixed_divergence() {
    let fixture = SpecValidateFixture::with_items(vec![divergence_item(
        DIVERGENCE,
        WORK_ITEM,
        "code-fixed",
        None,
    )]);
    fixture.write("part-01.md", VALID_PART);
    fixture.write("amendment-01.md", &valid_amendment(DIVERGENCE));

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "ok": true,
            "parts": ["part-01.md"],
            "amendments": [{
                "name": "amendment-01.md",
                "state": "pending",
                "violations": [
                    { "path": "amendment-01.md:3", "code": "amendment-divergence-closed" },
                ],
            }],
        })
    );
}

#[test]
fn it_should_report_amendment_divergence_closed_for_accepted_divergence() {
    let fixture = SpecValidateFixture::with_items(vec![divergence_item(
        DIVERGENCE, WORK_ITEM, "accepted", None,
    )]);
    fixture.write("part-01.md", VALID_PART);
    fixture.write("amendment-01.md", &valid_amendment(DIVERGENCE));

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "ok": true,
            "parts": ["part-01.md"],
            "amendments": [{
                "name": "amendment-01.md",
                "state": "pending",
                "violations": [
                    { "path": "amendment-01.md:3", "code": "amendment-divergence-closed" },
                ],
            }],
        })
    );
}

#[test]
fn it_should_report_amendment_correction_missing_when_emd_targets_another_item() {
    let fixture =
        SpecValidateFixture::with_items(vec![divergence_item(DIVERGENCE, WORK_ITEM, "open", None)]);
    fixture.write("part-01.md", VALID_PART);
    fixture.write(
        "amendment-01.md",
        &format!(
            "## Divergence\n\n{DIVERGENCE}\n\n## Corrections\n\n- EMD-001 CA-001: wrong target.\n\n## Reason\n\nReason.\n"
        ),
    );

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "ok": true,
            "parts": ["part-01.md"],
            "amendments": [{
                "name": "amendment-01.md",
                "state": "pending",
                "violations": [
                    { "path": "amendment-01.md:3", "code": "amendment-correction-missing" },
                ],
            }],
        })
    );
}

#[test]
fn it_should_refuse_spec_validate_when_workflow_tests_table_has_an_unknown_key() {
    let fixture =
        SpecValidateFixture::with_workflow(Some("version = 1\n\n[tests]\nsmoke = \"off\"\n"));
    fixture.write("part-01.md", VALID_PART);
    let expected_message = format!(
        "{}/.omhl/workflow.toml: tests.smoke is not a known key; use unit, integration, e2e or writing",
        fixture.main_dir().display()
    );

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "invalid-workflow-config",
                "message": expected_message,
                "details": [],
            }
        })
    );
}

fn division_work_item(title: &str, branch: &str, child_id: &str) -> serde_json::Value {
    let mut data = work_item_data(title);
    data["division"] = json!({
        "branch": branch,
        "children": [{
            "id": child_id,
            "title": "Child",
            "depends_on": [],
        }],
        "confirmed_by": {
            "by": "person:gabriel",
            "question": "Approve?",
            "answer": "ok",
        },
    });
    data
}

#[test]
fn it_should_satisfy_child_spec_validation_from_confirmed_grandparent_business_premise() {
    let fixture = SpecValidateFixture::with_workflow_and_items(
        None,
        vec![
            node_item(
                "work-items.gp",
                "work-item",
                division_work_item("Grandparent", "feat/wi-gp__root", "work-items.p"),
            ),
            node_item(
                "work-items.p",
                "work-item",
                division_work_item("Parent", "feat/wi-p__mid", WORK_ITEM),
            ),
            node_item(WORK_ITEM, "work-item", work_item_data("Child")),
            confirmed_premise(PREMISE, "work-items.gp", false),
        ],
    );
    fixture.write("part-01.md", VALID_PART);

    let (code, stdout, stderr) = fixture.validate_json();

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout)["ok"], json!(true), "{stdout}");
}

#[test]
fn it_should_reject_outside_chain_assumed_or_late_ancestor_premises_for_child_spec() {
    let cases = [
        ("outside chain", OTHER_WORK_ITEM, true, false),
        ("assumed on grandparent", "work-items.gp", false, false),
        ("late on grandparent", "work-items.gp", true, true),
    ];

    for (label, owner, confirmed, late) in cases {
        let mut premise_data = json!({
            "text": "Users have accounts",
            "kind": "business",
            "work_item": owner,
            "status": if confirmed { "confirmed" } else { "assumed" },
        });
        if confirmed {
            premise_data["confirmed_by"] = json!({
                "by": "person:gabriel",
                "question": "Confirmed?",
                "answer": "yes",
            });
        }
        if late {
            premise_data["origin"] = json!("late");
        }
        let fixture = SpecValidateFixture::with_workflow_and_items(
            None,
            vec![
                node_item(
                    "work-items.gp",
                    "work-item",
                    division_work_item("Grandparent", "feat/wi-gp__root", "work-items.p"),
                ),
                node_item(
                    "work-items.p",
                    "work-item",
                    division_work_item("Parent", "feat/wi-p__mid", WORK_ITEM),
                ),
                node_item(WORK_ITEM, "work-item", work_item_data("Child")),
                node_item(OTHER_WORK_ITEM, "work-item", work_item_data("Other")),
                node_item(PREMISE, "premise", premise_data),
            ],
        );
        fixture.write("part-01.md", VALID_PART);

        let (code, stdout, stderr) = fixture.validate_json();

        assert_eq!(code, ExitCode::from(1), "case: {label}");
        assert_eq!(stdout, "", "case: {label}");
        assert_eq!(
            json_line(&stderr)["error"]["code"],
            json!("spec-invalid"),
            "case: {label}: {stderr}"
        );
    }
}
