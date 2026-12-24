# omhl report decision-reviews

## Who uses it, at which stage and with which filter

The owner reads it to follow the health of the graph; the verifier reads it with `--work-item` for the list of what to review.

The review of the decisions comes before the code: the verifier, or a person at a terminal outside Claude Code (never an author of the decision), works from `to_review` and records one `decision-review` for each. A negative review holds nothing. Its ways out are: the author revises the decision, which then needs a new review; the decision is retired; or the question goes to the owner, and the premise they confirm `supports` or `contradicts` the decision.

## When to use

To see how the decisions fared in review: the counts of each work item, the decisions that still need a review, how the warnings were handled and how often they were shown. It is read-only: `omhl` changes nothing by it.

## Inputs

- `--work-item <id>`: keeps only the counts of that work item, like `work-items.w1`; `totals` and `notices` stay project-wide. The work item must exist (open or closed). Without the option, every work item with a decision is listed.
- `--db <path>` and `--project-dir <dir>`: as in the other commands. A `--db` with a new path creates the database, outside the project folder; `--project-dir` must exist.
- `--format <agent|human|json>`: global option, valid before or after the subcommand. The default is `agent`; `human` shows the same facts in blocks; `json` is the output for machines.

## Output

Text on stdout, exit 0: `✔ report decision-reviews · N work items`, one line per work item, a `totals` line and one line per notice. With `--format json` it is a JSON line, `{"work_items": [...], "totals": {...}, "notices": [...]}`.

A review here is the latest one that is not blind. A decision is reviewable when it has `discarded` and `work_item` and is not retired.

The review always works on a sample: 60 percent of the decisions of a work item, covering each author and each area of the files their facts cite; with fewer than 4 decisions, all of them. The same set of decisions always gives the same sample.

Each entry of `work_items` has:

- `work_item`: its id.
- `decisions`: the decisions that are not retired.
- `supported`, `unsupported`, `stale` and `missing`: the state of the reviewable ones. `stale` is a review of an older record, or one followed by a change of a cited fact.
- `not_reviewable`: the decisions without `discarded`.
- `to_review`: the ids of the sample that are `missing`, and the ids already reviewed that are `stale`. In the text, `to review none` when there is none.
- `judged_sources` and `failed_sources`: the evidence entries judged by the first review of each decision and how many of them failed. A retired decision still counts here.

`totals` has the same counts summed over the project, without `to_review`, and also:

- `facts`: the facts that are not retired.
- `warnings`: the warned decisions, those that ever got an `unsupported` review.
- `handled`: the warned decisions that were dealt with, each one counted once: `corrected` (approved later, over another record or after a cited fact changed), `retired` or `taken_to_owner` (a premise that a person confirmed after the negative review supports or contradicts it).
- `blind_sources` and `blind_disagreements`: the sources covered by blind reviews that have a review of the same record to compare with, and the blind reviews whose verdict or failed sources differ from it.
- `shown`: how many times each warning code was shown, from the telemetry of this project; `unavailable` when the telemetry is off or unreadable. See [docs/telemetry.md](../../../../docs/telemetry.md).

A notice is advice to the owner:

- `review-handling-below-target`: with at least 10 work items reviewed and 10 warned decisions, fewer than 8 in 10 were handled. The owner decides whether a negative review starts to hold the work.

## Errors

An error goes to stderr, with exit 1, as text (`✘ code · message`; with `--format json`, as a JSON line). An unknown option is a clap usage error, with exit 2 and no code. The errors common to all commands are in [errors.md](errors.md).

- `work-item-not-found` (exit 1): the `--work-item` does not exist. The pointer is `/work_item`. Check the id with `omhl get <id>`.
- `INVALID_INPUT` (exit 1): the `--work-item` has an invalid form (`semantic-id-format`).

## Examples

Refusal: the work item does not exist:

```omhl-example fixture=project
$ omhl report decision-reviews --work-item work-items.zz
2> ✘ work-item-not-found · work-item-not-found at /work_item
2>   - /work_item · work-item-not-found
# exit 1
```
