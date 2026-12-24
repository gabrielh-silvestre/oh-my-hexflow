use std::iter::Peekable;
use std::path::Path;

use serde_json::{Value, json};

use super::error::{OWNER_OVERRIDE_CODE, OWNER_OVERRIDE_REFUSAL};
use crate::guard::{ROLE_PREFIX, ROLE_VARIABLE, known_agent_role};
use crate::ports::files::read_regular_utf8;
use crate::workflow::omhl_leaf::{Group, resolve_leaf};
use crate::workflow::role_allow::{RoleAllow, parse_role_allow};
use crate::workflow::shell::{
    CommandLine, SimpleCommand, is_omhl_word, mentions_omhl, read_command,
};

pub(crate) const PLUGIN_PREFIX: &str = "oh-my-hexflow:";
const ASSIGNING_PROGRAMS: [&str; 5] = ["export", "declare", "typeset", "readonly", "local"];
/// Com `-p` e nomes, só estes imprimem o que o nome é; `export -p` e `readonly -p` atribuem (bash 5.2).
const PRINTING_PROGRAMS: [&str; 2] = ["declare", "typeset"];
const AGENT_FILE_MAX_BYTES: u64 = 64 * 1024;
/// Programas que só leem, aprovados junto das chamadas do `omhl` na mesma linha.
const READERS: [&str; 5] = ["cd", "head", "tail", "grep", "wc"];
/// Rodam como linha de comando o texto que recebem, onde o `omhl` não é uma palavra que o leitor veja.
const SHELLS: [&str; 5] = ["bash", "sh", "zsh", "dash", "eval"];
const OWNER_OVERRIDE: &str = "--owner-override";
const MAX_BODY_DEPTH: usize = 3;
/// A partir deste nível de aninhamento (substituição dentro de substituição, `(( ))`) nenhuma troca de papel é negada, nem o prefixo `OMHL_ROLE=x cmd`: é o limite aceito, porque o guarda é freio e não cofre.
const DENIAL_LEVEL_LIMIT: usize = 2;
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoleVerdict {
    Pass,
    Deny {
        code: &'static str,
        reason: String,
    },
    /// `approval` presente dispensa o pedido de permissão; sem ele a linha segue o fluxo normal.
    Rewrite {
        approval: Option<String>,
        updated_input: Value,
    },
}

pub struct AgentRoleEnv<'e> {
    pub plugin_root: Option<&'e Path>,
    pub groups: &'e [Group],
}

/// O hook `agent-role` para o evento `PreToolUse` do Bash, do Monitor e da tool Agent; não abre o banco, só lê o arquivo do agente.
pub fn agent_role(input: &Value, env: &AgentRoleEnv<'_>) -> RoleVerdict {
    if matches!(input["tool_name"].as_str(), Some("Agent" | "Task")) {
        return agent_call_verdict(&input["tool_input"]);
    }
    let Some(command) = input["tool_input"]["command"].as_str() else {
        return RoleVerdict::Pass;
    };
    let line = read_command(command);
    if let Some(change) = line.as_ref().ok().and_then(role_change) {
        return change.denial();
    }
    if line.as_ref().is_ok_and(uses_owner_override) {
        return deny(OWNER_OVERRIDE_CODE, OWNER_OVERRIDE_REFUSAL);
    }
    let Some(role) = input["agent_type"]
        .as_str()
        .and_then(|agent_type| agent_type.strip_prefix(PLUGIN_PREFIX))
    else {
        return RoleVerdict::Pass;
    };

    match line {
        // O bash executa `$(...)` e crase no corpo de um heredoc sem aspas, fora do prefixo e da matriz.
        Ok(line) if line.executes_heredoc && line.mentions_omhl => deny(
            "heredoc-substitution",
            "the heredoc body runs $( ) or backticks; quote the terminator (<<'EOF') so the body stays text",
        ),
        Ok(line) => plugin_role_verdict(role, &line, input, env),
        // Sem ler a linha não há o que conferir, mas o `omhl` que ela rodar ainda leva o papel.
        Err(_) if mentions_omhl(command) => {
            unknown_role_denial(role).unwrap_or_else(|| rewrite(input, role, None))
        }
        Err(_) => RoleVerdict::Pass,
    }
}

/// Com `name` o Claude Code não pré-carrega o `skills:` do agente do plugin; a chamada é negada, nunca reescrita (outro plugin pode reescrever o mesmo `tool_input`).
fn agent_call_verdict(tool_input: &Value) -> RoleVerdict {
    let plugin_agent = tool_input["subagent_type"]
        .as_str()
        .is_some_and(|subagent_type| subagent_type.starts_with(PLUGIN_PREFIX));
    let named = tool_input["name"]
        .as_str()
        .is_some_and(|name| !name.is_empty());
    if !(plugin_agent && named) {
        return RoleVerdict::Pass;
    }

    deny(
        "agent-named",
        "a plugin agent called with `name` does not preload its skills; repeat the call without `name`",
    )
}

/// O que um comando faz com `OMHL_ROLE`: dá um valor a ele ou o tira do ambiente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RoleChange {
    Assign,
    Unset,
}

impl RoleChange {
    fn denial(self) -> RoleVerdict {
        match self {
            Self::Assign => deny(
                "role-assignment",
                "OMHL_ROLE is set by the plugin hook only; do not assign it in a command",
            ),
            Self::Unset => deny(
                "role-unset",
                "OMHL_ROLE is set by the plugin hook only; do not unset it in a command",
            ),
        }
    }
}

/// Só a palavra exata: o `omhl` não aceita abreviação de opção longa; sem programa resolvido, toda palavra conta.
fn uses_owner_override(line: &CommandLine) -> bool {
    line.mentions_omhl && has_owner_override(line, 0)
}

/// Cada palavra é também relida como linha de comando (`bash -c '...'`), até `MAX_BODY_DEPTH` níveis.
fn has_owner_override(line: &CommandLine, depth: usize) -> bool {
    line.commands
        .iter()
        .flat_map(SimpleCommand::words)
        .any(|word| {
            word == OWNER_OVERRIDE
                || word.starts_with("--owner-override=")
                || (depth < MAX_BODY_DEPTH
                    && word.contains(OWNER_OVERRIDE)
                    && read_command(word).is_ok_and(|body| has_owner_override(&body, depth + 1)))
        })
}

/// A primeira mudança de `OMHL_ROLE` que algum comando faz: como prefixo (também depois de embrulho) ou como argumento de `export` e afins.
fn role_change(line: &CommandLine) -> Option<RoleChange> {
    line.commands
        .iter()
        .filter(|simple| simple.level() < DENIAL_LEVEL_LIMIT)
        .find_map(|simple| {
            let (prefix, program, args) = simple.split();

            prefix_role_change(prefix)
                .or_else(|| program.and_then(|program| builtin_role_change(program, args)))
        })
}

/// As palavras antes do programa: o valor de `env -u` / `--unset` tira o papel, `OMHL_ROLE=` em qualquer palavra o atribui.
/// O nome nu em outra palavra (`env -i grep OMHL_ROLE file`) não muda nada.
fn prefix_role_change(prefix: &[String]) -> Option<RoleChange> {
    let mut words = prefix.iter().map(String::as_str).peekable();
    while let Some(word) = words.next() {
        let change = match env_unset_value(word, &mut words) {
            Some(value) if value == ROLE_VARIABLE => Some(RoleChange::Unset),
            Some(value) => assigns_role_variable(value).then_some(RoleChange::Assign),
            None => assigns_role_variable(word).then_some(RoleChange::Assign),
        };
        if change.is_some() {
            return change;
        }
    }

    None
}

/// A tabela por builtin, aplicada ao programa resolvido depois dos embrulhos e sem os `builtin` e `command` na frente.
fn builtin_role_change(program: &str, args: &[String]) -> Option<RoleChange> {
    let (mut program, mut args) = (program, args);
    while let ("builtin" | "command", Some((inner, rest))) = (program, args.split_first()) {
        (program, args) = (inner.as_str(), rest);
    }
    let changes = match program {
        _ if ASSIGNING_PROGRAMS.contains(&program) => declares_role(program, args),
        "unset" => unsets_role(args),
        _ => false,
    };

    changes.then_some(RoleChange::Assign)
}

/// As opções vêm antes do primeiro nome; o `--` fica com os nomes.
fn split_options(args: &[String]) -> (&[String], &[String]) {
    let option_count = args
        .iter()
        .take_while(|word| word.starts_with('-') && word.as_str() != "--")
        .count();

    args.split_at(option_count)
}

/// `OMHL_ROLE=` atribui e o nome nu também, salvo em `declare -p NOME` / `typeset -p NOME`.
/// O `-p` só vale entre as opções: depois do primeiro nome ou do `--` ele já é um nome.
fn declares_role(program: &str, args: &[String]) -> bool {
    let (options, names) = split_options(args);
    let only_prints = PRINTING_PROGRAMS.contains(&program)
        && options
            .iter()
            .any(|option| !option.starts_with("--") && option.contains('p'));

    names
        .iter()
        .any(|name| assigns_role_variable(name) || (name == ROLE_VARIABLE && !only_prints))
}

/// Só o `-f` faz o `unset` mirar uma função em vez da variável.
fn unsets_role(args: &[String]) -> bool {
    let (options, names) = split_options(args);

    !options.iter().any(|option| option.contains('f'))
        && names.iter().any(|name| name == ROLE_VARIABLE)
}

/// O valor que o getopt do `env` dá à opção `-u`/`--unset` na palavra; `None` se a palavra não é essa opção.
/// Num cluster `-<letras>u<resto>` o valor é `<resto>` ou, se vazio, a palavra seguinte; `--u`..`--unset` são a mesma opção longa.
/// O `u` só abre o valor quando as letras antes dele são flags do `env` sem valor: em `-Cu` o `u` é parte do valor do `-C`.
fn env_unset_value<'w>(
    word: &'w str,
    following: &mut Peekable<impl Iterator<Item = &'w str>>,
) -> Option<&'w str> {
    if let Some(long) = word.strip_prefix("--") {
        let (name, attached) = match long.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (long, None),
        };

        return (!name.is_empty() && "unset".starts_with(name))
            .then(|| attached.or_else(|| following.next()).unwrap_or_default());
    }
    let (flags, tail) = word.strip_prefix('-')?.split_once('u')?;
    if !flags.chars().all(|flag| matches!(flag, 'i' | '0' | 'v')) {
        return None;
    }

    Some(if tail.is_empty() {
        following.peek().copied().unwrap_or_default()
    } else {
        tail
    })
}

/// `OMHL_ROLE=` ou `OMHL_ROLE+=`.
fn assigns_role_variable(word: &str) -> bool {
    word.strip_prefix(ROLE_VARIABLE)
        .is_some_and(|rest| rest.starts_with('=') || rest.starts_with("+="))
}

fn plugin_role_verdict(
    role: &str,
    line: &CommandLine,
    input: &Value,
    env: &AgentRoleEnv<'_>,
) -> RoleVerdict {
    let reaching: Vec<&SimpleCommand> = line
        .commands
        .iter()
        .filter(|simple| simple.may_run_omhl(line.mentions_omhl))
        .collect();
    let in_a_shell = line.mentions_omhl
        && line.commands.iter().any(|simple| {
            simple
                .program()
                .is_some_and(|program| SHELLS.contains(&program))
        });
    if reaching.is_empty() && !in_a_shell {
        return RoleVerdict::Pass;
    }
    if let Some(denial) = unknown_role_denial(role) {
        return denial;
    }
    let denial = reaching
        .iter()
        .filter(|simple| simple.program().is_some_and(is_omhl_word))
        .find_map(|simple| matrix_denial(role, simple, env));
    if let Some(denial) = denial {
        return denial;
    }
    let approval = only_role_calls_and_readers(line)
        .then(|| format!("the command is inside the {} matrix", agent_name(role)));

    rewrite(input, role, approval)
}

fn unknown_role_denial(role: &str) -> Option<RoleVerdict> {
    known_agent_role(&agent_name(role)).is_none().then(|| {
        deny(
            "role-unknown",
            "this plugin agent has no omhl role matrix; it cannot run omhl",
        )
    })
}

/// Aprovar a linha aprova tudo o que há nela: só o `omhl` e leitores chamados pelo nome, sem nada aninhado.
fn only_role_calls_and_readers(line: &CommandLine) -> bool {
    !line.writes_file
        && !line.assigns
        && line.commands.iter().any(is_role_call)
        && line.commands.iter().all(|simple| {
            let (prefix, program, _) = simple.split();
            simple.level() == 0
                && ((is_role_call(simple) && !may_run_another_program(simple))
                    || (prefix.is_empty()
                        && program.is_some_and(|program| {
                            READERS.contains(&program) && simple.words()[0] == program
                        })))
        })
}

fn is_role_call(simple: &SimpleCommand) -> bool {
    simple.program().is_some_and(is_omhl_word)
}

/// Um caminho relativo, o `PATH` ou o carregador podem pôr outro programa no lugar do `omhl`.
fn may_run_another_program(simple: &SimpleCommand) -> bool {
    let (prefix, _, _) = simple.split();
    let relative_path = simple
        .words()
        .get(prefix.len())
        .is_some_and(|word| word.contains('/') && !word.starts_with('/') && !word.starts_with('$'));

    relative_path
        || prefix
            .iter()
            .any(|word| word.starts_with("PATH=") || word.starts_with("LD_"))
}

fn rewrite(input: &Value, role: &str, approval: Option<String>) -> RoleVerdict {
    RoleVerdict::Rewrite {
        approval,
        updated_input: with_role_export(input, role),
    }
}

fn matrix_denial(
    role: &str,
    simple: &SimpleCommand,
    env: &AgentRoleEnv<'_>,
) -> Option<RoleVerdict> {
    let allow = match read_role_allow(role, env.plugin_root) {
        Ok(allow) => allow,
        Err(problem) => {
            return Some(deny(
                "role-matrix-unreadable",
                &format!("a ported role without a valid omhl-allow runs no omhl: {problem}"),
            ));
        }
    };
    let leaf = resolve_leaf(simple.split().2, env.groups);

    (!leaf.as_ref().is_some_and(|leaf| allow.permits(leaf))).then(|| {
        deny(
            "command-outside-matrix",
            &format!(
                "{} may run only these omhl commands (plus -h/--help, -V/--version and <group> help): {}",
                agent_name(role),
                allow.commands.join(", ")
            ),
        )
    })
}

/// O papel já passou pela lista fechada, então não vira caminho solto.
fn read_role_allow(role: &str, plugin_root: Option<&Path>) -> Result<RoleAllow, String> {
    let root = plugin_root.ok_or("CLAUDE_PLUGIN_ROOT is not set")?;
    let path = root.join("agents").join(format!("{role}.md"));
    let agent_file = read_regular_utf8(&path, AGENT_FILE_MAX_BYTES)
        .map_err(|code| format!("cannot read the agent file of {role}: {code}"))?;

    parse_role_allow(&agent_file)
}

/// O `updatedInput` substitui o objeto inteiro, então leva `description`, `timeout` e o resto como vieram.
/// O `export` vale para a linha toda; um prefixo alcançaria só o primeiro comando.
fn with_role_export(input: &Value, role: &str) -> Value {
    let mut tool_input = input["tool_input"].clone();
    if let Some(command) = input["tool_input"]["command"].as_str() {
        tool_input["command"] = json!(format!(
            "export {ROLE_VARIABLE}={ROLE_PREFIX}{role}; {command}"
        ));
    }

    tool_input
}

/// O nome do papel como o banco o grava no `agent` dos records.
fn agent_name(role: &str) -> String {
    format!("{ROLE_PREFIX}{role}")
}

fn deny(code: &'static str, reason: &str) -> RoleVerdict {
    RoleVerdict::Deny {
        code,
        reason: format!("{code}: {reason}"),
    }
}

#[cfg(test)]
mod tests;
