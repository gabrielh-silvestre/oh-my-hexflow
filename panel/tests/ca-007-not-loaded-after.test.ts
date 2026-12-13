import { beforeAll, afterAll, describe, expect, it } from "vitest";
import { useProfile } from "./helpers/profile.ts";
import { isolatedEnv, panelArgs, startPanel, type PanelProcess } from "./helpers/panel.ts";
import { openItem } from "./helpers/actions.ts";

describe("Unloaded additions to check dependencies", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess;

  beforeAll(async () => {
    const profile = fresh();
    server = await startPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), env: isolatedEnv() });
  });

  afterAll(async () => {
    await server?.kill();
  });

  it("should classify a check that only gained an after target as not-loaded with the new relation on the file side", async () => {
    const response = await openItem(server.port(), "checks.after-only");

    expect(response.status).toBe(200);
    expect(response.json()).toMatchObject({
      item: { id: "checks.after-only", alignment: "not-loaded", fileValue: { after: ["checks.aligned-check"] }, dbValue: { after: [] } },
    });
  });
});
