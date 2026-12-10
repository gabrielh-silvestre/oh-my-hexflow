//! As regras de teste nativas do plugin e os prompts que apontam para elas.

use crate::support;

use std::fs;

use omhl::app::TEST_ROLE_NAMES;
use omhl::workflow::config::TEST_KEYS;
use support::repo_checks::repo_root;

const RULES_DIR: &str = "plugin/skills/test-guidelines";
const RULES_POINTER: &str = "the `# Test rule: <level>` sections injected at start";
const CLASSIFY_BY_WHAT_IT_EXERCISES: &str =
    "Classify a test by what it exercises, not by its folder";

fn read(relative: &str) -> String {
    fs::read_to_string(repo_root().join(relative))
        .unwrap_or_else(|error| panic!("{relative} is readable: {error}"))
}

fn rule(level: &str) -> String {
    read(&format!("{RULES_DIR}/{level}.md"))
}

fn agent(role: &str) -> String {
    read(&format!("plugin/agents/{role}.md"))
}

fn assert_holds(text: &str, clauses: &[&str]) {
    for clause in clauses {
        assert!(text.contains(clause), "missing {clause:?} in:\n{text}");
    }
}

// Os textos nativos (CMP-001, CA-001)

#[test]
fn it_should_ship_one_rule_text_per_level_headed_by_its_level() {
    let headings: Vec<String> = TEST_KEYS
        .iter()
        .map(|level| rule(level).lines().next().unwrap_or_default().to_owned())
        .collect();

    assert_eq!(
        headings,
        TEST_KEYS.map(|level| format!("# Test rule: {level}"))
    );
}

#[test]
fn it_should_keep_the_rule_texts_out_of_the_skill_loader() {
    let skill = repo_root().join(RULES_DIR).join("SKILL.md");

    let exists = skill.exists();

    assert!(!exists, "{} must not exist", skill.display());
}

#[test]
fn it_should_state_the_critical_spot_criteria_in_the_unit_rule() {
    let text = rule("unit");

    assert_holds(
        &text,
        &[
            "A unit test exists only for a critical spot.",
            "logic with many branches or edge cases that integration tests cannot reach cheaply",
            "money, security or data loss",
            "the exact spot of a fixed bug",
            "a spot that changes often in the repository history",
            "A project may declare other critical spots in its instructions",
        ],
    );
}

#[test]
fn it_should_judge_change_frequency_from_history_without_a_numeric_threshold() {
    let text = rule("unit");

    assert_holds(
        &text,
        &[
            "read in the repository history",
            "there is no fixed numeric threshold",
        ],
    );
}

#[test]
fn it_should_state_one_integration_test_per_behavior_with_doubles_for_outside_services() {
    let text = rule("integration");

    assert_holds(
        &text,
        &[
            "Each behavior of the spec (each CMP, derived from the premises) has at least one integration test",
            "the happy path and each failure path the spec declares",
            "is replaced by a test double",
            "the SQLite database are part of the environment and are used for real",
        ],
    );
}

#[test]
fn it_should_state_journeys_through_the_real_entry_point_in_the_e2e_rule() {
    let text = rule("e2e");

    assert_holds(
        &text,
        &[
            "goes through the system's real entry point",
            "a journey that chains several behaviors of the spec",
            "lock the behavior against regression",
            "only a third-party service outside the project's control is replaced",
        ],
    );
}

#[test]
fn it_should_state_the_writing_rules() {
    let text = rule("writing");

    assert_holds(
        &text,
        &[
            "Each test checks one behavior only",
            "\"it should <behavior>\"",
            "three blocks separated by a blank line (arrange, act, assert)",
            "without digging a value out of a mock or object",
            "3 or more real repetitions",
            "only explains the why",
        ],
    );
}

#[test]
fn it_should_classify_tests_by_what_they_exercise_in_every_level_rule() {
    let texts: Vec<String> = TEST_KEYS
        .into_iter()
        .filter(|key| *key != "writing")
        .map(rule)
        .collect();

    for text in &texts {
        assert_holds(text, &[CLASSIFY_BY_WHAT_IT_EXERCISES]);
    }
}

#[test]
fn it_should_name_no_outside_skill_in_any_rule_text() {
    let texts: Vec<String> = TEST_KEYS.map(rule).to_vec();

    for text in &texts {
        assert!(
            !text.contains("test-standards"),
            "outside skill in:\n{text}"
        );
    }
}

// Os prompts e as visões de papel (CMP-004 a CMP-006, CA-005)

#[test]
fn it_should_tell_the_planner_to_write_the_test_plan_inside_the_spec_items() {
    let text = agent("planner");

    assert_holds(
        &text,
        &[
            RULES_POINTER,
            "in each `CMP-###`, the expected integration test in PO-level language",
            "the critical spots that get a unit test, each with the criterion that makes it critical",
            "Add no new section.",
            "For each variant and each limit an acceptance criterion names, follow the interface-case rule in the role-planner skill.",
        ],
    );
}

#[test]
fn it_should_point_the_planner_deliberate_test_plan_to_the_injected_rules() {
    let text = agent("planner");

    assert_holds(
        &text,
        &[
            "expanded test plan that follows the test rules injected at start",
            "plus observability as a separate item",
        ],
    );
}

#[test]
fn it_should_drop_the_old_level_list_from_the_planner_and_critic_prompts() {
    let texts: Vec<String> = ["planner", "critic"].map(agent).to_vec();

    for text in &texts {
        assert!(
            !text.contains("unit/integration/e2e"),
            "old list in:\n{text}"
        );
        assert!(
            !text.contains("(unit, integration, e2e)"),
            "old list in:\n{text}"
        );
    }
}

#[test]
fn it_should_tell_the_critic_to_reject_a_spec_without_the_test_plan() {
    let text = agent("critic");

    assert_holds(
        &text,
        &[
            "REJECT a spec that lacks the test plan of the test levels that are on",
            "the expected integration test in each `CMP-###`",
        ],
    );
}

#[test]
fn it_should_tell_the_critic_that_a_project_guideline_wins_over_a_native_rule() {
    let text = agent("critic");

    assert_holds(
        &text,
        &["When a project guideline conflicts with a native test rule, the project guideline wins"],
    );
}

#[test]
fn it_should_tell_the_code_reviewer_to_judge_only_the_tests_the_diff_touches() {
    let text = agent("code-reviewer");

    assert_holds(
        &text,
        &[
            "judge only the tests that the work item diff against its base adds or touches inside their body",
            CLASSIFY_BY_WHAT_IT_EXERCISES,
        ],
    );
}

#[test]
fn it_should_tell_the_code_reviewer_to_record_test_findings_as_open_divergences() {
    let text = agent("code-reviewer");

    assert_holds(
        &text,
        &[
            "Flag a missing test, a unit test outside a critical spot and a breach of the writing rules.",
            "Record each test finding as a `divergence` with `resolution` `open`",
            "the spec item (`CMP-###` or `CA-###`) or the native test rule",
        ],
    );
}

#[test]
fn it_should_replace_the_old_coverage_line_of_the_code_reviewer() {
    let text = agent("code-reviewer");

    assert!(!text.contains("Evaluate test coverage adequacy (unit, integration, e2e)"));
    assert_holds(
        &text,
        &["Evaluate the tests against the test rules injected at start"],
    );
}

#[test]
fn it_should_point_every_test_role_view_to_the_injected_rules() {
    let views: Vec<String> = TEST_ROLE_NAMES
        .map(|role| read(&format!("plugin/skills/role-{role}/SKILL.md")))
        .to_vec();

    for view in &views {
        assert_holds(
            view,
            &[&format!(
                "For the test levels that are on ({RULES_POINTER}):"
            )],
        );
    }
}

#[test]
fn it_should_own_the_interface_case_rule_in_the_role_planner_skill() {
    let text = read("plugin/skills/role-planner/SKILL.md");

    assert_holds(
        &text,
        &[
            "is its own case at the outermost execution level that is on in the test rules injected at start: e2e, then integration, then unit; `writing` never hosts a case.",
            "A limit case crosses the real limit, never a double or a lowered limit.",
            "unit takes it only at a critical spot under the unit rule",
        ],
    );
}
