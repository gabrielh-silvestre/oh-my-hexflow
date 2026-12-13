import fs from "node:fs";
import path from "node:path";
import { beforeAll, afterAll, describe, expect, it } from "vitest";
import { useProfile } from "./helpers/profile.ts";
import { openItem } from "./helpers/actions.ts";
import {
  callTool,
  getHealth,
  getState,
  isolatedEnv,
  mcpCall,
  openEvents,
  panelArgs,
  postAction,
  postAgui,
  request,
  sendTogether,
  startPanel,
  toolResult,
  type EventStream,
  type JsonResponse,
  type PanelProcess,
  type SseEvent,
  type WireRequest,
  type WireResponse,
} from "./helpers/panel.ts";
import type { Envelope } from "./helpers/actions.ts";

function envelopeOf(event: { data: string }): Envelope {
  return JSON.parse(event.data) as Envelope;
}

describe("Shared action state, FIFO execution, and failed actions", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess;
  let port: number;

  beforeAll(async () => {
    const profile = fresh();
    const script = path.join(profile.root, "agent-script.json");
    fs.writeFileSync(
      script,
      JSON.stringify({
        toolCalls: [{ name: "highlight_items", args: { ids: ["checks.dirty-timeout"], reason: "fifo" } }],
        text: "Highlighted.",
      }),
    );
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ PANEL_LLM_PROVIDER: "scripted", PANEL_LLM_SCRIPT: script }),
    });
    port = server.port();
  });

  afterAll(async () => {
    await server?.kill();
  });

  it("should run actions from REST, MCP and the embedded agent in order, each bumping the version by one and naming its actor", async () => {
    const win = ((await getState(port, { bootstrap: true })).json() as { windowId: string }).windowId;
    const events = openEvents(port, undefined, { windowId: win });
    try {
      const base = envelopeOf(await events.nextNamed("snapshot")).state.version;

      const fromUi = await postAction(port, "open_item", { id: "checks.aligned-check" }, "ui", win);
      const first = envelopeOf(await events.nextNamed("state_changed")).state;
      const fromMcp = await callTool(port, "open_timeline", { id: "checks.retired-check" });
      const second = envelopeOf(await events.nextNamed("state_changed")).state;
      await postAgui(port, [{ id: "m1", role: "user", content: "highlight" }], win);
      const third = envelopeOf(await events.nextNamed("state_changed")).state;

      expect(fromUi.status).toBe(200);
      expect(fromMcp.status).toBe(200);
      expect(toolResult(fromMcp).isError).toBe(false);
      expect([first, second, third].map((state) => [state.version, state.lastActor])).toEqual([
        [base + 1, "ui"],
        [base + 2, "mcp"],
        [base + 3, "embedded-agent"],
      ]);
      expect(first).toMatchObject({ selectedId: "checks.aligned-check", activeView: "config" });
      expect(second).toMatchObject({ selectedId: "checks.retired-check", activeView: "timeline" });
      expect(third).toMatchObject({ highlightedIds: ["checks.dirty-timeout"], highlightReason: "fifo" });
      expect(await events.idle(500)).toBeUndefined();
      expect(events.received.filter((event) => event.event === "state_changed")).toHaveLength(3);
      expect(((await getState(port, { windowId: win })).json() as Envelope).state).toMatchObject({ version: base + 3 });
    } finally {
      events.close();
    }
  });

  it("should leave the version and the state untouched and emit no state_changed when an action fails", async () => {
    const events = openEvents(port);
    try {
      const before = envelopeOf(await events.nextNamed("snapshot")).state;

      const response = await openItem(port, "checks.no-such-check");

      expect(response.status).toBe(404);
      expect(response.json()).toEqual({ error: { code: "item-not-found", message: expect.any(String) } });
      expect(await events.idle(500)).toBeUndefined();
      expect(events.received.map((event) => event.event)).toEqual(["snapshot"]);
      expect(await getHealth(port).then((health) => health.json())).toMatchObject({ version: before.version });
      expect((await readSnapshot(port)).state).toEqual(before);
    } finally {
      events.close();
    }
  });

  it("should keep a failing action in the middle of pending ones from changing the version order or the state", async () => {
    const events = openEvents(port);
    try {
      const base = envelopeOf(await events.nextNamed("snapshot")).state.version;

      const [first, failed, second] = await sendTogether(port, [
        actionWire("open_item", { id: "checks.aligned-check" }),
        actionWire("open_item", { id: "checks.no-such-check" }),
        actionWire("open_item", { id: "checks.dirty-timeout" }),
      ]);

      const firstChange = envelopeOf(await events.nextNamed("state_changed")).state;
      const secondChange = envelopeOf(await events.nextNamed("state_changed")).state;

      expect(failed.status).toBe(404);
      expect(failed.json()).toEqual({ error: { code: "item-not-found", message: expect.any(String) } });
      expect([first, second].map((response) => stateVersionOf(response))).toEqual([base + 1, base + 2]);
      expect([firstChange, secondChange].map((state) => [state.version, state.lastActor])).toEqual([
        [base + 1, "ui"],
        [base + 2, "ui"],
      ]);
      expect(firstChange).toMatchObject({ selectedId: "checks.aligned-check" });
      expect(secondChange).toEqual({ ...firstChange, version: base + 2, updatedAt: expect.any(String), selectedId: "checks.dirty-timeout" });
      expect(await events.idle(500)).toBeUndefined();
      expect(events.received.filter((event) => event.event === "state_changed")).toHaveLength(2);
      expect(await getHealth(port).then((health) => health.json())).toMatchObject({ version: base + 2 });
    } finally {
      events.close();
    }
  });

  it("should give actions of REST, MCP and the embedded agent pending at the same time one consecutive version each, with their own actor", async () => {
    const win = ((await getState(port, { bootstrap: true })).json() as { windowId: string }).windowId;
    expect((await postAction(port, "filter_items", { reset: true }, "ui", win)).status).toBe(200);
    const events = openEvents(port, undefined, { windowId: win });
    try {
      const base = envelopeOf(await events.nextNamed("snapshot")).state.version;

      const [agentRun, fromMcp, [first, second]] = await Promise.all([
        postAgui(port, [{ id: "m1", role: "user", content: "destaque" }], win),
        callTool(port, "open_timeline", { id: "checks.retired-check" }),
        sendTogether(port, [
          actionWire("open_item", { id: "checks.aligned-check" }, win),
          actionWire("open_item", { id: "checks.dirty-timeout" }, win),
        ]),
      ]);

      const traces = [
        { version: stateVersionOf(first), effect: { lastActor: "ui", selectedId: "checks.aligned-check" } },
        { version: stateVersionOf(second), effect: { lastActor: "ui", selectedId: "checks.dirty-timeout" } },
        { version: mcpStateVersion(fromMcp), effect: { lastActor: "mcp", selectedId: "checks.retired-check", activeView: "timeline" } },
        { version: agentSnapshotOf(agentRun).state.version, effect: { lastActor: "embedded-agent", highlightedIds: ["checks.dirty-timeout"], highlightReason: "fifo" } },
      ].toSorted((left, right) => left.version - right.version);

      const states: Array<Envelope["state"]> = [];
      for (let i = 0; i < 4; i += 1) {
        states.push(envelopeOf(await events.nextNamed("state_changed")).state);
      }

      expect(traces.map((trace) => trace.version)).toEqual([base + 1, base + 2, base + 3, base + 4]);
      expect(states.map((state) => [state.version, state.lastActor])).toEqual(traces.map(({ version, effect }) => [version, effect.lastActor]));
      for (const [index, trace] of traces.entries()) expect(states[index]).toMatchObject(trace.effect);
      expect(await events.idle(500, ["pending"])).toBeUndefined();
      expect(events.received.filter((event) => event.event === "state_changed")).toHaveLength(4);
      expect(((await getState(port, { windowId: win })).json() as Envelope).state).toMatchObject({ version: base + 4 });
    } finally {
      events.close();
    }
  });

  it("should bind each queued action's SSE state_changed broadcast to its own committed state and version", async () => {
    const events = openEvents(port);
    try {
      const base = envelopeOf(await events.nextNamed("snapshot")).state.version;

      const [first, second, third] = await sendTogether(port, [
        actionWire("open_item", { id: "checks.aligned-check" }),
        actionWire("open_timeline", { id: "checks.retired-check" }),
        actionWire("open_item", { id: "checks.dirty-timeout" }),
      ]);
      const changes = await Promise.all([0, 1, 2].map(async () => envelopeOf(await events.nextNamed("state_changed")).state));

      expect([first, second, third].map((response) => stateVersionOf(response))).toEqual([base + 1, base + 2, base + 3]);
      expect(changes.map((state) => [state.version, state.selectedId, state.activeView])).toEqual([
        [base + 1, "checks.aligned-check", "config"],
        [base + 2, "checks.retired-check", "timeline"],
        [base + 3, "checks.dirty-timeout", "config"],
      ]);
      expect(await events.idle(300)).toBeUndefined();
    } finally {
      events.close();
    }
  });

  it.each([[false], [[]], [null], ["x"]] as const)(
    "should reject non-object params %j on REST with invalid-input and no version change",
    async (badParams) => {
      const events = openEvents(port);
      try {
        const before = envelopeOf(await events.nextNamed("snapshot")).state.version;

        const rest = await request(port, "/api/actions/open_item", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ actor: "ui", params: badParams }),
        });

        expect(rest.status).toBe(400);
        expect(rest.json()).toMatchObject({ error: { code: "invalid-input", message: expect.any(String) } });
        expect(await events.idle(300)).toBeUndefined();
        expect(await getHealth(port).then((health) => health.json())).toMatchObject({ version: before });
      } finally {
        events.close();
      }
    },
  );

  it.each([[false], [[]], [null], ["x"]] as const)(
    "should reject non-object params %j on MCP with an isError tool result and no version change",
    async (badParams) => {
      const events = openEvents(port);
      try {
        const before = envelopeOf(await events.nextNamed("snapshot")).state.version;

        const mcp = await mcpCall(port, {
          jsonrpc: "2.0",
          id: 99,
          method: "tools/call",
          params: { name: "open_item", arguments: badParams },
        });

        expect(mcp.status).toBe(200);
        expect(mcp.json(), `MCP body: ${mcp.text}`).not.toHaveProperty("error");
        expect(toolResult(mcp).isError, `MCP body: ${mcp.text}`).toBe(true);
        expect(typeof toolResult(mcp).text).toBe("string");
        expect(String(toolResult(mcp).text).trim()).not.toBe("");
        expect(await events.idle(300)).toBeUndefined();
        expect(await getHealth(port).then((health) => health.json())).toMatchObject({ version: before });
      } finally {
        events.close();
      }
    },
  );

  it.each([[false], [[]], [null], ["x"]] as const)(
    "should reject non-object params %j on AG-UI with invalid-llm-script and no version change",
    async (badParams) => {
      const profile = fresh();
      const badScript = path.join(profile.root, "bad-params-script.json");
      fs.writeFileSync(
        badScript,
        JSON.stringify({
          toolCalls: [{ name: "open_item", args: badParams }],
          text: "never",
        }),
      );
      const aguiServer = await startPanel({
        args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
        env: isolatedEnv({ PANEL_LLM_PROVIDER: "scripted", PANEL_LLM_SCRIPT: badScript }),
      });
      const win = ((await getState(aguiServer.port(), { bootstrap: true })).json() as { windowId: string }).windowId;
      const events = openEvents(aguiServer.port(), undefined, { windowId: win });
      try {
        await events.nextNamed("snapshot");

        const aguiEvents = (await postAgui(aguiServer.port(), [{ id: "m1", role: "user", content: "open" }], win)).map(
          (event) => JSON.parse(event.data) as Record<string, unknown>,
        );

        expect(aguiEvents.at(-1), `AG-UI last event: ${JSON.stringify(aguiEvents.at(-1))}`).toMatchObject({
          type: "RUN_ERROR",
          code: "invalid-llm-script",
        });
        expect(await events.idle(300, ["pending"])).toBeUndefined();
        expect(((await getState(aguiServer.port(), { windowId: win })).json() as Envelope).state).toMatchObject({ version: 1 });
      } finally {
        events.close();
        await aguiServer.kill();
      }
    },
  );
});

function actionWire(name: string, params: Record<string, unknown>, windowId?: string): WireRequest {
  return {
    method: "POST",
    path: `/api/actions/${name}`,
    headers: windowId === undefined ? undefined : { "x-panel-window": windowId },
    body: JSON.stringify({ actor: "ui", params }),
  };
}

function stateVersionOf(response: WireResponse): number {
  return (response.json() as { stateVersion: number }).stateVersion;
}

function mcpStateVersion(response: JsonResponse): number {
  return (JSON.parse(String(toolResult(response).text)) as { stateVersion: number }).stateVersion;
}

function agentSnapshotOf(events: SseEvent[]): Envelope {
  // The run also relays the state changes of other actors, so the agent's own action is told by its actor.
  const own = events
    .map((event) => JSON.parse(event.data) as { type: string; snapshot?: Envelope })
    .filter((event) => event.type === "STATE_SNAPSHOT" && event.snapshot?.state.lastActor === "embedded-agent")
    .map((event) => event.snapshot!);
  if (own.length !== 1) throw new Error(`the agent run emitted ${own.length} snapshots of its own action`);
  return own[0]!;
}

async function readSnapshot(port: number): Promise<Envelope> {
  const events: EventStream = openEvents(port);
  try {
    return envelopeOf(await events.nextNamed("snapshot"));
  } finally {
    events.close();
  }
}
