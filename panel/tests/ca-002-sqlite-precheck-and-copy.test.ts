import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { isInside, runOmhl } from "../fixtures/omhl.ts";
import { createSpy, startedCalls } from "./helpers/spy.ts";
import { useProfile } from "./helpers/profile.ts";
import { getState, getHealth, isolatedEnv, panelArgs, spawnPanel, type PanelProcess } from "./helpers/panel.ts";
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

    const extensions = (state.json() as { config: { items: Array<Record<string, unknown>> } }).config.items.filter(
      (item) => item.type === "check" || item.type === "guideline",
    );
    expect(extensions.length).toBeGreaterThan(0);
    for (const item of extensions) {
      expect(item.alignment).toBe("provenance-unavailable");
      expect(item.provenanceUnavailable).toEqual({ refusalCode: "db-copy-failed", message: expect.any(String), issues: [] });
    }
    expect(startedCalls(spy)).toEqual([]);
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
