# omhl guideline retire

## When to use

To retire a repository guideline (`guideline`) by recording `force: retired` on its node. The node and its history stay in the graph. `omhl guideline retire` accepts any current `guidelines.*` node, including one that never had a TOML file. The command does not read the working tree or `origin/main`; retire when the owner agrees (remove or stop maintaining its `.omhl/guidelines/` source when there is one). The retirement is definitive for all clones and branches, because the database is append-only: ask the human before you run it.

## Inputs

- `<ID>`: the guideline id, like `guidelines.brief`. It must be a current guideline stored under the `guidelines.` namespace.
- `--by <id>`: the guideline that replaces the retired one. Optional; with it the command records in the same request the `supersedes` relation (from the new to the old) and the retirement. The successor must be current and different from the retired one.
- `--db <path>` and `--project-dir <dir>`: as in the other commands. `--project-dir` must exist.
- `--format <agent|human|json>`: global option, valid before or after the subcommand. The default is `agent`; `human` shows the same facts in blocks; `json` is the output for machines.

## Output

Text on stdout, exit 0: `✔ guideline retire · retired <id>`, with `· superseded by <id>` when there is `--by`. With `--format json` it is a JSON line: `retired` (the retired id) and `superseded_by` (the id of `--by`, or `null`). Decisions that rested only on that guideline start failing `decisions-anchored` until they gain another anchor.

## Errors

An error goes to stderr, with exit 1, as text (`✘ code · message`; with `--format json`, as a JSON line). Each refusal carries the cause in `message` and the next step in `next_step` (in the text, the `Next:` line), without repeating the input value. A missing `<ID>` is a clap usage error, with exit 2 and no code. The errors common to all commands are in [errors.md](errors.md).

- `guideline-not-found` (exit 1): the id is not a current guideline of the repository (it does not exist or is of another type). Check the id.
- `guideline-retired` (exit 1): the guideline is already retired. Nothing to do; `omhl get` shows it with `force` `retired`.
- `successor-not-current` (exit 1): the id of `--by` is not a current guideline. Load the successor with `omhl load` first, or retire without `--by`.
- `successor-is-self` (exit 1): `--by` is the retired guideline itself. Pass another, or retire without `--by`.
- `supersedes-cycle` (exit 1): the successor is already superseded by the retired one, directly or through others. Choose another successor.
- `guideline-retire-by-command` (exit 1): the retirement came through `omhl append`. Only this command records it.
- `INVALID_INPUT` (exit 1): an id has an invalid form (`semantic-id-format`). The `path` of the detail says which argument.

## Examples

Retires the guideline. Repeating the retirement fails, because it is already retired:

```omhl-example fixture=retire-guideline
$ omhl guideline retire guidelines.brief
✔ guideline retire · retired guidelines.brief
$ omhl guideline retire guidelines.brief
2> ✘ guideline-retired · the guideline is already retired
2>   - /id
2> Next: nothing to do; get shows it with force retired.
# exit 1
```

The `Next:` hint the command prints still mentions the TOML file.

With `--format json` the successor appears as `null` when there is no `--by`:

```omhl-example fixture=retire-guideline
$ omhl guideline retire guidelines.brief --format json
{"retired":"guidelines.brief","superseded_by":null}
```

Refusal: the successor is the guideline itself:

```omhl-example fixture=retire-guideline
$ omhl guideline retire guidelines.brief --by guidelines.brief
2> ✘ successor-is-self · a guideline cannot be its own successor
2>   - /by
2> Next: pass a different guideline in --by, or retire without --by.
# exit 1
```

Refusal: the successor does not exist:

```omhl-example fixture=retire-guideline
$ omhl guideline retire guidelines.brief --by guidelines.new
2> ✘ successor-not-current · the successor is not a current guideline
2>   - /by
2> Next: pass the id of a current guideline in --by, or retire without --by.
# exit 1
```

Refusal: the guideline does not exist:

```omhl-example fixture=retire-guideline
$ omhl guideline retire guidelines.nope
2> ✘ guideline-not-found · the id is not a current guideline stored in the repository
2>   - /id
2> Next: pass the id of a current guideline whose file lived in .omhl/guidelines.
# exit 1
```