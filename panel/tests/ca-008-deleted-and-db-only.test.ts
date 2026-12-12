import { beforeAll, afterAll, describe, expect, it } from "vitest";
import { useProfile } from "./helpers/profile.ts";
import { isolatedEnv, panelArgs, startPanel, type PanelProcess } from "./helpers/panel.ts";
import { openItem } from "./helpers/actions.ts";

describe("CA-008 deleted-in-file and db-only items", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess;

  beforeAll(async () => {
    const profile = fresh();
    server = await startPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), env: isolatedEnv() });
  });

  afterAll(async () => {
    await server?.kill();
  });

  it("should classify a loaded check whose file was deleted as deleted-in-file with no file value", async () => {
    const response = await openItem(server.port(), "checks.deleted-orphan");

    expect(response.json()).toMatchObject({
      item: { id: "checks.deleted-orphan", alignment: "deleted-in-file", fileValue: null, dbValue: { data: expect.any(Object) } },
    });
  });

  it("should classify a check that exists only in the database as db-only", async () => {
    const response = await openItem(server.port(), "checks.db-only-check");

    expect(response.json()).toMatchObject({ item: { id: "checks.db-only-check", alignment: "db-only", origin: "db-only" } });
  });
});
