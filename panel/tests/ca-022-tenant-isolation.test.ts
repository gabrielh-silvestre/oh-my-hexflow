import fs from "node:fs";
import path from "node:path";
import { beforeAll, afterAll, describe, expect, it } from "vitest";
import { useProfile } from "./helpers/profile.ts";
import { openItem } from "./helpers/actions.ts";
import { isolatedEnv, panelArgs, postAction, startPanel, type PanelProcess } from "./helpers/panel.ts";

const FOREIGN = "checks.other-tenant-check";

describe("CA-022 cross-tenant isolation", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess;
  let port: number;
  let home: string;

  beforeAll(async () => {
    const profile = fresh();
    const env = isolatedEnv();
    home = env.HOME!;
    server = await startPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), env });
    port = server.port();
  });

  afterAll(async () => {
    await server?.kill();
  });

  it("should never list a check that belongs to another tenant", async () => {
    const unfiltered = await postAction(port, "list_items");
    const searched = await postAction(port, "list_items", { search: "other-tenant" });

    const ids = (unfiltered.json() as { items: Array<{ id: string }> }).items.map((item) => item.id);
    expect(ids.length).toBeGreaterThan(0);
    expect(ids).not.toContain(FOREIGN);
    expect((searched.json() as { items: unknown[] }).items).toEqual([]);
  });

  it("should refuse to open a check that belongs to another tenant", async () => {
    const item = await openItem(port, FOREIGN);

    expect(item.status).toBe(404);
    expect(item.json()).toEqual({ error: { code: "item-not-found", message: expect.any(String) } });
  });

  it("should refuse the timeline of a check that belongs to another tenant", async () => {
    const timeline = await postAction(port, "open_timeline", { id: FOREIGN });

    expect(timeline.status).toBe(404);
    expect(timeline.json()).toEqual({ error: { code: "item-not-found", message: expect.any(String) } });
  });

  it("should never create a database under the home directory", async () => {
    const probe = await postAction(port, "list_items");

    expect(probe.status).toBe(200);
    expect(fs.existsSync(path.join(home, ".local", "share", "omhl", "omhl.db"))).toBe(false);
    expect(fs.existsSync(home)).toBe(false);
  });
});
