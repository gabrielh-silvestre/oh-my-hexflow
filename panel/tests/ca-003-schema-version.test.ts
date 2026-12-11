import { afterEach, describe, expect, it } from "vitest";
import { createSpy, startedCalls } from "./helpers/spy.ts";
import { useProfile } from "./helpers/profile.ts";
import { getHealth, isolatedEnv, panelArgs, spawnPanel, type PanelProcess } from "./helpers/panel.ts";
import { all, openDb } from "./helpers/sqlite.ts";

describe("CA-003 schema version guard", () => {
  const profileOf = useProfile("primary");
  let server: PanelProcess | undefined;

  afterEach(async () => {
    await server?.kill();
    server = undefined;
  });

  it("should report db-unsupported-version and never call omhl for a database at user_version 2", async () => {
    const profile = profileOf();
    const db = openDb(profile.dbPath);
    db.exec("PRAGMA user_version = 2");
    expect(all(db, "PRAGMA user_version")).toEqual([{ user_version: 2 }]);
    db.close();
    const spy = createSpy(profile.root, "passthrough");
    server = spawnPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ OMHL_BIN: spy.bin }),
    });

    const started = await server.started;

    expect(await getHealth(started.port).then((health) => health.json())).toMatchObject({ dbStatus: "db-unsupported-version" });
    expect(startedCalls(spy)).toEqual([]);
  });
});
