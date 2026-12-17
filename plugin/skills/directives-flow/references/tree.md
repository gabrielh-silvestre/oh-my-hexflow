# omhl tree

## Who uses it, at which stage and with which filter

| Role | Stage | Command |
|---|---|---|
| planner | 4 | `omhl tree work-items.<id>` |

## When to use

To inspect the structural plan of sprints and nested work items: list open (and optionally closed) top-level sprints, or inspect one work item's ancestor path, direct-child summary, subtree in division order, waits (`waits_for` and `waited_by`), amendment additions and removals, and plan-only delivery holds. It is read-only and never evaluates answers, amendment notices, CI, or review (which belong to `omhl gate-delivery`).

## Inputs

- `<ID>` (optional): a work item id, or a reserved child id in a current division. When omitted, lists top-level sprints.
- `--all`: include closed top-level sprints (`delivered`, `failed-delivery`, `abandoned`) when listing without `<ID>`. Passing `--all` together with `<ID>` is a usage error (exit 2).
- `--db <path>` and `--project-dir <dir>`: as in the other commands. A `--db` with a new path creates the database, outside the project folder; `--project-dir` must exist.
- `--format <agent|human|json>`: global option, valid before or after the subcommand. The default is `agent`; `human` shows the same facts in blocks; `json` is the output for machines.

## Output

Text on stdout, exit 0.

- Without `<ID>`: lists open top-level sprints (one per line with delivered count and what can start or what all pending children wait for), followed by the closed sprint count (and closed sprint outcomes when `--all` is passed). When no open sprints exist, states `no open sprints`.
- With `<ID>`:
  - For a parent work item: shows the direct-child summary first (delivered out of total, `failed-delivery` counted apart, ready children or combined waits), then the subtree in approved division order with each item's state, waits, and amendment mark, then any removed children in a separate group at the end (with amendment id, state or `removed before starting`, and divergence reason), and finally plan-only delivery holds pointing to `omhl gate-delivery` (or stating that the plan no longer holds the parent and `omhl gate-delivery` is missing when `pending` is empty). While the parent is `open`, an `abandoned` child still in the division also holds it, even with `pending` empty: remove it by an approved amendment.
  - For a child without children: shows its path up to the top parent, its state, `waits_for`, and `waited_by` (no siblings except by name in waits).
  - For an ordinary work item (no parent and no division): shows its state and states it has no parent and no children.

With `--format json`:

- Without `<ID>`: `{"sprints":[{"id","title","state","summary"}],"closed":N}`.
- With `<ID>`: `{"path":[...],"summary":Summary|null,"item":Node,"waited_by":[...],"removed":[...]}`.

## Errors

An error goes to stderr, as text (`✘ code · message`; with `--format json`, as a JSON line), with exit 1. Passing `--all` with `<ID>` is a clap usage error, with exit 2 and no code. The errors common to all commands are in [errors.md](errors.md).

- `work-item-not-found` (exit 1): `<ID>` is neither a recorded work item nor a reserved child in any current division (`pointer /id`). Next step: run `omhl tree` or `omhl list --type work-item`.

## Examples

Lists open sprints when none are open:

```omhl-example fixture=project
$ omhl tree
✔ tree · no open sprints · 0 closed
Next: omhl tree <id> for details; omhl tree --all to include closed sprints.
$ omhl tree --format json
{"closed":0,"sprints":[]}
```

Refusal when the id does not exist in the database or in any current division:

```omhl-example fixture=project
$ omhl tree work-items.zz
2> ✘ work-item-not-found · work item not found
2>   - /id
2> Next: run `omhl tree` to list sprints or `omhl list --type work-item` to list all work items.
# exit 1
```
