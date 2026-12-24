# omhl gate-delivery

## Who uses it, at which stage and with which filter

| Role | Stage | Command |
|---|---|---|
| session | plan-consensus 8, review 8, review rules | `omhl gate-delivery` |

## When to use

Before opening or merging the pull request of a work item, to know whether everything the gate asks for is already recorded. It is read-only: it records nothing and holds for an open or closed work item. The gate charges the **current commit** (`HEAD`): after any new commit, the checks need to be attested again. `omhl close` runs this same gate and records the result.

## Inputs

- `<WORK_ITEM>`: the work item id, like `work-items.w1`. It must exist.
- `--db <path>` and `--project-dir <dir>`: as in the other commands. A `--db` with a new path creates the database; `--project-dir` must exist.
- `--format <agent|human|json>`: global option, valid before or after the subcommand. The default is `agent`; `human` shows the same facts in blocks; `json` is the output for machines.
- `--base <ref>`: the base of the loosening review; the review reads the diff from the merge-base it prints to `HEAD`, and a pull request without `--base` is not recognized as a repair PR.
- It needs a git repository with a clean tree: the gate reads `HEAD` and its tree. It also reads the `.omhl/workflow.toml` of the main directory, which says which native checks are on ([native-checks.md](../../directives-flow/references/native-checks.md)).

## Output

Text on stdout, exit 0, **even with the gate failed**: the header symbol says the result (`✔ gate-delivery · delivery · passed · 7 questions` when it passes, `✘ gate-delivery · delivery · not passed · 7 questions · 4 failed` when it fails). Each question gets a `✔` or `✘` line with the `label`, the `kind` (omitted when it repeats the `label`), `matched N` (how many records answer it) and, when there are any, `failing <ids>` (the ids that fail) and `N omitted` (how many the report left unlisted). The `next_step` of the first failing question that carries one goes in the `Next:`; that of the others stays in the `next_step` field below its own line. With `--format json` it is a JSON line with `gate` (`delivery`), `passed`, `questions` and `chain_head`; each question carries `label`, `kind`, `passed`, `matched`, `failing`, `omitted` and, on a failed question that has one, `next_step`. The gate passes when all the questions pass, in order:

- one `occurred` question per required check: there must be an attestation with `ok: true` for the check and work item pair, tied to `HEAD` (to the tree of `HEAD`, for a check with a tree `snapshot`). The required ones are the native checks `checks.run-tests` (`before-commit`) and `checks.ci-green-before-merge` (`before-merge`) that `[native] checks` turns on, plus the project checks with `blocking = true` and event `before-commit`, `before-push` or `before-merge`. A native check that is off gets no question, and a project check never replaces a native one that is on: both are asked, each with its own attestation. The failed question of a native check carries the text of the check in `next_step`: that is where the text is read, since the session context does not carry it;
- for a check with `run`, the question `spec-digest-match:<check>`: the attestation must have been recorded with the check's current definition (if you edited the TOML after `check run`, run `omhl load` and the check again). On a native check, this failed question carries the text of the check in `next_step` too;
- `no-open-contradiction`: no decision of the work item contradicts another;
- `decisions-anchored` and `anchors-confirmed`: every decision of the work item rests (`rests-on`) on a confirmed guideline or premise.

Nested work items add `requirement` questions of class `refuse`, which `--force` does not bypass ([nested-work-items.md](../../directives-flow/references/nested-work-items.md)):

- on a child: `parent-open:<id>`, `parent-division-approved:<id>`, `parent-branch-exists:<id>`, `parent-spec-valid:<id>`, `dependency-delivered:<id>` and, for `feat`, `fix` and `refactor`, `owner-answers-minimum`;
- on a parent with a division: `child-delivered:<id>` for every child in it, and `checks.aggregate-verification`, which holds with an attestation on `HEAD` recorded after the latest approved amendment.

A check that failed in `check run` does not count: its question comes out with `matched 0`, as if it had never run; the cause is in `omhl byproduct`. A **manual** check (without `run`) gets the outcome of `omhl attest`; a check with `run`, of `omhl check run`. A check with `blocking = false` does not enter the gate.

## Errors

An error goes to stderr, with exit 1, as text (`✘ code · message`; with `--format json`, as a JSON line). A missing `<WORK_ITEM>` is a clap usage error, with exit 2 and no code. A failed gate is **not** an error. The errors common to all commands are in [errors.md](../../directives-flow/references/errors.md).

- `work-item-not-found` (exit 1): the work item does not exist (or the id belongs to another node type). The pointer is `/work_item`. Check the id.
- `INVALID_INPUT` (exit 1): the id has an invalid form (`semantic-id-format`). The `path` of the detail says which argument.
- `work-item-type-unknown` (exit 1): the work item has no type the project's matrix knows. Record the type with `omhl append` or name the branch with its prefix.
- `review-base-invalid` (exit 1): `--base` does not name a commit, is the same commit as `HEAD`, or the target branch (the parent's `division.branch` for a child per [nested-work-items.md](../../directives-flow/references/nested-work-items.md), else `branch.integration`) has no local ref. Pass the target branch the pull request targets.
- `snapshot-dirty` (exit 1): the tree has an uncommitted change. Commit and repeat.
- `probe-failed` (exit 1): git did not answer (outside a repository, or in one with no commits). Run inside a checkout with at least one commit.
- `invalid-workflow-config` (exit 1): the `.omhl/workflow.toml` of the main directory is not accepted (a bad key or value, an unsupported version, a symbolic link, a file that is not UTF-8 or one above the size limit). The gate refuses before asking anything, except for the repair pull request (`--base` naming a diff that only fixes the file), and the error never turns a native check on or off. The other exception is `close --abandon` (`--abandon`), which does not evaluate the gate. Fix the file; `omhl load --dry-run` details it.
- `main-dir-unknown` (exit 1): the main directory could not be resolved from this checkout. Check the repository.
- `gate-inconsistent` (exit 1): another write reached the database while the gate was reading it, so the answer would mix two states. Run the command again.

## Examples

With no attestation at all, the gate fails. Each required check appears with `matched 0` and its class (`warn` or `refuse`; only a failed `refuse` question stops `close`). The type requirements come last as `requires:*`, here with `requires:spec` failing because the spec is not valid (the fixture turns on `checks.run-tests` and `checks.ci-green-before-merge`):

```omhl-example fixture=native-checks
$ omhl gate-delivery work-items.w1
✘ gate-delivery · delivery · not passed · 9 questions · 5 failed
✘ checks.run-tests · warn · occurred · matched 0
✘ checks.ci-green-before-merge · refuse · occurred · matched 0
  next_step: wait until every check run on the head commit is green; if one fails, fix it, push, and run CI again
✘ checks.ok · refuse · occurred · matched 0
✘ spec-digest-match:checks.ok · refuse · occurred · matched 0
✔ no-open-contradiction · matched 0
✔ decisions-anchored · anchored · matched 0
✔ anchors-confirmed · anchored · matched 0
✔ requires:business-premise · requirement · matched 1
✘ requires:spec · refuse · requirement · matched 1
  next_step: make the spec valid with omhl spec validate
Next: run the project's test suite and confirm it passes before creating a commit.
```

The same gate, in JSON (the `passed` and the fields of each question that the text summarizes):

```omhl-example fixture=native-checks
$ omhl gate-delivery work-items.w1 --format json
{"chain_head":{"hash":"<hash>","seq":23},"gate":"delivery","passed":false,"questions":[{"class":"warn","failing":[],"kind":"occurred","label":"checks.run-tests","matched":0,"next_step":"run the project's test suite and confirm it passes before creating a commit","omitted":0,"passed":false},{"class":"refuse","failing":[],"kind":"occurred","label":"checks.ci-green-before-merge","matched":0,"next_step":"wait until every check run on the head commit is green; if one fails, fix it, push, and run CI again","omitted":0,"passed":false},{"class":"refuse","failing":[],"kind":"occurred","label":"checks.ok","matched":0,"omitted":0,"passed":false},{"class":"refuse","failing":[],"kind":"occurred","label":"spec-digest-match:checks.ok","matched":0,"omitted":0,"passed":false},{"failing":[],"kind":"no-open-contradiction","label":"no-open-contradiction","matched":0,"omitted":0,"passed":true},{"failing":[],"kind":"anchored","label":"decisions-anchored","matched":0,"omitted":0,"passed":true},{"failing":[],"kind":"anchored","label":"anchors-confirmed","matched":0,"omitted":0,"passed":true},{"failing":[],"kind":"requirement","label":"requires:business-premise","matched":1,"omitted":0,"passed":true},{"class":"refuse","failing":[],"kind":"requirement","label":"requires:spec","matched":1,"next_step":"make the spec valid with omhl spec validate","omitted":0,"passed":false}]}
```

With the two native checks attested by hand and the mechanical check run, on the same commit, the checks pass and only the `requires:spec` requirement still fails:

```omhl-example fixture=native-checks
$ omhl attest checks.run-tests work-items.w1 --outcome passed
✔ attest · checks.run-tests · work-items.w1 · passed · snapshot <snapshot>
$ omhl attest checks.ci-green-before-merge work-items.w1 --outcome passed
✔ attest · checks.ci-green-before-merge · work-items.w1 · passed · snapshot <snapshot>
$ omhl check run --event before-push --format json
{"blocked":[],"checks_planned":1,"event":"before-push","recorded":true,"results":[{"blocking":true,"check":"checks.ok","duration_ms":"<ms>","exit_code":0,"ok":true,"outcome":"passed","timed_out":false,"truncated":false}],"snapshot":{"id":"<commit>","kind":"git-commit"},"work_item":"work-items.w1"}
$ omhl gate-delivery work-items.w1
✘ gate-delivery · delivery · not passed · 9 questions · 1 failed
✔ checks.run-tests · occurred · matched 1
✔ checks.ci-green-before-merge · occurred · matched 1
✔ checks.ok · occurred · matched 1
✔ spec-digest-match:checks.ok · occurred · matched 1
✔ no-open-contradiction · matched 0
✔ decisions-anchored · anchored · matched 0
✔ anchors-confirmed · anchored · matched 0
✔ requires:business-premise · requirement · matched 1
✘ requires:spec · refuse · requirement · matched 1
Next: make the spec valid with omhl spec validate.
```

With no `[native]` table, the gate asks only about the project checks, the decisions and the type requirements:

```omhl-example fixture=checks
$ omhl gate-delivery work-items.w1
✘ gate-delivery · delivery · not passed · 7 questions · 3 failed
✘ checks.ok · refuse · occurred · matched 0
✘ spec-digest-match:checks.ok · refuse · occurred · matched 0
✔ no-open-contradiction · matched 0
✔ decisions-anchored · anchored · matched 0
✔ anchors-confirmed · anchored · matched 0
✔ requires:business-premise · requirement · matched 1
✘ requires:spec · refuse · requirement · matched 1
Next: make the spec valid with omhl spec validate.
```

Refusal: the `.omhl/workflow.toml` lists an id that is not a native check:

```omhl-example fixture=invalid-workflow
$ omhl gate-delivery work-items.w1
2> ✘ invalid-workflow-config · <repo>/.omhl/workflow.toml: native.checks must list only native check ids at line 4, column 11
2>   - /workflow
2> Next: fix the workflow file named in the message; `omhl load --dry-run` details the problem.
# exit 1
```

Refusal: the work item does not exist and the id has an invalid form:

```omhl-example fixture=checks
$ omhl gate-delivery work-items.zz
2> ✘ work-item-not-found · work-item-not-found at /work_item
2>   - /work_item · work-item-not-found
# exit 1
$ omhl gate-delivery Bad_Id
2> ✘ INVALID_INPUT · invalid semantic id
2>   - /work_item · semantic-id-format
# exit 1
```

Refusal: a tree with an uncommitted change (the fixture leaves the file `notes.txt` uncommitted):

```omhl-example fixture=dirty-checks
$ omhl gate-delivery work-items.w1
2> ✘ snapshot-dirty · snapshot-dirty at /snapshot
2>   - /snapshot · snapshot-dirty
# exit 1
```

Refusal: outside a git repository (the `project` fixture has no git):

```omhl-example fixture=project
$ omhl gate-delivery work-items.w1
2> ✘ probe-failed · probe-failed at /snapshot: fatal: not a git repository (or any of the parent directories): .git
2>   - /snapshot · probe-failed
# exit 1
```

A `[native.run."<id>"]` table of a native disabled in its own workflow.toml is ignored, with a `native-run-ignored` warning (`check`, `from`, `hint`). `from` is `main-directory` or `HEAD`.

A workflow.toml that is not valid UTF-8, or that git fails to read, adds no requirement and warns `evaluated-workflow-unreadable` (`from`, `reason`: `not-utf8` or `git-failed`, plus `message` with the git error on `git-failed`); `from` is `HEAD`. A repository with no commit on `HEAD` has no workflow.toml there and warns nothing.

The decisions of the work item that name what they discarded (field `discarded`) also enter `warnings` while their review does not support them; `passed`, the questions and the exit code do not change, and `close` and `merge` ignore these warnings. Each entry has `code`, `decision` and `hint`. Who reviews and what to do with a negative review are in [report-decision-reviews.md](../../directives-flow/references/report-decision-reviews.md#who-uses-it-at-which-stage-and-with-which-filter). The review that counts is the latest non-blind `decision-review`:

- `decision-review-missing`: a decision of the [review sample](../../directives-flow/references/report-decision-reviews.md#output) has none.
- `decision-review-stale`: the decision, or a `fact` it cites, was revised or retired after that review.
- `decision-review-unsupported`: that review is `unsupported`; the entry also has `review` and `failed` (the sources that do not support the decision). It is not shown when a premise confirmed by a person after the review `supports` or `contradicts` the decision.
