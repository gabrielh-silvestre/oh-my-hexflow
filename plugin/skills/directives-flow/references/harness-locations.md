# Harness locations for transposed directives

When to consult: when choosing where a transposed guideline should live in **Claude Code** or in **omhl**-driven surfaces.

Use the **block-only-without-judgment** rule for **Hooks** and **Checks**: prefer a hook or check when the behavior is a hard block or a fixed mechanical gate without the agent re-deciding policy on every turn.

## Instruction files

Project and user instruction files (**Claude Code** `CLAUDE.md`, `AGENTS.md`, and nested copies) carry standing rules for every session. Good for short, always-on constraints that must not depend on a skill being loaded.

## Rules

Cursor rules, Claude rules blocks, and similar scoped rule files apply by path or by mode. Good when the directive targets a subtree or a workflow without polluting the whole repo instruction file.

## Skills

Plugin and project skills (`SKILL.md` and their `references/`) load on demand. Good for protocols, command references, and multi-step flows the agent should read only when the task matches.

## Agents

Agent prompts under `plugin/agents/` (and project-defined agents) define role contracts: tools, output shape, and which `omhl` commands the role runs. Good when the directive changes how a subagent behaves, not what the main session reads at start.

## Hooks

**Claude Code** and harness hooks run at session, tool, or commit boundaries. Good for enforcement the model cannot skip; must satisfy **block-only-without-judgment** when the directive is only “do not do X”.

## Settings

Editor and harness settings (`.claude/settings.json`, plugin settings) toggle tools, models, and hook wiring. Good for enabling a capability or a guardrail without duplicating prose in an instruction file.

## Checks

**omhl** checks (`.omhl/checks/` and native checks) run at git events. Good for mechanical verification tied to commits or pushes; same **block-only-without-judgment** bar as hooks when the intent is “fail the hook if …”.