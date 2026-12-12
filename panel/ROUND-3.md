# Round 3 contract: fixes after the delivery review

Base: [CONTRACT.md](CONTRACT.md) (frozen), [ROUND-1.md](ROUND-1.md), [ROUND-2.md](ROUND-2.md). Each item names the open divergence it closes; read it with `omhl get divergences.<id>` (text and evidence). The decisions of the reviewers are in `omhl list --type decision --where work_item=work-items.management-panel-poc`. Where this file decides a point, it wins over the divergence text.

## Production

- **R3-P1** `panel-poc-review-temp-realpath` (CA-002): canonicalize (`realpath`) the temp root, the project root, the live database directory and the OMHL data root before creating anything; refuse the copy when the real temp location is inside any of them. Create the copy directory only after the check.
- **R3-P2** `panel-poc-review-db-fallback` (CA-001): `--db`, then `OMHL_DB_PATH`, resolve without needing `HOME` or `XDG_DATA_HOME`; the default data root is computed only when neither is given.
- **R3-P3** `panel-poc-review-workflow-value` (CA-005): `workflow.toml` and enabled native checks keep their parsed file value in `fileValue` (not `null`).
- **R3-P4** `panel-poc-review-provenance-display` (CA-009): the SPA shows the global refusal message of the dry-run above the list; an item is `invalid-file` only when the refusal cites its exact path (no suffix match).
- **R3-P5** `panel-poc-review-cli-shape` (CA-009): validate the shape of `omhl list` pages and of the dry-run report before use; a malformed result or a cursor that does not advance leaves provenance unavailable with a controlled error code, never a 500.
- **R3-P6** `panel-poc-review-guideline-confirmation` (CA-018): `force`, `transposition` and `transposition_confirmed_by` belong to the database. The guideline row takes these three from `dbValue` when it exists (defaults `in-force` / `not-transposed` / `—` when not); the other fields keep the CONTRACT.md:337 rule (file first). When `transposition_confirmed_by` is an object, `field-confirmation` shows its `by` value.
- **R3-P7** `panel-poc-review-timeline-view` and `panel-poc-review-timeline-fileonly` (CA-013, CA-018): the timeline panel renders from the shared state's selection (so an `open_timeline` from MCP or the embedded agent opens it too) and shows, per revision, date, author and the diff entries, plus retirement and `supersededBy`; for a file-only item it shows the frozen `history-unavailable` message.
- **R3-P8** `panel-poc-review-timeline-diff` (CA-013): the retirement diff keeps every changed field, not only `force`; adding or removing an empty array/object is an `add`/`remove` entry on that path.
- **R3-P9** `panel-poc-review-action-atomicity` (CA-014): validate every action's input against its schema before it enters the queue; inside the queued run, compute the result without mutating state, then commit state, version and the SSE broadcast together; a failing action changes nothing. Write the REST response before broadcasting the SSE event of the same version (CONTRACT.md:129).
- **R3-P10** `panel-poc-review-reconnect-stream` (CA-015): on reconnect, close the previous `EventSource`, abort any in-flight AG-UI request, and ignore callbacks of the old generation; only SSE `snapshot`/`state_changed` and AG-UI `STATE_SNAPSHOT` feed `applyEnvelope` (CONTRACT.md:127); the boot GET does not.
- **R3-P11** `panel-poc-review-script-shape` (CA-017): validate the whole `PANEL_LLM_SCRIPT` (required fields, each call's arguments against the action schema) before dispatching the first call; any error is `invalid-llm-script`.
- **R3-P12** `panel-poc-review-live-agent-results` (CA-017): the `anthropic` and `openai` providers run the tool loop: send each action's result back to the model and continue until it answers without tool calls (cap the loop at 8 rounds, then `RUN_ERROR`). The catalog stays the 6 read-only actions.
- **R3-P13** `panel-poc-review-after-ui` (CA-025, CA-007): the detail shows `after` of both sides next to each value, an empty list as `—`.
- **R3-P14** `panel-poc-review-mcp-negotiation` (CA-016): `initialize` always answers `protocolVersion: "2025-11-25"`.
- **R3-P15** `panel-poc-review-static-assets` (ROUND-1 R1-P4): serve any regular file under `dist/`; compare the `realpath` of the target against the `realpath` of `dist/` and refuse what falls outside.
- **R3-P16** `panel-poc-review-localized-status` (CA-018): every visible label and enum value of the controls in pt-BR (option `value`s keep the enum, CONTRACT.md:340); the database status banner follows `/health` after each refresh, not only at boot.
- **R3-P17** `panel-poc-security-child-env` (guideline `external-values-are-untrusted`): spawn `omhl` with only `PATH`, `HOME`, `XDG_DATA_HOME`, `LANG`, `LC_ALL`, `TMPDIR` (those that are set) and `OMHL_BIN`-related values it needs; no LLM keys.
- **R3-P18** security finding S1 (no divergence; hardening): apply the same Host/Origin guard of `/mcp` to every route (REST, SSE, AG-UI, `/health`, `/`, assets), and require `Content-Type: application/json` on POST, 415 otherwise.

## Tests

- **R3-T1** `panel-poc-review-fifo-proof` (CA-014): start several actions without awaiting, with a failing one in the middle, and assert the order of versions, `lastActor` and SSE events, and that the failure changed nothing.
- **R3-T2** `panel-poc-review-reconnect-proof` (CA-015): in the browser flow, prove that an AG-UI stream started before the restart cannot overwrite the new instance's snapshot (for example, start a scripted AG-UI run, restart, and assert the screen keeps the new `version: 1`).
- **R3-T3** `panel-poc-review-rest-order-proof` (CA-015): prove the REST response for version N reaches the client before the SSE `state_changed` of version N (production now writes REST first, R3-P9).
- **R3-T4** `panel-poc-review-busy-proof` (CA-004): keep the frozen case and add one where the lock is held past the first 250 ms attempt and released before the last, asserting the read recovers (`dbStatus: "ok"`) and that more than one attempt happened (observable time or log).
- **R3-T5** `panel-poc-review-copy-proof` (CA-002): assert that within one refresh both `list` types and the `load --dry-run` use the same `--db` copy path, and add a case with an explicit `--db` whose data root is reached through a symlink.
- **R3-T6** `panel-poc-review-scenario-evidence` (CA-024): `run-scenarios.ts` rejects an entry with an empty `actionsCalled`, `expected` or `observed`.
- **R3-T7**: tests that assert old behavior changed above (guideline row fields R3-P6, POST `Content-Type` R3-P18, any request without the right Host) are updated to the new rule, never weakened.
