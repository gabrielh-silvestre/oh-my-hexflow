# Querying the database

Index of the pages of the commands that read the project database. The rules that always apply are in the "Querying" section of [SKILL.md](../SKILL.md); here are the details that only a page resolves.

- A `get` of an id that does not exist is not an error: it says `node not found` (with `--format json`, `{"node":null}`) and exits 0. A malformed id is an error. Details in [get.md](get.md).
- A `get` of a retired guideline shows why it left in `data.retirement_reason`, when the reason was recorded, and what took its place in `superseded_by` (in the JSON, beside `node`), when there is a destination. With more than one destination, the most recent is shown. A guideline in force shows neither.
- To read everything a work item recorded, use `omhl list --where work_item=work-items.<id> --limit 200`, without `--type`, not one list per type. Details in [list.md](list.md#when-to-use).
- The `--id-prefix` of `list` matches by whole segment and starts with a type namespace (`premises`, `work-items`, `checks`). Details in [list.md](list.md).
- A `--db` with a new path creates the database, outside the project folder; `--project-dir` must exist. This holds for all the commands below. The `omhl hook` group ignores `--project-dir`, except `omhl hook branch-created`, which starts its search there.

| Command | Page |
|---|---|
| Find nodes by type and filter | [list.md](list.md) |
| Read a node by id | [get.md](get.md) |
| Read the sprint list or structural tree of a work item | [tree.md](tree.md) |
| Read the session context | [render.md](render.md) |
| Verify the hash chain | [verify.md](verify.md) |
| Regenerate the projection | [project.md](project.md) |
| Read the gaps report | [report-answers.md](report-answers.md) |
| Read the repeated premises report | [report-recurrences.md](report-recurrences.md) |
| Report the reviews of the decisions (`omhl report decision-reviews`) | [report-decision-reviews.md](report-decision-reviews.md) |
| List the sessions that recorded (`omhl report sessions`) | [report-sessions.md](report-sessions.md) |
| List every code with its group and reason (`omhl report codes`) | [report-codes.md](report-codes.md) |
| Report how `omhl` is used (`omhl report usage`) | [report-usage.md](report-usage.md) |
| Common errors | [errors.md](errors.md) |
