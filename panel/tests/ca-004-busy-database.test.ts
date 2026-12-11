import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { useProfile } from "./helpers/profile.ts";
import { getHealth, getState, isolatedEnv, panelArgs, spawnPanel, type PanelProcess } from "./helpers/panel.ts";
import { holdExclusiveWrite, listDir, setJournalMode, sha256 } from "./helpers/sqlite.ts";

const UNLOCK_WAIT_MS = 100;

function delay(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

describe("CA-004 busy database", () => {
  const profileOf = useProfile("primary");
  let server: PanelProcess | undefined;

  afterEach(async () => {
    await server?.kill();
    server = undefined;
  });

  async function startOnRollbackDatabase(): Promise<{ port: number; dbPath: string }> {
    const profile = profileOf();
    setJournalMode(profile.dbPath, "DELETE");

    server = spawnPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), env: isolatedEnv() });
    const started = await server.started;

    expect(await getHealth(started.port).then((health) => health.json())).toMatchObject({ dbStatus: "ok" });
    return { port: started.port, dbPath: profile.dbPath };
  }

  it("should report db-busy on /health and on stderr while an exclusive write is held", async () => {
    const { port, dbPath } = await startOnRollbackDatabase();
    const lock = holdExclusiveWrite(dbPath);
    try {
      await getState(port);

      expect(await getHealth(port).then((health) => health.json())).toMatchObject({ dbStatus: "db-busy" });
      await expect
        .poll(() => server!.logs("sqlite_read_error").some((line) => (line as { code?: unknown }).code === "db-busy"))
        .toBe(true);
      expect(server!.logs("sqlite_read_error")).toEqual(expect.arrayContaining([{ event: "sqlite_read_error", code: "db-busy" }]));
    } finally {
      lock.close();
    }
  });

  it("should recover to db-ok when the exclusive write is released during a refresh, without writing to the database", async () => {
    const { port, dbPath } = await startOnRollbackDatabase();
    const dbDir = path.dirname(dbPath);
    const lock = holdExclusiveWrite(dbPath);
    const pending = getState(port);
    await delay(UNLOCK_WAIT_MS);
    lock.close();

    const filesAfterUnlock = listDir(dbDir);
    const hashAfterUnlock = sha256(dbPath).digest("hex");
    await pending;

    expect(await getHealth(port).then((health) => health.json())).toMatchObject({ dbStatus: "ok" });
    expect(sha256(dbPath).digest("hex")).toBe(hashAfterUnlock);
    expect(listDir(dbDir)).toEqual(filesAfterUnlock);
  });
});
