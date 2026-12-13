import { beforeAll, afterAll, describe, expect, it } from "vitest";
import { useProfile } from "./helpers/profile.ts";
import { isolatedEnv, panelArgs, startPanel, type PanelProcess } from "./helpers/panel.ts";
import { openItem } from "./helpers/actions.ts";

describe("Unloaded removals of check dependencies", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess;

  beforeAll(async () => {
    const profile = fresh();
    server = await startPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), env: isolatedEnv() });
  });

  afterAll(async () => {
    await server?.kill();
  });

  it("should classify a check that only lost its after target as not-loaded, not deleted-in-file", async () => {
    const response = await openItem(server.port(), "checks.after-remove");

    expect(response.status).toBe(200);
    expect(response.json()).toMatchObject({
      item: {
        id: "checks.after-remove",
        alignment: "not-loaded",
        fileValue: { after: [] },
        dbValue: { after: ["checks.aligned-check"] },
      },
    });
  });
});
