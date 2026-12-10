use std::fs;
use std::path::PathBuf;

use super::fences::{FenceLine, lines_by_fence};
use super::repo_checks::repo_root;

pub fn agent_file(role: &str) -> PathBuf {
    repo_root().join(format!("plugin/agents/{role}.md"))
}

/// Each fenced block in the agent prompt whose first line starts with `omhl`.
pub fn fenced_omhl_commands(role: &str) -> Vec<String> {
    let file = fs::read_to_string(agent_file(role)).expect("the agent file is readable");
    let mut commands = Vec::new();
    let mut block: Vec<&str> = Vec::new();

    for (place, line) in lines_by_fence(&file) {
        match place {
            FenceLine::Open => block.clear(),
            FenceLine::Inside => block.push(line),
            FenceLine::Close => {
                if block.first().is_some_and(|first| first.starts_with("omhl")) {
                    commands.push(block.join("\n"));
                }
            }
            FenceLine::Outside => {}
        }
    }

    commands
}
