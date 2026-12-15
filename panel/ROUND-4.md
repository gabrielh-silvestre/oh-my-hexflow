# Round 4 contract: fixes after the verifier

Base: [CONTRACT.md](CONTRACT.md) (frozen), [ROUND-1.md](ROUND-1.md), [ROUND-2.md](ROUND-2.md), [ROUND-3.md](ROUND-3.md). The verifier checked HEAD 5433005 and left 11 divergences open, plus 4 premises without evidence. Each item names what it closes; read it with `omhl get divergences.<id>`. Where this file decides a point, it wins over the divergence text.

## Production

- **R4-P1** `panel-poc-review-temp-realpath` (CA-002): run the canonical containment check on the real temp root before `mkdtemp`; nothing is created on disk when the check refuses.
- **R4-P2** `panel-poc-review-provenance-display` and `panel-poc-verifier-premise-dry-run-refusal` (CA-009): whenever the dry-run refused, the global refusal banner (`provenance-banner`) shows the refusal message, including when the only extension in the project is the `invalid-file` one.
- **R4-P3** `panel-poc-review-cli-shape` (CA-009): besides the containers, check every element of an `omhl list` page and of the dry-run report (each listed item has a string `id`; each field read later has the expected type). The `next_after_seq` cursor must be strictly greater than the previous one. A violation leaves provenance unavailable with a controlled error code, never a 500.
- **R4-P4** `panel-poc-review-timeline-view` (CA-013): an `open_timeline` that came from MCP or the embedded agent opens the timeline panel without the SPA dispatching a second `open_timeline`; the SPA takes the timeline data from the result of the action that set the selection (carried in the state or the envelope). A timeline response for an id other than the current selection is dropped.
- **R4-P5** `panel-poc-review-action-atomicity` and `panel-poc-verifier-premise-action-catalog` (CA-014): no single mutable broadcast callback on the runtime. Each queued action carries its own broadcast, bound to the state and version it committed; the commit of state, version and that broadcast happens inside the same queued run. The REST response is still written before the SSE event of the same version.
- **R4-P6** `panel-poc-review-reconnect-stream` (CA-015): every (re)connection path, the browser's native reconnection included, ends with exactly one open `EventSource`: on error, close the old one and open a new one; then reset the client version and restart the AG-UI run as ROUND-3 R3-P10 says.
- **R4-P7** `panel-poc-review-script-shape` (CA-017): `PANEL_LLM_SCRIPT` must be a JSON object with `text` (string) and `toolCalls` (array), both required; each tool call is an object with `name` (string) and `args` (object), both required. Anything else is `invalid-llm-script`, before any tool call.
- **R4-P8** `panel-poc-review-timeline-fileonly` (CA-013, CA-018): opening the timeline of a file-only item from the SPA switches to the timeline view and shows the frozen `history-unavailable` message there.
- **R4-P9** `panel-poc-review-static-assets` (CA-001): `/` serves `index.html` through the same realpath containment as every other file under `dist`.
- **R4-P10** `panel-poc-review-localized-status` and `panel-poc-verifier-premise-local-ptbr` (CA-018):
  - when any refresh (an external `GET /api/state` included) changes `dbStatus`, the server sends the SSE event `db_status` with data `{ "dbStatus": "<value>" }`; it does not change `state.version`; the SPA updates the status banner from it;
  - visible UI text is pt-BR: the header reads `Painel OMHL`; the timeline label for `supersededBy` reads `Substituída por`. OMHL glossary terms (guideline, check, premise, work item) stay in the original.

## Tests

- **R4-T1** `panel-poc-review-copy-proof` (CA-002): add the case where the default data root (`XDG_DATA_HOME/omhl`) is reached through a symbolic link: the copy is refused when the real temp location falls inside the real data root.
- **R4-T2** One test per production item R4-P1 to R4-P10, at the layer that proves it (Vitest or the browser layer), with the exact values above: the `db_status` event name and payload, the header `Painel OMHL`, the label `Substituída por`, no second `open_timeline` (count the `action_executed` log lines or the version), the dropped stale timeline response, the banner with a single invalid extension, the malformed list element and the non-advancing cursor, the script missing `text` or `toolCalls`, and `/` refused when `dist/index.html` is a link outside `dist`.
- **R4-T3** No test writes, moves or deletes `panel/reports/scenarios-report.json`: a test that needs a scenarios report uses its own temp path.
- **R4-T4** Update tests that assert the old behavior of the items above (for example, a header `OMHL Panel`).

## Evidence of layer 2

The main session reruns the agent scenarios on the final HEAD and commits the report with who wrote and who validated what, so the premise `panel-poc-agent-validation` has evidence in the delivery.
