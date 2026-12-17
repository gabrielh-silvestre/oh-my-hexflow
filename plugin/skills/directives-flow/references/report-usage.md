# omhl report usage

## Who uses it, at which stage and with which filter

No stage of the cycle runs it. The main session and the owner run it.

## When to use

To see where `omhl` gets in the agent's way and where the time goes: which commands are used and which never, what is repeated or chained, which refusals take more attempts and which commands and hooks add up to more time. It reads only the local telemetry file, beside the database: it opens no database and reads no record.

## Inputs

- `--all-projects`: adds up every project of this machine. Without it, only the current project is shown, and data of another project never appears.
- `--db <path>`: global option, accepted as in the other commands; it has no effect here.
- `--project-dir <dir>`: global option; the current project is the one of the marker found from it.
- `--format <agent|human|json>`: global option, valid before or after the subcommand. The default is `agent`; `human` shows the same facts; `json` is the output for machines.

## Output

Text on stdout, exit 0. With no telemetry file, the only line is `✔ report usage · project <name> · no data` (`all projects` with the flag). Counts are shown, never percentages. The window is the last 30 days, except the comparison of versions, which covers all time.

- **Header:** the project, the window, the runs of the window (hooks included) and the record count of the latest run that has one; no record count with `--all-projects`.
- **`oldest detailed event`:** a young file covers less than the window.
- **`inside Claude Code` and `outside`:** outside Claude Code, hook runs and hook refusals are not collected. When every run is outside, `hooks: not collected` takes the place of the hook lines.
- **`most used` and `never used`:** commands, hooks left out. A command that did not parse, a help and a version run count in neither.
- **`commands and hooks by total time`:** per line, the runs by caller (`agent`, `automatic` for git hooks, `unidentified` for the owner at the terminal or an agent without a marker), the total time, the lock wait, each child program, the disk save, the remainder and the output size.
- **`repeated`, `sequences` and `paging`:** runs of one session and role, in order. A repeat is a command after the same command, `longest` is the most in a row, and a sequence is a pair of different commands. A `list --after-seq` right after a `list` is paging and counts apart. Hook runs and git hook runs do not enter and do not break a repeat. Runs without a session are linked by time (at most 10 minutes apart) and shown as `approximate (no session)`.
- **`refusals of commands`:** per command, code and field (written after the group, in that order), the group, the count, how many had a later success of the same command and target in the same chain, the average attempts until it, and how many have `no later success`. A code without a group has only its command, code, field and count.
- **`counted, not followed`:** usage errors, by command and kind (`(no command)` when none matched), and the refusals of hooks and git hooks, by command too, marked `(hook)` and `(git hook)`.
- **`versions (all time)`:** for each command or hook with runs in at least two `omhl` versions, the runs, the mean time and the mean records of each; and the refusals by group of each version.
- **Last lines:** the cleanups of the window and their total time, the lines that could not be read and what the telemetry cannot observe.

The groups of the refusals are those of [report-codes.md](report-codes.md).

With `--format json` it is one JSON line with the same facts: times in microseconds (`held_ms` in milliseconds), output in bytes, the runs with a session in `chains` and `refusals`, the others in `approximate_chains` and `approximate_refusals`, and `data` false when there is no file. Each refusal entry carries its `command`, absent when the run has none.

## Errors

An error goes to stderr, with exit 1, as text (`✘ code · message`; with `--format json`, as a JSON line). An unknown option is a clap usage error, with exit 2 and no code. The common errors are in [errors.md](errors.md); without `--all-projects` the command needs the project marker.

- `STORE_ERROR` (exit 1): the telemetry file exists and cannot be read, or what is at its path is not a file. Check the path and its permissions. A line that cannot be read is not an error: it is counted. An attribute that this version does not know is ignored.

## Examples

An excerpt:

```text
$ omhl report usage
✔ report usage · project alpha · last 30 days · 15 runs · 12 records
oldest detailed event: 2026-12-17
inside Claude Code: 12 runs · outside: 3 runs (hook runs and hook refusals are not collected outside)
most used: list 7 · get 4 · append 2
commands and hooks by total time
  list             7 runs · agent 5 · automatic 0 · unidentified 2 · 0.3 s · lock 0.0 · disk 0.0 · other 0.2 · 84 B
repeated: get 2 (longest 3) · list 2 (longest 3)
paging: list 1
refusals of commands
  friction      append append-invalid items/kind 1 · later success 0 · no later success 1
counted, not followed
  friction      list usage-error UnknownArgument 1
```
