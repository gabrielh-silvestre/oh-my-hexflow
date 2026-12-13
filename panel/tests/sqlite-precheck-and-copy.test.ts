import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import type { Profile } from "../fixtures/builder.ts";
import { isInside, runOmhl } from "../fixtures/omhl.ts";
import { createSpy, startedCalls, type Spy } from "./helpers/spy.ts";
import { useProfile } from "./helpers/profile.ts";
import {
  callTool,
  createSseParser,
  getState,
  getHealth,
  isolatedEnv,
  openEvents,
  panelArgs,
  postAction,
  postAgui,
  rawRequest,
  spawnPanel,
  toolResult,
  type JsonResponse,
  type PanelProcess,
} from "./helpers/panel.ts";
import { all, journalMode, openDb, setJournalMode, sha256 } from "./helpers/sqlite.ts";

const TENANT = "panel-fixture";
const NODE = "checks.wal-only-check";

describe("Read-only SQLite pre-check and disposable CLI copy", () => {
  const profileOf = useProfile("primary");
  let server: PanelProcess | undefined;

  afterEach(async () => {
    await server?.kill();
    server = undefined;
  });

  function start(args: string[], env: Record<string, string | undefined> = {}): PanelProcess {
    server = spawnPanel({ args, env: isolatedEnv(env) });
    return server;
  }

  function dbArg(argv: string[]): string {
    const index = argv.indexOf("--db");
    expect(index).toBeGreaterThan(-1);
    const db = argv[index + 1];
    expect(db).toBeTruthy();
    return db!;
  }

  it("should report db-missing without creating the file or calling omhl", async () => {
    const profile = profileOf();
    const spy = createSpy(profile.root, "passthrough");
    const missing = path.join(profile.root, "missing", "fixture.db");

    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath: missing }), { OMHL_BIN: spy.bin }).started;

    expect(await getHealth(started.port).then((health) => health.json())).toEqual({
      ok: true,
      tenant: TENANT,
      version: 1,
      dbPath: missing,
      dbStatus: "db-missing",
    });
    expect(fs.existsSync(missing)).toBe(false);
    expect(fs.existsSync(path.dirname(missing))).toBe(false);
    expect(startedCalls(spy)).toEqual([]);
  });

  it("should report tenant-missing without calling omhl", async () => {
    const profile = profileOf();
    const spy = createSpy(profile.root, "passthrough");
    fs.writeFileSync(path.join(profile.projectDir, ".omhl.toml"), 'version = 1\ntenant = "unknown-tenant"\n');

    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), { OMHL_BIN: spy.bin }).started;

    expect(await getHealth(started.port).then((health) => health.json())).toMatchObject({
      tenant: "unknown-tenant",
      dbStatus: "tenant-missing",
    });
    expect(startedCalls(spy)).toEqual([]);
  });

  it("should report db-unreadable-wal in a read-only directory without sidecars", async () => {
    const profile = profileOf();
    fs.chmodSync(profile.root, 0o500);
    try {
      const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath })).started;

      expect(await getHealth(started.port).then((health) => health.json())).toMatchObject({ dbStatus: "db-unreadable-wal" });
    } finally {
      await server?.kill();
      fs.chmodSync(profile.root, 0o755);
    }
  });

  it("should let WAL sidecars be created in a writable directory", async () => {
    const profile = profileOf();

    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath })).started;

    expect(await getHealth(started.port).then((health) => health.json())).toMatchObject({ dbStatus: "ok" });
  });

  it("should retain one disposable copy for startup provenance and serve passive GET and SSE reads without refreshing", async () => {
    const profile = profileOf();
    const controlledTmp = fs.mkdtempSync(path.join(os.tmpdir(), "omhl-panel-controlled-tmp-"));
    const spy = createSpy(profile.root, "passthrough");
    const tmpPrefix = path.resolve(controlledTmp) + path.sep;
    try {
      const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), {
        OMHL_BIN: spy.bin,
        TMPDIR: controlledTmp,
      }).started;

      const calls = startedCalls(spy);
      expect(calls.length).toBeGreaterThan(0);
      const commands = calls.map((call) => commandOf(call.argv));
      expect(commands).toEqual(expect.arrayContaining(REFRESH_COMMANDS));
      expect(commands.every((command) => REFRESH_COMMANDS.includes(command))).toBe(true);
      expect(new Set(calls.map((call) => dbArg(call.argv))).size).toBe(1);
      const copyDb = dbArg(calls[0]!.argv);
      for (const call of calls) {
        expect(call.argv).toEqual(expect.arrayContaining(["--project-dir", profile.projectDir]));
        expect(dbArg(call.argv)).toBe(copyDb);
      }
      expect(copyDb).not.toBe(profile.dbPath);
      expect(copyDb.startsWith(tmpPrefix)).toBe(true);
      expect(isInside(path.dirname(copyDb), profile.projectDir)).toBe(false);
      expect(fs.existsSync(path.dirname(copyDb))).toBe(true);
      expect(fs.existsSync(profile.dbPath)).toBe(true);

      const callsBefore = calls.length;
      const tmpEntriesBefore = fs.readdirSync(controlledTmp).filter((name) => !name.startsWith("tsx-"));
      expect(tmpEntriesBefore.length).toBeGreaterThan(0);

      const stateBefore = await getState(started.port);
      expect(stateBefore.status).toBe(200);
      expect(stateBefore.headers["content-type"]).toContain("application/json");
      const baseline = stateBefore.json();

      const sseBefore = openEvents(started.port);
      try {
        const snapshotEvent = await sseBefore.nextNamed("snapshot");
        expect(JSON.parse(snapshotEvent.data)).toEqual(baseline);
      } finally {
        sseBefore.close();
      }
      expect(startedCalls(spy).length).toBe(callsBefore);

      // Mutate both live inputs after readiness to prove passive reads keep serving the startup publication.
      editAlignedCheckFile(profile.projectDir, "Updated on disk", 99);
      appendDbOnlyCheckRevision(profile.projectDir, profile.dbPath, "Updated DB-only check", 77);

      const stateAfter = await getState(started.port);
      expect(stateAfter.status).toBe(200);
      expect(stateAfter.json()).toEqual(baseline);

      const sseAfter = openEvents(started.port);
      try {
        const snapshotAfter = await sseAfter.nextNamed("snapshot");
        expect(JSON.parse(snapshotAfter.data)).toEqual(baseline);
      } finally {
        sseAfter.close();
      }

      expect(startedCalls(spy).length).toBe(callsBefore);
      expect(fs.existsSync(path.dirname(copyDb))).toBe(true);
      expect(fs.readdirSync(controlledTmp).filter((name) => !name.startsWith("tsx-"))).toEqual(tmpEntriesBefore);
    } finally {
      await server?.kill();
      server = undefined;
      fs.rmSync(controlledTmp, { recursive: true, force: true });
    }
  });

  it("should serve published configuration to HTTP actions, MCP tool calls and AG-UI runs without triggering a refresh", async () => {
    const profile = profileOf();
    const spy = createSpy(profile.root, "passthrough");
    const scriptPath = path.join(profile.root, "agui-script.json");
    fs.writeFileSync(
      scriptPath,
      JSON.stringify({
        toolCalls: [{ name: "open_item", args: { id: "checks.aligned-check" } }],
        text: "Checked aligned-check.",
      }),
    );

    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), {
      OMHL_BIN: spy.bin,
      PANEL_LLM_PROVIDER: "scripted",
      PANEL_LLM_SCRIPT: scriptPath,
    }).started;

    const win = ((await getState(started.port, { bootstrap: true })).json() as { windowId: string }).windowId;
    const callsBefore = startedCalls(spy).length;
    const copyDir = path.dirname(dbArg(startedCalls(spy)[0]!.argv));

    editAlignedCheckFile(profile.projectDir, "Updated on disk", 99);
    appendDbOnlyCheckRevision(profile.projectDir, profile.dbPath, "Updated DB-only check", 77);

    const httpRes = await postAction(started.port, "open_item", { id: "checks.aligned-check" }, "ui", win);
    expect(httpRes.status).toBe(200);
    expect((httpRes.json() as { item: unknown }).item).toMatchObject({
      fileValue: { data: { timeout_secs: 30 } },
      dbValue: { data: { timeout_secs: 30 } },
    });

    const mcpRes = await callTool(started.port, "open_item", { id: "checks.db-only-check" });
    expect(mcpRes.status).toBe(200);
    const mcpItem = JSON.parse(String(toolResult(mcpRes).text)) as { item: unknown };
    expect(mcpItem.item).toMatchObject({
      dbValue: { data: { how: "DB-only check" } },
    });

    const aguiEvents = await postAgui(started.port, [{ role: "user", content: "open aligned-check" }], win);
    const snapshotEvent = aguiEvents.find((event) => (JSON.parse(event.data) as { type?: string }).type === "STATE_SNAPSHOT");
    expect(snapshotEvent).toBeDefined();
    const aguiItems = (JSON.parse(snapshotEvent!.data) as { snapshot: { config: { items: Array<{ id: string }> } } }).snapshot.config.items;
    expect(aguiItems.find((item) => item.id === "checks.aligned-check")).toMatchObject({
      fileValue: { data: { timeout_secs: 30 } },
      dbValue: { data: { timeout_secs: 30 } },
    });

    expect(startedCalls(spy).length).toBe(callsBefore);
    expect(fs.existsSync(copyDir)).toBe(true);
  });

  it("should copy normally when the explicit database path goes through a symlink", async () => {
    const profile = profileOf();
    const { dbPath, realDbDir, spy } = databaseBehindSymlink(profile);
    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath }), { OMHL_BIN: spy.bin }).started;

    const state = await getState(started.port);

    expect(state.status).toBe(200);
    expect(await getHealth(started.port).then((health) => health.json())).toMatchObject({ dbPath, dbStatus: "ok" });
    const copies = startedCalls(spy).map((call) => dbArg(call.argv));
    expect(copies.length).toBeGreaterThan(0);
    for (const copy of copies) {
      expect(copy).not.toBe(dbPath);
      expect(isInside(path.dirname(copy), realDbDir)).toBe(false);
    }
    expect(extensionsOf(state).some((item) => item.alignment !== "provenance-unavailable")).toBe(true);
  });

  it("should report db-copy-failed without calling omhl when TMPDIR reaches the project root through a symlink", async () => {
    const profile = profileOf();
    const inside = path.join(profile.projectDir, ".tmp-inside");
    fs.mkdirSync(inside);
    const tmpLink = path.join(profile.root, "tmp-link");
    fs.symlinkSync(inside, tmpLink);
    const spy = createSpy(profile.root, "passthrough");

    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), {
      OMHL_BIN: spy.bin,
      TMPDIR: tmpLink,
    }).started;

    const state = await getState(started.port);

    await expectCopyRefused(started.port, state, spy);
    // tsx keeps its own cache in TMPDIR; the copy directory must not be left next to it.
    expect(fs.readdirSync(inside).filter((name) => !name.startsWith("tsx-"))).toEqual([]);
  });

  it("should report db-copy-failed without calling omhl when TMPDIR sits in the real directory of a database given through a symlink", async () => {
    const profile = profileOf();
    const { dbPath, realDbDir, spy } = databaseBehindSymlink(profile);
    const tmpInsideRealDbDir = path.join(realDbDir, "tmp");
    fs.mkdirSync(tmpInsideRealDbDir);

    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath }), { OMHL_BIN: spy.bin, TMPDIR: tmpInsideRealDbDir }).started;

    await expectCopyRefused(started.port, await getState(started.port), spy);
  });

  it("should report db-copy-failed without calling omhl when TMPDIR falls inside the real default data root reached through a symlink", async () => {
    const profile = profileOf();
    const realDataRoot = path.join(profile.root, "real-omhl-data");
    fs.mkdirSync(realDataRoot);
    fs.copyFileSync(profile.dbPath, path.join(realDataRoot, "omhl.db"));
    const xdgDataHome = path.join(profile.root, "xdg-data");
    fs.mkdirSync(xdgDataHome);
    fs.symlinkSync(realDataRoot, path.join(xdgDataHome, "omhl"));
    const tmpInsideRealDataRoot = path.join(realDataRoot, "tmp");
    fs.mkdirSync(tmpInsideRealDataRoot);
    const spy = createSpy(profile.root, "passthrough");

    const started = await start(panelArgs({ projectDir: profile.projectDir }), {
      OMHL_BIN: spy.bin,
      XDG_DATA_HOME: xdgDataHome,
      TMPDIR: tmpInsideRealDataRoot,
    }).started;
    const state = await getState(started.port);

    await expectCopyRefused(started.port, state, spy);
    expect(fs.readdirSync(tmpInsideRealDataRoot).filter((name) => !name.startsWith("tsx-"))).toEqual([]);
  });

  it("should check canonical containment on the real temp root before creating any copy directory on disk", async () => {
    const profile = profileOf();
    const { dbPath, realDbDir, spy } = databaseBehindSymlink(profile);
    const tmpInsideRealDbDir = path.join(realDbDir, "tmp");
    fs.mkdirSync(tmpInsideRealDbDir);
    const tmpLink = path.join(profile.root, "tmp-to-real-db");
    fs.symlinkSync(tmpInsideRealDbDir, tmpLink);

    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath }), {
      OMHL_BIN: spy.bin,
      TMPDIR: tmpLink,
    }).started;
    const state = await getState(started.port);

    await expectCopyRefused(started.port, state, spy);
    expect(fs.readdirSync(tmpInsideRealDbDir).filter((name) => !name.startsWith("tsx-"))).toEqual([]);
  });

  it("should report db-copy-failed without calling omhl when the database file itself is a symlink whose real directory contains TMPDIR", async () => {
    const profile = profileOf();
    const realDbDir = path.join(profile.root, "real-db-file-dir");
    fs.mkdirSync(realDbDir);
    const realDbFile = path.join(realDbDir, "fixture.db");
    fs.copyFileSync(profile.dbPath, realDbFile);
    const dbFileLink = path.join(profile.root, "fixture-link.db");
    fs.symlinkSync(realDbFile, dbFileLink);
    const tmpInsideRealDbDir = path.join(realDbDir, "tmp");
    fs.mkdirSync(tmpInsideRealDbDir);
    const spy = createSpy(profile.root, "passthrough");

    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath: dbFileLink }), {
      OMHL_BIN: spy.bin,
      TMPDIR: tmpInsideRealDbDir,
    }).started;
    const state = await getState(started.port);

    await expectCopyRefused(started.port, state, spy);
    expect(fs.readdirSync(tmpInsideRealDbDir).filter((name) => !name.startsWith("tsx-"))).toEqual([]);
  });

  it("should keep dbStatus ok and emit no db_status SSE event on GET /api/state after removing the live database", async () => {
    const profile = profileOf();
    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath })).started;
    const events = openEvents(started.port);
    try {
      const snapshot = JSON.parse((await events.nextNamed("snapshot")).data) as { state: { version: number } };
      fs.rmSync(profile.dbPath, { force: true });
      fs.rmSync(`${profile.dbPath}-wal`, { force: true });
      fs.rmSync(`${profile.dbPath}-shm`, { force: true });

      const state = await getState(started.port);

      expect(state.status).toBe(200);
      expect(state.json()).toEqual(snapshot);
      expect(await events.idle(300)).toBeUndefined();
      expect(await getHealth(started.port).then((health) => health.json())).toMatchObject({
        version: snapshot.state.version,
        dbStatus: "ok",
      });
    } finally {
      events.close();
    }
  });

  it("should keep a rollback-mode database byte-identical after a read", async () => {
    const profile = profileOf();
    setJournalMode(profile.dbPath, "DELETE");
    const before = sha256(profile.dbPath).digest("hex");
    const beforeFiles = fs.readdirSync(profile.root).filter((name) => name.startsWith("fixture.db"));

    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath })).started;
    await getState(started.port);
    await getState(started.port);

    expect(sha256(profile.dbPath).digest("hex")).toBe(before);
    expect(journalMode(profile.dbPath)).toBe("delete");
    expect(fs.readdirSync(profile.root).filter((name) => name.startsWith("fixture.db"))).toEqual(beforeFiles);
  });

  it("should report db-copy-failed without calling omhl when TMPDIR is inside the project root", async () => {
    const profile = profileOf();
    const inside = path.join(profile.projectDir, ".tmp-inside");
    fs.mkdirSync(inside);
    const spy = createSpy(profile.root, "passthrough");

    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), {
      OMHL_BIN: spy.bin,
      TMPDIR: inside,
    }).started;
    const state = await getState(started.port);

    await expectCopyRefused(started.port, state, spy);
  });

  it("should expose an uncheckpointed WAL frame to omhl through the disposable copy", async () => {
    const profile = profileOf();
    const keeper = openDb(profile.dbPath);
    // An open read transaction is what keeps the writer from checkpointing the WAL away when it closes.
    keeper.exec("PRAGMA wal_autocheckpoint = 0");
    keeper.exec("BEGIN");
    keeper.prepare("SELECT count(*) FROM records").get();
    const appended = runOmhl(["append"], {
      projectDir: profile.projectDir,
      dbPath: profile.dbPath,
      input: JSON.stringify({
        key: "fixture-wal-only-check",
        items: [
          {
            body: {
              kind: "node",
              id: NODE,
              type: "check",
              data: { blocking: false, how: "WAL-only check", when: { vocabulary: "closed", event: "before-commit" } },
            },
          },
        ],
      }),
    });
    // The frame must still be uncheckpointed, or the copy would not need the WAL at all.
    expect(appended.exitCode).toBe(0);
    expect(fs.readFileSync(`${profile.dbPath}-wal`).includes(NODE)).toBe(true);
    expect(fs.readFileSync(profile.dbPath).includes(NODE)).toBe(false);
    const spy = createSpy(profile.root, "snapshot");

    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), { OMHL_BIN: spy.bin }).started;
    const state = await getState(started.port);

    expect(state.status).toBe(200);
    const dumps = spy.dumps();
    expect(dumps.length).toBeGreaterThan(0);
    const dump = openDb(path.join(profile.root, "spy", "dumps", dumps[0]!), { readOnly: true });
    try {
      expect(all(dump, "SELECT lineage_key FROM records WHERE tenant = ? AND lineage_key = ?", TENANT, NODE)).toEqual([
        { lineage_key: NODE },
      ]);
    } finally {
      dump.close();
      keeper.close();
    }
    const listCall = spy.calls().find((call) => call.phase === "end" && call.argv.includes("list") && call.argv.includes("check"));
    expect(listCall?.stdout).toContain(`"${NODE}"`);
  });

  it("should report readiness and ok health for a tenant row without records", async () => {
    const profile = profileOf();
    const emptyDbPath = path.join(profile.root, "empty-tenant.db");
    const dryRun = runOmhl(["load", "--dry-run"], { projectDir: profile.projectDir, dbPath: emptyDbPath });
    expect(dryRun.exitCode, dryRun.stderr).toBe(0);
    const db = openDb(emptyDbPath, { readOnly: true });
    try {
      expect(all(db, "SELECT count(*) AS count FROM records WHERE tenant = ?", TENANT)).toEqual([{ count: 0 }]);
    } finally {
      db.close();
    }

    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath: emptyDbPath })).started;

    expect(await getHealth(started.port).then((health) => health.json())).toMatchObject({
      ok: true,
      tenant: TENANT,
      dbStatus: "ok",
    });
    const state = await getState(started.port);
    expect(state.status).toBe(200);
    expect((state.json() as { config: { items: unknown[] } }).config.items.length).toBeGreaterThan(0);
  });

  it("should close open SSE responses and delete the retained copy directory when SIGTERM is sent to the server process group", async () => {
    const profile = profileOf();
    const spy = createSpy(profile.root, "passthrough");
    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), { OMHL_BIN: spy.bin }).started;
    const copyDir = path.dirname(dbArg(startedCalls(spy)[0]!.argv));
    expect(fs.existsSync(copyDir)).toBe(true);
    const bootstrap = await getState(started.port, { bootstrap: true });
    expect(bootstrap.status).toBe(200);
    const { windowId } = bootstrap.json() as { windowId: string };
    const legacy = await openSseStream(started.port);
    const addressed = await openSseStream(started.port, windowId);

    try {
      // The panel helper kill() sends SIGKILL; send SIGTERM to the process group directly to exercise graceful cleanup.
      process.kill(-server!.pid, "SIGTERM");
      await withTimeout(
        Promise.all([legacy.terminated, addressed.terminated, server!.exited]),
        10_000,
        "Timed out waiting for open SSE responses and server exit after SIGTERM",
      );
    } finally {
      legacy.close();
      addressed.close();
    }

    expect(fs.existsSync(copyDir)).toBe(false);
  });
});

type Extension = { type: string; alignment: string; provenanceUnavailable?: unknown };

const REFRESH_COMMANDS = ["list check", "list guideline", "load --dry-run", "render"];

function extensionsOf(state: JsonResponse): Extension[] {
  return (state.json() as { config: { items: Extension[] } }).config.items.filter(
    (item) => item.type === "check" || item.type === "guideline",
  );
}

async function expectCopyRefused(port: number, state: JsonResponse, spy: Spy): Promise<void> {
  expect(await getHealth(port).then((health) => health.json())).toMatchObject({ ok: true, dbStatus: "ok" });
  const extensions = extensionsOf(state);
  expect(extensions.length).toBeGreaterThan(0);
  for (const item of extensions) {
    expect(item.alignment).toBe("provenance-unavailable");
    expect(item.provenanceUnavailable).toEqual({ refusalCode: "db-copy-failed", message: expect.any(String), issues: [] });
  }
  expect(startedCalls(spy)).toEqual([]);
}

function editAlignedCheckFile(projectDir: string, how: string, timeoutSecs: number): void {
  const file = path.join(projectDir, ".omhl", "checks", "aligned-check.toml");
  const content = fs.readFileSync(file, "utf8");
  fs.writeFileSync(
    file,
    content.replace(/how = "[^"]*"/, `how = "${how}"`).replace(/timeout_secs = \d+/, `timeout_secs = ${timeoutSecs}`),
  );
}

function appendDbOnlyCheckRevision(projectDir: string, dbPath: string, how: string, timeoutSecs: number): void {
  const body = {
    kind: "node",
    id: "checks.db-only-check",
    type: "check",
    data: {
      blocking: false,
      how,
      timeout_secs: timeoutSecs,
      when: { vocabulary: "closed", event: "before-commit" },
    },
  };
  const probe = runOmhl(["append"], { projectDir, dbPath, input: JSON.stringify({ items: [{ body }] }) });
  const parsed = JSON.parse(probe.stderr.trim()) as { error?: { code?: string; details?: Array<{ current?: string }> } };
  const base = parsed.error?.details?.[0]?.current;
  expect(parsed.error?.code).toBe("FORK_REJECTED");
  expect(base).toBeTruthy();
  const appended = runOmhl(["append"], { projectDir, dbPath, input: JSON.stringify({ items: [{ base, body }] }) });
  expect(appended.exitCode, appended.stderr).toBe(0);
}

function commandOf(argv: string[]): string {
  if (argv[0] === "load") return "load --dry-run";
  if (argv[0] === "render") return "render";
  return `list ${argv[argv.indexOf("--type") + 1]}`;
}

// A copy of the profile database in a real directory, named through a symlink: the lexical and the real directory differ.
function databaseBehindSymlink(profile: Profile): { dbPath: string; realDbDir: string; spy: Spy } {
  const realDbDir = path.join(profile.root, "real-data");
  fs.mkdirSync(realDbDir);
  fs.copyFileSync(profile.dbPath, path.join(realDbDir, "fixture.db"));
  fs.symlinkSync(realDbDir, path.join(profile.root, "data-link"));
  return { dbPath: path.join(profile.root, "data-link", "fixture.db"), realDbDir, spy: createSpy(profile.root, "passthrough") };
}

type ObservedSseStream = {
  terminated: Promise<void>;
  close: () => void;
};

async function openSseStream(port: number, windowId?: string): Promise<ObservedSseStream> {
  const requestPath = windowId === undefined ? "/api/events" : `/api/events?window=${encodeURIComponent(windowId)}`;
  const { status, res } = await rawRequest(port, requestPath, {
    headers: { accept: "text/event-stream" },
  });
  expect(status).toBe(200);

  let settled = false;
  let resolveTerminated!: () => void;
  const terminated = new Promise<void>((resolve) => {
    resolveTerminated = () => {
      if (settled) return;
      settled = true;
      resolve();
    };
  });

  let resolveSnapshot!: () => void;
  let rejectSnapshot!: (error: Error) => void;
  const snapshot = new Promise<void>((resolve, reject) => {
    resolveSnapshot = resolve;
    rejectSnapshot = reject;
  });

  const parser = createSseParser((event) => {
    if (event.event === "snapshot") resolveSnapshot();
  });

  const onTerminate = () => {
    resolveTerminated();
    rejectSnapshot(new Error(`SSE stream ${requestPath} terminated before initial snapshot`));
  };

  res.on("data", (chunk: Buffer) => parser.push(chunk));
  res.once("end", onTerminate);
  res.once("close", onTerminate);
  res.once("error", onTerminate);

  try {
    await withTimeout(snapshot, 10_000, `Timed out waiting for initial snapshot from ${requestPath}`);
  } catch (error) {
    res.destroy();
    throw error;
  }

  return {
    terminated,
    close: () => res.destroy(),
  };
}

async function withTimeout<T>(promise: Promise<T>, ms: number, message: string): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    return await Promise.race([
      promise,
      new Promise<never>((_, reject) => {
        timer = setTimeout(() => reject(new Error(message)), ms);
      }),
    ]);
  } finally {
    if (timer !== undefined) clearTimeout(timer);
  }
}
