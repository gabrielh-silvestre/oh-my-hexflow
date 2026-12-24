# omhl report codes

## Who uses it, at which stage and with which filter

No stage of the cycle runs it.

## When to use

To learn what kind of refusal a code is, and why. Every code that a command or a hook of `omhl` can report is in one group. The list comes straight from the binary: it reads no record, opens no database and works outside a project.

## Inputs

- `--db <path>` and `--project-dir <dir>`: accepted as in the other commands. `--db` has no effect here; `--project-dir` must exist.
- `--format <agent|human|json>`: global option, valid before or after the subcommand. The default is `agent`; `human` shows the same facts in blocks; `json` is the output for machines.

## Output

Text on stdout, exit 0: `✔ report codes · N codes`, then each group with its count and one line per code, in alphabetical order, with the reason why the code is in that group. The groups are:

- `friction`: the agent solves it only by redoing the request.
- `protection`: the agent has to change the work or wait.
- `omhl-failure`: `omhl` itself, or the environment it runs in, failed. A hook may let the call through and still report one of these.

With `--format json` it is a JSON line, `{"groups": [...]}`. Each item carries `group` and `codes`, and each code carries `code` and `reason`.

The list has the code at the top of an error (`error.code`), not those of its `details`. `usage-error` stands for a command line that did not parse, which prints no code.

## Errors

An error goes to stderr, with exit 1, as text (`✘ code · message`; with `--format json`, as a JSON line). An unknown option is a clap usage error, with exit 2 and no code. The command has no error of its own; the common ones are in [errors.md](errors.md), and those about the marker and the database do not happen here.

## Examples

An excerpt, with one code of each group:

```text
$ omhl report codes
✔ report codes · N codes
friction · N codes
  heredoc-substitution                The heredoc body would run commands; send it again with the terminator quoted.
protection · N codes
  confirmation-required               The record needs the human's literal answer; ask for it first.
omhl-failure · N codes
  BUSY                                The database stayed locked past the retries; omhl could not serve.
```
