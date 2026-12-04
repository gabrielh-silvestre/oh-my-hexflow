use crate::app::TEST_ROLE_NAMES;
use crate::app::agent_role::PLUGIN_PREFIX;
use crate::workflow::config::{TEST_KEYS, TestRule, TestsConfig};

use super::selected_test_keys;

fn keys(agent_type: Option<&str>, tests: &TestsConfig) -> Vec<&'static str> {
    selected_test_keys(agent_type, tests)
        .into_iter()
        .map(|(key, _)| key)
        .collect()
}

#[test]
fn it_should_select_the_four_levels_in_order_for_each_test_role_by_default() {
    let tests = TestsConfig::default();

    let selected: Vec<_> = TEST_ROLE_NAMES
        .iter()
        .map(|name| keys(Some(&format!("{PLUGIN_PREFIX}{name}")), &tests))
        .collect();

    assert_eq!(selected, vec![TEST_KEYS.to_vec(); TEST_ROLE_NAMES.len()]);
}

#[test]
fn it_should_leave_out_each_level_turned_off_for_each_test_role() {
    let off = |level: &str| {
        let rule = |key: &str| {
            if key == level {
                TestRule::Off
            } else {
                TestRule::Native
            }
        };
        TestsConfig {
            unit: rule("unit"),
            integration: rule("integration"),
            e2e: rule("e2e"),
            writing: rule("writing"),
        }
    };

    let roles: Vec<String> = TEST_ROLE_NAMES
        .iter()
        .map(|name| format!("{PLUGIN_PREFIX}{name}"))
        .collect();

    let leaked: Vec<(&str, &str)> = roles
        .iter()
        .flat_map(|role| TEST_KEYS.iter().map(move |level| (role.as_str(), *level)))
        .filter(|(role, level)| {
            let tests = off(level);
            let selected = keys(Some(role), &tests);
            selected.contains(level) || selected.len() != 3
        })
        .collect();

    assert_eq!(leaked, Vec::<(&str, &str)>::new());
}

#[test]
fn it_should_pass_a_project_replacement_with_its_level() {
    let tests = TestsConfig {
        e2e: TestRule::Project(".omhl/tests/e2e.md".to_owned()),
        ..TestsConfig::default()
    };

    let selected = selected_test_keys(Some("oh-my-hexflow:code-reviewer"), &tests);

    assert_eq!(
        selected,
        vec![
            ("unit", &TestRule::Native),
            ("integration", &TestRule::Native),
            ("e2e", &TestRule::Project(".omhl/tests/e2e.md".to_owned())),
            ("writing", &TestRule::Native),
        ]
    );
}

#[test]
fn it_should_select_nothing_when_every_level_is_off() {
    let tests = TestsConfig {
        unit: TestRule::Off,
        integration: TestRule::Off,
        e2e: TestRule::Off,
        writing: TestRule::Off,
    };

    let selected = keys(Some("oh-my-hexflow:critic"), &tests);

    assert!(selected.is_empty());
}

#[test]
fn it_should_select_nothing_for_an_agent_that_does_not_write_or_review_tests() {
    let tests = TestsConfig::default();

    let selected: Vec<_> = [
        None,
        Some("oh-my-hexflow:analyst"),
        Some("oh-my-hexflow:architect"),
        Some("oh-my-hexflow:verifier"),
        Some("oh-my-hexflow:security-reviewer"),
    ]
    .map(|agent_type| keys(agent_type, &tests))
    .into();

    assert_eq!(selected, vec![Vec::<&str>::new(); 5]);
}

#[test]
fn it_should_select_nothing_for_a_bare_role_name() {
    let tests = TestsConfig::default();

    let selected: Vec<_> = TEST_ROLE_NAMES
        .map(|agent_type| keys(Some(agent_type), &tests))
        .into();

    assert_eq!(selected, vec![Vec::<&str>::new(); 3]);
}

#[test]
fn it_should_select_nothing_for_a_role_of_another_plugin() {
    let tests = TestsConfig::default();

    let selected: Vec<_> = [
        "oh-my-claudecode:critic",
        "other:planner",
        "oh-my-hexflow-fork:code-reviewer",
        "oh-my-hexflow:critic-extra",
    ]
    .map(|agent_type| keys(Some(agent_type), &tests))
    .into();

    assert_eq!(selected, vec![Vec::<&str>::new(); 4]);
}
