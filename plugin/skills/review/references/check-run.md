# omhl check run

## Who uses it, at which stage and with which filter

| Role | Stage | Command |
|---|---|---|
| session | review rules | `omhl check run` |
| session | review 8 | `omhl check run --event before-merge` |

## When to use

To run the mechanical checks (those with `run`) of an event, or a single check, and record the attestation of each one for the work item of the current branch. The git hooks call the command on their own (`--event before-commit --pre-commit` in `pre-commit`, `--event before-commit` in `pre-merge-commit`, `--event before-push --pre-push` in `pre-push`). By hand, use `--event before-merge` only with the integration off (with it on, the merge command runs that event; see [merge.md](merge.md)), or `--check <id>` to repeat a check. It only runs on Linux. If you touched a check, run `omhl load` first.

## Inputs

- Exactly one of `--event` (`before-commit`, `before-push` or `before-merge`) and `--check <id>` (for example `checks.ok`). `--check` must point to a check with `run`.
- `--format <agent|human|json>`: global option, valid before or after the subcommand; the output format, `agent` by default (today `human` prints the same text). Any other value, including `text`, is a clap usage error, with exit 2. The git hooks run without `--format` and show the `agent` text; to read the output from code, pass `--format json`.
- `--pre-commit`: mode of the installed `pre-commit` hook, which allows `fix` on `before-commit` checks (only valid with `--event before-commit`). Index eligibility, restart rules and `pre-merge-commit` behavior are in [mechanical-gates.md](https://github.com/gabrielh-silvestre/oh-my-hexflow/blob/main/docs/mechanical-gates.md).
- `--pre-push`: mode of the `pre-push` hook, which reads git's lines on stdin. It only holds with `--event before-push`.
- The work item comes from the branch name: `type/wi-<id>__<slug>`. On a branch that `.omhl/workflow.toml` declares in `[[branch.exception]]` nothing is recorded (`recorded` is `false`); on `main` the command refuses.
- It needs a git repository. In `before-push` and `before-merge` the tree must be clean.
- `--db <path>` and `--project-dir <dir>`: as in the other commands. A `--db` with a new path creates the database; `--project-dir` must exist.

## Output

The default is the `agent` text, in English, with no color or ANSI sequence. With `--format json` the output is the one-line JSON, described further below. The exit code is the same in both formats.

On success, the text goes to stdout, with exit 0 when no blocking check failed:

- The first line carries the event, the work item and whether the attestation was recorded: `✔ before-push · work-items.w1 · recorded (git-commit 1a2b3c4) · 1 planned`. The last part is the number of planned checks, `0` included. The part in parentheses is the snapshot type and the first 7 characters of the id (`git-tree` in `before-commit`, `git-commit` in the others); it disappears when there is no snapshot. On `develop` the line says `not recorded`.
- Each check has one line, in the order of the JSON: the icon (`✔` passed, `⚠` passed with warning, `✘` failed), the id, `concern/variant` when the check declares them, the outcome and the duration (`12ms` under one second, else seconds with one decimal, such as `1.5s`; the same format as the failure line). Notes in parentheses mark `non-blocking`, `exit N`, `timed out` and `truncated`.
- Each warning has a line of its own with the action to take: `no-checks-for-event` (no check planned for the event, which is not a pass), `check-orphaned` (the check file was deleted, so it did not run) and `output-stored` (a `passed_with_warning` check recorded: the warning carries `check`, `work_item` and the command `omhl byproduct <check> <work-item> --tail 40` that reads the stored output; it does not come out on `passed`, on `failed` or on `develop`, where nothing is recorded).
- When `fix` corrected tracked files, each corrected check appears as `✔ corrected <check>` (or `✘ corrected <check>` if `fix` or staging could not finish) followed by `file: <path>` lines and an optional `error: <message>`. The same `corrections` list appears on refusals (including `checks-failed` and post-correction index errors).
- The last line says nothing was blocked and the next step: `Nothing blocked. Next: go on with the push.` (or the commit, or the merge).
- On a `--pre-push` with nothing to attest (the push only deletes refs or only sends tags), a single line comes out: `✔ before-push · nothing to attest in this push; no check ran`.

On the `checks-failed` failure, the text goes to stderr, with exit 1:

- The first line says the event is blocked and how many checks failed, separating the blocking from the non-blocking: `✘ BLOCKED · before-push · work-items.w1 · 1 blocking failed, 1 non-blocking failed, 1 passed, 1 not run`. The `non-blocking failed` part disappears when it is zero. On `develop` the work item becomes `no work item`.
- Each failed check carries a line with the id, `concern/variant` (if declared), `blocking` or `non-blocking`, `timeout Ns` (the check's limit), `exit N` or `timed out`, the duration and `truncated` (if the output was cut). The duration comes out as `NNNms` below 1 second and as `N.Ns` from there. Below come the `command:` (the check's `run`) and the `how to read the output:` with the exact `omhl byproduct`. On `develop` there is no `byproduct`: the text shows the tail of the output, and only it.
- When it shows check output, the text warns that it may hold secrets and must not be copied or repeated to the user. It closes with `Next:`.

The other errors go to stderr, also as text, with exit 1 (or today's exit): `✘ <code> · <message>`, one line per detail (`- <code> at <path>`) and, when the JSON carries them, the `kind`, the check, the cause, the `hint` and the next step.

With `--format json`, the output is one line on stdout: `event`, `work_item`, `recorded`, `snapshot` (`git-tree` in `before-commit`, `git-commit` in the others), `results`, `blocked` and `checks_planned` (the number of planned checks, `0` included; absent when the branch mode skips the run and when a push has nothing to attest). Both the success object and the `error` object carry the optional `corrections` array (absent when there was no correction): each entry has `check`, `files` (relative paths) and optional `error` when `fix` or staging could not finish. Each item of `results` carries `check`, `blocking`, `outcome` (`passed`, `passed_with_warning` or `failed`), `ok`, `exit_code`, `duration_ms`, `timed_out` and `truncated`, plus `concern` and `variant` when the check declares them. The command's full output is stored; read it with `omhl byproduct`. At the start of each run the command also deletes, silently and at most once a day, the stored outputs older than 7 days that no live attestation uses ([byproduct-prune.md](byproduct-prune.md)). An event with no check in the database exits 0 with `checks_planned: 0` and the warning `no-checks-for-event`. A check whose id lacks the `checks.` prefix fails with the `spec-stale` miss, not as an orphan. A check whose file was deleted from the tree becomes a `check-orphaned` warning and does not run. The outcome of a snapshot is immutable: repeating the command on the same tree returns the recorded outcome. The exception is a `failed` without `exit_code` (deadline cut or signal): the next run on the same tree records a new revision of the same attestation, and the gate reads its outcome.

## Errors

An error goes to stderr with exit 1: text by default, a JSON line with `--format json`. The codes below hold in both formats. An unknown option or a missing argument is a clap usage error, with exit 2 and no code. That includes missing both `--event` and `--check`, using `--pre-commit` without `--event before-commit`, and using `--pre-push` without `--event before-push`. The errors common to all commands are in [errors.md](../../directives-flow/references/errors.md).

- `checks-failed` (exit 1): a blocking check failed. Each `details` with `failed` says how to read the output (`omhl byproduct <check> <work-item> --tail 40`). On an exception branch there is no `byproduct`: the tail comes in `context.output_tail`. In the JSON, `error.context` carries `event`, `work_item` (absent on an exception branch) and `summary` (`planned`, `passed`, `failed`, `blocking_failed` and `not_run`; `failed` counts every failure, and `blocking_failed` only the blocking ones), and the `context` of each `details` with `failed` carries `blocking`, `concern` and `variant` (if declared), `run`, `timeout_secs`, `exit_code` (absent with no code), `duration_ms`, `timed_out` and `truncated`. Fix the code and repeat. The output (including `context.output_tail`) may hold secrets: do not copy it to a PR, issue, commit, `--note` or `omhl append`, and do not repeat it to the user (rule in [byproduct.md](byproduct.md)).
- `check-not-run` (exit 1): a problem prevented the verdict, and nothing was recorded for the check (except `fix-failed`, which runs after a failed `run` whose verdict was already recorded on a work-item branch, or not recorded on an exception branch). Each `details` carries the reason and a `context.kind`: `spawn-failed` (the `run` binary does not exist in git's `PATH`: `context.kind` `spawn-not-found`; no permission to execute it: `spawn-permission-denied`), `fix-failed` (`fix` exited by timeout or signal, could not start, or staging or index verification failed; `context.kind` is `fix-failed`, `fix-timed-out`, `fix-signaled`, `probe-failed`, `stage-failed` or `index-restore-failed`; edits stay unstaged on disk, except in the last one, where the index may hold changes of the correction; a `fix` that exits normally with a non-zero code still stages its edits and lets `run` decide), `spec-stale` (the TOML diverges from the database: run `omhl load`), `spec-invalid`, `tree-changed` (the check changed the tree: keep it read-only; the `code` of the detail is `command-changed-tree`, or `command-changed-worktree` in `before-commit`) or `not-run` (the remaining check did not run). Follow the context's `hint` and repeat.
- `attestation-refused` (exit 1): the recording was refused, by the guard or by the environment's session. The detail `outcome-immutable` says the same snapshot already has another outcome: change the tree (a new commit) for a new verdict. Other reasons: `snapshot-tree-mismatch` and `snapshot-dirty` (do not stage during the hook), `work-item-closed`, `probe-failed`.
- `attestation-not-recorded` (exit 1): the database was locked or failed to record after the command; on a lock, `omhl` retries for up to about 74 seconds first. The verdict was computed and not recorded: repeat the same command.
- `check-not-found` (exit 1): the `--check` does not exist in the database. Check the id and run `omhl load`; for a native disabled in both declarations the error carries a `next_step` to enable it in `[native] checks` of `.omhl/workflow.toml`.
- `check-not-mechanical` (exit 1): the `--check` points to a manual check, without `run`. Whoever records its outcome is `omhl attest`.
- `probe-failed`: git did not answer (outside a repository, git older than 2.31). Run `git status` and fix the state.
- `branch-name-invalid`: the branch does not follow `type/wi-<id>__<slug>`. Rename with `git branch -m`.
- `branch-protected`: the branch is `main`, or the push has `main` as its destination. Create a work item branch and open a pull request.
- `head-ambiguous`: `HEAD` is detached and zero or several branches contain it. Go back to your branch with `git switch`.
- `work-item-not-found` (exit 1): the branch's work item does not exist. Record it first.
- `work-item-closed` (exit 1): the work item was already closed. Use another branch.
- `commit-mark-missing`: `before-commit` on a `dry-run-with-mark` exception branch without the mark. Create the mark with the command `/oh-my-hexflow:omhl-commit-mark`.
- `commit-mark-unavailable`: the mark cannot be read. Check the worktree git folder and write the mark again.
- The mark and a merge: see [the mark and a merge](../../../commands/omhl-commit-mark.md#the-mark-and-a-merge).
- `worktree-differs-from-index`: in `before-commit`, the tree differs from the index. Stage, ignore or delete the file.
- `worktree-dirty`: in `before-push` or `before-merge`, the tree is dirty. Commit, ignore or delete the file.
- `push-ref-not-checked-out` and `push-input-invalid`: `--pre-push` problems. The first appears when the `lsha` of a ref is not the checkout's `HEAD`, the second when a git line does not have four fields. Push only the checkout's branch.
- `input-unreadable` (exit 1): stdin could not be read. Check what is piped to the command.
- `attestation-id-mismatch` (exit 1): the attestation id does not match the one built from the snapshot, check and work item. The run builds the id itself: report it as a defect.
- `attestation-id-too-long` (exit 1): the attestation id built from the snapshot, check and work item exceeds the maximum length. Use shorter check or work item ids.
- `attestation-incomplete` (exit 1): the attestation lacks a required field; the pointer names it. Fill the field and retry.
- `snapshot-not-head` (exit 1): the snapshot differs from the current HEAD. Commit or check out the attested commit and retry.
- `invalid-workflow-config` (exit 1): `.omhl/workflow.toml` cannot be read or parsed; the message names the file and the reason. Fix the file.

## Examples

Runs the `before-push` event (one check passes), then `before-merge` (no mechanical check: the `no-checks-for-event` warning) and, finally, a check by id. Without `--format`, the output is the `agent` text:

```omhl-example fixture=checks
$ omhl check run --event before-push
✔ before-push · work-items.w1 · recorded (git-commit <snapshot>) · 1 planned
  ✔ checks.ok passed 12ms
Nothing blocked. Next: go on with the push.
$ omhl check run --event before-merge
✔ before-merge · work-items.w1 · recorded · 0 planned
⚠ no-checks-for-event: no check is planned for before-merge, so nothing ran and this is not a pass. Next: add a mechanical check for this event if one is expected.
Nothing blocked. Next: go on with the merge.
$ omhl check run --check checks.ok
✔ before-push · work-items.w1 · recorded (git-commit <snapshot>) · 1 planned
  ✔ checks.ok passed 12ms
Nothing blocked. Next: go on with the push.
```

The same three commands with `--format json`:

```omhl-example fixture=checks
$ omhl check run --event before-push --format json
{"blocked":[],"checks_planned":1,"event":"before-push","recorded":true,"results":[{"blocking":true,"check":"checks.ok","duration_ms":12,"exit_code":0,"ok":true,"outcome":"passed","timed_out":false,"truncated":false}],"snapshot":{"id":"<commit>","kind":"git-commit"},"work_item":"work-items.w1"}
$ omhl check run --event before-merge --format json
{"blocked":[],"checks_planned":0,"event":"before-merge","recorded":true,"results":[],"snapshot":null,"warnings":[{"code":"no-checks-for-event"}],"work_item":"work-items.w1"}
$ omhl check run --check checks.ok --format json
{"blocked":[],"checks_planned":1,"event":"before-push","recorded":true,"results":[{"blocking":true,"check":"checks.ok","duration_ms":12,"exit_code":0,"ok":true,"outcome":"passed","timed_out":false,"truncated":false}],"snapshot":{"id":"<commit>","kind":"git-commit"},"work_item":"work-items.w1"}
```

Refusals: a check that does not exist and a manual check (without `run`):

```omhl-example fixture=checks
$ omhl check run --check checks.nope --format json
2> {"error":{"code":"check-not-found","details":[{"code":"check-not-found","message":"check-not-found","path":"/check"}],"message":"check-not-found at /check"}}
# exit 1
$ omhl check run --check checks.review --format json
2> {"error":{"code":"check-not-mechanical","details":[{"code":"check-not-mechanical","message":"the check has no command","path":"/check"}],"message":"the check has no command"}}
# exit 1
```

A blocking check that fails: empty stdout, exit 1 and the exact command to read the cause. This fixture's check prints `first` and `second` on stdout, `boom` on stderr and exits 1. The text goes to stderr:

```omhl-example fixture=failing-check
$ omhl check run --event before-push
2> ✘ BLOCKED · before-push · work-items.w1 · 1 blocking failed, 0 passed, 0 not run
2>   ✘ checks.bad · blocking · timeout 60s · exit 1 · 12ms
2>     command: sh -c echo first; echo second; echo boom >&2; exit 1
2>     how to read the output: omhl byproduct checks.bad work-items.w1 --tail 40
2> The output may contain secrets: do not copy it into a PR, issue, commit, --note or omhl append, and do not repeat it to the user.
2> Next: read the output with the command above, fix the cause, then run the same command again.
# exit 1
```

The same error with `--format json`, with the summary in `error.context` and the check's facts in the detail's `context`:

```omhl-example fixture=failing-check
$ omhl check run --event before-push --format json
2> {"error":{"code":"checks-failed","context":{"event":"before-push","summary":{"blocking_failed":1,"failed":1,"not_run":0,"passed":0,"planned":1},"work_item":"work-items.w1"},"details":[{"code":"failed","context":{"blocking":true,"duration_ms":12,"exit_code":1,"run":["sh","-c","echo first; echo second; echo boom >&2; exit 1"],"timed_out":false,"timeout_secs":60,"truncated":false},"message":"omhl byproduct checks.bad work-items.w1 --tail 40","path":"checks.bad"}],"message":"a blocking check failed"}}
# exit 1
```

A **non-blocking** check that fails does **not** fail the command: it exits 0, and the matching `results` item still has `ok: false`. When at least one non-blocking check failed, the success JSON also carries a top-level `failures` array (absent when none failed); each item is the same detail `checks-failed` would put in `details` for that check (`path`, `code`, `message` with the `non-blocking: ` prefix and the command to read the output, `context`). The default text prints those same detail lines after the result lines, then the usual closing. Read `results` and `failures`, not just the exit code:

```omhl-example fixture=soft-check
$ omhl check run --event before-push
✔ before-push · work-items.w1 · recorded (git-commit <snapshot>) · 1 planned
  ✘ checks.soft failed 12ms (non-blocking, exit 1)
  ✘ checks.soft · non-blocking · timeout 60s · exit 1 · 12ms
    command: sh -c exit 1
    how to read the output: omhl byproduct checks.soft work-items.w1 --tail 40
Nothing blocked. Next: go on with the push.
$ omhl check run --event before-push --format json
{"blocked":[],"checks_planned":1,"event":"before-push","failures":[{"code":"failed","context":{"blocking":false,"duration_ms":12,"exit_code":1,"run":["sh","-c","exit 1"],"timed_out":false,"timeout_secs":60,"truncated":false},"message":"non-blocking: omhl byproduct checks.soft work-items.w1 --tail 40","path":"checks.soft"}],"recorded":true,"results":[{"blocking":false,"check":"checks.soft","duration_ms":12,"exit_code":1,"ok":false,"outcome":"failed","timed_out":false,"truncated":false}],"snapshot":{"id":"<commit>","kind":"git-commit"},"work_item":"work-items.w1"}
```

Refusal: a dirty tree in `before-push` (the fixture leaves the file `notes.txt` uncommitted). First the text, then the JSON:

```omhl-example fixture=dirty-checks
$ omhl check run --event before-push
2> ✘ worktree-dirty · the working tree has uncommitted changes
2>   - worktree-dirty
2>     the working tree has uncommitted changes
2> Next: follow the hint above if there is one, fix the cause, then run the same command again.
# exit 1
```

```omhl-example fixture=dirty-checks
$ omhl check run --event before-push --format json
2> {"error":{"code":"worktree-dirty","details":[{"code":"worktree-dirty","context":{"branch":"feat/wi-w1__x","event":"before-push","kind":"worktree-dirty","work_item":"work-items.w1"},"message":"the working tree has uncommitted changes","path":""}],"message":"the working tree has uncommitted changes"}}
# exit 1
```

Refusal: the `run` binary does not exist, so there is no verdict and nothing is recorded (`check-not-run`). First the text, then the JSON:

```omhl-example fixture=missing-binary
$ omhl check run --event before-push
2> ✘ check-not-run · a check could not run to a verdict
2>   - spawn-failed at checks.ghost
2>     the command could not run
2>     kind: spawn-not-found
2>     check: checks.ghost
2>     cause: omhl-ghost-binary did not start: No such file or directory (os error 2)
2>     hint: `omhl-ghost-binary` was not found; install it or add it to the PATH that git hooks see, then run the same `omhl check run` again
2> Next: follow the hint above if there is one, fix the cause, then run the same command again.
# exit 1
```

```omhl-example fixture=missing-binary
$ omhl check run --event before-push --format json
2> {"error":{"code":"check-not-run","details":[{"code":"spawn-failed","context":{"argv":["omhl-ghost-binary"],"branch":"feat/wi-w1__x","check":"checks.ghost","cwd":"<repo>","event":"before-push","hint":"`omhl-ghost-binary` was not found; install it or add it to the PATH that git hooks see, then run the same `omhl check run` again","kind":"spawn-not-found","os_error":"omhl-ghost-binary did not start: No such file or directory (os error 2)","snapshot":{"id":"<commit>","kind":"git-commit"},"work_item":"work-items.w1"},"message":"the command could not run","path":"checks.ghost"}],"message":"a check could not run to a verdict"}}
# exit 1
```

A `--pre-push` that only sends a tag has nothing to attest: it exits 0, no check runs and nothing is recorded. The stdin is what git hands the hook, one line per ref (local ref, local sha, remote ref, remote sha):

```omhl-example fixture=checks
$ omhl check run --event before-push --pre-push <<'EOF'
refs/tags/v1 1111111111111111111111111111111111111111 refs/tags/v1 0000000000000000000000000000000000000000
EOF
✔ before-push · nothing to attest in this push; no check ran
```

The native `checks.run-tests` can carry a command declared by the project in two `workflow.toml` files, the one in force and the one evaluated. `check run` reads the evaluated one from the index, runs both when they differ (one attestation per digest) and records the one of the evaluated declaration under the id `attestations.evaluated.<head>.<tail>.<check>.<work_item>`, written exactly like that; the gate questions of that declaration carry the `@head` label. The table, the warnings and the rules of the union are in [native-checks.md](../../directives-flow/references/native-checks.md); the refusal of a hand attestation is in [attest.md](attest.md); the output of the command is read with [byproduct.md](byproduct.md).

A workflow.toml that is not valid UTF-8, or that git fails to read, adds no requirement and warns `evaluated-workflow-unreadable` (`from`, `reason`: `not-utf8` or `git-failed`, plus `message` with the git error on `git-failed`); `from` is `index`.
