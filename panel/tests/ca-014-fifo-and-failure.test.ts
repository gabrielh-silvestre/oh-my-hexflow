import fs from "node:fs";
import path from "node:path";
import { beforeAll, afterAll, describe, expect, it } from "vitest";
import { useProfile } from "./helpers/profile.ts";
import { openItem } from "./helpers/actions.ts";
import {
  callTool,
  getHealth,
  isolatedEnv,
  openEvents,
  panelArgs,
  postAction,
  postAgui,
  startPanel,
  toolResult,
  type EventStream,
  type PanelProcess,
} from "./helpers/panel.ts";
import type { Envelope } from "./helpers/actions.ts";

function envelopeOf(event: { data: string }): Envelope {
  return JSON.parse(event.data) as Envelope;
}

describe("CA-014 shared state, FIFO queue and failure preservation", () => {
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
    const events = openEvents(port);
    try {
      const base = envelopeOf(await events.nextNamed("snapshot")).state.version;

      const fromUi = await postAction(port, "open_item", { id: "checks.aligned-check" }, "ui");
      const first = envelopeOf(await events.nextNamed("state_changed")).state;
      const fromMcp = await callTool(port, "open_timeline", { id: "checks.retired-check" });
      const second = envelopeOf(await events.nextNamed("state_changed")).state;
      await postAgui(port, [{ id: "m1", role: "user", content: "highlight" }]);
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
      expect(await getHealth(port).then((health) => health.json())).toMatchObject({ version: base + 3 });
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
});

async function readSnapshot(port: number): Promise<Envelope> {
  const events: EventStream = openEvents(port);
  try {
    return envelopeOf(await events.nextNamed("snapshot"));
  } finally {
    events.close();
  }
}
