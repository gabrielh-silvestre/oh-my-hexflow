# Nested work items

When to consult: before dividing a work item into children, or when conducting a parent or a child through interview, planning, execution, review, or delivery.

## Conductor

The **conductor** is the agent responsible for a work item from start to end, in the flow with roles or in the self-contained flow. By default each work item, parent or child, has its own.

- **One agent for several items.** A project may have the same agent conduct several work items. It keeps the responsibilities and the reviews of each one, and only the reports it would send to itself fall away.
- **Orchestration belongs to the project.** For now, the plugin has no opinion on how to orchestrate the agents: how one is opened, with which tool, provider or model, how many run at once, and how they exchange messages, are followed and are closed.
- **Only the conductor of the top talks to the owner.** The top is the work item without a parent. Wherever a skill says to ask, show, tell or stop for the owner, the conductor of a child sends it to the conductor of its parent instead, level by level up to the top.
- **A doubt goes up, the literal answer comes down.** Each level answers only what the owner already confirmed, citing the premise by id, and sends the rest up. The answer of the owner reaches whoever asked word for word.
- **Who records.** The conductor of the top hears the owner, so it records each `confirmed_by` of the owner, on the work item of whoever asked, and sends down the id of the record with the answer. Every other record of a work item is its own conductor's, except what the conductor of the parent writes when it merges or abandons the child, or stands in for one that has no conductor yet.

### What a child reports to its parent

| When | What the report says |
|---|---|
| The spec is closed, the code starts, the PR opens | The step reached; for the PR, its link |
| It finishes: PR reviewed, CI green, no doubt open | The PR, the result of the review and of the CI, the accepted limits, and what changed for other children |
| It gets stuck | The doubt, what was tried, what stopped and what continues |
| It needs an amendment | What is wrong in the contract and which children seem affected |

While it waits for an answer, a child continues only what does not depend on it. If that cannot be separated safely, it stops everything. A child that a proposed amendment of the parent contract seems to affect stops until the answer.

### When a conductor is lost

1. The conductor of the parent confirms that the old one stopped, so that two agents never work on the same branch.
2. The old conductor writes the handoff if it still answers. If not, the conductor of the parent writes it from the database, the spec, the branch and the PR. It goes to `.omhl/notes/handoff-<slug>.md`, in the main checkout, and lists every uncommitted file, which nobody discards.
3. The new conductor checks the handoff against those sources and reports to the parent where it resumes.

The owner comes in only when one of their answers is missing, or when the lost conductor is the one of the top.

## Dividing work

- When proposing a division (proactively, or when the gap count of the work item passes the limit configured by the project, 15 by default: 15 continues, 16 stops the plan and proposes, and a limit of 0 turns this trigger off), present two genuinely distinct divisions side by side.
- For each proposed division, show a dependency diagram, a short table of what starts working in each item, with the suggested flow of each child (`solo` or `roles`, see [cycle.md](cycle.md#self-contained-flow)) and its reason, the reason for every wait, and a recommendation; if only one division makes sense, explain why only one makes sense.
- Record the division proposal and the owner's acceptance or refusal in a `Division` section of the item's interview note (`.omhl/notes/interview-<slug>.md`).
- Once a division proposal is recorded in `Division`, never propose a division again for that item.
- The owner may accept, adjust, or refuse the proposal, and chooses the flow of each child in the same answer. Record it in the `flow` of the child when opening it; changing it later needs the owner again; if the owner refuses, continue the plan where it stopped.
- If the owner accepts, record the division with the owner's literal approval (which is required before the parent branch is born), drop the in-progress plan, and resume the planning of the flow the item follows ([cycle.md](cycle.md)): at confirming the technical premises (stage 3) if an open technical gap exists, or at writing the spec (stage 4) otherwise. Consensus rounds restart from 1; a flow without them redoes its own planning from that point. If the recorded division changes before the parent branch is born, that approval no longer counts: record the owner's literal approval of the division that will be born.

## Freezing and interviewing children

- Freeze the parent contract when the aggregation branch is born.
- Track a `Children` table (`child`, `note file`, `interview`: `pending` or `closed`) in the parent's interview note.
- The conductor of the top opens and interviews all initial children one by one, including dependent ones, and hands each one already interviewed to its conductor, before starting planning on the first child.
- After opening each child, record its literal answers and confirmed premises.
- Record parent answers with no minimum; if a child is also a parent, record its answers once and count them toward its minimum as a child.
- When an ordinary work item without a branch becomes a parent, record its prior interview answers at that moment.
- Count each interview question as one answer; do not count the "ok" confirming a drafted rule or the confirmation of the parts at the start.
- Apply the minimum per child only to a `feat`, `fix`, or `refactor` child. The minimum is 5 answers unless the project sets another; a child of another type is still interviewed, with no minimum.
- In a `refactor` child, ask questions about architecture and design patterns.
- If a `feat`, `fix`, or `refactor` child is still under its minimum and no useful question is left, suggest an owner release. State the reason, the answer count, the minimum, the current ambiguity and the project limit for that ambiguity. Only the owner decides. If the owner approves, record the owner's literal approval together with those numbers.
- Until all initial interviews close, an answer may revise another child's notes.
- Mark a row `closed` only after verifying the work item, answers, and premises with `omhl get` and `omhl list`; after compaction, resume from the `Children` table.
- When a child is added by an amendment, the amendment proposal names its suggested flow; add a row to the `Children` table; that child holds only its own start.
- Before planning a child, read its ancestors with `omhl get <work-item-id>`, list the confirmed premises of each ancestor, and cite them in the child's spec under their original ids, with no new confirmation and no copy.
- Never change an inherited premise inside a child; take any correction back to the owner, and apply it to the whole sprint.

## Execution, amendments, and failed delivery

- Before starting each child, and again before opening the parent PR, bring into the parent's aggregation branch what is new in its target branch (if anything) and run the tests. Solve text-only conflicts alone and report in the summary what was joined; if a conflict forces a choice between two behaviors or the tests fail after the join, stop and take it to the owner. The conductor of the parent does this. Do not interrupt an already-open child: it receives what is new before its own merge. When a child is also a parent, its target branch is the aggregation branch of the parent above.
- Once all initial interviews close, every dependency-free child may start, in parallel with the others; how many run at once belongs to the project ([Conductor](#conductor)).
- If a child's delivery alters an answer for another child, revisit only that point before starting the other child.
- If a child finds an error or a gap in the parent contract, it reports it to the conductor of the parent, who writes the amendment proposal at once for the conductor of the top to show to the owner, stating what changes, which children seem affected, and which open children will stop and for whom they will wait; pause the affected children until the owner answers, while unaffected children continue.
- After the owner approves the amendment, record it in this order: run `omhl spec validate` on the amendment file, close each removed open child with `omhl close --abandon`, send one `omhl append` with the parent `divergence` revised to `spec-stale` and the parent `work-item` carrying the new `division` and `division.amendment`, and then send one later `omhl append` per new child. Once the division has changed, undoing the amendment is another amendment: sending the parent `divergence` back to `open` does not bring the old plan back. Each later change of the parent contract gets a new `divergence`, never an approved one reopened: the notice is keyed by the divergence, so answers given before would still count.
- If an approved amendment makes an open child wait for another child, that child stops where it is (keeping its work in its branch), resumes only when the dependency is delivered (even as `failed-delivery`), pulls the new code into its branch, and runs tests before continuing.
- Right after an approved amendment, the conductor of each direct open child answers its notice, and the conductor of the parent answers for a child that has no conductor yet (including already-interviewed children that have not started: check whether confirmed answers and rules still hold against the new contract; if any lost meaning, return to the owner with that point only and replace the rule without erasing it, and do not start the child until settled). The conductor of the parent then gathers the answers in a single table (child, answer, reason) for the owner, without waiting for approval.
- Record each child notice answer as a `divergence` node with `work_item` set to the child, `source_ref` set to the parent divergence id (`divergences.<name>`), `kind: "missing"`, and `evidence` naming the parent amendment file (see [divergence.md](divergence.md)): `no-amendment-needed` with the reason when not affected; `open` stating what is left to find out when "not known yet" or when affected with a frozen spec (until the child's own amendment reaches `spec-stale`); or `no-amendment-needed` stating the adjustment when affected and the child's spec is not frozen yet and was adjusted against the new contract.
- Changing a notice answer revises the same `divergence` (`base` = current `record_id`), preserving earlier revisions; when a "not known yet" answer changes, show it to the owner again. If the owner disagrees at any moment, revise the child `divergence` appending an `evidence` item with `source: "person:<name>"` and the owner's literal words in `summary` (without `confirmed_by`), or open a new child if the child already entered.
- If an affected child is already delivered, correct it with a new child.
- Wording-only errors that change no behavior get no amendment of their own; carry them along with the next amendment.
- When a child enters as `failed-delivery`, that state does not block its dependents, but do not start another child yet. The conductor of the parent first checks whether the fix fits directly in the aggregation branch: the fix may only make work what that child already had to deliver, with no new behavior and no contract change, and it must be tested and reviewed in that part before another child starts.
- If the fix does not fit directly in the aggregation branch or the attempt does not solve it, assign the fix to the closest child so it enters that child's spec.
- If there is no next child to take the fix, the failure does not hold the parent and goes in the parent's PR as an accepted failure.
- Tell the owner which path was used and why; the owner may change it.
- Only integration work or such a fix of a failed child goes directly into the aggregation branch.

## Child autonomy vs owner gates

- Review a child against the branch of its immediate parent, checking both its own confirmed premises and its inherited confirmed premises (skill [review](../../review/SKILL.md)).
- Before an already-reviewed child is merged, its conductor brings what entered the parent's branch since the child started and runs the tests again. If there was no conflict, that is enough. If there was a conflict, the part the conflict changed goes through a new review (and only that part; the rest of the review still holds). State in the child's summary whether there was a conflict, with whom, and how it was solved. If the tests fail after the join, the conductor of the child fixes them and reviews only what the fix changed.
- If a PR targets another branch, the merge of the [review](../../review/SKILL.md) skill refuses with `pull-request-base-mismatch` and names the right target. When the PR is open, fix its base on GitHub, wait for CI, and repeat the merge without asking, and report it in the summary. When the PR is already merged into the wrong place, stop and take it to the owner, undoing nothing on your own.
- A child is always merged into the parent's branch by the conductor of the parent immediately above, acting in that role; a separate conductor of the child never merges it. Run the merge from the worktree of the child, because the merge command needs its branch checked out. The conductor of the parent merges without asking the owner when the spec was accepted per its cycle, review passed, and CI is green; then it sends a short summary up and advances to the next unblocked child. If it finds a conflict or a broken test, it returns the child to its conductor, who solves it and reports again.
- Stop for the owner, through the conductor of the top, on a verdict with reservations, a parent contract change, a failure, or a check that requires the owner's confirmation; the merge of a parent is never covered by this autonomy.

## Parent delivery and abandonment

- `omhl gate-worktree` blocks the branch of a child on the readiness of its parent, on its sibling dependencies and, for `feat`, `fix` and `refactor`, on the owner answer minimum ([gate-worktree.md](gate-worktree.md)). `omhl gate-delivery`, `omhl close` and the merge of the [review](../../review/SKILL.md) skill enforce the same checks on the child.
- On the parent, `omhl gate-delivery`, `omhl close` and the merge of the review skill require `child-delivered:<id>` for every child still in the division (`reserved`, `open` and `abandoned` fail; `failed-delivery` counts as delivered) and `checks.aggregate-verification`, attested on the evaluated commit after the latest approved amendment ([gate-delivery.md](../../review/references/gate-delivery.md), [close.md](../../review/references/close.md)).
- Aggregate verification is done on the aggregation branch by a single `oh-my-hexflow:verifier` agent that wrote nothing in the sprint. It verifies the set against the parent contract and the approved amendments, checking the integration between parts and where each recorded failure ended, without re-reviewing the code of each child. It gives evidence for each contract and amendment item, and the result enters the explanation of the delivery to the owner.
  - An adjustment between existing parts is fixed directly in the parent branch, with a review of that part, and noted in the summary.
  - A contract behavior that no child delivered goes to the owner: a new child by amendment, or a limit accepted with the owner's literal phrase.
  - After a fix, verify again only what changed.
  - After reading the verifier's report, the conductor of the parent records only a passing result on the parent, with `omhl attest` of `checks.aggregate-verification` (`passed`, or `passed_with_warning` when the owner accepted a limit), noting what was checked and where each failure went.
- Discover the delivery format from project instruction files (`CLAUDE.md`, `AGENTS.md`, and linked pages); when none is declared, default to a text summary in the PR and in the conversation.
- Open the parent PR to the integration branch or, when the parent is also a child, to the aggregation branch of its own parent.
- In the parent PR and conversation, explain what starts working, plan differences, and accepted failures or limits.
- The conductor of the top waits for the owner's explicit "yes" before merging its parent PR. When the parent is itself a child, the "yes" is still needed: its conductor asks for it level by level, and the conductor of the parent above does the merge.
- If the target branch moves after that "yes", pull the new code in, run the tests and verify only what changed, and record `checks.aggregate-verification` again on the new commit. With no conflict and no behavior change, the "yes" holds; with either, show the diff and ask for a new "yes". `omhl` does not check this: the "yes" and the judgment stay with this skill.
- If the parent's PR was merged while children are still open, keep the parent open and ask the owner, for each one, whether to deliver it into the aggregation branch or to abandon it and remove it by amendment. Then verify the set again and, if the aggregation branch has something new, open another parent PR to the same target. Closing the parent with `omhl close --failed-delivery` ends the normal delivery of every direct child still open.
- Clean each item on the machine only when it enters its own target: the child's worktree and local branch after its merge into the parent's branch, and the parent's only after its merge into its target branch. Only what is already in the target and has no uncommitted or untracked files is deleted, and the parent's local branch is never deleted while any child is still pending (`reserved` or `open`). Files that git ignores, such as `.env`, leave with the worktree. What cannot be deleted stays with the reason, and you ask the owner; a failed or skipped cleanup neither undoes nor prevents delivery.
- When abandoning a full sprint, present a single table before any change: one row per open child across all levels with what exists (answers, spec, commits, PR, unsaved files) and a suggested `keep` or `trash` destination with the reason; show delivered children apart with their branch (kept by default, locally and on GitHub, because their code lives there). A single owner answer confirms the abandonment and all destinations, and any row may be changed; without the owner's answer, nothing is abandoned or deleted. Complete cleanup (also deleting the parent branch locally and on GitHub) happens only if the owner asks for it, and the table names which delivered children exist only in that branch.
- Keep vs. trash destinations: keeping an open child leaves a record with the idea, the confirmed rules, what is left to do, and the branch name (which is not deleted) — a GitHub issue by default when the project uses GitHub, or a local file otherwise, and the owner may choose issue, local file, or branch-only per child; show the issue text before publishing and fall back to a local file if issue creation fails. Trashing an open child deletes its folder (with unsaved files), local branch, and GitHub branch, and closes its PR with the reason while keeping `omhl` history. When a trashed child is also a parent, its row names the delivered children that exist only in its branch.
- When abandoning a single child, send one message with the removing amendment, the suggested destination, and the impact on dependent children; one "yes" holds for all three. If the removed child is also a parent, its open descendants enter the same message and leave together.
- Follow this exact order after the owner's confirmation (never deleting inside `omhl`; destructive steps are conducted by the skill via `git` and `gh` only for what is in the owner-confirmed table):
  1. Commit the unsaved files of each kept child to its branch and, when the project uses GitHub, push the branch of every kept child.
  2. Run `omhl close --abandon` with `--descendant <id>`, `--by`, `--question`, and `--answer` ([close.md](../../review/references/close.md)); abandonment is recorded before any deletion, and a failed cleanup never undoes it.
  3. For a single child, run the amendment `omhl append` (if it fails, parent delivery stays blocked until the amendment is finished, and the conductor of the parent resumes from that point).
  4. Create the issue (after showing the text) or local file for each kept child.
  5. Compare again against the owner-confirmed table — if anything changed after confirmation (such as a new file in a folder), show it again before deleting — and delete only what was in the confirmed table using `git` and `gh`. Take each folder from `git worktree list --porcelain` by the branch of the row, never from the name of the folder. A kept child's folder has no defined destination, so leave it in place and report it in the summary.
