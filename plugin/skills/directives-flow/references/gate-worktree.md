# omhl gate-worktree

## When to use

Before `git worktree add -b <branch> <worktree.dir>/<folder> <start>` or `git switch -c <branch>`, to check whether the branch of the work item can be born. Running it first shows the refusal and what is missing without creating anything. Only after it exits 0 create the branch. After the creation, the `branch-birth` hook (in Claude Code) or `omhl hook branch-created --branch <branch>` writes the freeze mark of the spec. Never get around a refusal: the bypass is the owner's decision.

Limits of the creation gate and of the marks:

- The creation gate does not see a shell alias or a branch name built by command substitution: it reads only the literal name in the command.
- `gh pr checkout` and `git checkout` of an existing branch are not creations, so the gate does not act on them.
- A branch created and deleted with no event between gets no mark; `session-start` marks only the branches that still exist.

## Inputs

- `--branch <name>`: the branch name, in the format `type/wi-<id>__<slug>` (`feat`, `fix`, `refactor`, `tests`, `bugfix`, `chore` or `docs`). Required; accepts a value with a leading hyphen and the form `--branch=<value>`.
- `--db <path>` and `--project-dir <dir>`: as in the other commands. `--project-dir` must exist.
- `--format json`: global option, the only format of this command, which prints only JSON. `agent` and `human` exit with a usage error (exit 2), before the command runs.
- What each prefix requires is the default of the matrix plus what `.omhl/workflow.toml` adds with `require` (the matrix is in [matrix.md](matrix.md)): `feat` and `fix` ask for a confirmed business premise and a valid spec; `refactor` and `tests` ask for a confirmed technical premise; `bugfix` asks for an agent premise; `chore` and `docs` ask for nothing.

## Output

Without the `.omhl.toml` marker above the directory, the CLI exits 0 and prints nothing (the hook runs in any repository). With the marker, a JSON line on stdout, exit 0: `allowed: true`, `branch` and `reason`, which is `exempt-branch` (`main` and each branch that `.omhl/workflow.toml` declares in `[[branch.exception]]`; `develop` is exempt only when declared), `worktree-exists` (the local branch already has a worktree) or `matrix-satisfied` (the prefix was satisfied). On `matrix-satisfied`, the output also carries `base` when the work item has a delivery target (the parent's `division.branch` for a child per [nested-work-items.md](nested-work-items.md), or `branch.integration` when declared); `base` is omitted when neither exists, as well as on `exempt-branch` and `worktree-exists`.

On `matrix-satisfied`, the output also has `warnings` while a decision of the work item that names what it discarded (field `discarded`) is not supported by its review; the answer stays allowed, and the key is absent without warnings. The entries are the ones of [gate-delivery](../../review/references/gate-delivery.md#output): `decision-review-missing`, `decision-review-stale` and `decision-review-unsupported`. With `[creation_gate] enabled = true`, the creation hook allows the branch and adds one line with the work item, the number of decisions per code and `omhl report decision-reviews --work-item <id>`.

## Errors

An error goes to stderr, as a JSON line, with exit 1. A missing `--branch` is a clap usage error, with exit 2 and no code. The errors common to all commands are in [errors.md](errors.md).

- `worktree-gate-refused` (exit 1): the matrix of the prefix was not satisfied or a parent `division` has blockers. The `context` carries `missing` (the atoms that are missing: `business-premise`, `spec`, `technical-premise-confirmed`, `agent-premise`), `prefix`, `work_item` and `main_dir`. When the work item has a recorded `division`, the parent spec is validated even for a prefix with zero matrix atoms, and `context` includes `blockers` (`[{reason, expected?, next_step}]`) for `division-branch-mismatch` (`expected` is the recorded `division.branch`), `division-not-approved`, `parent-spec-invalid`, and `parent-spec-unreadable`. A child of a division also gets blockers for `parent-open:<id>`, `parent-division-approved:<id>`, `parent-branch-exists:<id>`, `parent-spec-valid:<id>`, `dependency-delivered:<id>` (one per sibling in its `depends_on`) and, for the types `feat`, `fix` and `refactor`, `owner-answers-minimum` (with `count` and `minimum`; off when `[nesting] min_owner_answers = 0`); what these mean for the sprint is in [nested-work-items.md](nested-work-items.md). Record and confirm what is missing, or fix the parent division/spec, and repeat the gate. When `.omhl/workflow.toml` sets `[creation_gate] enabled = true`, the creation hook blocks branch creation on `worktree-gate-refused` and prints each blocker (with `expected` when present) and its `next_step` alongside any missing atoms.
- `work-item-not-found` (exit 1): the work item of the branch does not exist. The gate looks up the work item of every work item branch, `chore/` and `docs/` included. The pointer is `/branch`. Record the work item with `omhl append`, or fix the branch id.
- `work-item-closed` (exit 1): the work item of the branch is already closed. Use an open work item.
- `prefix-not-allowed` (exit 1): the name does not follow the branch format (`type/wi-<id>__<slug>`, or the `branch.format` that `.omhl/workflow.toml` declares), or the `type` is not in the prefix table. `pr:N` and `dependabot/...` fall here. Fix the name.
- `work-item-type-unknown` (exit 1): the declared `branch.format` has no `<type>` and the work item records no type the matrix knows. Record the type on the work item with `omhl append` (field `type`), or name the branch with its prefix.
- `main-dir-unknown` (exit 1): git did not find the main directory (a bare repository, for example). Run in a regular checkout.
- `spec-store-unusable` (exit 1): the prefix asks for a spec and the spec folder of the work item cannot be read, or there is more than one `wi-<id>__*` folder. Fix the folder in the main directory.
- `invalid-workflow-config` (exit 1): `.omhl/workflow.toml` is invalid. Fix the file.

## Examples

`main` and a branch that `.omhl/workflow.toml` declares in `[[branch.exception]]` pass without checking anything else (the fixture declares `develop`):

```omhl-example fixture=git-develop-exception
$ omhl gate-worktree --branch develop
{"allowed":true,"branch":"develop","reason":"exempt-branch"}
```

A branch that already has a worktree (the fixture is on `feat/wi-w1__x`):

```omhl-example fixture=git
$ omhl gate-worktree --branch feat/wi-w1__x
{"allowed":true,"branch":"feat/wi-w1__x","reason":"worktree-exists"}
```

A prefix with no requirement (`chore/`) passes as soon as its work item exists and is open:

```omhl-example fixture=git
$ omhl gate-worktree --branch chore/wi-w1__tidy
{"allowed":true,"branch":"chore/wi-w1__tidy","reason":"matrix-satisfied"}
```

With the spec created and valid, the new `feat/` branch passes:

```omhl-example fixture=spec
$ omhl gate-worktree --branch feat/wi-w1__y
{"allowed":true,"branch":"feat/wi-w1__y","reason":"matrix-satisfied"}
```

Refusal: `feat/` without a spec (the business premise of the fixture is confirmed, only the spec is missing):

```omhl-example fixture=git
$ omhl gate-worktree --branch feat/wi-w1__y
2> {"error":{"code":"worktree-gate-refused","details":[{"code":"worktree-gate-refused","context":{"branch":"feat/wi-w1__y","kind":"worktree-gate-refused","main_dir":"<repo>","missing":["spec"],"prefix":"feat","work_item":"work-items.w1"},"message":"the premises the branch prefix requires are missing","path":"/branch"}],"message":"the premises the branch prefix requires are missing"}}
# exit 1
```

Refusal: `refactor/` without a confirmed technical premise:

```omhl-example fixture=git
$ omhl gate-worktree --branch refactor/wi-w1__z
2> {"error":{"code":"worktree-gate-refused","details":[{"code":"worktree-gate-refused","context":{"branch":"refactor/wi-w1__z","kind":"worktree-gate-refused","main_dir":"<repo>","missing":["technical-premise-confirmed"],"prefix":"refactor","work_item":"work-items.w1"},"message":"the premises the branch prefix requires are missing","path":"/branch"}],"message":"the premises the branch prefix requires are missing"}}
# exit 1
```

Refusal: the work item of the branch does not exist:

```omhl-example fixture=git
$ omhl gate-worktree --branch feat/wi-zz__y
2> {"error":{"code":"work-item-not-found","details":[{"code":"work-item-not-found","message":"work-item-not-found","path":"/branch"}],"message":"work-item-not-found at /branch"}}
# exit 1
```

Refusal: name outside the format:

```omhl-example fixture=git
$ omhl gate-worktree --branch pr:12
2> {"error":{"code":"prefix-not-allowed","details":[{"code":"prefix-not-allowed","message":"the branch name must be <type>/wi-<id>__<slug> with a type listed in the workflow prefixes","path":"/branch"}],"message":"the branch name must be <type>/wi-<id>__<slug> with a type listed in the workflow prefixes"}}
# exit 1
```

Refusal: a `--project-dir` that does not exist exits 1, unlike a missing marker, which exits 0 silently:

```omhl-example fixture=git
$ omhl gate-worktree --branch develop --project-dir /nonexistent
2> {"error":{"code":"invalid-project-dir","details":[],"message":"the project directory does not exist"}}
# exit 1
```
