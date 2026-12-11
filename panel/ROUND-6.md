# Round 6 contract: last fixes after the third verification

Base: [CONTRACT.md](CONTRACT.md) (frozen), [ROUND-1.md](ROUND-1.md) to [ROUND-5.md](ROUND-5.md). The verifier checked HEAD 664a5b7 and left 5 divergences open, from 3 causes; its report is `.ignore/tmp/panel-poc/verifier.md` in the main checkout.

## Production

- **R6-P1** `panel-poc-review-timeline-view`, `panel-poc-verifier-premise-action-catalog` (CA-013): the SPA shows the timeline of the most recent `open_timeline` for the current selection. A result is applied only when its `stateVersion` is greater than the one of the timeline already shown; an older result for the same id, from REST or from an envelope, is dropped.
- **R6-P2** `panel-poc-review-localized-status`, `panel-poc-verifier-premise-local-ptbr` (CA-013, CA-018): the diff operation in the timeline is shown in pt-BR: `add` as `adicionado`, `remove` as `removido`, `replace` as `alterado`. The diff path stays as it is.
- **R6-P3** `panel-poc-review-cli-shape` (CA-009): each `omhl list` item must have `data` as an object (a missing `data` is a violation, like a scalar one). `next_after_seq` is either absent (last page, as the real `omhl list` prints it) or a non-negative integer; `null` is a violation. A violation leaves provenance unavailable with `cli-invalid-output`, never a 500.

## Tests

- **R6-T1** One test per item: an older `open_timeline` result for the same id, delivered after a newer one, does not replace the timeline shown; the timeline shows `adicionado`, `removido` and `alterado` and no raw `add`, `remove` or `replace`; an `omhl list` item without `data`, and a page with `next_after_seq: null`, give `cli-invalid-output` with HTTP 200.
