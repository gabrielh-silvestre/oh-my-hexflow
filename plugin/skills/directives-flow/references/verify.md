# omhl verify

## Who uses it, at which stage and with which filter

No stage of the cycle runs it.

Reading the `verify` symbol (a broken chain exits 1 with the report on stdout) is a base rule: [directives-flow](../SKILL.md), Querying section.

## When to use

To prove that the project database was not tampered with: `verify` walks the hash chain of all the project records and says whether it closes. Use it when you suspect corruption, after restoring a database from backup, or before trusting an attestation. It is read-only.

## Inputs

- No arguments.
- `--db <path>` and `--project-dir <dir>`: as in the other commands. A `--db` with a new path creates the database, outside the project folder; `--project-dir` must exist.
- `--format <agent|human|json>`: global option, valid before or after the subcommand. The default is `agent`; `human` shows the same facts in blocks; `json` is the output for machines.

## Output

Text on stdout, **exit 1 on a broken chain** (exit 0 on a closed chain), in every format: read the symbol of the first line. Closed chain: `✔ verify · chain ok · N records` (`1 record` when there is one). The total counts every record, type definitions included, so it equals the `seq` of the last record; when there are definition records, both headers say apart how many, as in `N records (19 type definitions)` (`1 type definition` in the singular), and without any there are no parentheses. Broken chain: `✘ verify · chain broken · N records · M breaks`, one `- reason · seq S` line per break found (the first 100) and, only then, `Next:` with what to do. With `--format json` it is a JSON line, whose fields are:

- `ok`: `true` when the chain closes.
- `total_records`: how many records were walked.
- `type_definitions`: how many of them are type definitions; absent when there are none.
- `chain_head`: the hash of the chain head.
- `breaks`: the breaks found, each with `reason` and, when it applies, `seq`. The reasons are `diverging-seq`, `hash-mismatch`, `invalid-body`, `column-mismatch`, `batch-index-mismatch`, `anchor-mismatch`, `chain-head-not-found`, `definition-mismatch` e `superseded-version`. `definition-mismatch` proves that a definition record carries a fingerprint that is not the one of its own rule; `superseded-version`, that a record was written under a rule that was no longer the one in force at its position. Neither judges whether a new version was an honest addition.
- `total_breaks`: the total of breaks.

With `✘ verify · chain broken` (in JSON, `ok: false`), record nothing new in the database and do not trust the attestations: warn the owner, with the `reason` and the `seq` of the first break.

## Errors

An error goes to stderr, with exit 1, as text (`✘ code · message`; with `--format json`, as a JSON line). An unknown option is a clap usage error, with exit 2 and no code. A broken chain is **not** an error: it exits 1 with the report `✘ verify · chain broken` on stdout and nothing on stderr (in JSON, `ok: false`); an error of the verification itself (such as no `.omhl.toml` marker) keeps the error path above, with an empty stdout. The errors common to all commands are in [errors.md](errors.md).


## Examples

Verifies a database with the work item and the premise, after the definitions that its first write stored:

```omhl-example fixture=project
$ omhl verify
✔ verify · chain ok · 21 records (19 type definitions)
```

The chain grows with each record, and `verify` follows it; with `--format json` the same answer comes out for machines:

```omhl-example fixture=project
$ omhl append <<'EOF'
{"items":[{"body":{"kind":"node","id":"gaps.limit","type":"gap","data":{"question":"What is the row limit?","context":"CSV export.","work_item":"work-items.w1"}}}]}
EOF
✔ append · 1 record
- <record-id> · seq 22
$ omhl verify --format json
{"breaks":[],"chain_head":"<hash>","ok":true,"total_breaks":0,"total_records":22,"type_definitions":19}
```
