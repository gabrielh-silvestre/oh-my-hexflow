# omhl append

- [When to use](#when-to-use)
- [Inputs](#inputs)
- [Output](#output)
- [Errors](#errors)
- [Examples](#examples)

## When to use

To record in the project database: work item, premise, gap, fact, divergence, decision, decision review, guideline and relation. It is the only generic write command; the records that have their own command (`omhl attest`, `omhl guideline retire`) do not go through here. Under Claude Code the CLI records `agent: "claude"`. The guard refuses the whole request if an item breaks a rule: nothing is recorded halfway.

## Inputs

- The request is a JSON on stdin: `{"key": "<text>", "items": [...]}`. `items` has one to fifty items. Each item has `body` and, optionally, `base` (the `record_id` it revises), `snapshot` and `external_id`. Any other key at the top of the request is `append-invalid`.
- `body` is `{"kind":"node","id":"<namespace>.<name>","type":"<type>","data":{...}}`, `{"kind":"relation","relation_type":"<name>","from":"<id>","to":"<id>"}` or `{"kind":"retirement","lineage":{"kind":"relation","relation_type":"contradicts","from":"<id>","to":"<id>"}}`, which retires a current relation. The retirement requires the `base` of the relation (the current `record_id`) and no `omhl` command reads it: send the request without `base`, the answer is `FORK_REJECTED` with `not-current` and `details[0].current` is the `base`; repeat the request with that value in `base` on the item. Another error on the first call means the relation does not exist, was already retired or is yours: do not repeat. Only the verifier and the owner retire.
- `basis` marks that the critic or the solo flow confirmed a technical premise because it read the answer in code or in a measurement; `report answers` and `report retro` show it as `technical fact`. The guard checks only the form, not the code or the measurement.
- A `confirmed` premise carries `confirmed_by` with `by` (`person:<name>`), and verbatim `question` and `answer`, copied from the human's real answer.
- A new or revised guideline carries `kind`: `business` or `architecture`.
- Options: `--db <path>` (a new path creates the database) and `--project-dir <dir>` (the folder where the search for the `.omhl.toml` marker starts; it must exist).
- `--owner-override`: belongs to the owner, outside Claude Code; an agent never passes it ([config-loosening-review.md](../../review/references/config-loosening-review.md)).
- `--format <agent|human|json>`: global option, valid before or after the subcommand. The default is `agent`; `human` shows the same facts in blocks; `json` is the output for machines.
- `key` (optional, at the top of the JSON, next to `items`; there is no `--key` flag): a text of 1 to 200 characters that you choose to identify this request, for example `gaps-limit-1`. It exists for the retry. If `append` fails without you knowing whether it recorded (`BUSY`, `STORE_ERROR`, timeout), repeat the identical request with the same `key`:
  - If the first had not recorded, the second records and returns `replayed: false`.
  - If the first had already recorded, nothing is recorded again and the output carries the same `records` with `replayed: true`. In both cases the request is done: move on.
  - The same `key` with different `items` is `IDEMPOTENCY_CONFLICT` (`path` `/key`): the `key` already belongs to another request. Use a new `key` if the content changed on purpose.
  - Only `items` counts in the comparison: the author does not. An empty `key` or one with more than 200 characters is `INVALID_INPUT`.
  - The omhl guard runs before the `key`: if the state changed and the guard started refusing the request (for example, `work-item-closed`), the retry comes out with the guard error, not with `replayed: true`.
  - A request above the item limit is accepted only when it moves a type to a breaking version, and then it goes without `key`.
  - Without `key`, the retry is a new request. A revision (with `base`) that had already recorded comes back as `FORK_REJECTED` (`not-current`) instead of `replayed`. So: a request you may have to repeat carries `key`; a quick request with no retry can go without.

### `data` fields by type

An extra field is refused. Texts have 1 to 2000 characters (`title`, 1 to 200).

| Type | Required | Optional |
|---|---|---|
| `work-item` | `title`, `status` (`open`; `closed` only through `omhl close`) | `type`, `flow` (`solo`, `roles`), `division` |
| `premise` | `text`, `status` (`assumed` or `confirmed`) | `kind` (`technical`, `business`), `origin` (`late`, only in `business`), `basis` (`code` or `measurement`, only on a technical `confirmed` premise the critic or the solo flow confirms), `work_item`, `confirmed_by` |
| `guideline` | `text` | `kind` (`business`, `architecture`), `confirmed_by` |
| `gap` | `question`, `context` | `kind` (`technical`, `business`), `work_item` |
| `divergence` | `source_ref`, `kind` (`missing`, `partial`, `contradicts`, `unrequested`), `text`, `evidence`, `resolution` (`open`, `spec-stale`, `code-fixed`, `accepted`, `no-amendment-needed`), `work_item` | `confirmed_by`, `amendment` |
| `decision` | `text`, `evidence`, `discarded` (`option`, `reason`) | `work_item` |
| `fact` (id `facts.<name>`) | `text`, `basis` (`code` or `measurement`), `source`, `work_item` | `excerpt` (literal lines); `omhl` fills `snapshot` |
| `decision-review` (id `decision-reviews.<name>`) | `decision`, `verdict` (`supported`, `unsupported`), `failed` (evidence sources; empty when `supported`), `reason` | none; `omhl` fills `judged` and `work_item` |
| `interview-answer` | `work_item`, `confirmed_by` | — |
| `answer-release` | `work_item`, `confirmed_by`, `reason`, `answers`, `min_owner_answers`, `ambiguity`, `ambiguity_limit` | — |

`discarded` is required in a new decision and in a revision of one that has it; a revision of an older decision without it may omit it.

The `source` of a fact is `path`, `path:line` or `path:first-last`, relative to the project folder (the one with `.omhl.toml`), or what was run. The line part may also be a list of lines and ranges (`path:17,198`, `path:95-97,169-173`), and one comma or semicolon at the end of the first word is ignored. A source whose first word is a file of the project needs an `excerpt`, and `basis: code` needs such a source. For what was read in a worktree, use `--project-dir <worktree>` and a path relative to it. The excerpt of a file that git does not ignore must be in the last commit of that folder, so commit first: text that is only on disk is refused. Never copy a secret value into the `excerpt` of a fact: quote only the part of the line before the value. A file that git ignores (a spec, `.ignore/`), and any file outside a repository, is read from disk. `omhl` records that commit in the data field `snapshot` of the fact; it is absent outside a repository and before the first commit.

A fact is what already exists in the code; a premise is the goal to reach after the work. Fact: "`load.rs` has two responsibilities". Premise: "`load.rs` ends with one responsibility". A fact never takes the place of the technical premise that `refactor` and `tests` require.

In a decision, `evidence.source` cites a file only through the id of a fact. Cite one fact id per source, with nothing before or after it: the note goes in `summary`.

Record the `type` when creating the work item, in `data.type`; it picks what the prefix requires.

`evidence` is a list of 1 to 20 items `{"source": "...", "summary": "..."}`. `confirmed_by` is `{"by": "person:<name>", "question": "...", "answer": "..."}`.

`division` on a `work-item` is `{"branch": "<parent-branch>", "children": [{"id": "work-items.<name>", "title": "...", "depends_on": ["work-items.<sibling>"]}], "confirmed_by": {...}, "amendment": "amendment-NN"}` (`amendment` is `amendment-NN` or `emenda-NN`, valid only after freeze, and replaces `confirmed_by` in an amended division). Rules for `division`:

- **Separate appends**: record the parent's `division` and `confirmed_by` in an earlier `append` before the request that opens any listed child. Reserving and opening the same id in one request, or two parents reserving the same id, is refused.
- **Owner approval and plan comparison**: the plan is `{branch, children}`. A proposed `division` may be recorded without `confirmed_by`. On an unchanged plan, a stored `confirmed_by` must come back identical, and a missing `confirmed_by` may be added once (even after freeze). On a changed plan before freeze, omit `confirmed_by` (proposal) or provide `confirmed_by` (`by: person:<name>`) with a new `(question, answer)` pair.
- **Freeze**: adding a first `division`, changing `{branch, children}`, or removing `division` is refused once a local branch classifies as the parent, a spec `.frozen` mark exists, or any listed child is already recorded, except that the `children` of a frozen `division` may change with a new `amendment` (`amendment-NN` or `emenda-NN`) alongside a matching parent `divergence` revision to `spec-stale` in the same `append` (and every removed child is `reserved` or `abandoned`). No amendment changes `branch`. Before freeze, removing `division` is allowed so the item continues as an ordinary work item.
- **Opening a listed child**: the reserved id must open as a `work-item` whose parent is open, has an approved `division`, has that exact `division.branch` in local git branches, and passes `omhl spec validate`.

`interview-answer` (id `interview-answers.<name>`) and `answer-release` (id `answer-releases.<name>`) require an open `work_item` persisted by an earlier append and `confirmed_by` with `by` as `person:<name>` (plugin roles are refused; only the main session transcribes them; in a division, the one of the [conductor of the top](nested-work-items.md#conductor)). In `answer-release`, `confirmed_by.question` is the literal release request, `confirmed_by.answer` is the owner's literal phrase, `answers` is an integer `0..4294967295`, `min_owner_answers` is `1..4294967295`, and `ambiguity` and `ambiguity_limit` are percent integers `0..100` (the session derives `ambiguity_limit` as `interview.threshold * 100` rounded to the nearest integer). Correct either record by revision (`base` = current `record_id`), keeping the original `work_item` (even if that item is now closed), never by appending a second node for the same question; to withdraw a release or move a misfiled record, retire the record and append to the correct open work item.

The first write of a program in a project also stores, before the items of the request, the type definitions the project lacks. They do not appear in the output, do not count towards the item limit and are not part of the `key`; the `seq` of your records is higher because of them. The namespaces `type-definitions.` and `relation-definitions.` are reserved for them.

A breaking version of a type enters only in one request that revises or retires every record of that type in force; a request that leaves one out is refused and records nothing. The refusals are in [errors.md](errors.md#refusals-about-type-versions).

## Output

Text on stdout, exit 0: `✔ append · N records` (`1 record` in the singular) and one `- <record-id> · seq S` line per recorded item, in the order of the request. The whole `<record-id>` is the `base` of a future revision. When the `key` of the request had already recorded exactly these `items`, the header gains `· replayed` (see the Inputs section). The chain head does not appear in the text. With `--format json` it is a JSON line: `chain_head` (`hash` and `seq` of the chain head), `records` (the `id` and `seq` of each recorded item) and `replayed` (`true` or `false`). When the excerpt of a fact does not start at the cited line (with a list, at none of the cited lines or inside none of the ranges), the fact is recorded and the output has a warning `excerpt-line-differs` with the fact, the source, the `line` of the occurrence nearest to the cited line (the first one of a list) and `matches`, the lines where one starts; the JSON key `warnings` exists only when there is one. An error goes to stderr, with exit 1, as text (`✘ code · message`, one `- path · code · message` line per detail and `Next:` when there is `next_step`; with `--format json`, as a JSON line).

## Errors

Each error carries the code (`error.code` in the JSON) and, in the details, the `path` of the field (never the typed content). A clap usage error (unknown option) exits with 2, with no code. The errors common to all commands are in [errors.md](errors.md).

- `input-invalid-json` (exit 1): stdin is not valid JSON. The message says the line and the column. Fix the JSON.
- `input-not-utf8` (exit 1): stdin is not UTF-8. Resend in UTF-8.
- `input-too-large` (exit 1): the request exceeded the size ceiling. Split into smaller requests.
- `input-too-deep` (exit 1): the JSON has too much nesting. Flatten the structure.
- `append-invalid` (exit 1): an unknown key or a field with the wrong shape. The `path` points at the field (for example, `base` lives on the item, not in the `body`).
- `confirmation-required` (exit 1): a `confirmed` premise, guideline or `spec-stale` divergence without `confirmed_by`. Ask the human and record the verbatim question and answer.
- `confirmation-invalid` (exit 1): the `by` does not start with `person:` or the name has fewer than 3 visible characters (except `"by": "critic"` recorded by `omhl:critic` or `"by": "solo"` recorded by `omhl:solo` on a `technical` premise), or the `confirmed_by` came on a record that does not admit it (for example, `confirmed_by` or `amendment` on a divergence that is not in `spec-stale`). Fix the field.
- `kind-missing` (exit 1): a new or revised guideline without `kind`. Add `business` or `architecture`.
- `kind-invalid` (exit 1): a guideline `kind` with another value. Use `business` or `architecture`.
- `check-label-invalid` (exit 1): a `check` `concern` or `variant` with a character outside `a-z`, `0-9` and `-`. Use 1 to 40 characters of those.
- `basis-not-allowed` (exit 1, at `body/data/basis`): `basis` on a premise that is not a technical `confirmed` one confirmed by the critic or the solo flow (an `assumed`, human-confirmed or business premise). Remove `basis`, or confirm the technical premise as the critic or the solo flow.
- `origin-invalid` (exit 1): `origin` on a premise that is not a business one (technical or without `kind`). Remove the `origin`, or mark the premise as `business`.
- `origin-immutable` (exit 1): the revision adds, changes or removes the `origin` of the premise. Keep what it already has, or record a new premise.
- `origin-required` (exit 1): the work item already has a `decision` and the new business premise does not carry `origin: late`. On creation, add `origin: late` and record again; on a revision that makes the premise a business one, record a new premise with `origin: late`, because adding `origin` in a revision gives `origin-immutable`.
- `work-item-not-found` (exit 1): the `work_item` of the premise, gap, divergence, interview answer or answer release does not exist. Record the work item first.
- `work-item-immutable` (exit 1): a revision changes the `work_item` of an `interview-answer` or `answer-release`. Keep the original `work_item`, or retire the record and append the exchange to the correct open work item.
- `type-change-loosens` (exit 1): the new work item type asks for less than the current one. Keep the current type, or ask the owner to change it with `--owner-override`, outside Claude Code.
- `check-loosening-refused` (exit 1): the revised check loosens a check already stored. Keep it blocking, with its run and on a required event, or ask the owner to retire it and declare a new one.
- `owner-override` (exit 1): `--owner-override` was passed inside Claude Code (`CLAUDECODE=1`). Nothing is read from stdin and nothing is recorded. The owner runs it in a terminal outside Claude Code.
- `work-item-closed` (exit 1): the work item is already closed. Record in an open work item.
- `use-close-work-item` (exit 1): the `status` of the work item was changed to `closed` through here. Close with `omhl close`.
- `rests-on-architecture` (exit 1): a guideline rests on a guideline of `kind` `architecture`. Rest it on a business one.
- `rests-on-target-type` (exit 1): a guideline rests on a premise. The `rests-on` relation of a guideline accepts only a guideline.
- `guideline-retire-by-command` (exit 1): the guideline retirement, or a change of its `retirement_reason`, came through `append`. Use `omhl guideline retire`.
- `guideline-retired` (exit 1): the record points at a guideline whose `force` is `retired`. Point the record at a guideline in force.
- `transposition-confirmation-required` (exit 1): declaring or revoking a complete transposition needs the owner's confirmation. Add `transposition_confirmed_by` with `by` `person:<name>` and the owner's literal question and answer.
- `transposition-confirmation-reused` (exit 1): the confirmation copies one already stored; each declaration or revocation needs a new answer from the owner. Ask the owner again and record the new literal question and answer.
- `transposition-transition-invalid` (exit 1): this change of transposition is not allowed through `append`. Declare `transposed` only from `partially-transposed` and revoke only from `transposed`; close writes `partially-transposed`.
- `adjustment-commit-invalid` (exit 1): a harness adjustment `commit` must be 40 to 64 lowercase hexadecimal characters. Pin the full lowercase SHA of the commit that made the adjustment.
- `role-unknown` (exit 1): `OMHL_ROLE` has a value outside the seven hook-managed agent roles, or was set outside Claude Code. Fix or remove the variable.
- `role-lost` (exit 1): a plugin agent sent this request, but `OMHL_ROLE` was lost on the way because another `PreToolUse` hook rewrote the command; nothing is recorded. Do not retry: tell the owner to make that hook leave commands that mention `omhl` untouched.
- `role-record-forbidden` (exit 1): the role records a node type or relation that is not its own, a divergence created outside `open`, or a relation from a node of another role or a nonexistent one. A `decision-review` is recorded only by `omhl:verifier` or `user`. Record only what the role line allows.
- `role-revision-forbidden` (exit 1): the role revises a node of another (outside allowed premise confirmation), an already confirmed premise or an already resolved divergence, changes the `kind` of a premise or gap, or moves a divergence out of `open` outside the verifier closing. Record a node of your own or ask the owner.
- `role-answer-forbidden` (exit 1): the critic links `answers` to a target that is not a `technical` gap, or `solo` answers a business or untyped gap without a person-confirmed premise. Leave the gap to the owner, confirm the premise with a person, or point at a technical gap.
- `role-retirement-forbidden` (exit 1): the caller cannot retire this node or relation, or the `contradicts` is its own. Ask the verifier or the owner.
- `field-set-by-omhl` (exit 1): the request sends `snapshot` in the data of a fact, or `judged` or `work_item` of a review. Drop the field.
- `discarded-option-required` (exit 1): a decision without `discarded`. Add the option and the reason, or record what was seen as a `fact`.
- `file-source-in-evidence` (exit 1): an `evidence.source` of a decision is a file of the project. Record a fact with that source and cite its id.
- `cited-fact-missing` (exit 1): an `evidence.source` starts with `facts.` and is not exactly the id of a current fact: the fact does not exist, is retired, or there is something beside the id, a second id included. Cite one id per source; record the fact earlier in the same request or before.
- `file-source-required` (exit 1): a fact with `basis: code` or an `excerpt` without a file of the project as source, or a file source that is absolute, has `..` or belongs to another work tree. Give the relative path, run with `--project-dir` on the work tree the message names, or record a `measurement` without excerpt.
- `excerpt-required` (exit 1): a fact with a file source and no `excerpt`. When the first word is a file only because it is the command, write the program first (`sh scripts/x.sh --flag`).
- `file-source-unreadable` (exit 1): the file is not UTF-8, is above 1 MiB or cannot be read. Record a `measurement` whose source is the command that shows it.
- `excerpt-not-found` (exit 1): the excerpt is not in the last commit of the file (for a file that git ignores, not on disk); nothing of the request is recorded. The message names the file read and the `HEAD`. Commit, then record.
- `probe-failed` (exit 1): git could not read the file of a fact in the repository. Check that git can read the repository and append again.
- `review-target-invalid` (exit 1): the decision does not exist, is retired, has no `discarded` or has no `work_item`.
- `review-failed-sources-invalid` (exit 1): `failed` has a string outside the evidence, or contradicts the `verdict`. The message lists the sources.
- `review-immutable` (exit 1): a review is revised or retired. Record a new one; the latest counts.
- `review-author-forbidden` (exit 1): the reviewer wrote a revision of the decision. Ask the verifier or a person at a terminal.
- `mixed-authors` (exit 1): the batch mixes records of the solo role with records of the main session. Send one append request per author.
- `INVALID_INPUT` (exit 1): a value of the request has an invalid form for the database (for example, a malformed semantic id, `batch-size` with an empty batch or one of more than 50 items, or `idempotency-key-format`). The `path` and the `code` of the detail say which.
- `INVALID_RECORD` (exit 1): the `data` does not match the schema of the table above, or the relation points to a nonexistent node. Each violation comes in `details`, with `code` (`required`, `enum`, `additional-properties`, `min-length`, `endpoint-not-found`, among others) and the `path` of the field; the `message` does not carry the valid values, look at the table. Fix all the listed fields at once.
- `FORK_REJECTED` (exit 1): `not-current` means the `base` is not the current record of the id; use the `current` of the detail as the new `base` (if `retired` is `true`, the record was retired: stop and warn). `lineage-in-batch`: two items of the same id in the batch; merge them.
- `IDEMPOTENCY_CONFLICT` (exit 1): the `key` already recorded a different request. The detail is `key-reused`, at `path` `/key`. Repeat the same request with the same `key`, or use a new `key` for a new request.
- `CYCLE_REJECTED` (exit 1): the relation would close a cycle (`rests-on`, `supersedes`). The `next_step` of the detail says what to do.
- `BUSY` (exit 1): another `omhl` is recording. `omhl` already tried 3 times and nothing was recorded: repeat the same command.
- `STORE_ERROR` (exit 1): database failure; the result is uncertain. Repeat the request with the same `key`: if it had already recorded, `replayed: true` comes back.
- `TYPE_NOT_FOUND` (exit 1): the `type` does not exist. Use one from the table above.
- `RELATION_TYPE_NOT_FOUND` (exit 1): the `relation_type` does not exist (`answers`, `rests-on`, `supports`, `contradicts`, `supersedes`).
- `RESERVED_ID` (exit 1): the id belongs to a native node. Choose another id.
- `amendment-divergence-not-open` (exit 1): only an open divergence can be approved with an amendment. Check the divergence status with `omhl get`.
- `amendment-invalid` (exit 1): the amendment file is missing or breaks the spec rules; the details name each problem. Fix the file and retry; the detail `amendment-not-found` says the file is not in the spec folder of the work item.
- `input-unreadable` (exit 1): stdin could not be read. Check what is piped to the command.
- `id-namespace` (exit 1): the node id is outside the namespace of its type (e.g. `premises.` for a premise). Fix the id prefix.
- `reactivation-unsupported` (exit 1): the `base` points to a retired node; a retired node cannot be revived. Record a new node with a new id.
- `division-invalid` (exit 1): the `division.children` list has an invalid id, duplicate id, dependency cycle, unknown or self dependency, or collides with an existing item or another parent. Fix the child list, or abandon the existing item and use a new child id.
- `division-confirmation-reused` (exit 1): `division.confirmed_by` reuses the same `(question, answer)` pair as the stored approval on a changed plan. Ask the owner a new question with `person:<name>`.
- `division-approval-immutable` (exit 1): the division plan did not change, so the stored `confirmed_by` and `amendment` cannot be dropped or altered. Copy the stored `division.confirmed_by` and `division.amendment` into the revision.
- `division-amendment-reserved` (exit 1): `division.amendment` is only valid after the division is frozen. Omit `amendment` before freeze and update the plan with `confirmed_by`.
- `division-amendment-not-approved` (exit 1): a frozen division cannot change without a matching approved parent amendment in the same request. Validate the amendment file, close any removed open children with `omhl close --abandon`, and send the parent `divergence` revision to `spec-stale` with that `amendment` together with the parent `division` in one `omhl append` (or revise the divergence back to `open` first if it was already sent alone).
- `division-child-not-abandoned` (exit 1): a child removed from a frozen division is still `open`, `delivered`, or `failed-delivery` rather than `reserved` or `abandoned`. Abandon an open child with `omhl close --abandon` before the `omhl append` that removes it, or keep an already delivered or failed child in the division.
- `division-branch-mismatch` (exit 1): `division.branch` does not match the project branch format for the parent work item. Use the parent's formatted branch.
- `division-frozen` (exit 1): the work item already has a local branch, a spec `.frozen` mark, or a recorded child, so a late first division, plan change, or removal is refused. Finish as an ordinary item or abandon and restart a new parent for late division, or record a divergence and approved amendment to change the children of a frozen plan; its `branch` never changes.
- `parent-not-eligible` (exit 1): the parent is not yet eligible to open a reserved child. Record `division.confirmed_by`, create the parent branch, or fix `omhl spec validate` on the parent.

## Examples

Records a gap and the `answers` relation from a premise to it, in the same request:

```omhl-example fixture=project
$ omhl append <<'EOF'
{"items":[{"body":{"kind":"node","id":"gaps.limit","type":"gap","data":{"question":"What is the row limit?","context":"CSV export.","work_item":"work-items.w1"}}},{"body":{"kind":"relation","relation_type":"answers","from":"premises.p1","to":"gaps.limit"}}]}
EOF
✔ append · 2 records
- <record-id> · seq 22
- <record-id> · seq 23
```

With `--format json` the answer also carries the chain head:

```omhl-example fixture=project
$ omhl append --format json <<'EOF'
{"items":[{"body":{"kind":"node","id":"work-items.w8","type":"work-item","data":{"title":"Export PDF","status":"open"}}}]}
EOF
{"chain_head":{"hash":"<hash>","seq":22},"records":[{"id":"<record-id>","seq":22}],"replayed":false}
```

Creates the work item (step 2 of the protocol):

```omhl-example fixture=project
$ omhl append <<'EOF'
{"items":[{"body":{"kind":"node","id":"work-items.w9","type":"work-item","data":{"title":"Export CSV","status":"open"}}}]}
EOF
✔ append · 1 record
- <record-id> · seq 22
```

Refusal by the schema: the same work item without `title`:

```omhl-example fixture=project
$ omhl append <<'EOF'
{"items":[{"body":{"kind":"node","id":"work-items.w9","type":"work-item","data":{"status":"open"}}}]}
EOF
2> ✘ INVALID_RECORD · record content is invalid
2>   - /items/0/body/data/title · required · required
# exit 1
```

The same request, with the same `key`, twice: the second returns `replayed: true` and does not record again:

```omhl-example fixture=project
$ omhl append <<'EOF'
{"key":"gap-limit-1","items":[{"body":{"kind":"node","id":"gaps.limit","type":"gap","data":{"question":"What is the row limit?","context":"CSV export.","work_item":"work-items.w1"}}}]}
EOF
✔ append · 1 record
- <record-id> · seq 22
$ omhl append <<'EOF'
{"key":"gap-limit-1","items":[{"body":{"kind":"node","id":"gaps.limit","type":"gap","data":{"question":"What is the row limit?","context":"CSV export.","work_item":"work-items.w1"}}}]}
EOF
✔ append · 1 record · replayed
- <record-id> · seq 22
```

The same `key` with other content is refused with `IDEMPOTENCY_CONFLICT`:

```omhl-example fixture=project
$ omhl append <<'EOF'
{"key":"gap-limit-1","items":[{"body":{"kind":"node","id":"gaps.limit","type":"gap","data":{"question":"What is the row limit?","context":"CSV export.","work_item":"work-items.w1"}}}]}
EOF
✔ append · 1 record
- <record-id> · seq 22
$ omhl append <<'EOF'
{"key":"gap-limit-1","items":[{"body":{"kind":"node","id":"gaps.limit","type":"gap","data":{"question":"What is the row limit?","context":"Excel export.","work_item":"work-items.w1"}}}]}
EOF
2> ✘ IDEMPOTENCY_CONFLICT · idempotency key was used with different items
2>   - /key · key-reused
# exit 1
```

Refusal: `confirmed_by` on a divergence that is not `spec-stale` (when closing as `code-fixed` or `accepted`, omit `confirmed_by` and `amendment`):

```omhl-example fixture=project
$ omhl append <<'EOF'
{"items":[{"body":{"kind":"node","id":"divergences.limit","type":"divergence","data":{"source_ref":"CMP-001","kind":"missing","text":"The export has no row limit.","evidence":[{"source":"src/export.rs","summary":"No limit is applied."}],"resolution":"code-fixed","work_item":"work-items.w1","confirmed_by":{"by":"person:ana","question":"q","answer":"a"}}}}]}
EOF
2> ✘ confirmation-invalid · confirmation-invalid at /items/0/body/data/confirmed_by
2>   - /items/0/body/data/confirmed_by · confirmation-invalid
# exit 1
```

Refusal: a `confirmed` premise without `confirmed_by`:

```omhl-example fixture=project
$ omhl append <<'EOF'
{"items":[{"body":{"kind":"node","id":"premises.p2","type":"premise","data":{"text":"Dates are UTC.","status":"confirmed","kind":"business","work_item":"work-items.w1"}}}]}
EOF
2> ✘ confirmation-required · confirmation-required at /items/0/body/data/confirmed_by
2>   - /items/0/body/data/confirmed_by · confirmation-required
# exit 1
```

Refusal: the `by` without the `person:` prefix:

```omhl-example fixture=project
$ omhl append <<'EOF'
{"items":[{"body":{"kind":"node","id":"premises.p4","type":"premise","data":{"text":"Dates are UTC.","status":"confirmed","kind":"business","work_item":"work-items.w1","confirmed_by":{"by":"ana","question":"q","answer":"a"}}}}]}
EOF
2> ✘ confirmation-invalid · confirmation-invalid at /items/0/body/data/confirmed_by/by
2>   - /items/0/body/data/confirmed_by/by · confirmation-invalid
# exit 1
```

Refusal: a premise of a work item that does not exist:

```omhl-example fixture=project
$ omhl append <<'EOF'
{"items":[{"body":{"kind":"node","id":"premises.p3","type":"premise","data":{"text":"Dates are UTC.","status":"assumed","kind":"technical","work_item":"work-items.zz"}}}]}
EOF
2> ✘ work-item-not-found · work-item-not-found at /items/0/body/data/work_item
2>   - /items/0/body/data/work_item · work-item-not-found
# exit 1
```

Refusal: a guideline without `kind`:

```omhl-example fixture=project
$ omhl append <<'EOF'
{"items":[{"body":{"kind":"node","id":"guidelines.g1","type":"guideline","data":{"text":"Be brief."}}}]}
EOF
2> ✘ kind-missing · the guideline has no kind
2>   - /items/0/body/data/kind
2> Next: set kind to business or architecture in the item data and append again.
# exit 1
```

Refusal: stdin is not JSON:

```omhl-example fixture=project
$ omhl append <<'EOF'
not json
EOF
2> ✘ input-invalid-json · input is not valid JSON at line 1 column 2
# exit 1
```
