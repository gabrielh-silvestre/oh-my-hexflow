# Guideline transposition into the harness

When to consult: when moving a repository guideline into the host harness (Claude Code rules, skills, hooks, and related surfaces) without dropping traceability in the graph. Harness, harness adjustment, transposition, force and transposition state are defined in the project glossary. Where each host surface lives is in [harness-locations.md](harness-locations.md).

## Procedure

1. **Work item.** Open a work item for the transposition. Every `harness-adjustment` node and every `transposes` relation carries that `work_item`.

2. **One commit per adjustment.** Make one git commit per harness change you intend to pin at close. Squash several file edits into that commit when they belong to the same adjustment.

3. **Record the adjustment.** Before close, append a `harness-adjustment` node with the new text, the open `work_item`, and a `transposes` relation to the source guideline. You may record several adjustments on the same work item, each with its own commit at close.

4. **Commit pinned at close.** On every close that delivers the work item (see the review skill close and merge pages), each adjustment must carry the lowercase-hex `commit` that introduced the harness change. Ancestor checks use the snapshotted `HEAD` of the delivery. Successful close moves every transposed in-force guideline from `not-transposed` to `partially-transposed`.

5. **Overview and declaration.** Use `omhl get` on the guideline and `omhl list --type harness-adjustment` scoped to the work item to review what was recorded. When the owner agrees the harness copy matches the intent, declare complete transposition (`partially-transposed` → `transposed`) or revoke it (`transposed` → `partially-transposed`) through `omhl append` with a fresh `transposition_confirmed_by`.

## Merge strategy

No merge strategy is required. The graph records commits and relations; how the team merges the branch is a project choice.

## When squash or rebase breaks the pinned SHA

After squash or rebase, commits that existed only on the feature branch may no longer be reachable from `main`. If the original work item is closed with `omhl close --abandon` or with failed delivery, the adjustment does not hold (`holds: false` on `omhl get`) and you record the harness change again under a new open work item. That follow-up work item pins a commit that is an ancestor of its own HEAD: typically its own branch commit or the already integrated squash commit already on the integration branch when you close. Refusing to pin the squash SHA on the *original* closed work item is not a separate rule; it follows from the ancestry check on that work item's closing `HEAD`.

## Where the adjustment SHA lives after integration

On squash or rebase, the pinned commit may leave the main branch. On GitHub the **read-only** hidden ref **`refs/pull/<n>/head`** keeps the PR head **after the branch is deleted** and is fetched with an explicit **`git fetch origin pull/<n>/head`** (**a default clone does not fetch it**). GitHub documents removal of that ref only through a Support **sensitive-data removal** request.

When the ref is gone, read the adjustment diff only inside the `merge_commit` stored on the `pull-request` node, merged with the other adjustments of that PR. Use **`omhl get`** on the guideline and **`omhl list --type harness-adjustment`** to see work items, commits, and holding status; do not rely on `main` alone for historical SHAs.

## Related commands

- `omhl append` — record adjustments and owner declarations ([append.md](append.md)).
- `omhl close` — pin commits and write `partially-transposed`; with provider integration, the merge step listed in the review skill does the same ([review](../../review/SKILL.md)).
- `omhl guideline retire` — retire the guideline, with the reason and what took its place ([guideline-retire.md](guideline-retire.md)).