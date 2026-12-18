use std::fs;
use std::path::Path;
use std::process::ExitCode;

use crate::support;
use serde_json::{Value, json};
use support::hook::{bash_call, bash_call_with, json_line, pre_tool_use};
use support::inproc::{hook_env, run_cli_with_env};
use tempfile::TempDir;

const ROLE_ASSIGNMENT_REASON: &str =
    "OMHL_ROLE is set by the plugin hook only; do not assign it in a command";
const OWNER_OVERRIDE_REASON: &str =
    "--owner-override is for the owner, outside Claude Code; do not pass it in a command";
const ROLE_PREFIX_UNREACHABLE_REASON: &str = "start the command with omhl (after spaces or env/timeout/time only): no comment, blank line, redirection, `!` or control keyword before it";
const COMMAND_UNREADABLE_REASON: &str = "the command has an unclosed quote or heredoc, is too long or nests too deeply, and mentions omhl; fix the command";

fn run_agent_role(plugin_root: Option<&Path>, stdin: &str) -> (ExitCode, String, String) {
    let mut env = hook_env();
    env.plugin_root = plugin_root.map(Path::as_os_str);

    run_cli_with_env(Path::new("/"), &env, &["hook", "agent-role"], stdin)
}

fn assert_denied(plugin: Option<&Path>, stdin: &str, code: &str, reason: &str) {
    let (exit_code, stdout, stderr) = run_agent_role(plugin, stdin);

    assert_eq!(exit_code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), deny_output(code, reason));
}

fn assert_allowed(plugin: Option<&Path>, stdin: &str) {
    let (exit_code, stdout, stderr) = run_agent_role(plugin, stdin);

    assert_eq!(exit_code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

fn deny_output(code: &str, reason: &str) -> Value {
    json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": format!("{code}: {reason}"),
        }
    })
}

fn allow_output(reason: &str, updated_input: &Value) -> Value {
    json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "allow",
            "permissionDecisionReason": reason,
            "updatedInput": updated_input,
        }
    })
}

fn plugin_with_critic_matrix(body: &str) -> TempDir {
    let root = TempDir::new().expect("plugin root is created");
    let agents = root.path().join("agents");
    fs::create_dir_all(&agents).expect("agents dir is created");
    fs::write(agents.join("critic.md"), body).expect("agent file is written");

    root
}

fn critic_plugin() -> TempDir {
    plugin_with_critic_matrix("---\nname: critic\nomhl-allow:\n  commands: [list, get]\n---\n")
}

#[test]
fn it_should_deny_an_agent_call_to_a_plugin_agent_with_a_name() {
    let stdin = pre_tool_use(
        "Agent",
        None,
        &json!({
            "subagent_type": "oh-my-hexflow:critic",
            "name": "worker-1",
            "prompt": "do work",
        }),
    );

    assert_denied(
        None,
        &stdin,
        "agent-named",
        "a plugin agent called with `name` does not preload its skills; repeat the call without `name`",
    );
}

#[test]
fn it_should_deny_a_task_call_to_a_plugin_agent_with_a_name() {
    let stdin = pre_tool_use(
        "Task",
        None,
        &json!({
            "subagent_type": "oh-my-hexflow:critic",
            "name": "reviewer",
            "prompt": "review",
        }),
    );

    assert_denied(
        None,
        &stdin,
        "agent-named",
        "a plugin agent called with `name` does not preload its skills; repeat the call without `name`",
    );
}

#[test]
fn it_should_allow_an_agent_call_to_a_plugin_agent_without_name() {
    let stdin = pre_tool_use(
        "Agent",
        None,
        &json!({
            "subagent_type": "oh-my-hexflow:critic",
            "prompt": "do work",
        }),
    );

    assert_allowed(None, &stdin);
}

#[test]
fn it_should_allow_a_task_call_to_a_plugin_agent_without_name() {
    let stdin = pre_tool_use(
        "Task",
        None,
        &json!({
            "subagent_type": "oh-my-hexflow:critic",
            "prompt": "do work",
        }),
    );

    assert_allowed(None, &stdin);
}

#[test]
fn it_should_allow_a_named_agent_call_to_another_plugin() {
    let stdin = pre_tool_use(
        "Agent",
        None,
        &json!({
            "subagent_type": "other-plugin:helper",
            "name": "helper-1",
            "prompt": "help",
        }),
    );

    assert_allowed(None, &stdin);
}

#[test]
fn it_should_deny_assigning_omhl_role_as_a_prefix() {
    let stdin = bash_call("OMHL_ROLE=omhl:owner omhl list", None);

    assert_denied(None, &stdin, "role-assignment", ROLE_ASSIGNMENT_REASON);
}

#[test]
fn it_should_deny_assigning_omhl_role_through_export() {
    let stdin = bash_call("export OMHL_ROLE=omhl:owner", None);

    assert_denied(None, &stdin, "role-assignment", ROLE_ASSIGNMENT_REASON);
}

#[test]
fn it_should_deny_unsetting_omhl_role_via_env_u() {
    let stdin = bash_call("env -u OMHL_ROLE omhl list", None);

    assert_denied(
        None,
        &stdin,
        "role-unset",
        "OMHL_ROLE is set by the plugin hook only; do not unset it in a command",
    );
}

#[test]
fn it_should_allow_reading_omhl_role_with_declare_p() {
    let stdin = bash_call("declare -p OMHL_ROLE", None);

    assert_allowed(None, &stdin);
}

#[test]
fn it_should_allow_exec_cl_unset_omhl_role() {
    let stdin = bash_call("exec -cl unset OMHL_ROLE", None);

    assert_allowed(None, &stdin);
}

#[test]
fn it_should_deny_owner_override_in_the_main_session() {
    let stdin = bash_call("omhl load --owner-override", None);

    assert_denied(None, &stdin, "owner-override", OWNER_OVERRIDE_REASON);
}

#[test]
fn it_should_deny_owner_override_in_a_ported_role() {
    let plugin = critic_plugin();
    let stdin = bash_call("omhl append --owner-override", Some("oh-my-hexflow:critic"));

    assert_denied(
        Some(plugin.path()),
        &stdin,
        "owner-override",
        OWNER_OVERRIDE_REASON,
    );
}

#[test]
fn it_should_deny_owner_override_wrapped_in_bash_c() {
    let stdin = bash_call("bash -c 'omhl load --owner-override'", None);

    assert_denied(None, &stdin, "owner-override", OWNER_OVERRIDE_REASON);
}

#[test]
fn it_should_deny_owner_override_wrapped_in_bash_c_two_levels_deep() {
    let stdin = bash_call("bash -c \"bash -c 'omhl load --owner-override'\"", None);

    assert_denied(None, &stdin, "owner-override", OWNER_OVERRIDE_REASON);
}

#[test]
fn it_should_deny_owner_override_wrapped_in_bash_c_three_levels_deep() {
    let stdin = bash_call(
        "bash -c \"bash -c \\\"bash -c 'omhl load --owner-override'\\\"\"",
        None,
    );

    assert_denied(None, &stdin, "owner-override", OWNER_OVERRIDE_REASON);
}

#[test]
fn it_should_deny_owner_override_when_the_role_has_no_agent_file() {
    let plugin = TempDir::new().expect("plugin root is created");
    let stdin = bash_call("omhl load --owner-override", Some("oh-my-hexflow:ghost"));

    assert_denied(
        Some(plugin.path()),
        &stdin,
        "owner-override",
        OWNER_OVERRIDE_REASON,
    );
}

#[test]
fn it_should_allow_a_main_session_command_without_role_change_or_override() {
    let stdin = bash_call("omhl load", None);

    assert_allowed(None, &stdin);
}

#[test]
fn it_should_allow_another_plugin_agent_command_without_role_change_or_override() {
    let stdin = bash_call("omhl load", Some("other-plugin:critic"));

    assert_allowed(None, &stdin);
}

#[test]
fn it_should_allow_a_ported_agent_command_that_does_not_run_omhl() {
    let plugin = critic_plugin();
    let stdin = bash_call("cargo test", Some("oh-my-hexflow:critic"));

    assert_allowed(Some(plugin.path()), &stdin);
}

#[test]
fn it_should_deny_heredoc_substitution_mentioning_omhl_for_a_ported_agent() {
    let plugin = critic_plugin();
    let stdin = bash_call("cat <<EOF\n$(omhl list)\nEOF", Some("oh-my-hexflow:critic"));

    assert_denied(
        Some(plugin.path()),
        &stdin,
        "heredoc-substitution",
        "the heredoc body runs $( ) or backticks; quote the terminator (<<'EOF') so the body stays text",
    );
}

#[test]
fn it_should_deny_heredoc_backtick_substitution_mentioning_omhl_for_a_ported_agent() {
    let plugin = critic_plugin();
    let stdin = bash_call("cat <<EOF\n`omhl list`\nEOF", Some("oh-my-hexflow:critic"));

    assert_denied(
        Some(plugin.path()),
        &stdin,
        "heredoc-substitution",
        "the heredoc body runs $( ) or backticks; quote the terminator (<<'EOF') so the body stays text",
    );
}

#[test]
fn it_should_deny_an_unreadable_command_mentioning_omhl_for_a_ported_agent() {
    let plugin = critic_plugin();
    let stdin = bash_call("omhl list 'unclosed", Some("oh-my-hexflow:critic"));

    assert_denied(
        Some(plugin.path()),
        &stdin,
        "command-unreadable",
        COMMAND_UNREADABLE_REASON,
    );
}

#[test]
fn it_should_deny_a_command_larger_than_256_kib_mentioning_omhl_for_a_ported_agent() {
    let plugin = critic_plugin();
    let padding = "x".repeat(256 * 1024);
    let command = format!("omhl list {padding}");
    let stdin = bash_call(&command, Some("oh-my-hexflow:critic"));

    assert_denied(
        Some(plugin.path()),
        &stdin,
        "command-unreadable",
        COMMAND_UNREADABLE_REASON,
    );
}

#[test]
fn it_should_deny_a_command_nested_too_deep_mentioning_omhl_for_a_ported_agent() {
    let plugin = critic_plugin();
    let command = format!("{}omhl list{}", "$(".repeat(65), ")".repeat(65));
    let stdin = bash_call(&command, Some("oh-my-hexflow:critic"));

    assert_denied(
        Some(plugin.path()),
        &stdin,
        "command-unreadable",
        COMMAND_UNREADABLE_REASON,
    );
}

#[test]
fn it_should_deny_an_unclosed_heredoc_mentioning_omhl_for_a_ported_agent() {
    let plugin = critic_plugin();
    let stdin = bash_call("omhl list <<EOF\nbody", Some("oh-my-hexflow:critic"));

    assert_denied(
        Some(plugin.path()),
        &stdin,
        "command-unreadable",
        COMMAND_UNREADABLE_REASON,
    );
}

#[test]
fn it_should_deny_an_unknown_plugin_role_before_opening_any_file() {
    let stdin = bash_call("omhl list", Some("oh-my-hexflow:unknown-role"));

    assert_denied(
        None,
        &stdin,
        "role-unknown",
        "this plugin agent has no omhl role matrix; it cannot run omhl",
    );
}

#[test]
fn it_should_deny_a_plugin_agent_called_solo_as_an_unknown_role() {
    let stdin = bash_call("omhl list", Some("oh-my-hexflow:solo"));

    assert_denied(
        None,
        &stdin,
        "role-unknown",
        "this plugin agent has no omhl role matrix; it cannot run omhl",
    );
}

#[test]
fn it_should_deny_a_plugin_role_with_a_path_separator_as_unknown() {
    let stdin = bash_call("omhl list", Some("oh-my-hexflow:../critic"));

    assert_denied(
        None,
        &stdin,
        "role-unknown",
        "this plugin agent has no omhl role matrix; it cannot run omhl",
    );
}

#[test]
fn it_should_deny_omhl_behind_a_wrapper_with_an_opaque_option() {
    let plugin = critic_plugin();
    let stdin = bash_call("env -S 'omhl list'", Some("oh-my-hexflow:critic"));

    assert_denied(
        Some(plugin.path()),
        &stdin,
        "wrapper-unreadable",
        "the omhl call sits behind a wrapper option the hook cannot read; run omhl directly",
    );
}

#[test]
fn it_should_deny_omhl_in_a_compound_command() {
    let plugin = critic_plugin();
    let stdin = bash_call("omhl list && echo ok", Some("oh-my-hexflow:critic"));

    assert_denied(
        Some(plugin.path()),
        &stdin,
        "compound-command",
        "omhl must be the only command of the call: no pipe, chain, substitution or second line",
    );
}

#[test]
fn it_should_deny_with_role_matrix_unreadable_when_plugin_root_is_unset() {
    let stdin = bash_call("omhl list", Some("oh-my-hexflow:critic"));

    assert_denied(
        None,
        &stdin,
        "role-matrix-unreadable",
        "a ported role without a valid omhl-allow runs no omhl: CLAUDE_PLUGIN_ROOT is not set",
    );
}

#[test]
fn it_should_deny_with_role_matrix_unreadable_when_agent_file_is_missing() {
    let plugin = TempDir::new().expect("empty plugin dir is created");
    let stdin = bash_call("omhl list", Some("oh-my-hexflow:critic"));

    assert_denied(
        Some(plugin.path()),
        &stdin,
        "role-matrix-unreadable",
        "a ported role without a valid omhl-allow runs no omhl: cannot read the agent file of critic: io-error",
    );
}

#[test]
fn it_should_deny_with_role_matrix_unreadable_when_omhl_allow_is_not_valid_yaml() {
    let plugin = plugin_with_critic_matrix("---\nname: critic\nomhl-allow: [list\n---\n");
    let stdin = bash_call("omhl list", Some("oh-my-hexflow:critic"));

    let (code, stdout, stderr) = run_agent_role(Some(plugin.path()), &stdin);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let stable = "{\"hookSpecificOutput\":{\"hookEventName\":\"PreToolUse\",\"permissionDecision\":\"deny\",\"permissionDecisionReason\":\"role-matrix-unreadable: a ported role without a valid omhl-allow runs no omhl: ";
    assert!(stdout.starts_with(stable), "{stdout}");
}

#[test]
fn it_should_deny_with_role_matrix_unreadable_when_omhl_allow_breaks_its_shape_rule() {
    let plugin =
        plugin_with_critic_matrix("---\nname: critic\nomhl-allow:\n  commands: [append]\n---\n");
    let stdin = bash_call("omhl list", Some("oh-my-hexflow:critic"));

    assert_denied(
        Some(plugin.path()),
        &stdin,
        "role-matrix-unreadable",
        "a ported role without a valid omhl-allow runs no omhl: omhl-allow has an append block exactly when commands lists append",
    );
}

#[test]
fn it_should_deny_an_omhl_leaf_outside_the_role_matrix() {
    let plugin = critic_plugin();
    let stdin = bash_call("omhl load", Some("oh-my-hexflow:critic"));

    assert_denied(
        Some(plugin.path()),
        &stdin,
        "command-outside-matrix",
        "omhl:critic may run only these omhl commands (plus -h/--help, -V/--version and <group> help): list, get",
    );
}

#[test]
fn it_should_deny_an_allowed_leaf_after_a_comment() {
    let plugin = critic_plugin();
    let stdin = bash_call("# comment\nomhl list", Some("oh-my-hexflow:critic"));

    assert_denied(
        Some(plugin.path()),
        &stdin,
        "role-prefix-unreachable",
        ROLE_PREFIX_UNREACHABLE_REASON,
    );
}

#[test]
fn it_should_deny_an_allowed_leaf_after_a_blank_line() {
    let plugin = critic_plugin();
    let stdin = bash_call("\nomhl list", Some("oh-my-hexflow:critic"));

    assert_denied(
        Some(plugin.path()),
        &stdin,
        "role-prefix-unreachable",
        ROLE_PREFIX_UNREACHABLE_REASON,
    );
}

#[test]
fn it_should_deny_an_allowed_leaf_after_a_redirection() {
    let plugin = critic_plugin();
    let stdin = bash_call(">out.txt omhl list", Some("oh-my-hexflow:critic"));

    assert_denied(
        Some(plugin.path()),
        &stdin,
        "role-prefix-unreachable",
        ROLE_PREFIX_UNREACHABLE_REASON,
    );
}

#[test]
fn it_should_deny_an_allowed_leaf_after_a_negation() {
    let plugin = critic_plugin();
    let stdin = bash_call("! omhl list", Some("oh-my-hexflow:critic"));

    assert_denied(
        Some(plugin.path()),
        &stdin,
        "role-prefix-unreachable",
        ROLE_PREFIX_UNREACHABLE_REASON,
    );
}

#[test]
fn it_should_deny_an_allowed_leaf_after_a_control_keyword() {
    let plugin = critic_plugin();
    let stdin = bash_call("then omhl list", Some("oh-my-hexflow:critic"));

    assert_denied(
        Some(plugin.path()),
        &stdin,
        "role-prefix-unreachable",
        ROLE_PREFIX_UNREACHABLE_REASON,
    );
}

#[test]
fn it_should_allow_an_in_matrix_leaf_with_role_prefix_and_keep_other_tool_input_fields() {
    let plugin = critic_plugin();
    let stdin = bash_call_with(
        &json!({
            "command": "omhl list",
            "description": "list nodes",
            "timeout": 5000,
        }),
        Some("oh-my-hexflow:critic"),
    );

    let (exit_code, stdout, stderr) = run_agent_role(Some(plugin.path()), &stdin);

    assert_eq!(exit_code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        allow_output(
            "the command is inside the omhl:critic matrix",
            &json!({
                "command": "OMHL_ROLE=omhl:critic omhl list",
                "description": "list nodes",
                "timeout": 5000,
            }),
        )
    );
}

#[test]
fn it_should_allow_an_in_matrix_leaf_behind_a_known_wrapper() {
    let plugin = critic_plugin();
    let stdin = bash_call("env FOO=1 omhl list", Some("oh-my-hexflow:critic"));

    let (exit_code, stdout, stderr) = run_agent_role(Some(plugin.path()), &stdin);

    assert_eq!(exit_code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        allow_output(
            "the command is inside the omhl:critic matrix",
            &json!({ "command": "OMHL_ROLE=omhl:critic env FOO=1 omhl list" }),
        )
    );
}

#[test]
fn it_should_deny_a_monitor_role_assignment_on_omhl_role() {
    let stdin = pre_tool_use("Monitor", None, &json!({ "command": "OMHL_ROLE=x" }));

    assert_denied(None, &stdin, "role-assignment", ROLE_ASSIGNMENT_REASON);
}

#[test]
fn it_should_allow_a_monitor_omhl_list_with_role_prefix_in_updated_input() {
    let plugin = critic_plugin();
    let mut event: Value = serde_json::from_str(&pre_tool_use(
        "Monitor",
        Some(Path::new("/tmp")),
        &json!({ "command": "omhl list" }),
    ))
    .expect("payload is json");
    event["agent_type"] = json!("oh-my-hexflow:critic");
    let stdin = event.to_string();

    let (exit_code, stdout, stderr) = run_agent_role(Some(plugin.path()), &stdin);

    assert_eq!(exit_code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        allow_output(
            "the command is inside the omhl:critic matrix",
            &json!({ "command": "OMHL_ROLE=omhl:critic omhl list" }),
        )
    );
}

#[test]
fn it_should_emit_error_json_on_stderr_and_exit_zero_on_invalid_json_stdin() {
    let (code, stdout, stderr) = run_agent_role(None, "{not json\n");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "input-invalid-json",
                "message": "input is not valid JSON at line 1 column 2",
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_not_deny_the_documented_limit_of_a_role_assignment_through_eval() {
    let stdin = bash_call("eval 'OMHL_ROLE=omhl:owner'", None);

    assert_allowed(None, &stdin);
}

#[test]
fn it_should_not_deny_the_documented_limit_of_a_role_assignment_through_let() {
    let stdin = bash_call("let OMHL_ROLE=1", None);

    assert_allowed(None, &stdin);
}

#[test]
fn it_should_not_deny_the_documented_limit_of_a_role_assignment_through_select() {
    let stdin = bash_call("select OMHL_ROLE in a b; do break; done", None);

    assert_allowed(None, &stdin);
}

#[test]
fn it_should_not_deny_the_documented_limit_of_a_role_assignment_through_coproc() {
    let stdin = bash_call("coproc OMHL_ROLE { true; }", None);

    assert_allowed(None, &stdin);
}

#[test]
fn it_should_not_deny_the_documented_limit_of_a_role_assignment_through_env_split_string() {
    let stdin = bash_call("env -S 'FOO=1 OMHL_ROLE=omhl:owner true'", None);

    assert_allowed(None, &stdin);
}

#[test]
fn it_should_not_deny_the_documented_limit_of_a_role_assignment_through_an_indexed_name() {
    let stdin = bash_call("OMHL_ROLE[0]=x", None);

    assert_allowed(None, &stdin);
}

#[test]
fn it_should_not_deny_the_documented_limit_of_a_role_assignment_through_a_name_built_by_expansion()
{
    let stdin = bash_call("declare \"OMHL_${suffix}\"=x", None);

    assert_allowed(None, &stdin);
}

#[test]
fn it_should_not_deny_the_documented_limit_of_a_role_assignment_through_a_for_loop_variable() {
    let stdin = bash_call("for OMHL_ROLE in a b; do true; done", None);

    assert_allowed(None, &stdin);
}

#[test]
fn it_should_not_deny_the_documented_limit_of_a_role_assignment_through_a_default_assigning_expansion()
 {
    let stdin = bash_call(": ${OMHL_ROLE:=v}", None);

    assert_allowed(None, &stdin);
}

#[test]
fn it_should_not_deny_the_documented_limit_of_a_role_assignment_through_an_arithmetic_command() {
    let stdin = bash_call("(( OMHL_ROLE=1 ))", None);

    assert_allowed(None, &stdin);
}

#[test]
fn it_should_not_deny_the_documented_limit_of_a_role_assignment_through_nested_substitutions() {
    let stdin = bash_call("echo $(echo $(printf -v OMHL_ROLE x))", None);

    assert_allowed(None, &stdin);
}

#[test]
fn it_should_deny_a_role_assignment_one_substitution_deep() {
    let stdin = bash_call("echo $(printf -v OMHL_ROLE x)", None);

    assert_denied(None, &stdin, "role-assignment", ROLE_ASSIGNMENT_REASON);
}

#[test]
fn it_should_deny_a_role_assignment_one_group_deep() {
    let stdin = bash_call("(export OMHL_ROLE=1)", None);

    assert_denied(None, &stdin, "role-assignment", ROLE_ASSIGNMENT_REASON);
}

#[test]
fn it_should_not_deny_the_documented_limit_of_a_role_prefix_two_substitutions_deep() {
    let stdin = bash_call("echo $(echo $(OMHL_ROLE=x true))", None);

    assert_allowed(None, &stdin);
}
