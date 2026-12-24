# The cycle with the agents

When to consult: before starting a work item that will go through the plugin agents, or to know which step of the cycle you are in. Who plays each role and what the main session passes to each one is in [roles.md](roles.md). Steps 2 to 8 have the skill [plan-consensus](../../plan-consensus/SKILL.md); steps 9 and 10, the skill [review](../../review/SKILL.md).

**Before step 1.** In `feat` and `fix`, the main session runs the business interview with the owner (skill [interview](../../interview/SKILL.md)): rounds of questions until the ambiguity reaches 20% by default, and only then step 1 records the work item and the confirmed business premises. In the other prefixes the interview runs only at the owner's request. The state of the rounds stays in `.omhl/notes/`, outside the database and outside the spec.

In the **flow with roles**, the cycle has ten steps.

1. **Work item.** The main session records `work-items.<id>` with `omhl append`, with the chosen prefix and slug.
2. **Analyst.** `oh-my-hexflow:analyst` records `assumed` premises and gaps, each gap with `kind` (`technical` or `business`).
3. **Confirmation.** What is business goes to the human, who confirms inside the session. What is technical goes to the critic (`oh-my-hexflow:critic`). When the critic confirms it because it read the answer in code or in a measurement, it sets `basis` (`code` or `measurement`) on the premise. A gap without `kind` goes to the human.
4. **Planner.** `oh-my-hexflow:planner` creates the spec with `omhl spec init` and writes it in `.omhl/specs/wi-<id>__<slug>/`; it validates it with `omhl spec validate` until it passes.
5. **Architect.** `oh-my-hexflow:architect` records each `decision` with `rests-on` to the anchor. It does not answer a gap: the answer is a premise.
6. **Critic.** `oh-my-hexflow:critic` records, for each architect decision it evaluates, a `decision` of its own with `rests-on` and links it, to the architect decision, with a `supports` or `contradicts`; it confirms a technical premise and answers a `technical` gap.
7. **Consensus.** Round 1 is steps 5 and 6; without acceptance, `oh-my-hexflow:architect` (and `oh-my-hexflow:planner`, if the spec changes) revises and `oh-my-hexflow:critic` judges again, in at most 3 rounds in total. Without acceptance in the third, the main session stops and shows the impasse to the owner. A late premise (`origin: late`) confirmed by the owner until the spec is frozen, at the birth of the work item branch, reopens the plan: the round counts in the 3 and the impasse goes to the owner; after the freeze, it enters only by `divergence` and, if the spec was wrong, by `amendment-NN`. The critic verdict stays only in the message between the agents.
8. **Spec and worktree.** With acceptance, `oh-my-hexflow:verifier` retires the resolved `contradicts`; then come the final check with `omhl spec validate`, the dependency check against delivered work items (rule in [SKILL.md](../SKILL.md), "The order of the protocol"), `omhl gate-worktree`, the worktree and the implementation.
9. **Review.** `oh-my-hexflow:code-reviewer`, `oh-my-hexflow:security-reviewer` and `oh-my-hexflow:verifier` review the delivery.
10. **PR and closing.** The PR body carries the table of the critic decisions ([tracking-table.md](tracking-table.md)); then comes `omhl gate-delivery`. With `[provider]` on, `omhl merge` merges the PR and closes the work item; without it, a person merges the PR and the closing is `omhl close`. Both go through the skill [review](../../review/SKILL.md), step 8.

For a parent or a child, read [nested-work-items.md](nested-work-items.md) for who conducts it and who talks to the owner ([Conductor](nested-work-items.md#conductor)), and for the opening, recording, amendment, and closing order across the division.

The roles of each step, as data: the `role-<role>` skills of the agents and the tests read this block; the numbered list above is the prose.

```yaml omhl-cycle
stages:
  - {n: 1,  name: work-item,           roles: [session]}
  - {n: 2,  name: analyst,             roles: [analyst]}
  - {n: 3,  name: confirmation,        roles: [critic, session]}
  - {n: 4,  name: planner,             roles: [planner]}
  - {n: 5,  name: architect,           roles: [architect]}
  - {n: 6,  name: critic,              roles: [critic]}
  - {n: 7,  name: consensus,           roles: [planner, architect, critic]}
  - {n: 8,  name: spec-and-worktree,   roles: [verifier, session]}
  - {n: 9,  name: review,              roles: [code-reviewer, security-reviewer, verifier]}
  - {n: 10, name: pr-and-closing,      roles: [session]}
```

**Light path (`chore` and `docs`).** There is no spec: the consensus stays in steps 2 and 3 (the critic only in the mode of step 3), with no planner or rounds and without steps 4 to 7, and step 8 shrinks to `omhl gate-worktree`. The skill [plan-consensus](../../plan-consensus/SKILL.md) describes the path in the "Light path" section.

**Without `name`.** The main session calls the `oh-my-hexflow:*` agents without the `name` parameter. With `name`, the agent runs without the `omhl-allow` matrix and without the preloaded view (its skill does not arrive), and, by the design of the `agent-role` hook, what it records must come out as `claude`. Each call also names the language of the conversation with the person, as a fallback to the `SubagentStart` hook, never as the only channel ([roles.md](roles.md)).

## Self-contained flow

Use this flow when the owner chooses it at the start of a work item.

1. **Start question and resuming.** Before starting a work item, ask the owner whether the delivery follows the **self-contained flow** or the **flow with roles**, giving your recommendation and its reason. Recommend **self-contained** when the decisions are already made or the risk is low; recommend **roles** when there are design choices with real alternatives, a change in what blocks or protects, or several parts of the system at once. Skip the question if the request already names the flow, or if the work item is a child: the owner chose its flow with the division ([nested-work-items.md](nested-work-items.md#dividing-work)). A work item without a recorded `flow` follows the flow with roles. When resuming an open work item, read `flow` with `omhl get work-items.<id>` and its records with `omhl list --where work_item=work-items.<id> --limit 200` ([list.md](list.md#when-to-use)).
2. **Record `flow` first.** Record the choice in the `flow` field (`"solo"` or `"roles"`) of the `work-item` before the premises, in an `omhl append` request of its own. A batch never mixes `omhl:solo` and `claude` authors (`mixed-authors`).
3. **Planning stages with no subagent.** Execute the stages required by the work item's prefix ([matrix.md](matrix.md)) yourself, with **no subagent** before the review: interview (`feat` and `fix`, or when requested) and spec (`feat` and `fix`) when required, premises (`kind` required; technical premises confirmed with `confirmed_by.by: "solo"`, a literal question, and the evidence as the answer; business premises confirmed only by a human with `person:<name>`), and one `decision` (anchored with `rests-on`) per choice that had a real alternative. `omhl:solo` never confirms a business premise, never closes a divergence except its own answer to a parent amendment notice ([nested-work-items.md](nested-work-items.md#execution-amendments-and-failed-delivery)), and never retires a node or relation.
4. **Effective test rules.** Before planning or writing tests, read the effective `unit`, `integration`, `e2e`, and `writing` rules from `[tests]` in the main checkout's `.omhl/workflow.toml`: for each enabled key, read its project-relative rule file or, for `"native"` (and omitted keys), `plugin/skills/test-guidelines/<key>.md` in the installed plugin; skip keys set to `"off"`; if `.omhl/workflow.toml` or a replacement file cannot be read, fall back to `"native"` with a warning. Use these texts to write the tests, and pass the same texts and enabled levels in the solo `verifier` request.
5. **Self-critique and tests before code.** Before writing code, critique your own plan and fix the spec directly without recording the critique in the graph. Write the tests before the production code, from the spec or confirmed premises.
6. **When to stop and ask again.** Stop and ask the owner again which flow to follow when: (a) the delivery requires a business decision the owner has not made, (b) it contradicts a confirmed guideline or confirmed decision, or (c) it reaches a part of the system outside the request. Size alone is never a reason to stop. The owner chooses between continuing, switching to the flow with roles, or cutting scope. On a switch, update `flow` on the open `work-item` (`base` set to its `record_id`); confirmed premises remain valid.
7. **Review.** Call `oh-my-hexflow:verifier` once with the diff (`base` and `HEAD`), the absolute spec folder (if any), confirmed premises, scope, and effective test rules, stating it is the review of a self-contained delivery; when `.omhl/workflow.toml` or `.omhl/checks/` changed, include the inputs listed in [config-loosening-review.md](../../review/references/config-loosening-review.md). Fix findings, then call `oh-my-hexflow:verifier` once more to check only the fixes and close fixed divergences as `code-fixed` with fresh evidence; there is no third call.
8. **Open findings, credentials, and PR.** Before `omhl gate-delivery`, list open divergences (`omhl list --type divergence --where work_item=work-items.<id> --where resolution=open`); if any remain open, stop and take them to the owner (fix, accept, or switch flow). Take any verifier finding without a reference to the owner and list it in the PR body with their answer. Include in the PR table one row for each divergence opened by the verifier (take the ids from the verifier's first report) with its final state, even when `accepted` by the owner (`author.agent` becomes `claude`). Call `oh-my-hexflow:security-reviewer` separately whenever the change touches a credential (whether or not a local credential check exists), passing the text of the project's credential check when it has one; if a local credential check exists and no credential was touched, present its inapplicability to the owner for `omhl attest`.
9. **Amending a frozen spec.** Draft the amendment in `.omhl/notes/<id>-amendment-NN-draft.md`, critique the draft yourself without calling `oh-my-hexflow:critic`, create `amendment-NN.md` (or `emenda-NN.md` in an old Portuguese folder), validate with `omhl spec validate`, and record `spec-stale` only with the owner's literal approval.

The start question, self-critique, tests before code, the three stop-and-reask triggers, the single review with one fix check, and the separate `security-reviewer` call are instructions to the session; no guard or gate enforces them.

What the frozen spec, the divergence and the amendment ask for at any step stays in [SKILL.md](../SKILL.md).
