import { afterEach, describe, expect, it } from "vitest";
import { useProfile } from "./helpers/profile.ts";
import { isolatedEnv, panelArgs, postAction, startPanel, type PanelProcess } from "./helpers/panel.ts";

describe("CA-005 workflow and native checks as file-only items", () => {
  const profileOf = useProfile("primary");
  let server: PanelProcess | undefined;

  afterEach(async () => {
    await server?.kill();
    server = undefined;
  });

  it("should list workflow.toml as a file-only item without history", async () => {
    const profile = profileOf();
    server = await startPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), env: isolatedEnv() });

    const response = await postAction(server.port(), "list_items");

    const item = (response.json() as { items: Array<Record<string, unknown>> }).items.find((entry) => entry.id === "workflow.toml");
    expect(item).toMatchObject({ type: "workflow", origin: "file-only", alignment: "file-only", historyAvailable: false });
  });

  it("should list an enabled native check as a file-only item without history", async () => {
    const profile = profileOf();
    server = await startPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), env: isolatedEnv() });

    const response = await postAction(server.port(), "list_items");

    const item = (response.json() as { items: Array<Record<string, unknown>> }).items.find(
      (entry) => entry.id === "checks.ci-green-before-merge",
    );
    expect(item).toMatchObject({ type: "native", origin: "file-only", alignment: "file-only", historyAvailable: false });
  });

  it("should keep file-only items out of the misaligned list", async () => {
    const profile = profileOf();
    server = await startPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), env: isolatedEnv() });

    const response = await postAction(server.port(), "list_misaligned");

    const ids = (response.json() as { items: Array<{ id: string }> }).items.map((item) => item.id);
    expect(ids).not.toContain("workflow.toml");
    expect(ids).not.toContain("checks.ci-green-before-merge");
  });
});
