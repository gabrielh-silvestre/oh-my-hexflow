## Objective

Two fixes in how `omhl` talks to the local Git: the local calls stop receiving the whole session environment (#186), and the read of the evaluated `.omhl/workflow.toml` through Git finds the file when the omhl root is not the top of the repository (#237).

## Applicable directives and premises

- `guidelines.fail-closed-guard-needs-proof`
- `guidelines.honest-way-out`
- `checks.credential-leak-review`
- `premises.finishing-git-env-prefix-error-refuses`
- `premises.finishing-git-env-cleanup-covers-hooks-git`

## Behaviors

- CMP-001: Every local Git call of `omhl` (the probe, `GitProbe`, and the hooks installer, `GitHooks`) starts from an empty environment and receives only what Git needs to run and to read the person's configuration: `PATH`, `HOME`, `XDG_CONFIG_HOME` and `TMPDIR`, plus the neutral variables the probe already sets. Any other variable of the session, such as a token, does not reach Git.
- CMP-002: The `GIT_*` variables stay out of the probe, as today, except the ones already kept on purpose (`GIT_CONFIG_GLOBAL` for the ignore check). The hooks installer keeps the three `GIT_CONFIG_GLOBAL`, `GIT_CONFIG_SYSTEM` and `GIT_CONFIG_NOSYSTEM` it received before, because they only choose which configuration files Git reads.
- CMP-003: The only Git operation of `omhl` that talks to a remote is `fetch`, run by the tidy step. It keeps working: besides the variables it keeps today, it also receives the ones that carry the person's connection and credential (`SSH_AUTH_SOCK`, the proxy variables in both cases, `GH_TOKEN`, `GITHUB_TOKEN`). No other call receives them.
- CMP-004: The Git helper of the test support calls Git with the same restriction as CMP-001 (it keeps its own fixed `GIT_*` neutral values).
- CMP-005: The read of the evaluated `.omhl/workflow.toml` from a revision prefixes the path with the position of the omhl root in the repository (`git rev-parse --show-prefix`), as `check retire` and `guideline retire` do. With the marker in `sub/`, the file at `sub/.omhl/workflow.toml` is found.
- CMP-006: If reading that prefix fails, the read of the workflow file is refused as unreadable with the Git message; it never returns an empty listing or "absent" without warning. The read of the index is unchanged, because `ls-files` already resolves from the directory of the probe.
- CMP-007: Running the check programs (`ports/process.rs`) is not changed.

## Acceptance criteria

- CA-001: With a fake `git` first on `PATH` that records its environment, running a `GitProbe` query with an invented session variable set does not show that variable in the recorded environment, while `PATH` and `HOME` are there. (CMP-001)
- CA-002: The same holds for the Git call of `GitHooks`. (CMP-001)
- CA-003: The same holds for the Git helper of the test support. (CMP-004)
- CA-004: With the omhl marker in `sub/` of the repository and `sub/.omhl/workflow.toml` committed, `workflow_text` on `HEAD` returns its text. (CMP-005)
- CA-005: With a `git` that fails on `rev-parse --show-prefix`, `workflow_text` on `HEAD` returns `BlobReason::Unreadable` with the Git message, not `Absent`. (CMP-006)
- CA-006: The existing tidy tests of the fetch keep passing. That the fetch keeps its connection and credential variables is proven by review only: a test cannot set an environment variable (`set_var` is `unsafe`, and unsafe code is forbidden). (CMP-003)

## Out of scope

- The environment of the check programs and of any non-Git child process.
- Any change to `.omhl/workflow.toml` or `.omhl/checks/`.
