# Round 5 contract: fixes after the second verification

Base: [CONTRACT.md](CONTRACT.md) (frozen), [ROUND-1.md](ROUND-1.md) to [ROUND-4.md](ROUND-4.md). The verifier checked HEAD 04f10a7 and left 9 divergences open; its report is `.ignore/tmp/panel-poc/verifier.md` in the main checkout. Where this file decides a point, it wins over the divergence text and over ROUND-4.

## Production

- **R5-P1** `panel-poc-review-provenance-display` and `panel-poc-verifier-premise-dry-run-refusal` (CA-009): the global refusal banner depends on the dry-run result of the project, not on the items left after the filter. Any filter keeps it visible while the refusal holds.
- **R5-P2** `panel-poc-review-timeline-view` and `panel-poc-verifier-premise-action-catalog` (CA-013): each `open_timeline`, from any entry point, replaces the timeline the SPA shows with the result of that action, even when the id is the same as the current one. The SPA still never dispatches a second `open_timeline` of its own, and still drops a response for an id other than the current selection.
- **R5-P3** `panel-poc-review-action-atomicity` and `panel-poc-verifier-premise-action-catalog` (CA-014): `params` must be a JSON object (not an array, `null`, a number, a string or a boolean) for every action and every entry point (REST, MCP, AG-UI); anything else is `invalid-input`, before the queue, with no version change and no `state_changed`.
- **R5-P4** `panel-poc-review-localized-status` and `panel-poc-verifier-premise-local-ptbr` (CA-015, CA-018): on every (re)connection of the event stream the SPA reads `GET /health` again and updates the status banner from it, so a server that starts with another `dbStatus` is shown right away.
- **R5-P5** `panel-poc-review-localized-status` and `panel-poc-verifier-premise-local-ptbr` (CA-013, CA-018): the timeline shows enum values through the pt-BR labels the list already uses (force, transposition, retirement mode, alignment and the like), never the raw enum string. Field names in a diff entry path stay as they are.
- **R5-P6** `panel-poc-review-temp-realpath` (CA-002): resolve the database file itself with `realpath` before taking its directory as a protected root, so a link on the database file protects the real directory; create the copy under the canonical temp path that was checked, not `os.tmpdir()` again.
- **R5-P7** `panel-poc-review-cli-shape` (CA-009): each `omhl list` item has a string `id` and an object `data`; `next_after_seq` is absent or a non-negative integer (a number, or a string of digits), compared as a number, and strictly greater than the previous one. A violation leaves provenance unavailable with `cli-invalid-output`, never a 500.
- **R5-P8** `panel-poc-review-timeline-fileonly` (CA-013), correcting ROUND-4 R4-P8: `open_timeline` on a file-only item goes back to the frozen contract (CONTRACT.md:220, 303-304): `history-unavailable` error, HTTP `400` on REST, `isError` on MCP, no version change and no `state_changed`. The SPA, when the user asks for the timeline of a file-only item, switches to the timeline view on its own side and shows the `history-unavailable` message; nothing is shared with other clients.

## Tests

- **R5-T1** One test per production item R5-P1 to R5-P8, at the layer that proves it, with the exact values above: the banner under the `file-only` origin filter; a second `open_timeline` of the same id over MCP after a database revision replaces the shown timeline; `params` of `false`, `[]`, `null` and `"x"` on REST, MCP and AG-UI give `invalid-input` with no version change; the banner after a restart with a different `dbStatus`; no raw `in-force`, `not-transposed` or retirement-mode enum text in the timeline view; a link on the database file; an item with scalar `data` and a non-numeric or regressing cursor; `open_timeline` of a file-only item returns `history-unavailable` with HTTP 400 and no version change, while the SPA still shows the message.
- **R5-T2** Update the ROUND-4 tests that assert the success payload `historyUnavailable` of `open_timeline` (R4-P8): the contract outcome is now the R5-P8 error.

## Correction of R5-P3 by entry point

R5-P3 asked for `invalid-input` on every entry point; the frozen contract already fixes how each one refuses a malformed input, and it wins:
- REST: `invalid-input`, HTTP `400`, as R5-P3 says.
- MCP: arguments rejected by the input schema follow CONTRACT.md:272: a `tools/call` result with `isError: true` and a non-empty `text`, never a JSON-RPC `error` member.
- AG-UI: a tool call whose `args` is not an object makes the script invalid, `RUN_ERROR` `invalid-llm-script` before any tool call (ROUND-4 R4-P7).
On all three, the version does not change and no `state_changed` is sent.
