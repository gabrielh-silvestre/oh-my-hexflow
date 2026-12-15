# Round 2 contract: fixes after the round 1 test run

Base: [CONTRACT.md](CONTRACT.md), frozen, and [ROUND-1.md](ROUND-1.md). This file only fixes what the round 1 run showed. Nothing else changes; no test changes in this round.

## Production

- **R2-P1, busy database (CA-004).** When a read gets `SQLITE_BUSY` / "database is locked", the server retries it as `part-01.md:92` and CONTRACT.md:296 say (initial attempt + 3 retries, 250 ms `busy_timeout` and 50 ms backoff per query) instead of failing at once. When the 4th attempt still fails: `GET /health` reports `dbStatus: "db-busy"` and stderr gets one JSON line `{"event":"sqlite_read_error","code":"db-busy",...}`. When the lock goes away within those attempts, the read succeeds and `dbStatus` stays or goes back to `"ok"`. What `GET /api/state` answers while busy is not fixed here.
- **R2-P2, guideline values (CA-012, CA-018).** A guideline record in the database may omit `force` and `transposition`; `omhl list --type guideline --format json` shows them with their defaults (`force: "in-force"`, `transposition: "not-transposed"`). The panel shows each guideline's data exactly as `omhl list` shows it, defaults filled in, in every view: the item row (`field-force`, `field-transposition`), `open_item` (`fileValue`/`dbValue`) and the timeline diff. So the retirement diff becomes `{ path: "force", op: "replace", before: "in-force", after: "retired" }`, as in the normative example of `part-02.md` CMP-007. Take the defaults from what `omhl list` prints, not from a guess.
- **R2-P3, restart on the same port (CA-015).** On every (re)connect of the `EventSource`, the client calls `resetClientVersion` before the first `applyEnvelope` (CONTRACT.md:127), so the `snapshot` with `version: 1` of a restarted server replaces the screen (filter, search box, rows, empty state). Vector (3) of CONTRACT.md:128 is the rule.
- **R2-P4, user message in the sidebar (CA-021).** The sidebar shows each message the owner sends, in an element `data-testid="agent-message-user"` with the text typed, before the assistant's answer (CONTRACT.md:336 lists it as a stable id).

## Tests

- **R2-T1, CA-004 (b).** Keeps releasing the lock at about 100 ms; no change.
