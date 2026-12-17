# Nested work items

When to consult: before dividing a work item into children, or when conducting a parent or a child through interview, planning, execution, review, or delivery.

## Dividing work

- When proposing a division (proactively, or when the gap count of the work item passes the limit configured by the project, 15 by default: 15 continues, 16 stops the plan and proposes, and a limit of 0 turns this trigger off), present two genuinely distinct divisions side by side.
- For each proposed division, show a dependency diagram, a short table of what starts working in each item, the reason for every wait, and a recommendation; if only one division makes sense, explain why only one makes sense.
- Record the division proposal and the owner's acceptance or refusal in a `Division` section of the item's interview note (`.omhl/notes/interview-<slug>.md`).
- Once a division proposal is recorded in `Division`, never propose a division again for that item.
- The owner may accept, adjust, or refuse the proposal; if the owner refuses, continue the plan where it stopped.
- If the owner accepts, record the division with the owner's literal approval (which is required before the parent branch is born), drop the in-progress plan, and resume the planning of the flow the item follows ([cycle.md](cycle.md)): at confirming the technical premises (stage 3) if an open technical gap exists, or at writing the spec (stage 4) otherwise. Consensus rounds restart from 1; a flow without them redoes its own planning from that point. If the recorded division changes before the parent branch is born, that approval no longer counts: record the owner's literal approval of the division that will be born.

## Freezing and interviewing children

- Freeze the parent contract when the aggregation branch is born.
- Track a `Children` table (`child`, `note file`, `interview`: `pending` or `closed`) in the parent's interview note.
- Open and interview all initial children one by one, including dependent ones, before starting planning on the first child.
- After opening each child, record its literal answers and confirmed premises.
- Record parent answers with no minimum; if a child is also a parent, record its answers once and count them toward its minimum as a child.
- When an ordinary work item without a branch becomes a parent, record its prior interview answers at that moment.
- Count each interview question as one answer; do not count the "ok" confirming a drafted rule or the confirmation of the parts at the start.
- Apply the minimum per child only to a `feat`, `fix`, or `refactor` child. The minimum is 5 answers unless the project sets another; a child of another type is still interviewed, with no minimum.
- In a `refactor` child, ask questions about architecture and design patterns.
- If a `feat`, `fix`, or `refactor` child is still under its minimum and no useful question is left, suggest an owner release. State the reason, the answer count, the minimum, the current ambiguity and the project limit for that ambiguity. Only the owner decides. If the owner approves, record the owner's literal approval together with those numbers.
- Until all initial interviews close, an answer may revise another child's notes.
- Mark a row `closed` only after verifying the work item, answers, and premises with `omhl get` and `omhl list`; after compaction, resume from the `Children` table.
- When a child is added by an amendment, add a row to the `Children` table; that child holds only its own start.
- Before planning a child, read its ancestors with `omhl get <work-item-id>`, list the confirmed premises of each ancestor, and cite them in the child's spec under their original ids, with no new confirmation and no copy.
- Never change an inherited premise inside a child; take any correction back to the owner, and apply it to the whole sprint.

## Execution, amendments, and failed delivery

- Once all initial interviews close, start dependency-free children in parallel.
- If a child's delivery alters an answer for another child, revisit only that point before starting the other child.
- If a parent contract error or gap is found, propose the amendment to the owner at once, stating what changes, which children seem affected, and which open children will stop and for whom they will wait; pause the affected children until the owner answers, while unaffected children continue.
- After the owner approves the amendment, record it in this order: run `omhl spec validate` on the amendment file, close each removed open child with `omhl close --abandon`, send one `omhl append` with the parent `divergence` revised to `spec-stale` and the parent `work-item` carrying the new `division` and `division.amendment`, and then send one later `omhl append` per new child. Once the division has changed, undoing the amendment is another amendment: sending the parent `divergence` back to `open` does not bring the old plan back.
- If an approved amendment makes an open child wait for another child, that child stops where it is (keeping its work in its branch), resumes only when the dependency is delivered (even as `failed-delivery`), pulls the new code into its branch, and runs tests before continuing.
- Right after an approved amendment, answer the notice for every direct open child (including already-interviewed children that have not started: check whether confirmed answers and rules still hold against the new contract; if any lost meaning, return to the owner with that point only and replace the rule without erasing it, and do not start the child until settled) and show the owner a single table (child, answer, reason) without waiting for approval.
- Record each child notice answer as a `divergence` node with `work_item` set to the child, `source_ref` set to the parent divergence id (`divergences.<name>`), `kind: "missing"`, and `evidence` naming the parent amendment file (see [divergence.md](divergence.md)): `no-amendment-needed` with the reason when not affected; `open` stating what is left to find out when "not known yet" or when affected with a frozen spec (until the child's own amendment reaches `spec-stale`); or `no-amendment-needed` stating the adjustment when affected and the child's spec is not frozen yet and was adjusted against the new contract.
- Changing a notice answer revises the same `divergence` (`base` = current `record_id`), preserving earlier revisions; when a "not known yet" answer changes, show it to the owner again. If the owner disagrees at any moment, revise the child `divergence` appending an `evidence` item with `source: "person:<name>"` and the owner's literal words in `summary` (without `confirmed_by`), or open a new child if the child already entered.
- If an affected child is already delivered, correct it with a new child.
- Wording-only errors that change no behavior get no amendment of their own; carry them along with the next amendment.
- When a child enters as `failed-delivery`, that state does not block its dependents, but do not start another child yet. First check whether the fix fits directly in the aggregation branch: the fix may only make work what that child already had to deliver, with no new behavior and no contract change, and it must be tested and reviewed in that part before another child starts.
- If the fix does not fit directly in the aggregation branch or the attempt does not solve it, assign the fix to the closest child so it enters that child's spec.
- If there is no next child to take the fix, the failure does not hold the parent and goes in the parent's PR as an accepted failure.
- Tell the owner which path was used and why; the owner may change it.
- Only integration work or such a fix of a failed child goes directly into the aggregation branch.

## Child autonomy vs owner gates

- Review a child against the branch of its immediate parent, checking both its own confirmed premises and its inherited confirmed premises (skill [review](../../review/SKILL.md)).
- Take a child to merge into the parent's branch without asking the owner when its spec was accepted per its cycle, review passed, and CI is green; then show a short summary and advance to the next unblocked child.
- Stop for the owner on a verdict with reservations, a parent contract change, a failure, or a check that requires the owner's confirmation; the merge of a parent is never covered by this autonomy.

## Parent delivery and abandonment

- Start the parent delivery only when every child of the current division is delivered (a `failed-delivery` counts as delivered).
- On the aggregation branch, verify the whole set against the parent contract after the latest approved amendment, and repeat the verification if the branch changes.
- Discover the delivery format from project instruction files (`CLAUDE.md`, `AGENTS.md`, and linked pages); when none is declared, default to a text summary in the PR and in the conversation.
- Open the parent PR to the integration branch or, when the parent is also a child, to the aggregation branch of its own parent.
- In the parent PR and conversation, explain what starts working, plan differences, and accepted failures or limits.
- Wait for the owner's explicit "yes" before merging the parent PR, including when the parent is itself a child.
- If a child is abandoned, hold the parent until an amendment removes or replaces that child and redoes the dependencies that pointed to it.
- Before abandoning a parent, show the owner the exact list of open descendants that will be lost and how to save what matters; abandon only the list the owner confirmed, and keep what was already delivered as delivered.
