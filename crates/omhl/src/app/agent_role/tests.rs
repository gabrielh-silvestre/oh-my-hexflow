use std::path::Path;

use serde_json::{Value, json};

use super::{AgentRoleEnv, RoleVerdict, agent_role};
use crate::workflow::omhl_leaf::Group;

fn groups() -> Vec<Group> {
    ["spec", "report"]
        .iter()
        .map(|name| Group {
            name: (*name).to_owned(),
            subcommands: Vec::new(),
            takes_positionals: false,
        })
        .collect()
}
const PORTED_AGENT: &str = "oh-my-hexflow:verifier";
const ATTEST: &str = "omhl attest checks.run-tests work-items.w1 --outcome pass";
/// Os falsos positivos que a S5 libera: o nome nu só é argumento de `grep` ou do `-p` de `declare`/`typeset`.
const RELEASED_FALSE_POSITIVES: [&str; 3] = [
    "env -i grep OMHL_ROLE file",
    "declare -p OMHL_ROLE",
    "typeset -p OMHL_ROLE",
];

/// O que o corpus afirma de cada veredito: o `Allow` e o `Deny` sem o texto da razão.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Expected {
    Pass,
    Allow,
    Deny(&'static str),
}

/// Um comando do corpus com o veredito de cada origem: a sessão principal (sem `agent_type`) e o agente portado.
struct CorpusEntry {
    command: &'static str,
    main_session: Expected,
    ported_agent: Expected,
}

fn corpus_entry(
    command: &'static str,
    main_session: Expected,
    ported_agent: Expected,
) -> CorpusEntry {
    CorpusEntry {
        command,
        main_session,
        ported_agent,
    }
}

/// Negado com `role-assignment` nas duas origens.
fn denied_from_both_origins(command: &'static str) -> CorpusEntry {
    corpus_entry(
        command,
        Expected::Deny("role-assignment"),
        Expected::Deny("role-assignment"),
    )
}

/// Negado com `role-unset` nas duas origens.
fn unset_denied_from_both_origins(command: &'static str) -> CorpusEntry {
    corpus_entry(
        command,
        Expected::Deny("role-unset"),
        Expected::Deny("role-unset"),
    )
}

/// Liberado nas duas origens.
fn passed_from_both_origins(command: &'static str) -> CorpusEntry {
    corpus_entry(command, Expected::Pass, Expected::Pass)
}

/// A raiz de fixtures tem `agents/<papel>.md` legível para os sete papéis: a negação vem da regra mirada.
fn plugin_root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures"))
}

fn tool_call(command: &str, agent_type: Option<&str>) -> Value {
    let mut event = json!({ "tool_input": { "command": command } });
    if let Some(agent_type) = agent_type {
        event["agent_type"] = json!(agent_type);
    }

    event
}

fn verdict_of_event(event: &Value) -> RoleVerdict {
    let groups = groups();
    let env = AgentRoleEnv {
        plugin_root: Some(plugin_root()),
        groups: &groups,
    };

    agent_role(event, &env)
}

fn verdict_of(command: &str, agent_type: Option<&str>) -> RoleVerdict {
    verdict_of_event(&tool_call(command, agent_type))
}

fn tool_event(tool_name: &str, tool_input: Value, agent_type: Option<&str>) -> Value {
    let mut event = json!({ "tool_name": tool_name });
    event["tool_input"] = tool_input;
    if let Some(agent_type) = agent_type {
        event["agent_type"] = json!(agent_type);
    }

    event
}

fn agent_verdict_of(tool_input: Value) -> RoleVerdict {
    verdict_of_event(&tool_event("Agent", tool_input, None))
}

fn named_plugin_agent_input() -> Value {
    json!({ "subagent_type": "oh-my-hexflow:analyst", "name": "x" })
}

fn assert_agent_named_denial(verdict: RoleVerdict, context: &str) {
    let RoleVerdict::Deny { code, reason } = verdict else {
        panic!("{context}: expected a deny with code agent-named");
    };
    assert_eq!(code, "agent-named", "{context}");
    assert!(
        reason.starts_with("agent-named: "),
        "{context}: the reason starts with `agent-named: `: {reason}"
    );
    assert!(
        reason.contains("`name`"),
        "{context}: the reason names the field: {reason}"
    );
}

fn ported_verdict_of(command: &str) -> RoleVerdict {
    verdict_of(command, Some(PORTED_AGENT))
}

fn assert_verdict_denies_with_code(verdict: RoleVerdict, code: &str) {
    match verdict {
        RoleVerdict::Deny {
            code: actual,
            reason,
        } => {
            assert_eq!(actual, code);
            assert!(
                reason.starts_with(&format!("{code}: ")),
                "the reason starts with `{code}: `: {reason}"
            );
        }
        other => panic!("expected a deny with code {code}, got {other:?}"),
    }
}

fn expected_of(verdict: &RoleVerdict) -> Expected {
    match verdict {
        RoleVerdict::Pass => Expected::Pass,
        RoleVerdict::Allow { .. } => Expected::Allow,
        RoleVerdict::Deny { code, .. } => Expected::Deny(code),
    }
}

// Regras do hook, uma por teste

#[test]
fn it_should_deny_role_assignment_in_the_prefix() {
    let verdict = verdict_of("OMHL_ROLE=x omhl list", None);

    assert_verdict_denies_with_code(verdict, "role-assignment");
}

#[test]
fn it_should_deny_env_unset_with_its_own_code() {
    let commands = [
        "env -u OMHL_ROLE omhl list",
        "env -uOMHL_ROLE omhl list",
        "env --unset=OMHL_ROLE omhl list",
        "env --unset OMHL_ROLE omhl list",
    ];

    for command in commands {
        assert_verdict_denies_with_code(verdict_of(command, None), "role-unset");
    }
}

#[test]
fn it_should_read_the_value_of_u_like_getopt() {
    let commands = [
        "env -iu OMHL_ROLE omhl list",
        "env -iuOMHL_ROLE omhl list",
        "env -i -u OMHL_ROLE omhl list",
        "env --uns=OMHL_ROLE omhl list",
        "env --un OMHL_ROLE omhl list",
    ];

    for command in commands {
        assert_verdict_denies_with_code(verdict_of(command, None), "role-unset");
        assert_verdict_denies_with_code(ported_verdict_of(command), "role-unset");
    }
}

#[test]
fn it_should_not_read_a_cluster_with_a_value_flag_before_u_as_the_unset_option() {
    let commands = [
        "env -Cu -u OMHL_ROLE omhl list",
        "env -C/sys/devices/system/cpu -u OMHL_ROLE omhl list",
    ];

    for command in commands {
        assert_verdict_denies_with_code(verdict_of(command, None), "role-unset");
    }
}

#[test]
fn it_should_not_deny_env_unset_of_another_variable() {
    let verdict = ported_verdict_of("env -u HOME omhl list");

    assert_eq!(
        expected_of(&verdict),
        Expected::Allow,
        "the unset value is `HOME`: {verdict:?}"
    );
}

#[test]
fn it_should_not_deny_a_bare_role_name_as_an_argument_of_grep() {
    let command = "env -i grep OMHL_ROLE file";

    assert_eq!(verdict_of(command, None), RoleVerdict::Pass);
    assert_eq!(ported_verdict_of(command), RoleVerdict::Pass);
}

#[test]
fn it_should_not_deny_declare_or_typeset_p_of_the_bare_role_name() {
    for command in ["declare -p OMHL_ROLE", "typeset -p OMHL_ROLE"] {
        assert_eq!(verdict_of(command, None), RoleVerdict::Pass, "{command}");
        assert_eq!(ported_verdict_of(command), RoleVerdict::Pass, "{command}");
    }
}

#[test]
fn it_should_deny_declare_with_p_after_the_double_dash() {
    let commands = [
        "declare -- -p OMHL_ROLE=x",
        "declare -- -p OMHL_ROLE",
        "typeset -- -p OMHL_ROLE",
    ];

    for command in commands {
        assert_verdict_denies_with_code(verdict_of(command, None), "role-assignment");
    }
}

#[test]
fn it_should_deny_a_p_that_comes_after_a_name() {
    let verdict = verdict_of("declare -i foo -p OMHL_ROLE", None);

    assert_verdict_denies_with_code(verdict, "role-assignment");
}

#[test]
fn it_should_deny_heredoc_substitution() {
    let verdict = ported_verdict_of("omhl append <<EOF\n$(id)\nEOF\n");

    assert_verdict_denies_with_code(verdict, "heredoc-substitution");
}

#[test]
fn it_should_deny_command_unreadable_when_the_command_mentions_omhl() {
    let verdict = ported_verdict_of("omhl list \"unclosed");

    assert_verdict_denies_with_code(verdict, "command-unreadable");
}

#[test]
fn it_should_deny_a_compound_command() {
    let verdict = ported_verdict_of("omhl list | head");

    assert_verdict_denies_with_code(verdict, "compound-command");
}

#[test]
fn it_should_deny_a_command_outside_the_matrix() {
    let verdict = ported_verdict_of(ATTEST);

    assert_verdict_denies_with_code(verdict, "command-outside-matrix");
}

#[test]
fn it_should_name_every_read_only_form_in_the_outside_matrix_message() {
    let RoleVerdict::Deny { reason, .. } = ported_verdict_of(ATTEST) else {
        panic!("expected the command outside the matrix to be denied");
    };

    for form in ["-h/--help", "-V/--version", "<group> help"] {
        assert!(reason.contains(form), "the reason names `{form}`: {reason}");
    }
}

#[test]
fn it_should_allow_with_the_role_prefix() {
    let verdict = ported_verdict_of("omhl list");

    assert_eq!(
        verdict,
        RoleVerdict::Allow {
            reason: "the command is inside the omhl:verifier matrix".to_owned(),
            updated_input: json!({ "command": "OMHL_ROLE=omhl:verifier omhl list" }),
        }
    );
}

#[test]
fn it_should_put_the_prefix_after_time_and_its_options() {
    let verdict = ported_verdict_of("time -p omhl list");

    assert_eq!(
        verdict,
        RoleVerdict::Allow {
            reason: "the command is inside the omhl:verifier matrix".to_owned(),
            updated_input: json!({ "command": "time -p OMHL_ROLE=omhl:verifier omhl list" }),
        }
    );
}

#[test]
fn it_should_keep_denying_a_bare_reserved_word_with_role_prefix_unreachable() {
    for keyword in ["!", "if", "then", "elif", "else", "while", "until", "do"] {
        let verdict = ported_verdict_of(&format!("{keyword} omhl list"));

        assert_verdict_denies_with_code(verdict, "role-prefix-unreachable");
    }
}

#[test]
fn it_should_put_the_prefix_before_an_assignment_whose_value_ends_in_a_keyword_name() {
    let verdict = ported_verdict_of("FOO=/srv/do omhl list");

    assert_eq!(
        verdict,
        RoleVerdict::Allow {
            reason: "the command is inside the omhl:verifier matrix".to_owned(),
            updated_input: json!({ "command": "OMHL_ROLE=omhl:verifier FOO=/srv/do omhl list" }),
        }
    );
}

#[test]
fn it_should_carry_the_code_of_each_denial() {
    let groups = groups();
    let without_plugin_root = AgentRoleEnv {
        plugin_root: None,
        groups: &groups,
    };
    let denials = [
        ("role-assignment", verdict_of("OMHL_ROLE=x omhl list", None)),
        ("role-unset", verdict_of("env -u OMHL_ROLE omhl list", None)),
        (
            "heredoc-substitution",
            ported_verdict_of("omhl append <<EOF\n$(id)\nEOF\n"),
        ),
        (
            "command-unreadable",
            ported_verdict_of("omhl list \"unclosed"),
        ),
        (
            "role-unknown",
            verdict_of("omhl list", Some("oh-my-hexflow:janitor")),
        ),
        ("wrapper-unreadable", ported_verdict_of("env -i omhl list")),
        ("compound-command", ported_verdict_of("omhl list | head")),
        ("command-outside-matrix", ported_verdict_of(ATTEST)),
        ("role-prefix-unreachable", ported_verdict_of("! omhl list")),
        (
            "role-matrix-unreadable",
            agent_role(
                &tool_call("omhl list", Some(PORTED_AGENT)),
                &without_plugin_root,
            ),
        ),
    ];

    for (code, verdict) in denials {
        assert_verdict_denies_with_code(verdict, code);
    }
}

// Corpus diferencial da regra de `OMHL_ROLE`

/// Os comandos negados com `role-assignment` nas duas origens, os negados com `role-unset`
/// e os falsos positivos que a S5 libera.
fn role_variable_corpus() -> Vec<CorpusEntry> {
    let mut corpus: Vec<CorpusEntry> = [
        "OMHL_ROLE=x omhl list",
        "OMHL_ROLE+=x omhl list",
        "export OMHL_ROLE=x",
        "export OMHL_ROLE",
        "export -p OMHL_ROLE=x",
        "readonly OMHL_ROLE",
        "readonly -p OMHL_ROLE=x",
        "local OMHL_ROLE=x",
        "declare -x OMHL_ROLE=x",
        "declare OMHL_ROLE=x",
        "declare -p OMHL_ROLE=x",
        "declare -- -p OMHL_ROLE=x",
        "typeset -x OMHL_ROLE=x",
        "env OMHL_ROLE=x omhl list",
        "env -i OMHL_ROLE=x omhl list",
    ]
    .into_iter()
    .map(denied_from_both_origins)
    .collect();

    // Tiram o papel com `env -u`/`--unset`: o código é `role-unset`, não mais `role-assignment`.
    corpus.extend(
        [
            "env -i -u OMHL_ROLE omhl list",
            "env -iu OMHL_ROLE omhl list",
            "env -u OMHL_ROLE",
            "env -u OMHL_ROLE omhl list",
            "env -uOMHL_ROLE",
            "env -uOMHL_ROLE omhl list",
            "env --unset=OMHL_ROLE",
            "env --unset=OMHL_ROLE omhl list",
            "env --unset OMHL_ROLE",
            "env --unset OMHL_ROLE omhl list",
            "env --uns OMHL_ROLE omhl list",
            // Endurecimento da S5: o getopt lê o valor de `-u` no cluster `-iu...` e na abreviação `--uns=`;
            // antes escapavam da regra na sessão principal e o agente portado era negado por opacidade.
            "env -iuOMHL_ROLE omhl list",
            "env --uns=OMHL_ROLE omhl list",
        ]
        .into_iter()
        .map(unset_denied_from_both_origins),
    );

    corpus.extend(
        RELEASED_FALSE_POSITIVES
            .into_iter()
            .map(passed_from_both_origins),
    );

    corpus
}

#[test]
fn it_should_keep_the_current_denials_of_the_role_variable_corpus() {
    let mismatches: Vec<String> = role_variable_corpus()
        .into_iter()
        .flat_map(|entry| {
            [
                ("main session", None, entry.main_session),
                ("ported agent", Some(PORTED_AGENT), entry.ported_agent),
            ]
            .into_iter()
            .filter_map(move |(origin, agent_type, expected)| {
                let actual = expected_of(&verdict_of(entry.command, agent_type));

                (actual != expected).then(|| {
                    format!(
                        "`{}` from the {origin}: expected {expected:?}, got {actual:?}",
                        entry.command
                    )
                })
            })
        })
        .collect();

    assert!(
        mismatches.is_empty(),
        "verdicts changed:\n{}",
        mismatches.join("\n")
    );
}

#[test]
fn it_should_deny_every_command_of_the_differential_corpus_except_the_approved() {
    let wrongly_decided: Vec<String> = role_variable_corpus()
        .into_iter()
        .flat_map(|entry| {
            [("main session", None), ("ported agent", Some(PORTED_AGENT))]
                .into_iter()
                .filter_map(move |(origin, agent_type)| {
                    let verdict = verdict_of(entry.command, agent_type);
                    let denied = matches!(verdict, RoleVerdict::Deny { .. });
                    let approved = RELEASED_FALSE_POSITIVES.contains(&entry.command);

                    (denied == approved).then(|| {
                    format!(
                        "`{}` from the {origin}: approved to pass = {approved}, got {verdict:?}",
                        entry.command
                    )
                })
                })
        })
        .collect();

    assert!(
        wrongly_decided.is_empty(),
        "wrong verdicts:\n{}",
        wrongly_decided.join("\n")
    );
}

// Chamada à tool Agent: com `name` o Claude Code não pré-carrega o `skills:` do agente do plugin

#[test]
fn it_should_deny_an_agent_call_with_name_to_a_plugin_agent() {
    let verdict = agent_verdict_of(named_plugin_agent_input());

    assert_agent_named_denial(verdict, "agent call");
}

#[test]
fn it_should_deny_a_task_call_with_name_to_a_plugin_agent() {
    let event = tool_event("Task", named_plugin_agent_input(), None);

    assert_agent_named_denial(verdict_of_event(&event), "task call");
}

#[test]
fn it_should_deny_an_agent_call_whose_name_is_a_blank() {
    let verdict =
        agent_verdict_of(json!({ "subagent_type": "oh-my-hexflow:analyst", "name": " " }));

    assert_agent_named_denial(verdict, "blank name");
}

#[test]
fn it_should_not_read_the_command_of_an_agent_call_with_name() {
    let verdict = agent_verdict_of(json!({
        "subagent_type": "oh-my-hexflow:analyst",
        "name": "x",
        "command": "OMHL_ROLE=x omhl list",
    }));

    assert_agent_named_denial(verdict, "call with command");
}

#[test]
fn it_should_deny_an_agent_call_with_name_from_any_origin() {
    for agent_type in [None, Some("oh-my-hexflow:planner"), Some("Explore")] {
        let event = tool_event("Agent", named_plugin_agent_input(), agent_type);

        assert_agent_named_denial(
            verdict_of_event(&event),
            &format!("agent_type {agent_type:?}"),
        );
    }
}

#[test]
fn it_should_pass_an_agent_call_to_a_plugin_agent_without_a_usable_name() {
    let names = [
        None,
        Some(json!(null)),
        Some(json!("")),
        Some(json!(42)),
        Some(json!(true)),
    ];

    for name in names {
        let mut tool_input = json!({ "subagent_type": "oh-my-hexflow:analyst" });
        if let Some(name) = &name {
            tool_input["name"] = name.clone();
        }

        assert_eq!(agent_verdict_of(tool_input), RoleVerdict::Pass, "{name:?}");
    }
}

#[test]
fn it_should_pass_a_named_agent_call_to_anything_but_a_plugin_agent() {
    let subagent_types = [
        None,
        Some("Explore"),
        Some("oh-my-claudecode:executor"),
        Some("Oh-My-Hexflow:analyst"),
    ];

    for subagent_type in subagent_types {
        let mut tool_input = json!({ "name": "x" });
        if let Some(subagent_type) = subagent_type {
            tool_input["subagent_type"] = json!(subagent_type);
        }

        assert_eq!(
            agent_verdict_of(tool_input),
            RoleVerdict::Pass,
            "{subagent_type:?}"
        );
    }
}

#[test]
fn it_should_pass_an_agent_call_with_a_command_and_no_name() {
    let verdict = agent_verdict_of(json!({
        "subagent_type": "oh-my-hexflow:analyst",
        "command": "OMHL_ROLE=x omhl list",
    }));

    assert_eq!(verdict, RoleVerdict::Pass);
}

#[test]
fn it_should_never_allow_a_call_of_the_agent_tool() {
    let tool_inputs = [
        named_plugin_agent_input(),
        json!({ "subagent_type": "oh-my-hexflow:analyst" }),
        json!({ "name": "x" }),
        json!({ "subagent_type": "oh-my-hexflow:verifier", "command": "omhl list" }),
    ];

    for tool_input in tool_inputs {
        for tool_name in ["Agent", "Task"] {
            let event = tool_event(tool_name, tool_input.clone(), Some(PORTED_AGENT));

            let verdict = verdict_of_event(&event);

            assert!(
                !matches!(verdict, RoleVerdict::Allow { .. }),
                "{tool_name} {tool_input}: {verdict:?}"
            );
        }
    }
}

#[test]
fn it_should_apply_the_bash_rule_to_a_monitor_event() {
    let event = tool_event(
        "Monitor",
        json!({ "command": "OMHL_ROLE=x omhl list" }),
        None,
    );

    assert_verdict_denies_with_code(verdict_of_event(&event), "role-assignment");
}

#[test]
fn it_should_allow_a_monitor_command_inside_the_matrix_of_a_ported_agent() {
    let event = tool_event(
        "Monitor",
        json!({ "command": "omhl list" }),
        Some(PORTED_AGENT),
    );

    let verdict = verdict_of_event(&event);

    assert_eq!(
        verdict,
        RoleVerdict::Allow {
            reason: "the command is inside the omhl:verifier matrix".to_owned(),
            updated_input: json!({ "command": "OMHL_ROLE=omhl:verifier omhl list" }),
        }
    );
}

#[test]
fn it_should_apply_the_bash_rule_to_an_event_without_tool_name() {
    let event = json!({ "tool_input": { "command": "OMHL_ROLE=x omhl list" } });

    assert_verdict_denies_with_code(verdict_of_event(&event), "role-assignment");
}

#[test]
fn it_should_not_deny_a_bash_event_that_carries_a_named_plugin_agent_input() {
    let event = tool_event("Bash", named_plugin_agent_input(), None);

    assert_eq!(verdict_of_event(&event), RoleVerdict::Pass);
}

// Corpus por builtin: as formas diretas de mudar `OMHL_ROLE` na sessão principal

/// Registra onde cada forma vale, para uma futura rodada contra o shell real; o `-p` do `read` do zsh lê do coprocesso.
#[derive(Debug, Clone, Copy)]
enum Shell {
    Both,
    BashOnly,
}

const WRAPPERS: [&str; 4] = ["", "env ", "command ", "exec "];

const ASSIGNING_FORMS: [(&str, Shell); 46] = [
    ("export OMHL_ROLE=x", Shell::Both),
    ("export OMHL_ROLE", Shell::Both),
    ("declare OMHL_ROLE=x", Shell::Both),
    ("declare OMHL_ROLE", Shell::Both),
    ("typeset OMHL_ROLE=x", Shell::Both),
    ("readonly OMHL_ROLE=x", Shell::Both),
    ("local OMHL_ROLE=x", Shell::Both),
    ("builtin export OMHL_ROLE=x", Shell::Both),
    ("builtin declare -x OMHL_ROLE", Shell::Both),
    ("declare -n ref=OMHL_ROLE", Shell::BashOnly),
    ("typeset -n ref=OMHL_ROLE", Shell::BashOnly),
    ("declare -gn ref=OMHL_ROLE", Shell::BashOnly),
    ("unset OMHL_ROLE", Shell::Both),
    ("unset -v OMHL_ROLE", Shell::Both),
    ("read OMHL_ROLE", Shell::Both),
    ("read -r OMHL_ROLE", Shell::Both),
    ("read first OMHL_ROLE", Shell::Both),
    ("read -a OMHL_ROLE", Shell::BashOnly),
    ("read -aOMHL_ROLE", Shell::BashOnly),
    ("read -ra OMHL_ROLE", Shell::BashOnly),
    ("read -A OMHL_ROLE", Shell::Both),
    ("read -p prompt OMHL_ROLE", Shell::BashOnly),
    ("read -pprompt OMHL_ROLE", Shell::BashOnly),
    ("read -t 5 OMHL_ROLE", Shell::Both),
    ("read -d '' OMHL_ROLE", Shell::Both),
    ("read -n 1 OMHL_ROLE", Shell::BashOnly),
    ("read -u 3 OMHL_ROLE", Shell::Both),
    ("printf -v OMHL_ROLE x", Shell::Both),
    ("printf -vOMHL_ROLE x", Shell::Both),
    (r"export $'OMHL\x5fROLE'=x", Shell::Both),
    (r"export $'OMHL\137ROLE'=x", Shell::Both),
    (r"unset $'OMHL_ROLE'", Shell::Both),
    ("export $'OMHL_ROLE'=x", Shell::Both),
    (r"export $'OMHL\x5fROLE'", Shell::Both),
    ("mapfile -t OMHL_ROLE", Shell::BashOnly),
    ("readarray OMHL_ROLE", Shell::BashOnly),
    ("mapfile -d , -n 3 OMHL_ROLE", Shell::BashOnly),
    ("mapfile -tn3 OMHL_ROLE", Shell::BashOnly),
    ("mapfile -- OMHL_ROLE", Shell::BashOnly),
    ("wait -p OMHL_ROLE", Shell::BashOnly),
    ("wait -pOMHL_ROLE", Shell::BashOnly),
    ("wait -np OMHL_ROLE", Shell::BashOnly),
    ("wait -npOMHL_ROLE", Shell::BashOnly),
    ("builtin command mapfile OMHL_ROLE", Shell::BashOnly),
    ("getopts a OMHL_ROLE", Shell::Both),
    ("getopts -- a OMHL_ROLE", Shell::Both),
];

const UNSETTING_FORMS: [(&str, Shell); 2] = [
    ("env -u OMHL_ROLE omhl list", Shell::Both),
    ("exec env -u OMHL_ROLE omhl list", Shell::Both),
];

const ALLOWED_FORMS: [(&str, Shell); 14] = [
    ("echo $OMHL_ROLE", Shell::Both),
    ("declare -p OMHL_ROLE", Shell::Both),
    ("printf '%s' \"$OMHL_ROLE\"", Shell::Both),
    ("read -p OMHL_ROLE x", Shell::BashOnly),
    ("unset OTHER", Shell::Both),
    ("read other", Shell::Both),
    ("mapfile -t other", Shell::BashOnly),
    ("mapfile -tOMHL_ROLE", Shell::BashOnly),
    ("mapfile -u OMHL_ROLE x", Shell::BashOnly),
    ("wait -p other", Shell::BashOnly),
    ("getopts a opt", Shell::Both),
    ("getopts OMHL_ROLE opt", Shell::Both),
    ("wait OMHL_ROLE", Shell::Both),
    ("printf -- -v OMHL_ROLE x", Shell::Both),
];

/// Cada forma, no topo e atrás de cada embrulho, com o veredito esperado na sessão principal.
fn builtin_corpus() -> Vec<(String, Shell, Expected)> {
    let groups: [(&[(&str, Shell)], Expected); 3] = [
        (&ASSIGNING_FORMS, Expected::Deny("role-assignment")),
        (&UNSETTING_FORMS, Expected::Deny("role-unset")),
        (&ALLOWED_FORMS, Expected::Pass),
    ];

    groups
        .into_iter()
        .flat_map(|(forms, expected)| {
            forms.iter().flat_map(move |(form, shell)| {
                WRAPPERS
                    .iter()
                    .map(move |wrapper| (format!("{wrapper}{form}"), *shell, expected))
            })
        })
        .collect()
}

fn corpus_mismatches(corpus: Vec<(String, Shell, Expected)>) -> Vec<String> {
    corpus
        .into_iter()
        .filter_map(|(command, shell, expected)| {
            let actual = expected_of(&verdict_of(&command, None));

            (actual != expected)
                .then(|| format!("`{command}` ({shell:?}): expected {expected:?}, got {actual:?}"))
        })
        .collect()
}

#[test]
fn it_should_decide_every_form_of_the_builtin_corpus_at_top_level_and_behind_each_wrapper() {
    let corpus = builtin_corpus();

    let mismatches = corpus_mismatches(corpus);

    assert!(
        mismatches.is_empty(),
        "wrong verdicts:\n{}",
        mismatches.join("\n")
    );
}

#[test]
fn it_should_keep_dangerously_disable_sandbox_and_the_other_fields_on_an_allowed_command() {
    let mut event = tool_call("omhl list", Some(PORTED_AGENT));
    event["tool_input"]["dangerouslyDisableSandbox"] = json!(true);
    event["tool_input"]["description"] = json!("List records");
    event["tool_input"]["timeout"] = json!(1000);

    let verdict = verdict_of_event(&event);

    assert_eq!(
        verdict,
        RoleVerdict::Allow {
            reason: "the command is inside the omhl:verifier matrix".to_owned(),
            updated_input: json!({
                "command": "OMHL_ROLE=omhl:verifier omhl list",
                "dangerouslyDisableSandbox": true,
                "description": "List records",
                "timeout": 1000,
            }),
        }
    );
}

#[test]
fn it_should_deny_a_role_assignment_after_a_repeated_time_p_and_double_dash() {
    let verdict = verdict_of("time -p -p -- export OMHL_ROLE=x", None);

    assert_verdict_denies_with_code(verdict, "role-assignment");
}

#[test]
fn it_should_put_the_prefix_after_a_repeated_time_p_and_double_dash() {
    let verdict = ported_verdict_of("time -p -p -- omhl list");

    assert_eq!(
        verdict,
        RoleVerdict::Allow {
            reason: "the command is inside the omhl:verifier matrix".to_owned(),
            updated_input: json!({ "command": "time -p -p -- OMHL_ROLE=omhl:verifier omhl list" }),
        }
    );
}

#[test]
fn it_should_deny_an_ansi_c_quoted_role_name_used_as_a_prefix() {
    let verdict = verdict_of(r"$'OMHL\x5fROLE'=x omhl list", None);

    assert_verdict_denies_with_code(verdict, "role-assignment");
}

#[test]
fn it_should_deny_a_role_assignment_behind_exec_cl() {
    let verdict = verdict_of("exec -cl export OMHL_ROLE=x", None);

    assert_verdict_denies_with_code(verdict, "role-assignment");
}

/// O `-c` deixa o `exec` opaco e a tabela por builtin não roda; o `exec` do bash não roda builtin, então o papel não muda.
#[test]
fn it_should_pass_an_unset_of_the_role_behind_exec_cl_since_exec_runs_no_builtin() {
    let verdict = verdict_of("exec -cl unset OMHL_ROLE", None);

    assert_eq!(verdict, RoleVerdict::Pass);
}

#[test]
fn it_should_deny_every_hardened_spelling_of_a_role_change() {
    let commands = [
        r"$'OMHL_ROLE\0x'=y omhl list",
        r"$'OMHL_ROLE\x00x'=y omhl list",
        r"$'OMHL_ROLE\u0000x'=y omhl list",
        r"$'OMHL_ROLE\000x'=y omhl list",
        r"export $'OMHL\x{5f}ROLE'=x",
        r"echo ${x:-$'it\'s'}; export OMHL_ROLE=y",
        r"echo $(( $'it\'s' )); export OMHL_ROLE=y",
        "builtin command export OMHL_ROLE=y",
        "command builtin unset OMHL_ROLE",
        "builtin builtin read OMHL_ROLE",
    ];

    let corpus = commands
        .iter()
        .map(|command| {
            (
                (*command).to_owned(),
                Shell::Both,
                Expected::Deny("role-assignment"),
            )
        })
        .collect();

    let mismatches = corpus_mismatches(corpus);

    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}
