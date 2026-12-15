import { beforeAll, afterAll, describe, expect, it } from "vitest";
import { useProfile } from "./helpers/profile.ts";
import { isolatedEnv, panelArgs, startPanel, type PanelProcess } from "./helpers/panel.ts";
import { openItem } from "./helpers/actions.ts";

describe("Check normalization and unloaded file changes", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess;

  beforeAll(async () => {
    const profile = fresh();
    server = await startPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), env: isolatedEnv() });
  });

  afterAll(async () => {
    await server?.kill();
  });

  it("should classify an edited timeout_secs as not-loaded with the file and database values side by side", async () => {
    const response = await openItem(server.port(), "checks.dirty-timeout");

    expect(response.status).toBe(200);
    expect(response.json()).toMatchObject({
      item: {
        id: "checks.dirty-timeout",
        alignment: "not-loaded",
        fileValue: { data: { timeout_secs: 120 } },
        dbValue: { data: { timeout_secs: 60 } },
      },
    });
  });
});
