use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{Value, json};

use crate::app::ProcessRunner;
use crate::app::action::{Action, Caller};
use crate::app::error::AppError;
use crate::app::input::{absolute_path, read_json_input};
use crate::app::runtime::Runtime;
use crate::app::{
    AgentRoleEnv, EditInput, LanguageRungs, Replacement, RoleVerdict, SpecLockEvent, Tool, Verdict,
    agent_role as check_agent_role, language_line, record_main_call, record_role_claim,
    resolve_language, settings_language, spec_lock as check_spec_lock, user_settings_language,
};
use crate::app::{
    BashEvent, GuardOutcome, MergeToolEvent, PUSH_WARNING_TIMEOUT, ProviderAccess, WriteToolEvent,
    branch_birth as check_branch_birth, command_guard as check_command_guard, heal_branch_marks,
    merge_tool_guard as check_mcp_merge_guard, write_tool_warning as check_mcp_write_warning,
};
use crate::app::{ExtensionKind, Group, RunOutcome, Target, created_branches, test_rule_parts};
use crate::project::Env;

/// Nunca bloqueia: uma falha de leitura vai ao stderr, e a rede do `session-start` cobre a marca que faltou.
pub fn branch_birth(stdin: &mut impl Read, err: &mut impl Write) -> RunOutcome {
    let result = read_json_input(stdin)
        .and_then(|input| bash_event(&input))
        .and_then(|event| check_branch_birth(&event));
    match result {
        Ok(_) => RunOutcome::success(),
        Err(error) => {
            let _ = writeln!(err, "{}", error.to_json());
            RunOutcome::refused(ExitCode::SUCCESS, &error)
        }
    }
}

pub fn command_guard(
    stdin: &mut impl Read,
    out: &mut impl Write,
    err: &mut impl Write,
    env: &Env<'_>,
) -> RunOutcome {
    let runner = ProcessRunner::new();
    let gh = ProviderAccess {
        runner: &runner,
        timeout: PUSH_WARNING_TIMEOUT,
    };
    let mut branches = Vec::new();
    let run = pre_tool_use(stdin, out, err, ExitCode::SUCCESS, |input| {
        let event = bash_event(input)?;
        branches = created_branches(&event.command);
        check_command_guard(&event, &gh, env).map(guard_decision)
    });

    run.about(branches.into_iter().map(Target::Branch).collect())
}

pub fn mcp_merge_guard(
    stdin: &mut impl Read,
    out: &mut impl Write,
    err: &mut impl Write,
) -> RunOutcome {
    // Falha fechada: o script troca a saída não zero por 2, que bloqueia o merge.
    pre_tool_use(stdin, out, err, ExitCode::from(1), |input| {
        let field = |name: &str| input["tool_input"][name].as_str().map(str::to_owned);
        let event = MergeToolEvent {
            cwd: absolute_path(&input["cwd"])?,
            owner: field("owner"),
            repo: field("repo"),
        };
        check_mcp_merge_guard(&event).map(guard_decision)
    })
}

pub fn mcp_write_warning(
    stdin: &mut impl Read,
    out: &mut impl Write,
    err: &mut impl Write,
) -> RunOutcome {
    let runner = ProcessRunner::new();
    let gh = ProviderAccess {
        runner: &runner,
        timeout: PUSH_WARNING_TIMEOUT,
    };
    pre_tool_use(stdin, out, err, ExitCode::SUCCESS, |input| {
        let field = |name: &str| input["tool_input"][name].as_str().map(str::to_owned);
        let event = WriteToolEvent {
            cwd: absolute_path(&input["cwd"])?,
            owner: field("owner"),
            repo: field("repo"),
            branch: field("branch"),
        };
        check_mcp_write_warning(&event, &gh).map(guard_decision)
    })
}

fn bash_event(input: &Value) -> Result<BashEvent, AppError> {
    Ok(BashEvent {
        cwd: absolute_path(&input["cwd"])?,
        command: input["tool_input"]["command"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
    })
}

/// What the hook prints, if anything, and the code its run reports.
#[derive(Default)]
struct Decision {
    output: Option<Value>,
    code: Option<String>,
    warnings: BTreeMap<String, u64>,
}

impl Decision {
    fn deny(code: &str, reason: &str) -> Decision {
        Decision {
            output: Some(
                json!({ "permissionDecision": "deny", "permissionDecisionReason": reason }),
            ),
            code: Some(code.to_owned()),
            ..Decision::default()
        }
    }
}

fn guard_decision(outcome: GuardOutcome) -> Decision {
    Decision {
        output: guard_output(&outcome),
        code: outcome.code,
        warnings: outcome.warnings,
    }
}

/// Sem negação nem aviso, nada sai no stdout.
fn guard_output(outcome: &GuardOutcome) -> Option<Value> {
    let mut decision = json!({});
    if let Some(reason) = &outcome.deny {
        decision["permissionDecision"] = json!("deny");
        decision["permissionDecisionReason"] = json!(reason);
    }
    if !outcome.context.is_empty() {
        decision["additionalContext"] = json!(outcome.context.join("\n"));
    }

    (outcome.deny.is_some() || !outcome.context.is_empty()).then_some(decision)
}

pub fn session_start(
    stdin: &mut impl Read,
    out: &mut impl Write,
    err: &mut impl Write,
    env: &Env<'_>,
) -> RunOutcome {
    match context_for_session(stdin, err, env) {
        Ok(None) => RunOutcome::success(),
        Ok(Some(SessionContext {
            text,
            git_notice,
            code,
        })) => {
            let mut output = json!({
                "hookSpecificOutput": {
                    "hookEventName": "SessionStart",
                    "additionalContext": text,
                }
            });
            // O `additionalContext` não aparece no chat, e quem corrige o git é a pessoa.
            if let Some(notice) = git_notice {
                output["systemMessage"] = json!(notice);
            }
            let _ = writeln!(out, "{output}");
            RunOutcome {
                code,
                ..RunOutcome::success()
            }
        }
        Err(error) => {
            let _ = writeln!(err, "{}", error.to_json());
            RunOutcome::refused(ExitCode::from(1), &error)
        }
    }
}

/// Nunca bloqueia nem falha: sem idioma nem regra de teste a injetar, sai mudo com 0; uma falha ao ler as regras de teste vira aviso no contexto.
pub fn subagent_start(stdin: &mut impl Read, out: &mut impl Write, env: &Env<'_>) -> RunOutcome {
    let input = read_json_input(stdin).ok();
    let cwd = input
        .as_ref()
        .and_then(|input| input["cwd"].as_str().map(PathBuf::from));
    let agent_type = input
        .as_ref()
        .and_then(|input| input["agent_type"].as_str());
    let project = non_empty(env.claude.project_dir.as_deref())
        .map(PathBuf::from)
        .or(cwd)
        .filter(|dir| dir.is_absolute());
    let user = non_empty(env.claude.config_dir.as_deref())
        .map(PathBuf::from)
        .or_else(|| non_empty(env.home).map(|home| Path::new(home).join(".claude")));
    let project_file = |name: &str| project.as_ref().map(|dir| dir.join(".claude").join(name));
    let managed = settings_language(env.claude.managed_settings.as_deref());
    let local = settings_language(project_file("settings.local.json").as_deref());
    let shared = settings_language(project_file("settings.json").as_deref());
    let personal = user_settings_language(user.map(|dir| dir.join("settings.json")).as_deref());
    let language = resolve_language(&LanguageRungs {
        plugin_option: env
            .claude
            .plugin_option_language
            .as_deref()
            .and_then(OsStr::to_str),
        managed: managed.as_deref(),
        local: local.as_deref(),
        project: shared.as_deref(),
        user: personal.as_deref(),
    });

    let mut parts: Vec<String> = language.as_deref().map(language_line).into_iter().collect();
    parts.extend(test_rule_parts(
        agent_type,
        project.as_deref(),
        env.plugin_root.map(Path::new),
    ));

    if !parts.is_empty() {
        let output = json!({
            "hookSpecificOutput": {
                "hookEventName": "SubagentStart",
                "additionalContext": parts.join("\n\n"),
            }
        });
        let _ = writeln!(out, "{output}");
    }

    RunOutcome::success()
}

fn non_empty(value: Option<&OsStr>) -> Option<&OsStr> {
    value.filter(|text| !text.is_empty())
}

/// Só a recusa de `--format agent|human` sai com 2, e vem antes de o hook rodar; a negação vai no JSON, e um erro interno antes de reconhecer a spec libera a escrita, com a linha de erro no stderr; depois do reconhecimento, a falha de git ou de leitura nega com `spec-lock-unavailable`. Quem decide o código de saída que bloqueia é o `omhl-hook.sh`, cujo ramo sem o binário sai com `exit 0` fora de projeto marcado (`docs/directives-flow.md`). Além das specs, nega a mudança do `specs.dir` no `workflow.toml` principal com spec congelada (`spec-dir-frozen`), qualquer edição sob um `.git` de projeto omhl (`git-dir-protected`) e a edição que deixaria o marcador do projeto inválido (`marker-protected`).
pub fn spec_lock(stdin: &mut impl Read, out: &mut impl Write, err: &mut impl Write) -> RunOutcome {
    let mut notices = Vec::new();
    let mut edited = None;
    let mut run = pre_tool_use(stdin, out, err, ExitCode::SUCCESS, |input| {
        let event = spec_lock_event(input)?;
        if let SpecLockEvent::Edit { file_path, .. } = &event {
            edited = Some(Target::SpecPath(file_path.clone()));
        }
        let outcome = check_spec_lock(event)?;
        notices = outcome.notices;

        Ok(match outcome.verdict {
            Verdict::Allow => Decision::default(),
            Verdict::Deny { code, reason } => Decision::deny(code, &reason),
        })
    });
    // Os avisos acompanham a decisão: a negação vai no stdout e uma linha por aviso, no stderr.
    for notice in notices {
        let _ = writeln!(err, "{}", notice.to_json());
        run.code.get_or_insert_with(|| notice.code().to_owned());
    }

    run.about(edited.into_iter().collect())
}

/// Ferramenta que não edita sai antes de ler o `file_path`: o evento dela não precisa dele.
fn spec_lock_event(input: &Value) -> Result<SpecLockEvent, AppError> {
    let Some(tool) = input["tool_name"].as_str().and_then(Tool::parse) else {
        return Ok(SpecLockEvent::NotAnEdit);
    };

    Ok(SpecLockEvent::Edit {
        tool,
        file_path: absolute_path(&input["tool_input"]["file_path"])?,
        input: edit_input(tool, &input["tool_input"]),
    })
}

/// O que a ferramenta vai gravar; campo ausente ou com tipo errado vira `Unreadable`, e quem decide vê o que fazer.
fn edit_input(tool: Tool, tool_input: &Value) -> EditInput {
    match tool {
        Tool::Write => tool_input["content"]
            .as_str()
            .map(|content| EditInput::Write {
                content: content.to_owned(),
            }),
        Tool::Edit => replacement(tool_input).map(EditInput::Edit),
        Tool::MultiEdit => tool_input["edits"]
            .as_array()
            .and_then(|edits| edits.iter().map(replacement).collect())
            .map(EditInput::MultiEdit),
    }
    .unwrap_or(EditInput::Unreadable)
}

fn replacement(value: &Value) -> Option<Replacement> {
    let replace_all = match &value["replace_all"] {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        _ => return None,
    };

    Some(Replacement {
        old: value["old_string"].as_str()?.to_owned(),
        new: value["new_string"].as_str()?.to_owned(),
        replace_all,
    })
}

/// Mesmo contrato do `spec_lock`; o Bash, o Monitor e a tool Agent. O que passa segue o fluxo normal de permissão; só a linha de chamadas do papel e leitores recebe `allow`.
pub fn agent_role(
    stdin: &mut impl Read,
    out: &mut impl Write,
    err: &mut impl Write,
    env: &Env<'_>,
    groups: &[Group],
) -> RunOutcome {
    let role_env = AgentRoleEnv {
        plugin_root: env.plugin_root.map(Path::new),
        groups,
    };

    pre_tool_use(stdin, out, err, ExitCode::SUCCESS, |input| {
        Ok(match check_agent_role(input, &role_env) {
            RoleVerdict::Pass => {
                record_main_call(env, input);
                Decision::default()
            }
            RoleVerdict::Deny { code, reason } => Decision::deny(code, &reason),
            RoleVerdict::Rewrite {
                approval,
                updated_input,
            } => {
                record_role_claim(env, input);
                let mut output = json!({ "updatedInput": updated_input });
                if let Some(reason) = approval {
                    output["permissionDecision"] = json!("allow");
                    output["permissionDecisionReason"] = json!(reason);
                }
                Decision {
                    output: Some(output),
                    ..Decision::default()
                }
            }
        })
    })
}

fn pre_tool_use(
    stdin: &mut impl Read,
    out: &mut impl Write,
    err: &mut impl Write,
    on_error: ExitCode,
    decide: impl FnOnce(&Value) -> Result<Decision, AppError>,
) -> RunOutcome {
    match read_json_input(stdin).and_then(|input| decide(&input)) {
        Ok(Decision {
            output,
            code,
            warnings,
        }) => {
            if let Some(mut output) = output {
                output["hookEventName"] = json!("PreToolUse");
                let _ = writeln!(out, "{}", json!({ "hookSpecificOutput": output }));
            }
            RunOutcome {
                code,
                warnings,
                ..RunOutcome::success()
            }
        }
        Err(error) => {
            let _ = writeln!(err, "{}", error.to_json());
            RunOutcome::refused(on_error, &error)
        }
    }
}

struct SessionContext {
    text: String,
    git_notice: Option<String>,
    /// A failure that did not keep the context from the session.
    code: Option<String>,
}

fn context_for_session(
    stdin: &mut impl Read,
    err: &mut impl Write,
    env: &Env<'_>,
) -> Result<Option<SessionContext>, AppError> {
    let cwd = absolute_path(&read_json_input(stdin)?["cwd"])?;
    let runtime = match Runtime::discover(&cwd, None, env) {
        Ok(runtime) => runtime,
        Err(error) if error.code() == "no-marker" => return Ok(None),
        Err(error) => return Err(error),
    };
    // A rede da marca de nascimento: uma falha aqui não tira o contexto da sessão.
    let healed = heal_branch_marks(&cwd);
    if let Err(error) = &healed {
        let _ = writeln!(err, "{}", error.to_json());
    }
    let mut app = runtime.app()?;
    let caller = Caller::hook();
    let mut rendered = app.dispatch(&caller, &Action::Render)?;
    let Value::String(mut text) = rendered["text"].take() else {
        return Err(AppError::render_failed());
    };
    // A dry run never writes: the hook only tells what `omhl load` would do.
    let checked = app.dispatch(&caller, &Action::Load { dry_run: true });
    if let Some(line) = extension_notice(&checked) {
        text.push_str(&format!("\n{line}\n"));
    }
    let notices: Vec<String> = [runtime.git_notice(), app.git_hooks_notice()]
        .into_iter()
        .flatten()
        .collect();
    for line in &notices {
        text.push_str(&format!("\n{line}\n"));
    }
    let git_notice = (!notices.is_empty()).then(|| notices.join("\n"));

    Ok(Some(SessionContext {
        text,
        git_notice,
        code: healed.err().map(|error| error.code().to_owned()),
    }))
}

fn extension_notice(checked: &Result<Value, AppError>) -> Option<String> {
    match checked {
        Ok(report) => {
            let notes: Vec<String> = [
                pending_note(report),
                orphan_note(report),
                guideline_orphan_note(report),
            ]
            .into_iter()
            .flatten()
            .collect();

            (!notes.is_empty()).then(|| notes.join("\n"))
        }
        Err(error) => Some(warning(error)),
    }
}

fn pending_note(report: &Value) -> Option<String> {
    let pending: usize = ["created", "revised", "relations_created"]
        .iter()
        .map(|key| report[key].as_array().map_or(0, Vec::len))
        .sum();

    (pending > 0).then(|| {
        let tenant = report["tenant"].as_str().unwrap_or_default();

        format!(
            "NOTE: {pending} extension change(s) not loaded into tenant {tenant}; run omhl load"
        )
    })
}

fn orphans_of(report: &Value, kind: ExtensionKind) -> Vec<&str> {
    report["orphans"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|id| id.starts_with(kind.id_prefix()))
        .collect()
}

/// Own line for guidelines: `omhl check retire` does not cover them, so the note leaves it out.
fn guideline_orphan_note(report: &Value) -> Option<String> {
    let orphans = orphans_of(report, ExtensionKind::Guideline);

    (!orphans.is_empty()).then(|| {
        format!(
            "NOTE: {} guideline(s) have no file in this working tree: {}; if this branch or worktree predates the guideline, rebase it onto main (or restore the file)",
            orphans.len(),
            orphans.join(", ")
        )
    })
}

fn orphan_note(report: &Value) -> Option<String> {
    let orphans = orphans_of(report, ExtensionKind::Check);

    (!orphans.is_empty()).then(|| {
        format!(
            "NOTE: {} check(s) have no file in this working tree: {}; if this branch or worktree predates the check, rebase it onto main (or restore the file); omhl check retire <id> is permanent for every clone and branch (the id never comes back), so run it only after the file removal is merged",
            orphans.len(),
            orphans.join(", ")
        )
    })
}

/// Only codes and counts: file names and contents never reach the agent context.
fn warning(error: &AppError) -> String {
    let reasons = match error.code() {
        "extensions-invalid" => issue_counts(error),
        code => code.to_owned(),
    };

    format!("WARNING: extensions not checked ({reasons}); run omhl load --dry-run for details")
}

fn issue_counts(error: &AppError) -> String {
    let mut counts = BTreeMap::new();
    for code in error.detail_codes() {
        *counts.entry(code).or_insert(0_usize) += 1;
    }

    counts
        .iter()
        .map(|(code, count)| format!("{code} x{count}"))
        .collect::<Vec<_>>()
        .join(", ")
}
