import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { useProfile } from "./helpers/profile.ts";
import { getHealth, getState, isolatedEnv, panelArgs, spawnPanel, type PanelProcess } from "./helpers/panel.ts";
import { holdExclusiveWrite, listDir, setJournalMode, sha256 } from "./helpers/sqlite.ts";

const UNLOCK_WAIT_MS = 100;
const ATTEMPTS = 4;
const ATTEMPT_TIMEOUT_MS = 250;
const BACKOFF_MS = 50;
// The sleeps of a retry are never shorter than prescribed; the tolerance only absorbs their millisecond rounding.
const TIMING_TOLERANCE_MS = 50;

function delay(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

describe("Database status and retry during an exclusive write", () => {
  const profileOf = useProfile("primary");
  let server: PanelProcess | undefined;

  afterEach(async () => {
    await server?.kill();
    server = undefined;
  });

  function spawnOnRollbackDatabase(dbPath: string, projectDir: string): PanelProcess {
    server = spawnPanel({ args: panelArgs({ projectDir, dbPath }), env: isolatedEnv() });
    return server;
  }

  it("should report db-busy readiness, health, stderr and globalRefusal, and keep serving the busy snapshot after unlock", async () => {
    const profile = profileOf();
    setJournalMode(profile.dbPath, "DELETE");
    const lock = holdExclusiveWrite(profile.dbPath);
    let lockOpen = true;
    const closeLock = () => {
      if (!lockOpen) return;
      lockOpen = false;
      lock.close();
    };
    try {
      const proc = spawnOnRollbackDatabase(profile.dbPath, profile.projectDir);
      const started = await proc.started;

      expect(await getHealth(started.port).then((health) => health.json())).toMatchObject({
        ok: true,
        dbStatus: "db-busy",
      });
      await expect
        .poll(() => proc.logs("sqlite_read_error").some((line) => (line as { code?: unknown }).code === "db-busy"))
        .toBe(true);
      expect(proc.logs("sqlite_read_error")).toEqual(
        expect.arrayContaining([{ event: "sqlite_read_error", code: "db-busy" }]),
      );

      const busyState = await getState(started.port);
      expect(busyState.status).toBe(200);
      expect((busyState.json() as { config: { globalRefusal?: unknown } }).config.globalRefusal).toEqual({
        refusalCode: "db-busy",
        message: "db-busy",
        issues: [],
      });

      closeLock();

      // Passive reads after unlock must continue serving the startup publication without refreshing.
      const afterUnlock = await getState(started.port);
      expect(afterUnlock.status).toBe(200);
      expect(afterUnlock.json()).toEqual(busyState.json());
      expect(await getHealth(started.port).then((health) => health.json())).toMatchObject({ dbStatus: "db-busy" });
    } finally {
      closeLock();
    }
  });

  it("should spend the four prescribed startup attempts before reporting db-busy", async () => {
    const profile = profileOf();
    setJournalMode(profile.dbPath, "DELETE");
    const lock = holdExclusiveWrite(profile.dbPath);
    try {
      const spawnedAt = performance.now();
      const proc = spawnOnRollbackDatabase(profile.dbPath, profile.projectDir);
      const started = await proc.started;

      expect(performance.now() - spawnedAt).toBeGreaterThanOrEqual(
        ATTEMPTS * ATTEMPT_TIMEOUT_MS + (ATTEMPTS - 1) * BACKOFF_MS - TIMING_TOLERANCE_MS,
      );
      expect(await getHealth(started.port).then((health) => health.json())).toMatchObject({ dbStatus: "db-busy" });
    } finally {
      lock.close();
    }
  });

  it("should recover to db-ok when the exclusive write is released during startup retries, without writing to the database", async () => {
    const profile = profileOf();
    const dbDir = path.dirname(profile.dbPath);
    setJournalMode(profile.dbPath, "DELETE");
    const lock = holdExclusiveWrite(profile.dbPath);
    let lockOpen = true;
    const closeLock = () => {
      if (!lockOpen) return;
      lockOpen = false;
      lock.close();
    };
    try {
      const proc = spawnOnRollbackDatabase(profile.dbPath, profile.projectDir);
      await delay(UNLOCK_WAIT_MS);
      closeLock();

      const filesAfterUnlock = listDir(dbDir);
      const hashAfterUnlock = sha256(profile.dbPath).digest("hex");
      const started = await proc.started;

      expect(await getHealth(started.port).then((health) => health.json())).toMatchObject({ dbStatus: "ok" });
      expect(proc.logs("sqlite_read_error")).toEqual([]);
      expect(sha256(profile.dbPath).digest("hex")).toBe(hashAfterUnlock);
      expect(listDir(dbDir)).toEqual(filesAfterUnlock);
    } finally {
      closeLock();
    }
  });
});
