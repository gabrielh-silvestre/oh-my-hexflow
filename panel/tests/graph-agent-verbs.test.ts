import fs from "node:fs";
import path from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { omhl } from "../fixtures/omhl.ts";
import {
  callTool,
  getState,
  isolatedEnv,
  mcpCall,
  openEvents,
  panelArgs,
  postAgui,
  request,
  startPanel,
  type JsonResponse,
  type PanelProcess,
  type SseEvent,
} from "./helpers/panel.ts";
import { useProfile } from "./helpers/profile.ts";

const MCP_CATALOG = [
  "list_items",
  "filter_items",
  "open_item",
  "list_misaligned",
  "open_timeline",
  "highlight_items",
];

const GRAPH_VERBS = [
  "filter_graph",
  "select_node",
  "open_trail",
  "open_revisions",
  "zoom_back",
  "highlight_nodes",
];

function typed(events: SseEvent[]): Array<Record<string, unknown>> {
  return events.map((event) => JSON.parse(event.data) as Record<string, unknown>);
}

async function bootstrapWindow(port: number): Promise<string> {
  const response = await getState(port, { bootstrap: true });
  expect(response.status).toBe(200);
  return (response.json() as { windowId: string }).windowId;
}

function mcpToolsOf(response: JsonResponse): string[] {
  const result = (response.json() as { result: { tools: Array<{ name: string }> } }).result;
  return result.tools.map((tool) => tool.name);
}

describe("Embedded-agent graph verbs and MCP scope", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess;
  let port: number;

  beforeAll(async () => {
    const profile = fresh();
    omhl(["append"], {
      projectDir: profile.projectDir,
      dbPath: profile.dbPath,
      input: JSON.stringify({
        items: [
          {
            body: {
              kind: "node",
              id: "work-items.w-agent",
              type: "work-item",
              data: { title: "Agent verbs WI", status: "open" },
            },
          },
        ],
      }),
    });
    omhl(["append"], {
      projectDir: profile.projectDir,
      dbPath: profile.dbPath,
      input: JSON.stringify({
        items: [
          {
            body: {
              kind: "node",
              id: "premises.p-agent",
              type: "premise",
              data: {
                text: "Premise for agent graph verbs",
                status: "assumed",
                work_item: "work-items.w-agent",
              },
            },
          },
        ],
      }),
    });

    const scriptPath = path.join(profile.root, "graph-verbs-script.json");
    fs.writeFileSync(
      scriptPath,
      JSON.stringify({
        toolCalls: [
          { name: "filter_graph", args: { liveness: ["live", "retired"], includeRetiredRelations: true } },
          { name: "select_node", args: { id: "guidelines.arch-rule" } },
          { name: "open_trail", args: { id: "work-items.w-agent" } },
          { name: "open_revisions", args: { id: "guidelines.arch-rule" } },
          { name: "zoom_back", args: {} },
          { name: "highlight_nodes", args: { ids: ["premises.p-agent"], reason: "Agent focus" } },
        ],
        text: "Updated graph view for the active window.",
      }),
    );

    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ PANEL_LLM_PROVIDER: "scripted", PANEL_LLM_SCRIPT: scriptPath }),
    });
    port = server.port();
  });

  afterAll(async () => {
    await server?.kill();
  });

  it("should route all six graph verbs strictly to the calling windowId", async () => {
    const windowA = await bootstrapWindow(port);
    const windowB = await bootstrapWindow(port);

    const streamA = openEvents(port, undefined, { windowId: windowA });
    const streamB = openEvents(port, undefined, { windowId: windowB });
    try {
      await streamA.nextNamed("snapshot");
      await streamB.nextNamed("snapshot");
      const windowBBefore = (await getState(port, { windowId: windowB })).json() as { state: Record<string, unknown> };
      const graphBBefore = (
        await request(port, "/api/graph", { headers: { "x-panel-window": windowB } })
      ).json() as Record<string, unknown>;

      const events = typed(await postAgui(port, [{ id: "m1", role: "user", content: "inspect graph" }], windowA));

      expect(events[0]).toMatchObject({ type: "RUN_STARTED" });
      expect(events.at(-1), JSON.stringify(events.at(-1))).toMatchObject({ type: "RUN_FINISHED" });
      expect(events.filter((event) => event.type === "TOOL_CALL_START").map((event) => event.toolCallName)).toEqual(
        GRAPH_VERBS,
      );

      const changedA = JSON.parse((await streamA.nextNamed("state_changed")).data) as {
        windowId: string;
        state: { lastActor: string };
      };
      expect(changedA.windowId).toBe(windowA);
      expect(changedA.state.lastActor).toBe("embedded-agent");

      const windowAAfter = (await getState(port, { windowId: windowA })).json() as {
        state: Record<string, unknown>;
      };
      expect(windowAAfter.state).toMatchObject({
        lastActor: "embedded-agent",
        selectedId: "guidelines.arch-rule",
        highlightedIds: ["premises.p-agent"],
        highlightReason: "Agent focus",
      });

      const graphAAfter = (
        await request(port, "/api/graph", { headers: { "x-panel-window": windowA } })
      ).json() as {
        selectedId: string | null;
        filter: { liveness: string[]; includeRetiredRelations: boolean };
      };
      expect(graphAAfter.selectedId).toBe("guidelines.arch-rule");
      expect(graphAAfter.filter.liveness).toEqual(["live", "retired"]);
      expect(graphAAfter.filter.includeRetiredRelations).toBe(true);

      expect(await streamB.idle(200, ["pending"])).toBeUndefined();
      const windowBAfter = (await getState(port, { windowId: windowB })).json() as { state: Record<string, unknown> };
      const graphBAfter = (
        await request(port, "/api/graph", { headers: { "x-panel-window": windowB } })
      ).json() as Record<string, unknown>;
      expect(windowBAfter.state).toEqual(windowBBefore.state);
      expect(graphBAfter).toEqual(graphBBefore);
    } finally {
      streamA.close();
      streamB.close();
    }
  });

  it("should expose zero graph tools on the MCP server", async () => {
    const listRes = await mcpCall(port, { jsonrpc: "2.0", id: 1, method: "tools/list" });

    expect(listRes.status).toBe(200);
    const toolNames = mcpToolsOf(listRes);
    expect(toolNames).toEqual(MCP_CATALOG);
    for (const verb of GRAPH_VERBS) {
      expect(toolNames).not.toContain(verb);
    }

    const callRes = await callTool(port, "select_node", { id: "guidelines.arch-rule" });
    expect(callRes.status).toBe(200);
    const body = callRes.json() as { error?: unknown; result?: { isError?: boolean } };
    expect(Boolean(body.error) || body.result?.isError === true).toBe(true);
  });
});
