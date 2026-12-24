# omhl load

## Who uses it, at which stage and with which filter

| Role | Stage | Command |
|---|---|---|
| session | review rules | `omhl load` |

## When to use

After creating, editing or deleting a file in `.omhl/` (check or guideline), so the database reflects the files. Run it before any `omhl check run` that comes after a change to a check: `check run` refuses with `spec-stale` if the TOML and the database diverge. `--dry-run` shows the plan without recording anything.

Edit `.omhl/workflow.toml` and `.omhl/checks/` only inside a worktree, never in the main directory.

## Inputs

- No positional arguments. It reads the project files in `.omhl/`.
- `--dry-run`: reports what it would do, without recording.
- `--db <path>` and `--project-dir <dir>`: as in the other commands. A `--db` with a new path creates the database; `--project-dir` must exist.
- `--owner-override`: belongs to the owner, outside Claude Code; an agent never passes it ([config-loosening-review.md](../../review/references/config-loosening-review.md)).
- `--format <agent|human|json>`: global option, valid before or after the subcommand. The default is `agent`; `human` shows the same facts in blocks; `json` is the output for machines.

## Output

Text on stdout, exit 0: `✔ loaded` (or `✔ dry run`, which records nothing) with the counts of `created`, `revised` and `unchanged`, and those of `skipped`, relations, orphans and `warning` when they exist; then one line per non-empty group with the ids (`created`, `revised`, `orphan`) or one line per item (`skipped`, `relation`, `orphan relation`, `warning` with path, code and message). With `warning` the header becomes `⚠`. The `unchanged` ids only enter the count. With `--format json` it is a JSON line: `tenant`, `dry_run`, and the id lists `created`, `revised`, `unchanged`, `skipped`, `orphans`, `orphan_relations`, `relations_created`, plus `warnings`. A file deleted from the tree does not vanish from the database: `load` only lists the id in `orphans` (`orphan` in the text). To discard it for good, use `omhl check retire` (check) or `omhl guideline retire` (guideline). An id already retired comes back in `skipped` and is not recreated. The command is idempotent: with no change to the files, everything comes out in `unchanged`.

## Errors

An error goes to stderr, with exit 1, as text (`✘ code · message`; with `--format json`, as a JSON line). An unknown option or a missing argument is a clap usage error, with exit 2 and no code. The errors common to all commands are in [errors.md](../../directives-flow/references/errors.md).

- `extensions-invalid` (exit 1): some file in `.omhl/` is invalid. The `details` carry the `path` and the `code` of the problem (for example `event-unsupported`, for an event outside `before-commit`, `before-push`, `before-merge` and `before-publishing-review-comments`, or `rule-two-streams`, for a rule with a pattern in `stdout` and in `stderr`). Fix the TOML and run again.
- `event-not-runnable` (exit 1): a check with `run` is bound to `before-publishing-review-comments`, an instruction event that runs no command. Remove `run` or bind the check to `before-commit`, `before-push` or `before-merge`.
- `check-loosening-refused` (exit 1): the revised check turns blocking off, removes its run or moves a blocking check out of the required events. Keep it blocking, with its run and on a required event, or ask the owner to retire it and declare a new one.
- `owner-override` (exit 1): `--owner-override` was passed inside Claude Code (`CLAUDECODE=1`). Nothing is read from stdin and nothing is recorded. The owner runs it in a terminal outside Claude Code.

A guideline file may list `rests_on` (up to 16 guideline ids, not itself, no repeats; a violation is `value-too-long` or `value-not-allowed` with `rests_on[<index>]` in the message). `load` writes one `rests-on` relation per item, counted with the other relations and skipped when the pair is already live. Removing an item from the file leaves the relation in the graph and lists it as an orphan relation. In `extensions-invalid`, the code `unknown-rests-on-target` means the target is neither declared in the files nor a guideline in the store, and nothing is written. The warning `rests-on-target-retired` means the target is retired, and no relation is planned. The guard still refuses a target that is not a guideline or is an architecture guideline (`rests-on-target-type`, `rests-on-architecture`), which can leave a `load-partial` report; run `omhl load` again.

A `.omhl/workflow.toml` that cannot be read or parsed is not an error of this command: the load goes on with the default configuration, exits 0 and reports a warning with the code `invalid-workflow-config`, the path `.omhl/workflow.toml` and the reason in the message. Fix the file.

A release of `omhl` may bring a breaking version of the check. While it has not entered the database, `load` revises every check in force that has a file, even one that did not change, and sends checks, guidelines and relations in one request: either everything moves in one write, or nothing is written. Files of the check are validated against the new version. A missing, invalid or older check file moves nothing (`move-incomplete` lists the records left out), a guideline or relation with a problem of its own also stops the whole load. `--dry-run` reports the refusals of the check files and those of the type versions; a refusal that only the write gives (for example `rests-on-architecture` of a guideline) appears only in the real load. A check that must not move is retired with `omhl check retire`. The refusals are in [errors.md](../../directives-flow/references/errors.md#refusals-about-type-versions). With no breaking version pending, `load` writes in batches as usual.

## Examples

Loads the project files. With no change at all, the checks come out in `unchanged`; `--dry-run` only reports:

```omhl-example fixture=checks
$ omhl load
✔ loaded · 0 created · 0 revised · 2 unchanged
$ omhl load --dry-run
✔ dry run · 0 created · 0 revised · 2 unchanged
```

With `--format json` the report comes out for machines, with the id lists in full:

```omhl-example fixture=checks
$ omhl load --format json
{"created":[],"dry_run":false,"orphan_relations":[],"orphans":[],"relations_created":[],"revised":[],"skipped":[],"tenant":"acme","unchanged":["checks.ok","checks.review"],"warnings":[]}
```
