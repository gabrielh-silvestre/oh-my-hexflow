# Test x Production Contract: Management Panel POC (`panel/`)

Derived strictly from the frozen spec at `.omhl/specs/wi-management-panel-poc__panel/` (`part-01.md`, `part-02.md`, `part-03.md`).
Every rule cites the `CMP-###` or `CA-###` and `part-NN.md:line` it comes from. Items marked `[choice]` are free shared choices fixed here so the production writer and test writer fit on the first run without seeing each other's code (`guidelines.contract-no-stricter-than-spec`).

---

## 1. Package Layout (`panel/`)

- **Location & Git isolation** (`CMP-001`, `part-01.md:31`):
  - Lives at `panel/` at the repository root on branch `poc/panel` (never in Cargo workspace or `.omhl/specs/`).
  - Contains `panel/package.json`, `panel/package-lock.json`, and `panel/.gitignore` excluding `node_modules/`, `dist/`, `.vite/`, and `reports/`.
- **`panel/package.json`** (`CMP-001`, `part-01.md:31-32`):
  - `"name": "omhl-management-panel"` `[choice]`
  - `"private": true` `[choice]`
  - `"type": "module"` `[choice]`
  - `"engines": { "node": ">=24.18.0" }` (`CMP-001`, `part-01.md:31`)
  - `"scripts"` (`CMP-001`, `part-01.md:32`):
    - `"start": "tsx src/server/cli.ts"`
    - `"build": "vite build && tsc -p tsconfig.server.json --noEmit"`
    - `"test": "vitest run"`
    - `"test:scenarios": "tsx src/validation/run-scenarios.ts"`
    - `"test:browser": "tsx src/validation/run-browser.ts"`
- **TypeScript run mode** (`CMP-001`, `part-01.md:32`):
  - Server and validation scripts execute via `tsx` (`^4`).
  - Frontend bundles via `vite build` (`^8`).
  - Server TypeScript type-checking runs via `tsc -p tsconfig.server.json --noEmit`.
- **Dependencies (major versions)** `[choice]`:
  - Runtime `dependencies`:
    - `react`: `^19.3.1`
    - `react-dom`: `^19.3.1`
    - `@modelcontextprotocol/sdk`: `^1.32.2` (must be >= 1.25.0, the first release whose LATEST_PROTOCOL_VERSION is `2025-11-25`)
    - `@ag-ui/core`: `^1.0.5`
    - `@ag-ui/encoder`: `^1.0.5` (AG-UI SSE encoding; no hand-written alternative)
    - `@anthropic-ai/sdk`: `^1.20.0`
    - `openai`: `^7.72.0`
    - `smol-toml`: `^1.9.1`
  - `devDependencies`:
    - `typescript`: `^5.9.3` `[choice: stays on major 5 although 7 is current; TS 7 replaces the compiler implementation and is not needed by a POC]`
    - `tsx`: `^4.23.15`
    - `vite`: `^8.4.2`
    - `@vitejs/plugin-react`: `^6.3.1`
    - `vitest`: `^5.1.2`
    - `playwright`: `^1.66.0`
    - `@types/node`: `^24.19.5` (matches the Node 24 runtime)
    - `@types/react`: `^19.3.3`
    - `@types/react-dom`: `^19.3.0`
- **Folder ownership**:
  - **Production**: `panel/src/server/` (server, adapters, dispatcher, HTTP/SSE/MCP/AG-UI) `[choice]`, `panel/web/` (React SPA) `[choice]`, `panel/web/index.html`, `panel/vite.config.ts`, `panel/tsconfig.json`, `panel/tsconfig.server.json`.
  - **Tests / Validation**: `panel/tests/` (Layer 1 Vitest unit & integration tests) `[choice]`, `panel/fixtures/` (fixture builder, `CMP-014`, `part-03.md:39`), `panel/scenarios/` (Layer 2 scenarios) `[choice]`, `panel/src/validation/run-scenarios.ts` and `panel/src/validation/run-browser.ts` (`CMP-001`, `part-01.md:32`).
  - **Production also owns** `panel/package.json` and `panel/package-lock.json`, with exactly the dependencies of this section (test devDependencies included). The test side adds no dependency; a missing one is reported back as `NEEDS_CONTEXT`.
  - **Test side owns** `panel/vitest.config.ts` `[choice]`: `test.include = ["tests/**/*.test.ts"]`, `test.environment = "node"`, `test.testTimeout = 60000`, `test.hookTimeout = 120000`, `test.fileParallelism = false`. Browser flows live in `panel/src/validation/` and use the `playwright` library API, never files named `*.test.ts`.
  - `vite.config.ts` (production) sets `root` to `panel/web` and `build.outDir` to `panel/dist` (absolute via `fileURLToPath`) `[choice]`.
  - `tsconfig.server.json` (production) includes only `src/server/**/*.ts` `[choice]`; `src/validation/`, `tests/` and `fixtures/` are never type-checked by `npm run build`.

---

## 2. Process Interface

- **Server startup command** (`CMP-001`, `part-01.md:32`):
  - Tests spawn `node_modules/.bin/tsx src/server/cli.ts` with `cwd = panel/` `[choice]`; `npm start` is not used by tests. Direct `tsx` invocation ensures stdout/stderr and exit codes are captured without `npm` wrapper noise `[choice]`.
- **CLI flags** (`CMP-001`, `part-01.md:33-35`):
  - `--project-dir <path>`: target project directory.
  - `--db <path>`: effective SQLite database path.
  - `--port <n>`: HTTP port on `127.0.0.1` (default `0` for ephemeral localhost port).
- **Environment variables**:
  - `OMHL_PROJECT_DIR` (`CMP-001`, `part-01.md:33`): fallback if `--project-dir` is omitted; otherwise `process.cwd()`.
  - `OMHL_DB_PATH` (`CMP-001`, `part-01.md:34`): fallback if `--db` is omitted (panel-only; panel always passes `--db <copyPath>` explicitly when spawning `omhl`).
  - `XDG_DATA_HOME`, `HOME` (`CMP-001`, `part-01.md:34`): fallback DB root (`$XDG_DATA_HOME/omhl/omhl.db` only if `XDG_DATA_HOME` is absolute, else `$HOME/.local/share/omhl/omhl.db`).
  - `PANEL_PORT` (`CMP-001`, `part-01.md:35`): fallback if `--port` is omitted (default `0`).
  - `OMHL_BIN` (`CMP-003`, `part-01.md:48`): executable path/name for `omhl` CLI (defaults to `"omhl"` on `PATH`). `OMHL_BIN` is spawned directly (no shell) with the argv of `part-01.md:51-53`, so a stub script can record its argv.
  - `TMPDIR` (`CMP-003`, `part-01.md:49`): respected via `os.tmpdir()`. `[choice]` If the `fs.mkdtemp` result is not outside `projectRoot`, `path.dirname(effectiveDbPath)` and the OMHL data root, production removes that empty directory, spawns no `omhl` and reports `db-copy-failed` (`part-01.md:57`). Black-box mechanism for `CA-002(d)`: start the server with `TMPDIR=<projectRoot>/.tmp-inside` (writable, so `tsx` still runs).
  - `PANEL_LLM_PROVIDER` (`CMP-011`, `part-02.md:66`): `"anthropic"` (default) | `"openai"` | `"scripted"`.
  - `PANEL_LLM_MODEL` (`CMP-011`, `part-02.md:67-68`): optional for `"anthropic"` (default `"claude-haiku-5-5"`), required non-empty for `"openai"`.
  - `ANTHROPIC_API_KEY`, `OPENAI_API_KEY` (`CMP-011`, `part-02.md:67-68`).
  - `PANEL_LLM_SCRIPT` (`CMP-011`, `part-02.md:69`): path to JSON script file when `PANEL_LLM_PROVIDER=scripted`.
  - `SQLITE_BUSY` testing (`CA-004`, `part-01.md:92`): tests hold `PRAGMA locking_mode = EXCLUSIVE` with an active write on a second SQLite connection; no test-only env hook exists; busy handling runs during the startup SQLite pre-check before publication.
- **Readiness signal & effective port reporting** (`CMP-013`, `part-03.md:34`; `CMP-010`, `part-02.md:61`):
  - Once listening on `127.0.0.1:<effectivePort>`, the server writes a single-line JSON log to `stderr`:
    `{"event":"server_started","tenant":"<tenant>","port":<effectivePort>,"dbPath":"<effectiveDbPath>"}`
    Other `stderr` lines: `{"event":"action_executed","action","actor","version","durationMs","ok","errorCode"?}` (`version` after the action; unchanged on failure), `{"event":"sqlite_read_error","code"}`, `{"event":"agui_run","provider","model","toolCalls":<number>,"ok"}` (`toolCalls`: count of dispatched calls `[choice]`).
  - It also writes, on `stdout` (never `stderr`), the plain-text line `claude mcp add --transport http omhl-panel-<tenant> http://127.0.0.1:<effectivePort>/mcp` `[choice]`. Every `stderr` line is one JSON object.
  - Tests read `port` from the `server_started` JSON line on `stderr` and may poll `GET http://127.0.0.1:<port>/health` until HTTP `200` `[choice]`.
  - Tests wait up to 60000ms for `server_started` (startup publication may run up to three 10000ms `omhl` timeouts). The `CA-009` `cli-timeout` case spawns the server in `beforeAll` and sets its own test timeout to `120000`; its stub is a Node script (`#!/usr/bin/env node`, `setTimeout` 15000) so killing it closes its stdout at once.
- **Startup publication & passive reads** (`CMP-001` / CA-001, `part-01.md:27`, `part-01.md:47`) `[t01]`: before `server_started`, the server builds one immutable startup snapshot (SQLite pre-check, disposable copy when pre-check succeeds, database-derived configuration from that copy with `COALESCE(max(seq), 0)` for the tenant sequence, `omhl list` pages and `omhl load --dry-run` against the same copy). It publishes that snapshot and keeps the SQLite copy on disk for the process lifetime when publication retained one. `GET /api/state`, `GET /api/events`, `GET /health`, `POST /api/actions/:name`, MCP `tools/call` and AG-UI tool calls read the publication only: zero `omhl` children and zero new SQLite copies on those reads. Ordinary reads do not rescan live project files or the live `--db` path.
  - When pre-check fails or the copy cannot be made, publication carries the established diagnostic configuration and has no retained copy or sequence. When the copy exists and an `omhl` child fails, publication carries the refusal configuration and still retains the copy. Startup diagnostics never delete a retained copy.
  - `GET /health.dbStatus` reports the startup SQLite pre-check result (`"ok"` when pre-check succeeds, including `db-copy-failed` surfaced only in config); `/health` itself never reads SQLite and ordinary state reads do not change `dbStatus` or emit `db_status` SSE.
  - On `SIGINT` or `SIGTERM` the server deletes every retained copy (database file, `-wal`, `-shm`, temporary directory) with an idempotent handler, then exits. `SIGKILL` and crashes may leave copies behind.
- **Tenant poll & pending SSE** (`CMP-001` / CA-001; `CMP-002`; `t06`) `[t06]`: a dedicated read-only SQLite connection to the effective `--db` samples `SELECT COALESCE(max(seq), 0) AS m FROM records WHERE tenant = ?` every 2000 ms. An empty tenant yields `0`. A failed sample yields `unknown` for that tick only. Shutdown clears the interval and closes the poll connection. Polling never copies SQLite, spawns `omhl`, publishes, adopts, or records owner use. Addressed `GET /api/state` stays passive.
  - Addressed `GET /api/events?window=<id>` sends `event: snapshot` with the addressed envelope, then `event: pending` from the latest sample (`maxSeq`/`pendingRecords` both `null` before the first sample).
  - Each poll tick rebroadcasts `event: pending\ndata: {"windowId":"<id>","maxSeq":number|null,"pendingRecords":number|null}\n\n` to every connected addressed subscriber. `pendingRecords = max(0, maxSeq - adoptedShownSeq)` when both are known; measured `maxSeq` with unknown adoption leaves `pendingRecords:null`; unavailable measurement sets both `null`. Legacy subscribers never receive `pending`.
- **Refresh actions & addressed envelope fields** (`EMD-001` / `EMD-002`; `t05`; `t06`) `[t05,t06]`: `POST /api/actions/refresh` and `POST /api/actions/set_live_mode` require `X-Panel-Window`. Refresh accepts `{"actor":"ui","params":{}}` (explicit) or `{"actor":"ui","params":{"automatic":true}}` (live). Success returns the addressed envelope (`shownSeq`, `liveMode` only when `true`, `refreshFailure` only when outstanding). Failure returns HTTP `503` `{"error":{"code":"<failure-code>","message":"Refresh failed"}}` and addressed `event: refresh_failed\ndata: {"windowId":"<id>","refreshFailure":{"code":"<failure-code>"}}\n\n` for that window only. Automatic refresh does not record owner use; explicit refresh and `Tentar de novo` do.
  - **Browser controls** (`t06`): manual mode shows `N registros novos no banco` when pending count is known and positive; live mode hides the notice. `Atualizar` always available except while `Tentar de novo` is shown. `role="switch"` accessible name `Modo satisfatório` posts `set_live_mode`; enabling with known positive pending may trigger one automatic refresh. Live auto-refresh uses a per-window session-storage watermark of the last attempted `maxSeq` (page memory when storage is unavailable); retries after failure require a strictly greater `maxSeq` or an owner action.
- **Window navigation** (`CMP-001` / CA-001; `CMP-002` / CA-002; `t02`) `[t02]`: the process keeps an in-memory window registry (`panel/src/server/window-registry.ts`). Each window holds mutable navigation, an adopted `ServerSnapshot` from the startup publication, and owner-recency metadata (24h TTL from last bootstrap or addressed `actor:"ui"` action). Bootstrap and reload adopt `ctx.publication` without new `omhl` children or SQLite copies. Restart clears the registry. Passive addressed `GET /api/state`, addressed SSE connect/reconnect, and synthetic `actor:"test"` actions do not renew expiry.
- **Startup error exit behavior** (`CMP-001`, `part-01.md:33-34`; `CMP-011`, `part-02.md:66,68`):
  - Exits with code `1`.
  - Writes a single-line JSON error to `stderr` `[choice]`:
    `{"error":{"code":"<code>","message":"<message>"}}`
  - Startup failure codes:
    - `project-not-marked` (`CMP-001`, `part-01.md:33`)
    - `no-database-path` (`CMP-001`, `part-01.md:34`)
    - `invalid-llm-provider` (`CMP-011`, `part-02.md:66`)
    - `missing-llm-model` with message `"PANEL_LLM_MODEL é obrigatório quando PANEL_LLM_PROVIDER=openai."` (`CMP-011`, `part-02.md:68`)
  - Note: `db-missing`, `db-unsupported-version`, `tenant-missing`, `db-unreadable-wal`, and `db-busy` do **not** fail startup; the server starts and reports them in `GET /health` (`dbStatus`) and UI error banners (`CMP-010`, `part-02.md:56`).

---

## 3. Test Boundary

- Tests are strictly black-box through:
  - Process spawning (`cli.ts`, `stderr`, exit code, `OMHL_BIN` spy, env vars)
  - HTTP REST (`GET /`, `GET /health`, `GET /api/state`, `POST /api/actions/:name`)
  - SSE (`GET /api/events`)
  - MCP Streamable HTTP (`POST /mcp`, `GET /mcp`, `DELETE /mcp`)
  - AG-UI (`POST /api/agui`)
  - Real browser (Playwright against `http://127.0.0.1:<port>/`)
- **Single allowed production module import** (for `CA-015` client reducer unit test, `part-02.md:78`) `[choice]`:
  - Module: `panel/web/src/state/reducer.ts`
  - Exported types & signature:
    ```ts
    export interface ClientStoreState {
      lastSeenVersion: number;
      state: PanelState | null;
      config: PanelConfig | null;
    }
    export function applyEnvelope(
      current: ClientStoreState,
      envelope: { state: PanelState; config: PanelConfig }
    ): ClientStoreState;
    export function resetClientVersion(current: ClientStoreState): ClientStoreState;
    ```
  - Behavior (`CMP-009`, `part-02.md:51`; `CA-015`, `part-02.md:78`): `applyEnvelope` ignores any incoming envelope where `envelope.state.version <= current.lastSeenVersion` (returns `current` unchanged); otherwise sets `lastSeenVersion = envelope.state.version`, `state = envelope.state`, `config = envelope.config`. `resetClientVersion` sets `lastSeenVersion = 0`.
  - `reducer.ts` is pure: it imports only types (`import type`) and no React, DOM, `EventSource` or `fetch`; it exports `PanelState`, `PanelConfig` and `Item` types.
  - The client feeds `applyEnvelope` ONLY from SSE `snapshot`/`state_changed` and AG-UI `STATE_SNAPSHOT.snapshot`; on every (re)connect it calls `resetClientVersion` before the first `applyEnvelope`.
  - Unit vectors the test asserts: (1) lastSeen 3 + envelope v3 -> unchanged object; (2) lastSeen 3 + v4 -> state/config replaced, lastSeen 4; (3) lastSeen 7 -> `resetClientVersion` -> v1 snapshot -> applied (server restart); (4) lastSeen 5 + v2 STATE_SNAPSHOT -> ignored.
  - Black-box part of `CA-015`: REST response for version N arrives, the SSE `state_changed` with `state.version === N` still arrives and carries the new `config`. `EventSource` close and AG-UI abort are covered in Layer 3: restart the server on the same `--port`, and the open page shows the new instance's `snapshot` without reload.
- No other production module may be imported by any test.

---

## 4. External Interfaces & Exact Shapes

### 4.1 `GET /` (`CMP-010`, `part-02.md:55`)
- Returns `200` `text/html` from `panel/dist/index.html` (path resolved from the server module, not from `cwd`) `[choice: no dev proxy]`. `src/validation/run-browser.ts` (test side) runs `npm run build` once and requires Chromium installed by `npx playwright install chromium` before starting any server; if `dist/index.html` is missing, `GET /` returns `503` with `{ error: { code: "spa-not-built", message } }`.

### 4.2 `GET /health` (`CMP-010`, `part-02.md:56`; `CMP-013`, `part-03.md:35`)
- Returns `200` `application/json`:
  ```json
  {
    "ok": true,
    "tenant": "string",
    "version": 1,
    "dbPath": "string",
    "dbStatus": "ok | db-missing | db-unsupported-version | tenant-missing | db-unreadable-wal | db-busy"
  }
  ```

### 4.3 `GET /api/state` (`CMP-010`, `part-02.md:57`; window routing `CMP-002` / CA-002, `t02`)
- **Legacy (POC)** — no `bootstrap` query flag and no `X-Panel-Window` header: returns `200` `application/json` `{ state: PanelState, config: PanelConfig }` from the process-wide legacy navigation and startup publication. Allocates no window.
- **Bootstrap** — `?bootstrap=1` without header: allocates a fresh window, adopts the startup publication, records owner use, returns the addressed envelope below.
- **Reload** — `?bootstrap=1` with `X-Panel-Window: <id>`: reuses a known non-expired window (navigation and `state.version` preserved) or allocates a fresh window when the ID is unknown or expired; adopts the startup publication, records owner use; returns the addressed envelope.
- **Clone** — `?bootstrap=1&clone=1` with `X-Panel-Window: <source-id>`: new window ID with navigation copied from the source (metadata reset to `version:1`, `lastActor:null`, new `updatedAt`); source unchanged; adopts publication and records owner use for the clone; `404` `{ error: { code: "window-not-found", message: "Window not found" } }` when the source is unavailable.
- **Ordinary addressed read** — `X-Panel-Window: <id>` without `bootstrap`: returns the addressed envelope for that window (`404` when unknown or expired); does not adopt, refresh, or record owner use.
- **Addressed envelope** — `200` `application/json`:
  - With tenant sequence on the adopted publication (including `0` on an empty tenant): `{ state: PanelState, config: PanelConfig, windowId: string, shownSeq: number }`.
  - On a diagnostic publication without sequence: `{ state: PanelState, config: PanelConfig, windowId: string }` (no `shownSeq` key).
  - `config` is `configForFilter` applied to the adopted publication using the window filter. `state` serializes exactly the ten `PanelState` keys (server-only navigation fields such as `zoomStack`, `graphFilter`, `trailLens`, `liveMode`, and `lastUsedSeq` are omitted).
- **Window request errors** (`t02`): `400` `{ error: { code: "invalid-input", message: "Invalid window request" } }` for empty/repeated `X-Panel-Window`, invalid `bootstrap`/`clone` query values, repeated keys, or `clone` without both `bootstrap=1` and a source header; `404` `{ error: { code: "window-not-found", message: "Window not found" } }` on ordinary addressed read (not on non-clone bootstrap reload, which recovers with a fresh ID).
- **Browser bootstrap (`t03`)** — the SPA persists the issued `windowId` in `sessionStorage["omhl.panel.windowId"]` only after a successful `GET /api/state?bootstrap=1` response; addressed `GET /api/state`, `POST /api/actions/:name`, `POST /api/agui`, and `GET /api/events?window=<id>` send `X-Panel-Window` / `window` for the current ID. A fresh tab without an active peer reloads with `X-Panel-Window`; a duplicate tab uses `?bootstrap=1&clone=1` after a same-origin `BroadcastChannel` (`omhl.panel.window`) `probe` / `in-use` handshake (250 ms wait). When `sessionStorage` or `BroadcastChannel` is unavailable and a stored ID exists, the page bootstraps as a clone instead of reusing the ID. On `window-not-found`, the browser runs one non-clone bootstrap without the rejected ID, replaces storage, resets stale client view state, and reconnects SSE; it never replays the rejected mutation or falls back to windowless actions. Ordinary SSE reconnect uses passive `GET /api/state` with the same ID when the stream errors; legacy `STATE_SNAPSHOT` from `POST /api/agui` does not replace addressed browser navigation while the SPA holds a window ID.
- **Addressed wire `activeTimeline` (`t03`)** — on the addressed envelope, `state.activeTimeline` is `string | null` (timeline item id only). Full timeline payloads are not embedded in state; use `GET /api/timeline` for passive restoration.
- Legacy POC shape (unaddressed):
- `PanelState` (`CMP-009`, `part-02.md:47`):
  ```ts
  {
    version: number, // starts at 1
    lastActor: "ui" | "embedded-agent" | "mcp" | "test" | null,
    updatedAt: string, // ISO-8601 timestamp
    tenant: string,
    activeView: "config" | "timeline",
    selectedId: string | null,
    highlightedIds: string[],
    highlightReason: string | null,
    filter: {
      type: "all" | "check" | "guideline" | "native" | "workflow",
      origin: "all" | "file" | "db-only" | "file-only",
      alignment: "all" | "aligned" | "misaligned",
      search: string,
      blockingOnly: boolean,
      event: string | null,
      guidelineKind: "business" | "architecture" | null
    }
  }
  ```
- **Filter applicability by `filter.type`** (`event`, `blockingOnly`, `guidelineKind` only apply where marked):

  | Filter field | all | check | guideline | native | workflow |
  |---|---|---|---|---|---|
  | `origin`, `alignment`, `search` | yes | yes | yes | yes | yes |
  | `event`, `blockingOnly` | no | yes | no | no | no |
  | `guidelineKind` | no | no | yes | no | no |

  Not-applicable values: `event: null`, `blockingOnly: false`, `guidelineKind: null`. `filter_items` and `list_misaligned` run `normalizeFilter` in `panel/src/server/filter.ts` on the merged filter: when the patch omits `type`, setting a check-only field implies `type: "check"` (check signals win over `guidelineKind`), or a non-null `guidelineKind` implies `type: "guideline"`; then fields inapplicable to the resulting type are reset. `origin`, `alignment`, and `search` are never cleared by normalization.
- `PanelConfig` (`CMP-008`, `part-02.md:37`; `CMP-010`, `part-02.md:57`):
  ```ts
  {
    items: Item[],
    counts: {
      total: number,
      aligned: number,
      misaligned: number,
      provenanceUnavailable: number
    }
  }
  ```
- `Item` (`CMP-005`, `part-01.md:75`):
  ```ts
  {
    id: string,
    type: "check" | "guideline" | "native" | "workflow",
    origin: "file" | "db-only" | "file-only",
    alignment: "aligned" | "not-loaded" | "deleted-in-file" | "invalid-file" | "skipped-retired" | "provenance-unavailable" | "file-only" | "db-only",
    historyAvailable: boolean,
    fileValue: { data: Record<string, unknown>, after: string[] } | null,
    dbValue: { data: Record<string, unknown>, after: string[] } | null,
    fileError?: { code: string, message: string },
    provenanceUnavailable?: {
      refusalCode: string,
      message: string,
      issues: Array<{ path: string, code: string, message: string }>
    },
    workflowStatus?: { status: "ok" | "missing" | "invalid", error?: string }
  }
  ```

### 4.4 `POST /api/actions/:name` (`CMP-008`, `part-02.md:36-43`; `CMP-010`, `part-02.md:58`; window routing `CMP-002` / CA-002, `t02`)
- `:name` in `["list_items", "filter_items", "open_item", "list_misaligned", "open_timeline", "highlight_items"]`. Unknown action name returns `404` `{ error: { code: "unknown-action", message } }` `[choice]`.
- **Legacy** — no `X-Panel-Window` header: mutates the process-wide legacy navigation and broadcasts on the legacy SSE subscriber set only.
- **Addressed** — `X-Panel-Window: <id>`: window validation (`400`/`404` per §4.3) runs after request guards and the `415` content-type check and before the JSON body is parsed. Success mutates only that window's navigation and increments its `state.version`. Addressed SSE subscribers for that `windowId` alone receive `state_changed`. Every `actor:"ui"` action that resolves a usable window records owner use before dispatch, including when the action later fails validation; `actor:"test"` does not.
- Request body: `{ actor: "ui" | "test", params?: Record<string, unknown> }` (`params` defaults to `{}` `[choice]`; `actor` missing or not `"ui"`/`"test"` -> `400` `invalid-input`).
- Success (`200` `application/json`):
  - `list_items`: `{ items: Item[], counts: Counts, stateVersion: number }`
  - `filter_items`: `{ filter: PanelFilter, items: Item[], counts: Counts, stateVersion: number }`
  - `open_item`: `{ item: Item, stateVersion: number }`
  - `list_misaligned`: `{ items: Item[], counts: Counts, stateVersion: number }`
  - `open_timeline`: `{ id: string, retired: boolean, retirementMode: "tombstone" | "force-retired" | null, supersededBy: string[], supersedes: string[], entries: TimelineEntry[], afterChanges: AfterChange[], stateVersion: number }`
  - `highlight_items`: `{ highlightedIds: string[], stateVersion: number }`
- Error responses (`CMP-008`, `part-02.md:39,41,43`; `CMP-009`, `part-02.md:50`):
  - `invalid-input` -> HTTP `400` `[choice]`: `{ error: { code: "invalid-input", message: string, details: unknown } }` (for example the list of rejected fields).
  - `item-not-found` -> HTTP `404` `[choice]`: `{ error: { code: "item-not-found", message: string } }`
  - `not-in-snapshot` -> HTTP `404` `[choice]`: `{ error: { code: "not-in-snapshot", message: "Item not in snapshot: <id>", details: { id: string, pendingRecords: number | null } } }` on addressed `open_item`, `open_timeline`, or `highlight_items` when an id is absent from the adopted item set (`pendingRecords` is live tenant `max(seq)` minus adopted `shownSeq`, floored at `0`, or `null` when sequence or tenant read is unavailable). Does not change navigation and emits no `state_changed`.
  - `history-unavailable` -> HTTP `400` `[choice]`: `{ error: { code: "history-unavailable", message: string } }`
  - On any error, `state.version` and `PanelState` remain unchanged and no `state_changed` SSE event is emitted.

### 4.5 Timeline Entry & `afterChanges` Shapes (`CMP-007`, `part-02.md:22-33`)
- `TimelineEntry`:
  ```ts
  {
    seq: number,
    kind: "creation" | "revision" | "retirement", // "revision" for i > 0 that is not a retirement [choice]
    at: string,
    author: { agent: string, model: string | null, client: string },
    data: Record<string, unknown> | null,
    lastData?: Record<string, unknown>, // present on check tombstone retirement
    diff: Array<{ path: string, op: "add" | "remove" | "replace", before: unknown, after: unknown }>
  }
  ```
- `AfterChange`:
  ```ts
  {
    seq: number,
    at: string,
    author: { agent: string, model: string | null, client: string },
    kind: "added" | "retired",
    to: string
  }
  ```

### 4.5a `GET /api/timeline` (passive read, `CMP-001` / CA-001; `CMP-002` / CA-002, `t03`)
- **Addressed only** — requires exactly one non-empty `X-Panel-Window: <id>` header. No legacy mode. Request guard runs first.
- **Success** — `200` `application/json`:
  - `{ windowId: string, stateVersion: number, timeline: { id: string, data: TimelinePayload } }` when the window retains an `open_timeline` result (`data` is the successful `open_timeline` payload without the transport `stateVersion` field).
  - `{ windowId: string, stateVersion: number, timeline: null }` when no timeline result is retained for that window.
- **Errors** — same `400` / `404` window errors as §4.3 (`invalid-input`, `window-not-found`). Does not mutate navigation, increment `state.version`, read SQLite, dispatch actions, or emit SSE.

### 4.6 `GET /api/events` (SSE, `CMP-009`, `part-02.md:51`; `CMP-010`, `part-02.md:59`; window routing `CMP-002` / CA-002, `t02`)
- **Legacy** — no `window` query parameter: `200 text/event-stream`; first event `event: snapshot` with the legacy `{ state, config }` JSON; `state_changed` after successful legacy actions only.
- **Addressed** — `?window=<id>` (`404` JSON before the stream opens when unknown or expired): `200 text/event-stream`; first event `event: snapshot` with the addressed envelope (§4.3); immediately followed by `event: pending` (`t06`); `state_changed` with the same envelope shape after successful addressed actions on that window only; `refresh_failed` on operational refresh failure (`t06`). Connect and reconnect do not adopt, refresh, or record owner use. Legacy and addressed subscriber sets never cross-deliver.
- Events (shape per path above):
  - On connect/reconnect: `event: snapshot\ndata: <JSON envelope>\n\n` then `event: pending\ndata: {"windowId","maxSeq","pendingRecords"}\n\n`
  - Every 2000 ms poll: `event: pending\ndata: <same shape>\n\n` per addressed subscriber
  - On every successful action on the same path: `event: state_changed\ndata: <JSON envelope>\n\n`
  - On refresh failure for that window: `event: refresh_failed\ndata: {"windowId":"<id>","refreshFailure":{"code":"..."}}\n\n`

### 4.7 `/mcp` (Stateless Streamable HTTP MCP 2025-11-25, `CMP-010`, `part-02.md:60`)
- **Pre-dispatch Guard** (all `POST`, `GET`, `DELETE` on `/mcp`):
  - `Host`: must be `127.0.0.1:<effectivePort>` or `localhost:<effectivePort>`. Otherwise `403`.
  - `Origin`: must be absent OR strictly equal to `http://127.0.0.1:<effectivePort>` or `http://localhost:<effectivePort>`. Literal `Origin: null`, other ports, or external origins return `403`.
- **`GET /mcp` and `DELETE /mcp`**: return `405` after passing guard.
- **`POST /mcp`**:
  - `Accept`: must include both `application/json` and `text/event-stream`; otherwise `406`.
  - `MCP-Protocol-Version`: absent or `"2025-11-25"`; any other value returns `400`.
  - Response `Content-Type: application/json`, no `Mcp-Session-Id` header.
  - `initialize` -> `200` JSON-RPC result `{ protocolVersion: "2025-11-25", capabilities: { tools: <object> }, serverInfo: { name: "omhl-panel", version: "0.1.0" } }` (`[choice]` for `serverInfo` values). Tests assert only `typeof result.capabilities.tools === "object"`.
  - Test `initialize` request `[choice]`: `{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"panel-tests","version":"0.0.0"}}}`. Production always answers `protocolVersion: "2025-11-25"` (SDK transport with `sessionIdGenerator: undefined`, `enableJsonResponse: true`).
  - `notifications/initialized` -> `202` with empty body.
  - `tools/list` -> `200` JSON-RPC result `{ tools: [...] }` containing exactly the 6 catalog actions:
    1. `list_items`: `{ type?: enum, origin?: enum, alignment?: enum, search?: string, blockingOnly?: boolean, event?: string | null, guidelineKind?: "business" | "architecture" | null }`
    2. `filter_items`: same as `list_items` plus `reset?: boolean`
    3. `open_item`: `{ id: string }` (required: `["id"]`)
    4. `list_misaligned`: `{}`
    5. `open_timeline`: `{ id: string }` (required: `["id"]`)
    6. `highlight_items`: `{ ids: string[], reason?: string }` (required: `["ids"]`)
  - `tools/call`: routes to the most recently owner-used eligible window (disconnected windows remain eligible); does not record owner use and ignores any `X-Panel-Window` header on the request. Executes the action with `actor: "mcp"` on that window's adopted snapshot only. When no eligible window exists and the tool name is one of the six catalog actions, returns `200` JSON-RPC result `{ content: [{ type: "text", text: "{\"error\":{\"code\":\"no-window\",\"message\":\"No active panel window\"}}" }], isError: true }` without mutating legacy navigation or emitting SSE. Otherwise returns `200` JSON-RPC result `{ content: [{ type: "text", text }], isError }`. For a known tool whose arguments reach the dispatcher, `text === JSON.stringify(actionResult)` and `isError === true` iff `actionResult` has `error` (`invalid-input`, `item-not-found`, `not-in-snapshot`, `history-unavailable`, `no-window`). An unknown tool name, or arguments rejected by the SDK input schema, yields `isError: true` with a non-empty `text` that tests do not parse (SDK `McpServer` behavior) `[choice]`. Tests never assert a JSON-RPC `error` member on `tools/call`.

### 4.8 `POST /api/agui` (`CMP-011`, `part-02.md:64-70`)
- Requires exactly one non-empty `X-Panel-Window: <id>` header after the request guard and `415` content-type check and before the JSON body is read. Missing, empty, or repeated header -> `400` `{ error: { code: "invalid-input", message: "Invalid window request" } }` with no stream. Unknown or expired ID -> `404` `{ error: { code: "window-not-found", message: "Window not found" } }` with no stream. A usable ID records owner use once before the stream opens; tool calls and navigation mutations target only that window for the whole run.
- Request body `[choice]`:
  `{ threadId?: string, runId?: string, messages: Array<{ id?: string, role: "user" | "assistant" | "system", content: string }>, state?: unknown }`
- Response: `200 text/event-stream` emitting `data: <JSON>\n\n` events with `type` in:
  `RUN_STARTED`, `TEXT_MESSAGE_START`, `TEXT_MESSAGE_CONTENT`, `TEXT_MESSAGE_END`, `TOOL_CALL_START`, `TOOL_CALL_ARGS`, `TOOL_CALL_END`, `TOOL_CALL_RESULT` (after `TOOL_CALL_END` when a tool returns `error`, with `content` the JSON string of the action result), `STATE_SNAPSHOT` (with `snapshot` the addressed envelope from §4.3), `RUN_FINISHED`, `RUN_ERROR` (with `message`, `code`).
  Every accepted `POST /api/agui` answers `200 text/event-stream`; the first event is `RUN_STARTED` and the last is `RUN_FINISHED` or `RUN_ERROR` (`{ type, message, code }`). Tests spawn the server with an explicit env that omits `ANTHROPIC_API_KEY` and `OPENAI_API_KEY` unless the case sets them.
- `PANEL_LLM_SCRIPT` JSON file shape (`CMP-011`, `part-02.md:69`):
  `{ toolCalls: Array<{ name: string, args: Record<string, unknown> }>, text: string }`.
  `[choice]` A script `toolCalls[i].name` outside the 6 catalog actions makes the script invalid: the run emits `RUN_ERROR` with `code: "invalid-llm-script"` before dispatching any tool call (no `state_changed`). The `CA-017` assertion "only 6 catalog tools" is: a script calling `shell` (or `omhl`) yields that `RUN_ERROR` and `state.version` unchanged.

### 4.9 Complete Error / Refusal Codes

| Code | Where | Condition | Spec Ref |
| :--- | :--- | :--- | :--- |
| `project-not-marked` | Startup exit 1 | No `.omhl.toml` found or `tenant` missing | `CMP-001` (`part-01.md:33`) |
| `no-database-path` | Startup exit 1 | No `--db`, `OMHL_DB_PATH`, `XDG_DATA_HOME`, or `HOME` | `CMP-001` (`part-01.md:34`) |
| `invalid-llm-provider` | Startup exit 1 | `PANEL_LLM_PROVIDER` not in `anthropic \| openai \| scripted` | `CMP-011` (`part-02.md:66`) |
| `missing-llm-model` | Startup exit 1 | `PANEL_LLM_PROVIDER=openai` and `PANEL_LLM_MODEL` missing/empty | `CMP-011` (`part-02.md:68`) |
| `db-missing` | `/health.dbStatus` | `effectiveDbPath` does not exist (`ENOENT`) | `CMP-002` (`part-01.md:40`) |
| `db-unsupported-version` | `/health.dbStatus` | `PRAGMA user_version !== 1` | `CMP-002` (`part-01.md:41`) |
| `tenant-missing` | `/health.dbStatus` | `tenants` table has no row for `tenant` | `CMP-002` (`part-01.md:42`) |
| `db-unreadable-wal` | `/health.dbStatus` | `SQLITE_CANTOPEN` / read-only dir without WAL sidecars | `CMP-002` (`part-01.md:43`) |
| `db-busy` | `/health.dbStatus` | `SQLITE_BUSY` persists after 4 attempts (250ms timeout + 50ms backoff) | `CMP-002` (`part-01.md:44`) |
| `db-copy-failed` | `Item.provenanceUnavailable` | Disposable copy creation fails | `CMP-003` (`part-01.md:57`) |
| `cli-timeout` | `Item.provenanceUnavailable` | `omhl` subprocess exceeds 10000ms | `CMP-003` (`part-01.md:58`) |
| `cli-invalid-output` | `Item.provenanceUnavailable` | `omhl` emits invalid JSON | `CMP-003` (`part-01.md:58`) |
| `extensions-invalid` | `Item.provenanceUnavailable` | `omhl load --dry-run` global refusal for invalid TOML/MD | `CMP-003` (`part-01.md:59`) |
| `check-loosening-refused` | `Item.provenanceUnavailable` | `omhl load --dry-run` global refusal for check loosening | `CMP-003` (`part-01.md:59`) |
| `invalid-input` | `ActionDispatcher` | Action input fails schema/type validation | `CMP-008` (`part-02.md:43`) |
| `item-not-found` | `open_item` / `open_timeline` | Legacy path only: `open_item`: `id` absent from `config.items`. `open_timeline`: `id` absent from `config.items` AND no matching node row. `history-unavailable` when the item is in `config.items` with `historyAvailable === false`. | `CMP-008` (`part-02.md:39,41`) |
| `not-in-snapshot` | addressed `open_item` / `open_timeline` / `highlight_items` | Id absent from the window adopted item set (REST `404`, MCP `isError`, AG-UI `TOOL_CALL_RESULT`). | addressed snapshot reads |
| `no-window` | MCP `tools/call` | No eligible panel window for a catalog tool call. | window routing |
| `history-unavailable` | `open_timeline` | `historyAvailable === false` (`file-only` items) | `CMP-008` (`part-02.md:41`) |
| `missing-llm-credentials` | `POST /api/agui` `RUN_ERROR` | Missing `ANTHROPIC_API_KEY` or `OPENAI_API_KEY` | `CMP-011` (`part-02.md:67-68`) |
| `invalid-llm-script` | `POST /api/agui` `RUN_ERROR` | `PANEL_LLM_SCRIPT` missing, invalid JSON, or a `toolCalls[i].name` outside the 6 catalog actions `[choice]` (emitted before any tool call is dispatched) | `CMP-011` (`part-02.md:69`) |

---

## 5. UI Contract (Browser Layer)

### 5.1 Literal pt-BR Texts (`CMP-012`, `part-03.md:25-31`; `CA-018`, `part-03.md:66`)
- **Origin badges**: `'arquivo'` (`file`), `'só banco'` (`db-only`), `'só arquivo'` (`file-only`).
- **Misalignment badges**: `'não carregado'` (`not-loaded`), `'apagado no arquivo'` (`deleted-in-file`), `'arquivo inválido'` (`invalid-file`), `'ignorado (retirado)'` (`skipped-retired`), `'procedência indisponível'` (`provenance-unavailable`).
- **Side-by-side headers**: `'Valor no arquivo'`, `'Valor no banco'`.
- **Navigation / tabs**: `'Configuração'`, `'Desalinhados'`, `'Linha do tempo'`, `'Agente'`.
- **Empty states**: `'Nenhum item encontrado para o filtro atual.'`, `'Tudo alinhado: nenhum item deste tenant precisa de ação.'`, `'Histórico indisponível para itens só arquivo.'`.
- **Error banners**:
  - `'Banco de dados não encontrado.'`
  - `'Versão do schema do banco incompatível.'`
  - `'Tenant não encontrado neste banco.'`
  - `'Diretório sem permissão para sidecars WAL.'`
  - `'Banco ocupado no momento; tente novamente.'`
  - `'Credenciais de LLM não configuradas para o agente embutido.'`
- **Highlight**: `'Destacado pelo agente'` (in banner with count & `highlightReason`, and on each visible matching row).
- **Unconfirmed guideline confirmation fallback**: `'—'` (`CA-018`, `part-03.md:66`).

### 5.2 Stable `data-testid` Attributes `[choice]`
- Header: `project-header`
- Tabs: `nav-tab-config`, `nav-tab-misaligned`, `nav-tab-timeline`, `nav-tab-agent`
- Filters: `filter-type`, `filter-origin`, `filter-alignment`, `filter-search`, `filter-blocking-only`, `filter-guideline-kind`
- Item list & rows: `item-list`, `item-row-<id>` (e.g., `item-row-checks.dirty-timeout`, `item-row-workflow.toml`), containing `origin-badge`, `alignment-badge`, `highlight-badge` (only rendered when highlighted)
- Detail & side-by-side: `item-detail`, `file-value-panel`, `db-value-panel`
- Timeline: `timeline-panel`, `timeline-entry-<seq>`, `timeline-after-changes`
- Banners & empty states: `highlight-banner`, `error-banner`, `empty-state`
- Embedded agent sidebar: `agent-sidebar`, `agent-input`, `agent-send`, `agent-messages`, `agent-message-assistant`, `agent-message-user`
- Row fields (inside `item-row-<id>`): `field-event`, `field-blocking`, `field-after`, `field-kind`, `field-force`, `field-transposition`, `field-confirmation`; each `textContent` is the raw value: booleans `true`/`false`, `after` joined by `, ` (empty -> `—`), `field-confirmation` the literal `transposition_confirmed_by` text or `—`. Values come from `fileValue` when non-null, else `dbValue` `[choice]`. `field-event`, `field-blocking`, `field-after` are rendered only on `check` rows; `field-kind`, `field-force`, `field-transposition`, `field-confirmation` only on `guideline` rows; tests assert them on `checks.aligned-check` and `guidelines.arch-rule`.
- Clicking `item-row-<id>` calls `open_item` (actor `ui`) and renders `item-detail`. `file-value-panel` / `db-value-panel` contain the header (`Valor no arquivo` / `Valor no banco`) and a `<pre>` with `JSON.stringify(value.data, null, 2)`; assertions use the substring `"timeout_secs": 120`. When the value is `null`, that panel is not rendered.
- `highlight-banner` contains `highlight-count` (`textContent` `1`) and `highlight-reason` (`textContent` = `highlightReason`).
- Controls: `filter-type`, `filter-origin`, `filter-alignment`, `filter-guideline-kind` are `<select>` whose option values are the enum values (`all`, ..., guideline kind empty value = `null`); `filter-search` is `<input type="text">`; `filter-blocking-only` is `<input type="checkbox">`. Each change calls `filter_items` (actor `ui`).
- `nav-tab-misaligned` calls `list_misaligned`. `agent-sidebar` is always rendered; `nav-tab-agent` only focuses `agent-input`. `agent-send` posts `agent-input` to `POST /api/agui`.

---

## 6. Fixture Ownership (`CMP-014`, `part-03.md:38-56`)

- The fixture builder lives under `panel/fixtures/` and is owned by the **test side**.
- It seeds isolated temp directories for the 3 profiles (`primary`, `invalid-toml`, `loosening`) with `CLAUDECODE` and `OMHL_ROLE` unset in child `omhl` processes, following phases (A), (B), (C) in order, and asserting the frozen `primary` final dry-run JSON:
  `{"created":[],"dry_run":true,"orphan_relations":[{"from":"checks.after-remove","to":"checks.aligned-check"}],"orphans":["checks.deleted-orphan"],"relations_created":[{"from":"checks.after-only","to":"checks.aligned-check"}],"revised":["checks.dirty-timeout"],"skipped":[{"code":"extension-retired","id":"guidelines.retired-rule"}],"tenant":"panel-fixture","unchanged":["checks.after-only","checks.after-remove","checks.after-timeline","checks.aligned-check","guidelines.arch-rule","guidelines.business-rule"],"warnings":[]}`
- **Production assumptions**: Production may assume **nothing** about `panel/fixtures/` beyond the standard CLI flags (`--project-dir`, `--db`, `--port`), env vars, `.omhl.toml`, `.omhl/`, and `omhl.db` schema.

---

## 7. Layer 2 Scenarios (`CMP-015`, `part-03.md:60`; `CA-024`, `part-03.md:72`)

- **Location & format** `[choice]`: `panel/scenarios/scenarios.json` containing an array of `{ id: string, title: string, profile: "primary" | "invalid-toml" | "loosening", prompt: string, expected: string }`.
- **Runner** `[choice]`: `npm run test:scenarios` builds the fixture profile of each scenario, starts the server, prints `{"event":"scenarios_ready","profile","baseUrl","mcpUrl"}` per profile on stdout, and waits until `panel/reports/scenarios-report.json` exists, written by the validator agent (different model family) that calls the 6 actions over HTTP/MCP; it then validates the report shape and exits `0` iff every scenario has `verdict: "PASS"`. No LLM is called from `run-scenarios.ts`.
- **Report** `[choice]`: the validator agent writes `panel/reports/scenarios-report.json`, an array of `{ scenario: string, actionsCalled: string[], expected: string, observed: string, verdict: "PASS" | "FAIL" }` (`CMP-015`, `part-03.md:60`), one entry per `scenarios.json` id; `run-scenarios.ts` only reads it, rejects a missing or extra scenario id or a malformed entry (exit `1`), prints a summary, and exits `0` iff every entry is `"PASS"` `[choice]`. `observed` plus `actionsCalled` are the evidence of `CA-024`.

---

## 8. Per-CA Verification Table

| CA | Layer | Interface Observed | Exact Expected Output / Assertion | Spec Ref |
| :--- | :--- | :--- | :--- | :--- |
| `CA-001` | 1 (Vitest) | Process + `GET /health` | `--project-dir` loads tenant; unmarked dir exits `1` with `project-not-marked`; DB precedence `--db > OMHL_DB_PATH > abs XDG_DATA_HOME > HOME` reflected in `GET /health.dbPath` | `part-01.md:89` |
| `CA-002` | 1 (Vitest) | Process + `OMHL_BIN` stub + `GET /api/state` + `GET /health` | Missing DB -> `db-missing` (no file created, 0 `omhl` calls); missing tenant -> `tenant-missing` (0 `omhl` calls); read-only dir without sidecars -> `db-unreadable-wal`; valid read uses `--db <tmpdir copy>`, deletes temp dir after completion/timeout, keeps rollback DB byte-identical; `TMPDIR` inside `projectRoot` -> `db-copy-failed` & 0 `omhl` calls; uncheckpointed WAL frame visible in copy | `part-01.md:90` |
| `CA-003` | 1 (Vitest) | `GET /health` + `OMHL_BIN` stub | `PRAGMA user_version = 2` -> `dbStatus: "db-unsupported-version"`, 0 `omhl` calls | `part-01.md:91` |
| `CA-004` | 1 (Vitest) | `GET /health` + `GET /api/state` + `stderr` | Server started on an unlocked `primary` copy (`dbStatus: "ok"`). Then a second connection in the test process runs `PRAGMA locking_mode = EXCLUSIVE` plus one write and keeps it open. (a) `GET /api/state` then `GET /health` -> `dbStatus: "db-busy"`, and `stderr` has `{"event":"sqlite_read_error","code":"db-busy"}`. (b) Lock again, start `GET /api/state`, close the locking connection within 200ms, await -> `GET /health.dbStatus === "ok"`. Write-free proxy: the test sets its copy to `PRAGMA journal_mode = DELETE` before starting the server; after (b) closes the locking connection it takes sha256 of the DB, and after the (b) `GET /api/state` response it takes sha256 again: the two are equal and no new file appears next to the DB. | `part-01.md:92` |
| `CA-005` | 1 (Vitest) | `POST /api/actions/list_items` | `workflow.toml` and `checks.ci-green-before-merge` have `origin: "file-only"`, `alignment: "file-only"`, `historyAvailable: false` | `part-01.md:93` |
| `CA-006` | 1 (Vitest) | `POST /api/actions/open_item` | `checks.dirty-timeout` has `alignment: "not-loaded"`, `fileValue.data.timeout_secs === 120`, `dbValue.data.timeout_secs === 60` | `part-01.md:94` |
| `CA-007` | 1 (Vitest) | `POST /api/actions/open_item` | `checks.after-only` has `alignment: "not-loaded"`, `fileValue.after: ["checks.aligned-check"]`, `dbValue.after: []` | `part-01.md:95` |
| `CA-008` | 1 (Vitest) | `POST /api/actions/open_item` | `checks.deleted-orphan` has `alignment: "deleted-in-file"`, `fileValue: null`, `dbValue` non-null; `checks.db-only-check` has `alignment: "db-only"`, `origin: "db-only"` | `part-01.md:97` |
| `CA-009` | 1 (Vitest) | `GET /api/state` + `OMHL_BIN` stub | `invalid-toml`: item `{ id: "checks.broken", type: "check", origin: "file", alignment: "invalid-file" }` (`id` = `checks.` + file stem) `[choice]`; every other check/guideline extension not cited by a non-empty `issues[].path` has `alignment: "provenance-unavailable"` and `provenanceUnavailable.refusalCode === "extensions-invalid"` with a non-empty `message` and an `issues` array; natives and `workflow.toml` stay `file-only`. `loosening`: every check/guideline extension is either `invalid-file` (its file is cited in `issues[].path`) or `provenance-unavailable` with `refusalCode === "check-loosening-refused"`, and at least one is the latter; the test does not hard-code which. `OMHL_BIN` stub that sleeps 15s on every call -> `refusalCode: "cli-timeout"`, `issues: []`, and the recorded `--db` copy dir no longer exists when `GET /api/state` returns; stub that prints `not json` with exit 0 -> `refusalCode: "cli-invalid-output"`, `issues: []`. | `part-01.md:98` |
| `CA-010` | 1 (Vitest) | `POST /api/actions/open_item` | On a test-side copy of `primary` (taken after the frozen dry-run assertion, so the literal stays valid), the test reads `headSha = git rev-parse HEAD` in the copied project dir, appends a throwaway work-item (`{"items":[{"body":{"kind":"node","id":"work-items.throwaway","type":"work-item","data":{"type":"docs","title":"Throwaway CA-010","status":"open"}}}]}`), appends a `harness-adjustment` + `transposes` relation (`{"items":[{"body":{"kind":"node","id":"harness-adjustments.throwaway","type":"harness-adjustment","data":{"work_item":"work-items.throwaway","commit":"<headSha>","text":"Throwaway transposition"}}},{"body":{"kind":"relation","relation_type":"transposes","from":"harness-adjustments.throwaway","to":"guidelines.arch-rule"}}]}`), and runs `omhl close work-items.throwaway --format json --project-dir <copyProject> --db <copyDb>` (moving `guidelines.arch-rule` to `transposition: "partially-transposed"`). Then `omhl load --dry-run --format json` lists `guidelines.arch-rule` in `unchanged`, and `open_item` returns `alignment: "aligned"` with `dbValue.data.transposition === "partially-transposed"`. Every `omhl` call of this derivation runs with `CLAUDECODE` and `OMHL_ROLE` unset and `--format json --project-dir <copyProject> --db <copyDb>` (same env as the fixture builder, `part-03.md:39`). If any of these calls exits non-zero, the tester reports NEEDS_CONTEXT with the refusal JSON; it never edits the shared fixture or the production side. | `part-01.md:99` |
| `CA-011` | 1 (Vitest) | `POST /api/actions/open_timeline` | `checks.retired-check` -> `retired: true`, `retirementMode: "tombstone"`, retirement entry has `data: null`, `lastData` from prior rev, `at`/`author` | `part-02.md:74` |
| `CA-012` | 1 (Vitest) | `POST /api/actions/open_timeline` | `guidelines.retired-rule` -> `retired: true`, `retirementMode: "force-retired"`, `supersededBy: ["guidelines.business-rule"]`, `diff` has `force` -> `"retired"` | `part-02.md:75` |
| `CA-013` | 1 (Vitest) | `POST /api/actions/open_timeline` | `checks.after-timeline` -> ordered `seq` entries with sorted dot/bracket `diff` paths + `afterChanges` with both `"added"` and `"retired"` | `part-02.md:76` |
| `CA-014` | 1 (Vitest) | REST + MCP + AG-UI + SSE | Actions serialize FIFO incrementing `state.version` by 1 with `lastActor` (`"ui"`, `"mcp"`, `"embedded-agent"`); failing `open_item` (`item-not-found`) leaves `version` unchanged and emits no `state_changed` | `part-02.md:77` |
| `CA-015` | 1 (Vitest) + 3 (Browser) `[choice]` | `reducer.ts` vectors + SSE/REST + Playwright restart | Layer 1: the 4 unit vectors of Section 3 and the black-box REST-before-SSE assertion (`state_changed` with `state.version === N` arrives after the REST response and carries the new `config`). Layer 3: `run-browser.ts` runs one extra flow besides `CA-018`..`CA-021`: restart the server on the same fixed `--port`, and the open page shows the new instance's `snapshot` (`version === 1`) without reload. | `part-02.md:78` |
| `CA-016` | 1 (Vitest) | `/mcp` + SSE | `initialize` (`200`, `2025-11-25`, no `Mcp-Session-Id`) -> `notifications/initialized` (`202`) -> `tools/list` (6 tools) -> `tools/call` (`filter_items`, broadcasts `state_changed`); missing `Accept` -> `406`; bad `MCP-Protocol-Version` -> `400`; `GET`/`DELETE` -> `405`; `Origin: null` / wrong port / evil origin / foreign `Host` -> `403` | `part-02.md:79` |
| `CA-017` | 1 (Vitest) | Process + `POST /api/agui` | `openai` without `PANEL_LLM_MODEL` exits `1` with pt-BR error; missing key -> `RUN_ERROR` `missing-llm-credentials`; `scripted` drives `ActionDispatcher` and emits `STATE_SNAPSHOT`; only 6 catalog tools exposed | `part-02.md:80` |
| `CA-018` | 3 (Browser) | Playwright SPA (`primary`) | `workflow.toml` (`'só arquivo'`), `checks.ci-green-before-merge` (`'só arquivo'`), extension checks (`event`, `blocking`, `after`), guidelines (`kind`, `force`, `transposition`, confirmation or `'—'`) with `'arquivo'`/`'só banco'`/`'só arquivo'` | `part-03.md:66` |
| `CA-019` | 3 (Browser) | Playwright SPA (`primary`) | Under `'Desalinhados'`: `checks.dirty-timeout` has `'não carregado'`, `'Valor no arquivo'` (`"timeout_secs": 120`), `'Valor no banco'` (`"timeout_secs": 60`); `checks.deleted-orphan` has `'apagado no arquivo'` (no `'Valor no arquivo'`, `'Valor no banco'` present) | `part-03.md:67` |
| `CA-020` | 3 (Browser) | Playwright SPA + `POST /mcp` | `tools/call` `filter_items` `{ guidelineKind: "business" }` updates live list without reload: `guidelines.business-rule` visible, `checks.aligned-check` & `guidelines.arch-rule` hidden | `part-03.md:68` |
| `CA-021` | 3 (Browser) | Playwright SPA + scripted AG-UI | `scripted` calls `list_items` (`blockingOnly: true`) + `highlight_items` (`["checks.dirty-timeout"]`, `"Check bloqueante"`): sidebar shows assistant text, banner `'Destacado pelo agente'` (1); resetting filter shows `'Destacado pelo agente'` on `checks.dirty-timeout` only | `part-03.md:69` |
| `CA-022` | 1 (Vitest) | Process + `POST /api/actions/*` | `checks.other-tenant-check` never appears in `list_items`, `open_item`, `open_timeline` for `"panel-fixture"`; `~/.local/share/omhl/omhl.db` untouched | `part-03.md:70` |
| `CA-023` | 1 (Vitest) | `GET /health` + `stderr` | `/health` returns `{ ok: true, tenant, version, dbPath, dbStatus }`; actions emit structured JSON logs to `stderr` | `part-03.md:71` |
| `CA-024` | 2 & 3 | `test:scenarios` + `test:browser` | `test:scenarios` produces report with verdict & evidence for every scenario; `test:browser` passes all 4 owner flows (`CA-018`..`CA-021`) | `part-03.md:72` |
| `CA-025` | 1 (Vitest) | `POST /api/actions/open_item` | `checks.after-remove` has `alignment: "not-loaded"` (NOT `deleted-in-file`), `fileValue.after: []`, `dbValue.after: ["checks.aligned-check"]` | `part-01.md:96` |

---

## 9. Summary of `[choice]` Items (non-exhaustive; every `[choice]` marker in Sections 1-8 is binding)

1. `panel/package.json` `"name": "omhl-management-panel"`, `"private": true`, `"type": "module"`, and major dependency versions (`react ^19.3.1`, `react-dom ^19.3.1`, `@modelcontextprotocol/sdk ^1.32.2`, `@ag-ui/core ^1.0.5`, `@ag-ui/encoder ^1.0.5`, `@anthropic-ai/sdk ^1.20.0`, `openai ^7.72.0`, `smol-toml ^1.9.1`, `typescript ^5.9.3`, `tsx ^4.23.15`, `vite ^8.4.2`, `@vitejs/plugin-react ^6.3.1`, `vitest ^5.1.2`, `playwright ^1.66.0`, `@types/node ^24.19.5`, `@types/react ^19.3.3`, `@types/react-dom ^19.3.0`).
2. Folder split: `panel/src/server/` & `panel/web/` for production; `panel/tests/` & `panel/scenarios/` for tests/validation (alongside spec-fixed `panel/fixtures/` and `panel/src/validation/`).
3. Direct `tsx src/server/cli.ts` invocation in tests; readiness via `server_started` JSON line on `stderr` + `/health` poll; startup errors as single-line JSON `{"error":{"code","message"}}` on `stderr`.
4. Pure reducer module `panel/web/src/state/reducer.ts` (`applyEnvelope`, `resetClientVersion`) as the single allowed test import for `CA-015`.
5. REST error HTTP status codes: `400` (`invalid-input`, `history-unavailable`), `404` (`item-not-found`, `unknown-action`), `params` defaulting to `{}`.
6. `POST /api/agui` request body `{ threadId?, runId?, messages, state? }` and MCP `serverInfo` `{ name: "omhl-panel", version: "0.1.0" }`.
7. `data-testid` attributes listed in Section 5.2.
8. Layer 2 scenario input file `panel/scenarios/scenarios.json` and output report `panel/reports/scenarios-report.json`.
9. Refresh trigger: synchronously at startup (before `server_started`) and at the start of every `GET /api/state`; `/health.dbStatus` reports the last completed refresh.
10. `TMPDIR` guard: `fs.mkdtemp` inside `projectRoot`, DB dir, or OMHL data root removes the dir and reports `db-copy-failed` without spawning `omhl`.
11. `stdout` MCP hint line (`claude mcp add ...`), `agui_run` `"toolCalls":<number>` log field, and MCP `McpServer` unknown-tool/schema-rejection `isError: true` behavior.
12. `panel/vitest.config.ts` (test-owned), `panel/tsconfig.server.json` (`src/server/**/*.ts` only), and `panel/vite.config.ts` (`root: panel/web`, `build.outDir: panel/dist`).
13. `invalid-llm-script` emitted before any tool call when `toolCalls[i].name` is outside the 6 catalog actions.
14. Row field `data-testid`s (`field-*`), `fileValue`-over-`dbValue` precedence, and per-type visibility; `CA-015` Layer 1 + Layer 3 browser restart split.
15. Layer 2 validator-written `scenarios-report.json` contract (`run-scenarios.ts` validates only).
