# Plugin and project boundary

The plugin brings behavior to every project that installs it. This page says, for each behavior, whether it belongs to the plugin, to a choice the project makes, or to this repository alone. Terms are in [GLOSSARY.md](../GLOSSARY.md).

## Method

What the plugin imposes on every project that uses it: a premise confirmed by a human before anything rests on it, a decision anchored on a guideline or a premise, a spec that is frozen once approved, the history kept in a graph, and the roles of the agents.

A project does not turn a Method behavior off. Changing one is a change of the plugin itself. It lives in the plugin (skills, agents, hooks) and in the `omhl` binary.

## Optional default configuration

What the project chooses. It stays off until the project turns it on, unless its row in the table below says it is on by default; then the project can change it in its `.omhl/`. The default is a suggestion of the plugin, never an obligation: a project that does not copy the example of a behavior that is off does not get it.

The example lives in `plugin/examples/` (see [its README](../plugin/examples/README.md)) or as a default inside the binary. The project's own copy lives in its `.omhl/`.

## Exclusive to this repository

What only this repository needs: its checks, its conventions and the language of its code and documents. It lives here, in `.omhl/`, `AGENTS.md` and the documents of the repository, and never in the plugin. A project that installs the plugin must not notice it.

## When the class is unclear

The owner decides. Until the owner chooses a class, the behavior is not planned, built or reviewed as if it had one. The delivery that moves a behavior from one class to another edits the row of that behavior in the table below, in the same delivery.

The directive `.omhl/guidelines/boundary-classification.toml` carries this rule into the planning, the execution and the review.

## Classification

`Today` says how the code differs from that, and says `none` when the behavior is already where its class puts it.

| Behavior | Class | Where it lives | Today |
|---|---|---|---|
| The lock of the spec | Method | The `spec-lock` hook of the plugin and the `omhl` binary | none |
| The role hook of the agents | Method | The `agent-role` hook of the plugin and the matrix in the frontmatter of `plugin/agents/` | none |
| The context injected at session start | Method | The `session-start` hook of the plugin, with the context rendered by the `omhl` binary from the graph | none |
| The native checks | Optional default configuration | The native catalog of the binary, off until a project turns each one on | none |
| The refusal of `close` | Method | The `omhl` binary, with the options and codes in the page of the command `close` of the plugin | none |
| The example guidelines | Optional default configuration | The files in `plugin/examples/guidelines/`; the binary keeps no copy of any guideline text and no guideline node | To turn one on, copy its example into the project's `.omhl/guidelines/` and run `omhl load` |
| The guideline `measure-before-performance-ceiling` | Optional default configuration | The example `plugin/examples/guidelines/measure-before-performance-ceiling.toml`; this repository's copy is `.omhl/guidelines/measure-before-performance-ceiling.toml` | To turn it on, copy the example into the project's `.omhl/guidelines/` and run `omhl load` |
| The native test guidelines (unit, integration, e2e, writing) | Optional default configuration | The files in `plugin/skills/test-guidelines/` of the plugin, which the `subagent-start` hook reads and injects into the planner, the critic and the code-reviewer in the flow with roles, and which the main session reads once and passes to `verifier` in the self-contained flow; the binary keeps no copy of their text and no graph node for them | Each of the `[tests]` keys `unit`, `integration`, `e2e` and `writing` of the project's `.omhl/workflow.toml` takes `"native"` (the default), `"off"` or a repository path to the project's own text |
| The branch name format | Optional default configuration | A default of the binary that `.omhl/workflow.toml` of the project can change | `<type>/wi-<id>__<slug>` unless `branch.format` declares another template; `main` is the only fixed name, and each other branch outside the format must be declared in `[[branch.exception]]` |
| The matrix of requirements by prefix | Optional default configuration | A default of the binary that `require` in `[prefix.<type>]` of the `.omhl/workflow.toml` of the project adds to | On in every marked project: without a `workflow.toml`, the binary applies its own matrix |
| The commit mark | Optional default configuration | The command `plugin/commands/omhl-commit-mark.md`, used only by a project that declares a `dry-run-with-mark` exception | Required by every `before-commit` run on a branch declared with `mode = "dry-run-with-mark"`; another `mode` of the exception does without it |
| The git hooks (`omhl hooks install`) | Optional default configuration | The command of the binary, run in each clone of a project that declares `[git] hooks = true` in its `.omhl/workflow.toml`; with that key, the session start warns when the clone's hooks are missing or outdated | The command installs a fixed set of git hooks: the project cannot pick one |
| Auto-fix on `before-commit` (`fix`) | Optional default configuration | A project check's `fix` field and [rust-fmt.toml](../plugin/examples/checks/rust-fmt.toml); off unless a project declares `fix` on a `before-commit` check | Rules in [mechanical-gates.md](mechanical-gates.md) |
| The use of GitHub | Optional default configuration | The `[provider]` table of the `.omhl/workflow.toml` of the project, which replaces the manual merge of the pull request with `omhl merge` (resolving the target from `division.branch` or `branch.integration`, reading CI on already-merged PRs when unattested at `HEAD`, and tidying the target in its checked-out worktree while guarding pending children) | none |
| The birth mark of a branch | Method | The `branch-birth` hook of the plugin, which freezes the spec of a new work item branch in every marked project | none |
| The warning of a push to `main` | Optional default configuration | The `command-guard` and `mcp-write-warning` hooks of the plugin, on when the project declares `[provider]`; they warn on a push or an MCP write that reaches `main` or the default branch of the provider | none |
| The creation gate of a branch | Optional default configuration | The `command-guard` hook of the plugin, on when the `.omhl/workflow.toml` of the project declares `[creation_gate] enabled = true` (also enforces the [parent division branch checks](../plugin/skills/directives-flow/references/gate-worktree.md) when the item has a division, and `omhl gate-worktree` outputs `base` on `matrix-satisfied` from `division.branch` or `branch.integration`) | none |
| The merge guards | Optional default configuration | The `command-guard` and `mcp-merge-guard` hooks of the plugin, on when the project declares `[provider]` | none |
| The worktree folder line in `info/exclude` | Optional default configuration | The `omhl` binary, which writes the folder of `[worktree] dir` of the project's `.omhl/workflow.toml` | On in every marked project: without `[worktree] dir`, the binary uses `.worktrees` |
| Guideline transposition | Method | [transposition.md](../plugin/skills/directives-flow/references/transposition.md), [harness-locations.md](../plugin/skills/directives-flow/references/harness-locations.md), the `omhl` binary (guideline axes, `harness-adjustment`, close pinning) and filtered `list` in plugin agents and role views | none |
| Work item division, freeze, child opening, and inherited confirmed premises | Method | The `omhl` binary (catalog schema, append guard, Engine proofs, `Omhl::nesting`, matrix evaluation, and spec validation) | none |
| Parent division amendment and child amendment notices | Method | The `omhl` binary (`catalog.json`, `guard/division.rs`, `Engine::check_division_proofs`, `Engine::amendment_notices`), [nested-work-items.md](../plugin/skills/directives-flow/references/nested-work-items.md), [divergence.md](../plugin/skills/directives-flow/references/divergence.md), and [append.md](../plugin/skills/directives-flow/references/append.md) | none |
| Structural sprint and work item tree (`omhl tree`) | Method | The `omhl` binary (`Omhl::nesting`, revision diffing for amendment additions and removals, plan-only hold summary) and [tree.md](../plugin/skills/directives-flow/references/tree.md) | none |
| Interview answer and owner release recording | Method | The `omhl` binary (`interview-answer` and `answer-release` schemas, append guard, `Omhl::owner_answer_facts`, scoped `omhl report answers`) and [append.md](../plugin/skills/directives-flow/references/append.md) | none |
| The `[nesting]` limits (`min_owner_answers`, `max_gaps`) | Optional default configuration | A default of the binary (`min_owner_answers = 5`, `max_gaps = 15`; `0` disables each limit independently) that `[nesting]` in the project's `.omhl/workflow.toml` can change | On in every marked project: without `[nesting]`, the binary applies defaults `5` and `15` |
| The language of the plugin texts | Method | The skills, agents and references of the plugin, written in English | none |
| The language injected into the plugin agents | Method | The `subagent-start` hook of the plugin, which passes the `language` option of the plugin, or else the `language` setting of Claude Code, to each `oh-my-hexflow:*` agent | none |
| Conducting a parent work item and its children (proposing a division, interviews first, child autonomy, and the owner's explicit yes for the parent) | Method | [nested-work-items.md](../plugin/skills/directives-flow/references/nested-work-items.md) | none |
| The responsibilities of the conductor of a work item (who talks to the owner, how a doubt goes up, who merges a child, what a child reports, and how another conductor takes over) | Method | [nested-work-items.md](../plugin/skills/directives-flow/references/nested-work-items.md#conductor) | none |
| One conductor per work item | Optional default configuration | A default of [nested-work-items.md](../plugin/skills/directives-flow/references/nested-work-items.md#conductor) that the project can change by having one agent conduct several work items. For now, the plugin has no opinion on how to orchestrate the agents: the tool, the provider, the model, how many run at once and how they exchange messages belong to the project | On by default |
| Cascade abandonment of a parent and its open descendants | Method | `omhl close --abandon` (`catalog.json`, `adapters/cli.rs`, `Engine::abandon`, `Omhl::abandon_work_item`, `adapters/text/gate.rs`), [nested-work-items.md](../plugin/skills/directives-flow/references/nested-work-items.md), and [close.md](../plugin/skills/review/references/close.md) | none |
| The form of the parent delivery | Optional default configuration | A text summary in PR and conversation by default, replaced by the form the project declares in its instruction files (`CLAUDE.md`, `AGENTS.md`, and linked pages) | none |
| The local telemetry | Optional default configuration | The `omhl` binary, which keeps the [telemetry file](telemetry.md) beside the database and reports on it (`omhl report usage`); `[telemetry] enabled` in the project's `.omhl/workflow.toml` turns it off | On in every marked project: without the key, every run that returns is recorded, except one with `--db` |
| The self-contained flow and `omhl:solo` author resolution | Method | [cycle.md](../plugin/skills/directives-flow/references/cycle.md#self-contained-flow), `omhl` binary (`Engine::append` resolution and `omhl:solo` matrix), and [verifier.md](../plugin/agents/verifier.md) | none |
| The experimental install | Optional default configuration | The script `scripts/omhl-experimental.sh`, published with the experimental pre-release and run by the person in each project, as [experimental-install.md](experimental-install.md) teaches; the session start notice comes from the hook script of the plugin | Off until the person installs it in a project |
| The language and the emoji rule of the code | Exclusive to this repository | `AGENTS.md` and the lints `non_ascii_idents` and `clippy::non_ascii_literal` | none |
| The scripts `scripts/graph-sync.sh` and `scripts/bump-version.sh` and the hook of `.claude/settings.json` | Exclusive to this repository | The files themselves, in this repository; the plugin carries none of them | none |
| The checks and the conventions of this repository | Exclusive to this repository | `.omhl/checks/`, `.omhl/guidelines/`, `AGENTS.md` and `CONTRIBUTING.md` | none |
| The runbook that measures the refusals of `omhl` | Exclusive to this repository | [refusal-runbook.md](refusal-runbook.md) and `scripts/refusal-cases.py` | none |
| The issue intake: rules, forms, labels and the triage agent | Exclusive to this repository | [issues.md](issues.md), `.github/ISSUE_TEMPLATE/` and `.github/workflows/issue-triage-label.yml` | none |
| Child start/delivery blocks and parent aggregate verification | Method | `omhl` (`native/mod.rs`, `delivery_gate.rs`, `gate_worktree.rs`, `Engine::child_requirements`, `Engine::nesting_blocks`), [nested-work-items.md](../plugin/skills/directives-flow/references/nested-work-items.md), [gate-worktree.md](../plugin/skills/directives-flow/references/gate-worktree.md), [native-checks.md](../plugin/skills/directives-flow/references/native-checks.md), [gate-delivery.md](../plugin/skills/review/references/gate-delivery.md) and [close.md](../plugin/skills/review/references/close.md) | none |

## Where text lives

Each kind of text has one home, and each fact lives in one home only. The other side links to it and does not copy it.

- `plugin/skills/*/references/`: what the agent consumes while it works, such as the reference of a command or the steps of a protocol.
- `plugin/examples/`: the files a project copies into its `.omhl/`.
- `docs/`: what describes the plugin and the binary to whoever studies them.
- `README.md`: what whoever uses the plugin needs, including the [update notices](../README.md#avisos-de-atualização).
- `CONTRIBUTING.md`: what whoever develops the plugin needs.

The rule covers the text the plugin brings to a project and applies to every work item that follows. An obligation that holds only for this repository is not part of it: it lives in `.omhl/guidelines/` and, described as the class Exclusive to this repository, on this page.
