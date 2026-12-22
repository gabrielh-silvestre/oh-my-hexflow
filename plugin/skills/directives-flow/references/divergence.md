# The divergence and its outcomes

When to consult: when recording a `divergence` (the agent strayed from the frozen spec) or when closing it. The `data` fields are in the table of [append.md](append.md); here are the values and what each outcome asks for.

| Field | Value |
|---|---|
| `source_ref` | The spec item (`CMP-###` or `CA-###`) or the id of the guideline or premise |
| `kind` | `missing`, `partial`, `contradicts` or `unrequested` |
| `text` | What was expected, what was done and the reason |
| `evidence` | 1 to 20 items `{source, summary}` |
| `resolution` | `open`, `spec-stale`, `code-fixed`, `accepted` or `no-amendment-needed` |
| `work_item` | The work item of the divergence |
| `confirmed_by`, `amendment` | Only in `spec-stale` |

Every divergence is born `open`. The outcomes are new revisions of the same `divergence` (`omhl append` with `base`, the `record_id` from `omhl get divergences.<name>`), except when a child answers a parent amendment notice directly in `no-amendment-needed`:

- `spec-stale`: the spec was wrong and the human approved the amendment. The revision carries `amendment` (`amendment-NN` or `emenda-NN`, without `.md`) and `confirmed_by`; the step by step is in `SKILL.md`, under "Correcting the spec after approval".
- `code-fixed`: the spec was right and you fixed the code to follow it.
- `accepted`: the spec was right and the human accepts the deviation. Record it only with their answer; `accepted` keeps no proof, because `confirmed_by` is forbidden in it.
- `no-amendment-needed`: used by a direct open child answering a parent amendment notice ([nested-work-items.md](nested-work-items.md#execution-amendments-and-failed-delivery)) either when the child is not affected (with the reason in `text`) or when the child is affected, its spec is not frozen yet, and it was adjusted against the new contract (with the adjustment in `text`). Notice answers carry `kind: "missing"` and at least one `evidence` item whose `source` is the parent amendment file (and append an `evidence` item with `source: "person:<name>"` and the owner's literal words in `summary` when changed on owner disagreement).

In `code-fixed`, `accepted`, and `no-amendment-needed`, do not carry `confirmed_by` or `amendment`: the guard refuses with `confirmation-invalid`. A divergence that already left `open` cannot go directly to `spec-stale`: revise it back to `open` first before approving an amendment. While a divergence stays `open`, it appears in every retro (`omhl report retro`).
