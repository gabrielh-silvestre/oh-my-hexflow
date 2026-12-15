import path from "node:path";
import { beforeAll, afterAll, describe, expect, it } from "vitest";
import { useProfile } from "./helpers/profile.ts";
import { getHealth, isolatedEnv, panelArgs, postAction, request, startPanel, type PanelProcess } from "./helpers/panel.ts";

describe("Observability and health", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess;
  let port: number;
  let dbPath: string;
  let env: NodeJS.ProcessEnv;

  beforeAll(async () => {
    const profile = fresh();
    dbPath = profile.dbPath;
    env = isolatedEnv();
    server = await startPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: dbPath }), env });
    port = server.port();
  });

  afterAll(async () => {
    await server?.kill();
  });

  it("should report ok, tenant, version, database path and status on /health", async () => {
    const response = await getHealth(port);

    expect(response.status).toBe(200);
    expect(String(response.headers["content-type"])).toMatch(/^application\/json/);
    expect(response.json()).toEqual({ ok: true, tenant: "panel-fixture", version: 1, dbPath, dbStatus: "ok" });
  });

  it("should log each successful action as one JSON line on stderr", async () => {
    const before = server.stderrLines().length;

    const response = await postAction(port, "open_item", { id: "checks.aligned-check" }, "ui");

    expect(response.status).toBe(200);
    const version = (await getHealth(port).then((health) => health.json())) as { version: number };
    expect(server.logs("action_executed")).toEqual([
      {
        event: "action_executed",
        action: "open_item",
        actor: "ui",
        version: version.version,
        durationMs: expect.any(Number),
        ok: true,
      },
    ]);
    expect(server.stderrLines().slice(before)).toHaveLength(1);
  });

  it("should log a failed action with ok false and its error code, at the unchanged version", async () => {
    const version = (await getHealth(port).then((health) => health.json())) as { version: number };

    const response = await postAction(port, "open_item", { id: "checks.no-such-check" });

    expect(response.status).toBe(404);
    expect(server.logs("action_executed").at(-1)).toEqual({
      event: "action_executed",
      action: "open_item",
      actor: "test",
      version: version.version,
      durationMs: expect.any(Number),
      ok: false,
      errorCode: "item-not-found",
    });
  });

  it("should write only JSON objects to stderr", async () => {
    await postAction(port, "list_items");

    const lines = server.stderrText().split("\n").filter((line) => line.trim() !== "");

    expect(lines.length).toBeGreaterThan(1);
    for (const line of lines) {
      const parsed = JSON.parse(line) as unknown;
      expect(typeof parsed).toBe("object");
      expect(parsed).not.toBeNull();
      expect(Array.isArray(parsed)).toBe(false);
    }
  });

  it("should print the claude mcp add hint on stdout and keep it off stderr", async () => {
    const expected = `claude mcp add --transport http omhl-panel-panel-fixture http://127.0.0.1:${port}/mcp`;

    expect(server.stdoutText().trim().split("\n")).toEqual([expected]);
    expect(server.stderrText()).not.toContain("claude mcp add");
  });

  it("should log the server start with the tenant, the effective port and the database path", async () => {
    const stateHome = env.XDG_STATE_HOME || path.join(env.HOME!, ".local", "state");
    const changeRequestsPath = path.join(stateHome, "omhl-panel", "panel-fixture", "change-requests.jsonl");
    expect(server.logs("server_started")).toEqual([
      { event: "server_started", tenant: "panel-fixture", port, dbPath, changeRequestsPath },
    ]);
  });

  it("should serve the built SPA or refuse with spa-not-built", async () => {
    const response = await request(port, "/");

    expect([200, 503]).toContain(response.status);
    if (response.status === 200) {
      expect(String(response.headers["content-type"])).toMatch(/^text\/html/);
      expect(response.text.toLowerCase()).toContain("<!doctype html>");
    } else {
      expect(response.json()).toEqual({ error: { code: "spa-not-built", message: expect.any(String) } });
    }
  });
});
