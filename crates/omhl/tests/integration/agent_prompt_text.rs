use std::path::Path;
use std::process::ExitCode;

use crate::support;
use serde_json::json;
use support::agent_examples::fenced_omhl_commands;
use support::hook::{bash_call, json_line};
use support::inproc::{hook_env, run_cli_with_env};
use support::repo_checks::repo_root;

fn allowed_fenced_commands(role: &str, plugin_root: &Path, commands: &[String]) -> Vec<String> {
    let agent_type = format!("oh-my-hexflow:{role}");
    let mut allowed = Vec::new();

    for command in commands {
        let stdin = bash_call(command, Some(&agent_type));
        let mut env = hook_env();
        env.plugin_root = Some(plugin_root.as_os_str());
        let (code, stdout, stderr) =
            run_cli_with_env(plugin_root, &env, &["hook", "agent-role"], &stdin);

        let decision = json_line(&stdout)["hookSpecificOutput"].clone();
        let expected = json!({
            "hookEventName": "PreToolUse",
            "permissionDecision": "allow",
            "permissionDecisionReason": format!("the command is inside the omhl:{role} matrix"),
            "updatedInput": {
                "command": format!("OMHL_ROLE=omhl:{role} {command}"),
            },
        });
        if code == ExitCode::SUCCESS && stderr.is_empty() && decision == expected {
            allowed.push(command.clone());
        }
    }

    allowed
}

#[test]
fn it_should_allow_every_fenced_command_of_the_analyst_through_the_agent_role_hook() {
    let plugin_root = repo_root().join("plugin");
    let commands = fenced_omhl_commands("analyst");

    let allowed = allowed_fenced_commands("analyst", &plugin_root, &commands);

    assert!(!commands.is_empty());
    assert_eq!(allowed, commands);
}

#[test]
fn it_should_allow_every_fenced_command_of_the_architect_through_the_agent_role_hook() {
    let plugin_root = repo_root().join("plugin");
    let commands = fenced_omhl_commands("architect");

    let allowed = allowed_fenced_commands("architect", &plugin_root, &commands);

    assert!(!commands.is_empty());
    assert_eq!(allowed, commands);
}

#[test]
fn it_should_allow_every_fenced_command_of_the_code_reviewer_through_the_agent_role_hook() {
    let plugin_root = repo_root().join("plugin");
    let commands = fenced_omhl_commands("code-reviewer");

    let allowed = allowed_fenced_commands("code-reviewer", &plugin_root, &commands);

    assert!(!commands.is_empty());
    assert_eq!(allowed, commands);
}

#[test]
fn it_should_allow_every_fenced_command_of_the_security_reviewer_through_the_agent_role_hook() {
    let plugin_root = repo_root().join("plugin");
    let commands = fenced_omhl_commands("security-reviewer");

    let allowed = allowed_fenced_commands("security-reviewer", &plugin_root, &commands);

    assert!(!commands.is_empty());
    assert_eq!(allowed, commands);
}

#[test]
fn it_should_allow_every_fenced_command_of_the_critic_through_the_agent_role_hook() {
    let plugin_root = repo_root().join("plugin");
    let commands = fenced_omhl_commands("critic");

    let allowed = allowed_fenced_commands("critic", &plugin_root, &commands);

    assert!(!commands.is_empty());
    assert_eq!(allowed, commands);
}

#[test]
fn it_should_allow_every_fenced_command_of_the_verifier_through_the_agent_role_hook() {
    let plugin_root = repo_root().join("plugin");
    let commands = fenced_omhl_commands("verifier");

    let allowed = allowed_fenced_commands("verifier", &plugin_root, &commands);

    assert!(!commands.is_empty());
    assert_eq!(allowed, commands);
}
