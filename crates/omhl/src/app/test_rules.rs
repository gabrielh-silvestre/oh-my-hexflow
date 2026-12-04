use std::path::Path;

use super::agent_role::PLUGIN_PREFIX;
use crate::ports::files::read_regular_utf8;
use crate::ports::workflow::{contained_rule_path, policy_dir, read_workflow};
use crate::project::layout::EXT_FILE_MAX_BYTES;
use crate::workflow::config::{TestRule, TestsConfig};

pub const TEST_ROLE_NAMES: [&str; 3] = ["planner", "critic", "code-reviewer"];

fn is_test_role(agent_type: Option<&str>) -> bool {
    agent_type
        .and_then(|agent_type| agent_type.strip_prefix(PLUGIN_PREFIX))
        .is_some_and(|role| TEST_ROLE_NAMES.contains(&role))
}

fn selected_test_keys<'a>(
    agent_type: Option<&str>,
    tests: &'a TestsConfig,
) -> Vec<(&'static str, &'a TestRule)> {
    if !is_test_role(agent_type) {
        return Vec::new();
    }
    tests
        .rules()
        .into_iter()
        .filter(|(_, rule)| **rule != TestRule::Off)
        .collect()
}

/// Um papel sem regra de teste sai antes de ler o `workflow.toml`, então nunca recebe aviso.
pub fn test_rule_parts(
    agent_type: Option<&str>,
    project: Option<&Path>,
    plugin_root: Option<&Path>,
) -> Vec<String> {
    if !is_test_role(agent_type) {
        return Vec::new();
    }
    // A política vem do diretório principal, como nos comandos: a cópia do branch ou um subdiretório não desliga regras.
    let main_dir = project.map(policy_dir);
    let project = main_dir.as_deref();
    let mut warnings = Vec::new();
    let tests = match project.map(read_workflow) {
        Some(Ok(config)) => config.tests,
        Some(Err(error)) => {
            warnings.push(format!(
                "Warning: .omhl/workflow.toml could not be read ({}); the native test rules apply.",
                error.message
            ));
            TestsConfig::default()
        }
        None => TestsConfig::default(),
    };
    let mut texts = Vec::new();
    let mut native_failure = None;
    for (key, rule) in selected_test_keys(agent_type, &tests) {
        let replacement = match (rule, project) {
            (TestRule::Project(file), Some(project)) => {
                let text = contained_rule_path(project, file)
                    .and_then(|path| read_regular_utf8(&path, EXT_FILE_MAX_BYTES).ok());
                if text.is_none() {
                    warnings.push(format!(
                        "Warning: the test rule file {file} of tests.{key} could not be read; the native {key} rule applies."
                    ));
                }
                text
            }
            _ => None,
        };
        match replacement.map_or_else(|| native_test_text(plugin_root, key), Ok) {
            Ok(text) => texts.push(text.trim_end().to_owned()),
            Err(reason) => {
                native_failure.get_or_insert(reason);
            }
        }
    }
    if let Some(reason) = native_failure {
        warnings.push(format!(
            "Warning: the plugin test rules could not be loaded ({reason})."
        ));
    }
    texts.extend(warnings);

    texts
}

/// `key` vem de `TestsConfig::rules`, então não vira caminho solto.
fn native_test_text(plugin_root: Option<&Path>, key: &'static str) -> Result<String, String> {
    let root = plugin_root.ok_or("CLAUDE_PLUGIN_ROOT is not set")?;
    let path = root
        .join("skills")
        .join("test-guidelines")
        .join(format!("{key}.md"));

    read_regular_utf8(&path, EXT_FILE_MAX_BYTES)
        .map_err(|code| format!("cannot read {}: {code}", path.display()))
}

#[cfg(test)]
mod tests;
