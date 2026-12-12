import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import type { Profile } from "../fixtures/builder.ts";
import { isInside, runOmhl } from "../fixtures/omhl.ts";
import { createSpy, startedCalls, type Spy } from "./helpers/spy.ts";
import { useProfile } from "./helpers/profile.ts";
import {
  getState,
  getHealth,
  isolatedEnv,
  openEvents,
  panelArgs,
  spawnPanel,
  type JsonResponse,
  type PanelProcess,
} from "./helpers/panel.ts";
import { all, journalMode, openDb, setJournalMode, sha256 } from "./helpers/sqlite.ts";

const TENANT = "panel-fixture";
const NODE = "checks.wal-only-check";

describe("CA-002 read-only SQLite pre-check and disposable CLI copy", () => {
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

  it("should pass omhl a disposable copy instead of the effective database and delete it after the read", async () => {
    const profile = profileOf();
    const spy = createSpy(profile.root, "passthrough");
    const tmp = path.resolve(os.tmpdir()) + path.sep;

    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), { OMHL_BIN: spy.bin }).started;
    const state = await getState(started.port);

    expect(state.status).toBe(200);
    const calls = startedCalls(spy);
    expect(calls.length).toBeGreaterThan(0);
    for (const call of calls) {
      expect(call.argv).toEqual(expect.arrayContaining(["--project-dir", profile.projectDir]));
      const db = dbArg(call.argv);
      expect(db).not.toBe(profile.dbPath);
      expect(db.startsWith(tmp)).toBe(true);
      expect(isInside(path.dirname(db), profile.projectDir)).toBe(false);
      expect(fs.existsSync(path.dirname(db))).toBe(false);
    }
    expect(fs.existsSync(profile.dbPath)).toBe(true);
  });

  it("should give both list types and the dry-run of one refresh the same disposable copy", async () => {
    const profile = profileOf();
    const spy = createSpy(profile.root, "passthrough");
    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), { OMHL_BIN: spy.bin }).started;
    const callsBefore = startedCalls(spy).length;

    await getState(started.port);

    const refresh = startedCalls(spy).slice(callsBefore);
    const commands = refresh.map((call) => commandOf(call.argv));
    expect(commands).toEqual(expect.arrayContaining(REFRESH_COMMANDS));
    expect(commands.every((command) => REFRESH_COMMANDS.includes(command))).toBe(true);
    expect(new Set(refresh.map((call) => dbArg(call.argv))).size).toBe(1);
    for (const call of refresh) {
      expect(isInside(path.dirname(dbArg(call.argv)), profile.projectDir)).toBe(false);
      expect(fs.existsSync(path.dirname(dbArg(call.argv)))).toBe(false);
    }
    expect(refresh.map((call) => dbArg(call.argv))).not.toContain(profile.dbPath);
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

    await expectCopyRefused(state, spy);
    // tsx keeps its own cache in TMPDIR; the copy directory must not be left next to it.
    expect(fs.readdirSync(inside).filter((name) => !name.startsWith("tsx-"))).toEqual([]);
  });

  it("should report db-copy-failed without calling omhl when TMPDIR sits in the real directory of a database given through a symlink", async () => {
    const profile = profileOf();
    const { dbPath, realDbDir, spy } = databaseBehindSymlink(profile);
    const tmpInsideRealDbDir = path.join(realDbDir, "tmp");
    fs.mkdirSync(tmpInsideRealDbDir);

    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath }), { OMHL_BIN: spy.bin, TMPDIR: tmpInsideRealDbDir }).started;

    await expectCopyRefused(await getState(started.port), spy);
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

    expectCopyRefused(state, spy);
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

    expectCopyRefused(state, spy);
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

    expectCopyRefused(state, spy);
    expect(fs.readdirSync(tmpInsideRealDbDir).filter((name) => !name.startsWith("tsx-"))).toEqual([]);
  });

  it("should emit a db_status SSE event without changing state.version when an external GET /api/state detects a dbStatus change", async () => {
    const profile = profileOf();
    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath })).started;
    const events = openEvents(started.port);
    try {
      const snapshot = JSON.parse((await events.nextNamed("snapshot")).data) as { state: { version: number } };
      fs.rmSync(profile.dbPath, { force: true });
      fs.rmSync(`${profile.dbPath}-wal`, { force: true });
      fs.rmSync(`${profile.dbPath}-shm`, { force: true });

      const state = await getState(started.port);
      const dbStatusEvent = await events.nextNamed("db_status");

      expect(state.status).toBe(200);
      expect(JSON.parse(dbStatusEvent.data)).toEqual({ dbStatus: "db-missing" });
      expect(await events.idle(300)).toBeUndefined();
      expect(await getHealth(started.port).then((health) => health.json())).toMatchObject({
        version: snapshot.state.version,
        dbStatus: "db-missing",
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

    await expectCopyRefused(state, spy);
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
});

type Extension = { type: string; alignment: string; provenanceUnavailable?: unknown };

const REFRESH_COMMANDS = ["list check", "list guideline", "load --dry-run"];

function extensionsOf(state: JsonResponse): Extension[] {
  return (state.json() as { config: { items: Extension[] } }).config.items.filter(
    (item) => item.type === "check" || item.type === "guideline",
  );
}

function expectCopyRefused(state: JsonResponse, spy: Spy): void {
  const extensions = extensionsOf(state);
  expect(extensions.length).toBeGreaterThan(0);
  for (const item of extensions) {
    expect(item.alignment).toBe("provenance-unavailable");
    expect(item.provenanceUnavailable).toEqual({ refusalCode: "db-copy-failed", message: expect.any(String), issues: [] });
  }
  expect(startedCalls(spy)).toEqual([]);
}

function commandOf(argv: string[]): string {
  return argv[0] === "load" ? "load --dry-run" : `list ${argv[argv.indexOf("--type") + 1]}`;
}

// A copy of the profile database in a real directory, named through a symlink: the lexical and the real directory differ.
function databaseBehindSymlink(profile: Profile): { dbPath: string; realDbDir: string; spy: Spy } {
  const realDbDir = path.join(profile.root, "real-data");
  fs.mkdirSync(realDbDir);
  fs.copyFileSync(profile.dbPath, path.join(realDbDir, "fixture.db"));
  fs.symlinkSync(realDbDir, path.join(profile.root, "data-link"));
  return { dbPath: path.join(profile.root, "data-link", "fixture.db"), realDbDir, spy: createSpy(profile.root, "passthrough") };
}
