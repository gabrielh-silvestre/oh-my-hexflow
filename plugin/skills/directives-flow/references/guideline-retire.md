# omhl guideline retire

## When to use

To retire a repository guideline (`guideline`) by recording `force: retired` and the reason on its node. The node and its history stay in the graph. `omhl guideline retire` accepts any current `guidelines.*` node, including one that never had a TOML file. The command does not read the working tree or `origin/main`; retire when the owner agrees (remove or stop maintaining its `.omhl/guidelines/` source when there is one). The retirement is definitive for all clones and branches, because the database is append-only: ask the human before you run it.

## Inputs

- `<ID>`: the guideline id, like `guidelines.brief`. It must be a current guideline stored under the `guidelines.` namespace.
- `--reason <text>`: why the guideline leaves, 1 to 500 characters and not only whitespace. Required: ask the owner and pass the answer. It is stored in `retirement_reason` of the guideline.
- `--by <id>`: the guideline in force or the stored check (`checks.*`) that takes the place of the retired one. Optional; with it the command records in the same request the `supersedes` relation (from the new to the old) and the retirement. The successor must be current and different from the retired one.
- `--db <path>` and `--project-dir <dir>`: as in the other commands. `--project-dir` must exist.
- `--format <agent|human|json>`: global option, valid before or after the subcommand. The default is `agent`; `human` shows the same facts in blocks; `json` is the output for machines.

## Output

Text on stdout, exit 0: `✔ guideline retire · retired <id> · superseded by <id>` and a `reason:` line. Without `--by` the retirement also succeeds, but the first line starts with `⚠` and counts the warning, and a line shows it: `retired-without-destination`, nothing took the place of the guideline. With `--format json` it is a JSON line: `retired` (the retired id), `superseded_by` (the id of `--by`, or `null`), `reason` and, only without `--by`, `warnings` (a list with `code` and `message`). `omhl get` of the retired guideline shows `retirement_reason` in `data` and the destination in `superseded_by`. Decisions that rested only on that guideline start failing `decisions-anchored` until they gain another anchor.

## Errors

An error goes to stderr, with exit 1, as text (`✘ code · message`; with `--format json`, as a JSON line). Each refusal carries the cause in `message` and the next step in `next_step` (in the text, the `Next:` line), without repeating the input value. A missing `<ID>` is a clap usage error, with exit 2 and no code. The errors common to all commands are in [errors.md](errors.md).

- `guideline-not-found` (exit 1): the id is not a current guideline of the repository (it does not exist or is of another type). Check the id.
- `guideline-retired` (exit 1): the guideline is already retired. Nothing to do; `omhl get` shows it with `force` `retired`.
- `retirement-reason-required` (exit 1): `--reason` is missing. Ask the owner why the guideline leaves and pass the answer in `--reason`.
- `successor-not-current` (exit 1): the id of `--by` is not a guideline in force or a current stored check. Load the successor with `omhl load` first, or retire without `--by`.
- `successor-is-self` (exit 1): `--by` is the retired guideline itself. Pass another, or retire without `--by`.
- `supersedes-cycle` (exit 1): the successor is already superseded by the retired one, directly or through others. Choose another successor.
- `guideline-retire-by-command` (exit 1): the retirement or its `retirement_reason` came through `omhl append`. Only this command records them.
- `INVALID_INPUT` (exit 1): an id has an invalid form (`semantic-id-format`), or the reason is empty, only whitespace or longer than 500 characters. The `path` of the detail says which argument.

## Examples

Retires the guideline with nothing in its place. Repeating the retirement fails, because it is already retired:

```omhl-example fixture=retire-guideline
$ omhl guideline retire guidelines.brief --reason 'The team dropped the rule.'
⚠ guideline retire · retired guidelines.brief · 1 warning
  reason: The team dropped the rule.
- warning · retired-without-destination · nothing took the place of the guideline
$ omhl guideline retire guidelines.brief --reason 'The team dropped the rule.'
2> ✘ guideline-retired · the guideline is already retired
2>   - /id
2> Next: nothing to do; get shows it with force retired.
# exit 1
```

With `--format json` the successor appears as `null` when there is no `--by`:

```omhl-example fixture=retire-guideline
$ omhl guideline retire guidelines.brief --reason 'The team dropped the rule.' --format json
{"reason":"The team dropped the rule.","retired":"guidelines.brief","superseded_by":null,"warnings":[{"code":"retired-without-destination","message":"nothing took the place of the guideline"}]}
```

Refusal: the reason is missing:

```omhl-example fixture=retire-guideline
$ omhl guideline retire guidelines.brief
2> ✘ retirement-reason-required · retiring a guideline needs the reason why it leaves
2>   - /reason
2> Next: ask the owner why the guideline leaves and pass the answer in --reason.
# exit 1
```

Refusal: the successor is the guideline itself:

```omhl-example fixture=retire-guideline
$ omhl guideline retire guidelines.brief --by guidelines.brief --reason 'The team dropped the rule.'
2> ✘ successor-is-self · a guideline cannot be its own successor
2>   - /by
2> Next: pass a different guideline in --by, or retire without --by.
# exit 1
```

Refusal: the successor does not exist:

```omhl-example fixture=retire-guideline
$ omhl guideline retire guidelines.brief --by guidelines.new --reason 'The team dropped the rule.'
2> ✘ successor-not-current · the successor is not a current guideline or check
2>   - /by
2> Next: pass the id of a current guideline or check in --by, or retire without --by.
# exit 1
```

Refusal: the guideline does not exist:

```omhl-example fixture=retire-guideline
$ omhl guideline retire guidelines.nope --reason 'The team dropped the rule.'
2> ✘ guideline-not-found · the id is not a current guideline stored in the repository
2>   - /id
2> Next: pass the id of a current guideline; omhl list --type guideline shows them.
# exit 1
```