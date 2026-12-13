import fs from "node:fs";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { useProfile } from "./helpers/profile.ts";
import type { Profile } from "../fixtures/builder.ts";
import {
  callTool,
  getHealth,
  getState,
  isolatedEnv,
  jsonHeaders,
  openEvents,
  panelArgs,
  postAction,
  postAgui,
  request,
  spawnPanel,
  startPanel,
  toolResult,
  type PanelProcess,
  type SseEvent,
} from "./helpers/panel.ts";

type Script = { toolCalls: Array<{ name: string; args: Record<string, unknown> }>; text: string };

const AGUI_EVENT_TYPES = [
  "RUN_STARTED",
  "TEXT_MESSAGE_START",
  "TEXT_MESSAGE_CONTENT",
  "TEXT_MESSAGE_END",
  "TOOL_CALL_START",
  "TOOL_CALL_ARGS",
  "TOOL_CALL_END",
  "STATE_SNAPSHOT",
  "RUN_FINISHED",
  "RUN_ERROR",
];

const HIGHLIGHT_SCRIPT: Script = {
  toolCalls: [{ name: "highlight_items", args: { ids: ["checks.dirty-timeout"], reason: "Check bloqueante" } }],
  text: "Destaquei o check bloqueante.",
};

function scriptFile(profile: Profile, script: unknown): string {
  const file = path.join(profile.root, "agent-script.json");
  fs.writeFileSync(file, JSON.stringify(script));
  return file;
}

function typed(events: SseEvent[]): Array<Record<string, unknown>> {
  return events.map((event) => JSON.parse(event.data) as Record<string, unknown>);
}

async function bootstrapWindow(port: number): Promise<string> {
  const response = await getState(port, { bootstrap: true });
  expect(response.status).toBe(200);
  return (response.json() as { windowId: string }).windowId;
}

describe("Embedded AG-UI agent and LLM configuration", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess | undefined;

  afterEach(async () => {
    await server?.kill();
    server = undefined;
  });

  it("should exit with code 1 and missing-llm-model for openai without a model", async () => {
    const profile = fresh();
    server = spawnPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ PANEL_LLM_PROVIDER: "openai" }),
    });

    const exit = await server.exited;

    expect(exit.code).toBe(1);
    expect(exit.stderr.trim().split("\n")).toHaveLength(1);
    expect(JSON.parse(exit.stderr.trim())).toEqual({
      error: { code: "missing-llm-model", message: "PANEL_LLM_MODEL é obrigatório quando PANEL_LLM_PROVIDER=openai." },
    });
  });

  it("should exit with code 1 and invalid-llm-provider for an unknown provider", async () => {
    const profile = fresh();
    server = spawnPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ PANEL_LLM_PROVIDER: "grok" }),
    });

    const exit = await server.exited;

    expect(exit.code).toBe(1);
    expect(JSON.parse(exit.stderr.trim())).toEqual({ error: { code: "invalid-llm-provider", message: expect.any(String) } });
  });

  it("should emit RUN_ERROR missing-llm-credentials for the default provider without an API key", async () => {
    const profile = fresh();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv(),
    });
    const windowId = await bootstrapWindow(server.port());

    const events = typed(await postAgui(server.port(), [{ id: "m1", role: "user", content: "olá" }], windowId));

    expect(events[0]).toMatchObject({ type: "RUN_STARTED" });
    expect(events.at(-1)).toEqual({ type: "RUN_ERROR", message: expect.any(String), code: "missing-llm-credentials" });
  });

  it("should emit RUN_ERROR missing-llm-credentials for openai with a model but without an API key", async () => {
    const profile = fresh();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ PANEL_LLM_PROVIDER: "openai", PANEL_LLM_MODEL: "gpt-test" }),
    });
    const windowId = await bootstrapWindow(server.port());

    const events = typed(await postAgui(server.port(), [{ id: "m1", role: "user", content: "olá" }], windowId));

    expect(events.at(-1)).toEqual({ type: "RUN_ERROR", message: expect.any(String), code: "missing-llm-credentials" });
  });

  it("should run the scripted tool calls through the dispatcher and emit STATE_SNAPSHOT", async () => {
    const profile = fresh();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ PANEL_LLM_PROVIDER: "scripted", PANEL_LLM_SCRIPT: scriptFile(profile, HIGHLIGHT_SCRIPT) }),
    });
    const windowId = await bootstrapWindow(server.port());

    const events = typed(await postAgui(server.port(), [{ id: "m1", role: "user", content: "destaque" }], windowId));

    const types = events.map((event) => event.type);
    expect(types[0]).toBe("RUN_STARTED");
    expect(types.at(-1)).toBe("RUN_FINISHED");
    expect(types.every((type) => AGUI_EVENT_TYPES.includes(String(type)))).toBe(true);
    expect(events.filter((event) => event.type === "TOOL_CALL_START").map((event) => event.toolCallName)).toEqual(["highlight_items"]);
    const snapshots = events.filter((event) => event.type === "STATE_SNAPSHOT").map((event) => event.snapshot);
    expect(snapshots.length).toBeGreaterThan(0);
    expect(snapshots.at(-1)).toMatchObject({
      state: { version: 2, lastActor: "embedded-agent", highlightedIds: ["checks.dirty-timeout"], highlightReason: "Check bloqueante" },
    });
    const text = events
      .filter((event) => event.type === "TEXT_MESSAGE_CONTENT")
      .map((event) => String(event.delta))
      .join("");
    expect(text).toBe(HIGHLIGHT_SCRIPT.text);
    expect(server.logs("agui_run")).toEqual([expect.objectContaining({ provider: "scripted", toolCalls: 1, ok: true })]);
  });

  it("should refuse a script that calls a tool outside the catalog before any tool runs", async () => {
    const profile = fresh();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({
        PANEL_LLM_PROVIDER: "scripted",
        PANEL_LLM_SCRIPT: scriptFile(profile, { toolCalls: [{ name: "shell", args: { command: "ls" } }], text: "never" }),
      }),
    });
    const windowId = await bootstrapWindow(server.port());
    const events = openEvents(server.port(), undefined, { windowId });
    try {
      await events.nextNamed("snapshot");

      const run = typed(await postAgui(server.port(), [{ id: "m1", role: "user", content: "rode um comando" }], windowId));

      expect(run[0]).toMatchObject({ type: "RUN_STARTED" });
      expect(run.at(-1)).toEqual({ type: "RUN_ERROR", message: expect.any(String), code: "invalid-llm-script" });
      expect(await events.idle(500, ["pending"])).toBeUndefined();
      expect(events.received.map((event) => event.event).filter((name) => name !== "pending")).toEqual(["snapshot"]);
      expect(await getHealth(server.port()).then((health) => health.json())).toMatchObject({ version: 1 });
    } finally {
      events.close();
    }
  });

  it("should emit RUN_ERROR invalid-llm-script when the script file is missing", async () => {
    const profile = fresh();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ PANEL_LLM_PROVIDER: "scripted", PANEL_LLM_SCRIPT: path.join(profile.root, "no-such-script.json") }),
    });
    const windowId = await bootstrapWindow(server.port());

    const events = typed(await postAgui(server.port(), [{ id: "m1", role: "user", content: "olá" }], windowId));

    expect(events.at(-1)).toEqual({ type: "RUN_ERROR", message: expect.any(String), code: "invalid-llm-script" });
  });

  it.each([
    ["is missing text", { toolCalls: [{ name: "highlight_items", args: { ids: ["checks.dirty-timeout"] } }] }],
    ["is missing toolCalls", { text: "hello" }],
    ["has a tool call missing args", { toolCalls: [{ name: "highlight_items" }], text: "hello" }],
    ["has a tool call with non-object args", { toolCalls: [{ name: "highlight_items", args: "bad" }], text: "hello" }],
  ])("should emit RUN_ERROR invalid-llm-script before any tool call when the script %s", async (_label, badScript) => {
    const profile = fresh();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ PANEL_LLM_PROVIDER: "scripted", PANEL_LLM_SCRIPT: scriptFile(profile, badScript) }),
    });
    const windowId = await bootstrapWindow(server.port());
    const events = openEvents(server.port(), undefined, { windowId });
    try {
      await events.nextNamed("snapshot");

      const run = typed(await postAgui(server.port(), [{ id: "m1", role: "user", content: "olá" }], windowId));

      expect(run.at(-1)).toEqual({ type: "RUN_ERROR", message: expect.any(String), code: "invalid-llm-script" });
      expect(await events.idle(300, ["pending"])).toBeUndefined();
      expect(events.received.map((event) => event.event).filter((name) => name !== "pending")).toEqual(["snapshot"]);
      expect(await getHealth(server.port()).then((health) => health.json())).toMatchObject({ version: 1 });
    } finally {
      events.close();
    }
  });
});

describe("AG-UI window routing, pre-stream errors, and run recency", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess | undefined;

  afterEach(async () => {
    await server?.kill();
    server = undefined;
  });

  it("should reject missing, empty, repeated, or unknown window headers before streaming", async () => {
    const profile = fresh();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ PANEL_LLM_PROVIDER: "scripted", PANEL_LLM_SCRIPT: scriptFile(profile, HIGHLIGHT_SCRIPT) }),
    });
    const port = server.port();
    const body = JSON.stringify({ threadId: "agui-guard", messages: [{ id: "m1", role: "user", content: "destaque" }] });

    const missing = await request(port, "/api/agui", { method: "POST", headers: jsonHeaders(), body });
    const empty = await request(port, "/api/agui", { method: "POST", headers: jsonHeaders({ "x-panel-window": "   " }), body });
    const repeated = await request(port, "/api/agui", {
      method: "POST",
      headers: jsonHeaders({ "x-panel-window": ["win-1", "win-2"] }),
      body,
    });
    const unknown = await request(port, "/api/agui", { method: "POST", headers: jsonHeaders({ "x-panel-window": "missing-win" }), body });

    for (const res of [missing, empty, repeated]) {
      expect(res.status).toBe(400);
      expect(String(res.headers["content-type"])).toContain("application/json");
      expect(res.json()).toEqual({ error: { code: "invalid-input", message: "Invalid window request" } });
    }
    expect(unknown.status).toBe(404);
    expect(String(unknown.headers["content-type"])).toContain("application/json");
    expect(unknown.json()).toEqual({ error: { code: "window-not-found", message: "Window not found" } });
    expect(server.logs("agui_run")).toEqual([]);
  });

  it("should route AG-UI tools and SSE to the calling window, isolate other windows, and update MCP recency", async () => {
    const profile = fresh();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ PANEL_LLM_PROVIDER: "scripted", PANEL_LLM_SCRIPT: scriptFile(profile, HIGHLIGHT_SCRIPT) }),
    });
    const port = server.port();
    const first = await bootstrapWindow(port);
    const second = await bootstrapWindow(port);

    expect((await postAction(port, "open_item", { id: "checks.aligned-check" }, "ui", first)).status).toBe(200);
    expect((await postAction(port, "open_item", { id: "checks.aligned-check" }, "ui", second)).status).toBe(200);

    const firstStream = openEvents(port, undefined, { windowId: first });
    const secondStream = openEvents(port, undefined, { windowId: second });
    try {
      await firstStream.nextNamed("snapshot");
      const secondBefore = JSON.parse((await secondStream.nextNamed("snapshot")).data) as { state: Record<string, unknown> };

      const run = typed(await postAgui(port, [{ id: "m1", role: "user", content: "destaque" }], first));

      const firstChanged = JSON.parse((await firstStream.nextNamed("state_changed")).data) as {
        windowId: string;
        state: { lastActor: string; highlightedIds: string[]; highlightReason: string };
      };
      expect(firstChanged.windowId).toBe(first);
      expect(firstChanged.state).toMatchObject({
        lastActor: "embedded-agent",
        highlightedIds: ["checks.dirty-timeout"],
        highlightReason: "Check bloqueante",
      });

      const snapshotEvent = run.filter((event) => event.type === "STATE_SNAPSHOT").at(-1);
      expect(snapshotEvent?.snapshot).toMatchObject({
        windowId: first,
        state: {
          lastActor: "embedded-agent",
          highlightedIds: ["checks.dirty-timeout"],
          highlightReason: "Check bloqueante",
        },
        config: { items: expect.any(Array) },
      });

      expect(await secondStream.idle(200, ["pending"])).toBeUndefined();
      expect(((await getState(port, { windowId: second })).json() as { state: Record<string, unknown> }).state).toEqual(secondBefore.state);

      const mcp = await callTool(port, "filter_items", { guidelineKind: "business" });
      expect(mcp.status).toBe(200);
      expect(toolResult(mcp).isError).toBe(false);
      const afterMcp = JSON.parse((await firstStream.nextNamed("state_changed")).data) as {
        windowId: string;
        state: { lastActor: string; filter: { guidelineKind: string | null } };
      };
      expect(afterMcp.windowId).toBe(first);
      expect(afterMcp.state).toMatchObject({ lastActor: "mcp", filter: { guidelineKind: "business" } });
      expect(await secondStream.idle(200, ["pending"])).toBeUndefined();
    } finally {
      firstStream.close();
      secondStream.close();
    }
  });
});
