# Round 1 contract: fixes after the first test run

Base: [CONTRACT.md](CONTRACT.md), frozen; this file only fixes what the first test run showed. Nothing else changes.

## Production

- **R1-P1, disposable copy (CA-002, CA-005..009, CA-025).** `DatabaseSync.prototype.backup` does not exist on Node v24.18.1, the pinned runtime. The copy uses `VACUUM INTO '<copyPath>'` on the read-only connection (same output: one consistent file with the WAL commits, no `-wal`/`-shm` needed). The `backup()` path is removed, not kept as a fallback.
- **R1-P2, read-only database directory (CA-002).** When the database directory is not writable and no WAL sidecars exist, the server does not exit: it starts, `GET /health` reports `dbStatus: "db-unreadable-wal"` (CONTRACT.md:97, :295), and no `omhl` is spawned. Startup never writes to the database or its directory.
- **R1-P3, guideline retirement diff (CA-012).** A key present on both sides with different values is `op: "replace"` with `before` and `after` (`force`: `before: "in-force"`, `after: "retired"`), as in the normative example of `part-02.md` CMP-007. `add` only when the key is absent in the previous record; `remove` only when absent in the new one.
- **R1-P4, SPA assets (CA-018..021, layer 3).** The server serves every file under `panel/dist/` by path (`GET /assets/<file>` -> the file, `Content-Type` by extension: `.js` `text/javascript`, `.css` `text/css`, `.svg` `image/svg+xml`, `.html` `text/html; charset=utf-8`), 404 for a missing file, no directory listing, and refuses any path that resolves outside `panel/dist/`. `GET /` keeps CONTRACT.md 4.1.

## Tests

- **R1-T1, CA-004.** Write `tests/ca-004-busy-database.test.ts` exactly as the CA-004 row of CONTRACT.md section 8 says, with `holdExclusiveWrite` from `tests/helpers/sqlite.ts`.
- **R1-T2, retired-rule file.** Restoring `.omhl/guidelines/retired-rule.toml` in phase C is accepted: the frozen dry-run literal (`skipped: [{"code":"extension-retired","id":"guidelines.retired-rule"}]`) requires it.
- **R1-T3, `no-database-path`.** Stays without a test: reproducing it needs `HOME` unset, and a wrong fallback could reach the owner's real database.
- **R1-T4, CA-010.** Out of the delivery by the owner's decision (divergence `divergences.panel-poc-ca010-out`, accepted). Delete the CA-010 test file and every CA-010 assertion; do not leave it skipped.
