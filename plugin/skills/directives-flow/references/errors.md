# Errors common to all commands

This holds for every `omhl` command. The page of each command lists only its own errors.

## Errors

An error goes to stderr, with exit 1, as text (`✘ code · message`); with `--format json`, as a JSON line. The machine-read commands (the `hook` subcommands, `hooks post-commit`, `hooks post-merge` and `gate-worktree`) print only JSON, on error too, and refuse `--format agent` and `--format human` with exit 2. A clap usage error (unknown option, missing argument) exits with 2 and no code.

The order of the checks is: clap usage; a `--project-dir` that cannot be made absolute; the `--owner-override` refusal inside Claude Code (`owner-override`), before stdin is read; arguments and input of the command; `OMHL_ROLE`; existence of `--project-dir`; marker; `--db`. The first one that fails is the one you see.

- `invalid-project-dir` (exit 1): `--project-dir` does not exist, or the starting folder cannot be resolved (the current folder was deleted). The CLI does not climb to a project in a folder above: fix the path.
- `role-unknown` (exit 1): `OMHL_ROLE` has a value outside the seven hook-managed agent roles, or was set outside Claude Code. Fix or remove the variable.
- `invalid-session-id` (exit 1): `CLAUDE_CODE_SESSION_ID` is set but empty, is not UTF-8, exceeds 100 UTF-16 units or equals the `outside-claude-code` marker; nothing is recorded and the error does not show the value (empty `path`). Remove the variable or run `omhl` in a Claude Code session.
- `no-marker` (exit 1): there is no `.omhl.toml` in the folder or above it. Run inside the project; on a branch older than the marker, rebase onto `main`.
- `invalid-marker` (exit 1): the `.omhl.toml` found cannot be read or parsed, or `--project-dir` is a file or sits below one; the message names the file and the reason. Fix the marker file or the path.
- `database-file` (exit 1): the database path cannot be resolved, or its folder or file cannot be created; the message names the path and the reason, except when the path cannot be resolved. Check `--db` and the folder permissions.
- `no-database-path` (exit 1): cannot locate the database. Set `HOME` or `XDG_DATA_HOME`, or pass `--db`.
- `db-inside-project` (exit 1): `--db` points inside the project. Use a path outside it.

## Refusals about type versions

The database keeps the rule of each node type and relation type with a version, stored by the first write. These refusals are common to every command that writes; nothing of the request is recorded. Commands that only read keep working.

- `RESERVED_ID`, detail `reserved-definition-id` (exit 1): the request writes, revises or retires a type definition, uses an id in `type-definitions.` or `relation-definitions.`, or names one as a relation endpoint. Definitions are written by the program alone: give your record the type and the id namespace of what it is.
- `INVALID_SCHEMA`, detail `version-not-an-addition`, `breaking-version-not-allowed` or `policy-cannot-change` (exit 1): the program brings a new version of a type that is not the addition it claims to be, breaks a type that does not allow it, or changes a policy that cannot change. Install an `omhl` release without that version change.
- `INVALID_SCHEMA`, detail `version-content-differs` (exit 1): the database holds, for a version number, a rule different from the one of this program; the type cannot be written. Update `omhl`.
- `INVALID_SCHEMA`, detail `version-unreadable` (exit 1): this program cannot read the stored rule of the type; only a retirement of it is accepted. Update `omhl`.
- `INVALID_RECORD`, detail `revision-erases-unknown-field` (exit 1): the stored rule has a property this program does not know, and the revision would drop it. Keep the field as the record holds it, or update `omhl`.
- `INVALID_RECORD`, detail `newer-program-required` (exit 1): the database holds a breaking version newer than this program; only records of that type can be retired. Update `omhl`.
- `INVALID_RECORD`, detail `move-incomplete` (exit 1): the type has a breaking version still to enter, and the request writes it without covering every record in force, which the message lists. Run `omhl load` with a file for every one of them ([load.md](../../review/references/load.md)); a check that must not move is retired with `omhl check retire`.
- `INVALID_INPUT`, detail `move-takes-no-key` (exit 1): a request above the item limit that moves a type carries `key`. Send it again without the `key`.

## Examples

Refusal: a `--project-dir` that does not exist:

```omhl-example fixture=project
$ omhl append --project-dir /nonexistent <<'EOF'
{"items":[]}
EOF
2> ✘ invalid-project-dir · the project directory does not exist
# exit 1
```
