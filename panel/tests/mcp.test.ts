import { beforeAll, afterAll, afterEach, describe, expect, it } from "vitest";
import { useProfile } from "./helpers/profile.ts";
import type { Envelope } from "./helpers/actions.ts";
import {
  MCP_PROTOCOL_VERSION,
  callTool,
  getHealth,
  getState,
  isolatedEnv,
  mcpCall,
  openEvents,
  panelArgs,
  postAction,
  request,
  startPanel,
  toolResult,
  type JsonResponse,
  type PanelProcess,
} from "./helpers/panel.ts";

const CATALOG = ["list_items", "filter_items", "open_item", "list_misaligned", "open_timeline", "highlight_items"];

type ToolSchema = { name: string; inputSchema: { properties: Record<string, { enum?: string[] }>; required?: string[] } };

type Headers = Record<string, string | undefined>;

function resultOf(response: JsonResponse): Record<string, unknown> {
  return (response.json() as { result: Record<string, unknown> }).result;
}

function schemaOf(response: JsonResponse): Record<string, ToolSchema["inputSchema"]> {
  const tools = resultOf(response).tools as ToolSchema[];
  return Object.fromEntries(tools.map((tool) => [tool.name, tool.inputSchema]));
}

async function versionOf(port: number): Promise<number> {
  const health = (await getHealth(port).then((response) => response.json())) as { version: number };
  return health.version;
}

const INITIALIZE = {
  jsonrpc: "2.0",
  id: 1,
  method: "initialize",
  params: { protocolVersion: "2025-11-25", capabilities: {}, clientInfo: { name: "panel-tests", version: "0.0.0" } },
};

describe("MCP Streamable HTTP and Origin/Host guard", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess;
  let port: number;

  beforeAll(async () => {
    const profile = fresh();
    server = await startPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), env: isolatedEnv() });
    port = server.port();
  });

  afterAll(async () => {
    await server?.kill();
  });

  it("should answer initialize with the 2025-11-25 protocol, the tools capability and no session id", async () => {
    const response = await mcpCall(port, INITIALIZE);

    expect(response.status).toBe(200);
    expect(String(response.headers["content-type"])).toMatch(/^application\/json/);
    expect(response.headers).not.toHaveProperty("mcp-session-id");
    expect(resultOf(response).protocolVersion).toBe("2025-11-25");
    expect(typeof (resultOf(response).capabilities as { tools: unknown }).tools).toBe("object");
    expect(resultOf(response).serverInfo).toMatchObject({ name: "omhl-panel", version: "0.1.0" });
  });

  it("should answer notifications/initialized with 202 and an empty body", async () => {
    const response = await mcpCall(port, { jsonrpc: "2.0", method: "notifications/initialized" });

    expect(response.status).toBe(202);
    expect(response.text).toBe("");
  });

  it("should list exactly the six catalog actions", async () => {
    const response = await mcpCall(port, { jsonrpc: "2.0", id: 2, method: "tools/list" });

    expect(response.status).toBe(200);
    const schemas = schemaOf(response);
    expect(Object.keys(schemas)).toEqual(CATALOG);
    expect(Object.keys(schemas.list_items!.properties).sort()).toEqual(
      ["alignment", "blockingOnly", "event", "guidelineKind", "origin", "search", "type"].sort(),
    );
    expect(Object.keys(schemas.filter_items!.properties).sort()).toEqual([...Object.keys(schemas.list_items!.properties), "reset"].sort());
    expect(schemas.list_items!.properties.type!.enum).toEqual(["all", "check", "guideline", "native", "workflow"]);
    expect(schemas.list_items!.properties.origin!.enum).toEqual(["all", "file", "db-only", "file-only"]);
    expect(schemas.list_items!.properties.alignment!.enum).toEqual(["all", "aligned", "misaligned"]);
    expect(schemas.open_item).toMatchObject({ required: ["id"] });
    expect(Object.keys(schemas.open_item!.properties)).toEqual(["id"]);
    expect(schemas.list_misaligned!.properties).toEqual({});
    expect(schemas.open_timeline).toMatchObject({ required: ["id"] });
    expect(Object.keys(schemas.open_timeline!.properties)).toEqual(["id"]);
    expect(schemas.highlight_items).toMatchObject({ required: ["ids"] });
    expect(Object.keys(schemas.highlight_items!.properties).sort()).toEqual(["ids", "reason"]);
  });

  it("should broadcast state_changed over SSE when a tool is called", async () => {
    const boot = (await getState(port, { bootstrap: true })).json() as { windowId: string };
    const events = openEvents(port, undefined, { windowId: boot.windowId });
    try {
      const before = (JSON.parse((await events.nextNamed("snapshot")).data) as Envelope).state;

      const response = await callTool(port, "filter_items", { guidelineKind: "business" });

      const changed = (JSON.parse((await events.nextNamed("state_changed")).data) as Envelope).state;
      expect(response.status).toBe(200);
      expect(toolResult(response).isError).toBe(false);
      expect(changed).toMatchObject({
        version: before.version + 1,
        lastActor: "mcp",
        activeView: "config",
        filter: { guidelineKind: "business" },
      });
      expect(JSON.parse(String(toolResult(response).text))).toMatchObject({
        filter: { guidelineKind: "business" },
        stateVersion: changed.version,
      });
    } finally {
      events.close();
    }
  });

  it.each([
    ["without Accept", { accept: undefined }],
    ["with only application/json", { accept: "application/json" }],
    ["with only text/event-stream", { accept: "text/event-stream" }],
  ])("should return 406 for a POST %s", async (_case, headers: Headers) => {
    const response = await mcpCall(port, INITIALIZE, { headers });

    expect(response.status).toBe(406);
  });

  it("should return 400 for an unsupported MCP-Protocol-Version", async () => {
    const response = await mcpCall(port, INITIALIZE, { headers: { "mcp-protocol-version": "2024-11-05" } });

    expect(response.status).toBe(400);
  });

  it.each(["GET", "DELETE"])("should return 405 for %s /mcp", async (method) => {
    const response = await mcpCall(port, undefined, { method });

    expect(response.status).toBe(405);
  });

  it.each([
    ["without Origin", (_port: number): Headers => ({})],
    ["with the same origin on 127.0.0.1", (port: number): Headers => ({ origin: `http://127.0.0.1:${port}` })],
    ["with the same origin on localhost", (port: number): Headers => ({ host: `localhost:${port}`, origin: `http://localhost:${port}` })],
  ])("should accept a POST %s", async (_case, headersOf: (port: number) => Headers) => {
    const response = await mcpCall(port, INITIALIZE, { headers: headersOf(port) });

    expect(response.status).toBe(200);
    expect(resultOf(response).protocolVersion).toBe("2025-11-25");
  });

  it.each([
    ["Origin: null", (_port: number): Headers => ({ origin: "null" })],
    ["an Origin on another port", (port: number): Headers => ({ origin: `http://127.0.0.1:${port + 1}` })],
    ["an external Origin", (_port: number): Headers => ({ origin: "https://evil.example" })],
    ["a foreign Host", (_port: number): Headers => ({ host: "panel.example:443" })],
  ])("should return 403 before dispatch for %s", async (_case, headersOf: (port: number) => Headers) => {
    const before = await versionOf(port);

    const response = await callTool(port, "highlight_items", { ids: ["checks.aligned-check"] }, headersOf(port));

    expect(response.status).toBe(403);
    expect(await versionOf(port)).toBe(before);
  });

  describe("on every route", () => {
    const ROUTES: Array<[method: string, path: string]> = [
      ["GET", "/api/state"],
      ["POST", "/api/actions/list_items"],
      ["GET", "/api/events"],
      ["POST", "/api/agui"],
      ["GET", "/health"],
      ["GET", "/"],
      ["GET", "/assets/guard-probe.js"],
    ];
    const REQUESTS: Record<string, string | undefined> = {
      "POST /api/actions/list_items": JSON.stringify({ actor: "test", params: {} }),
      "POST /api/agui": JSON.stringify({ messages: [{ id: "m1", role: "user", content: "olá" }] }),
    };
    const rejectedHeaders: Array<[description: string, headersOf: (port: number) => Headers]> = [
      ["a foreign Host", (): Headers => ({ host: "panel.example:443" })],
      ["Origin: null", (): Headers => ({ origin: "null" })],
      ["an Origin on another port", (port: number): Headers => ({ origin: `http://127.0.0.1:${port + 1}` })],
      ["an external Origin", (): Headers => ({ origin: "https://evil.example" })],
    ];

    const REJECTED = rejectedHeaders.flatMap(
      ([description, headersOf]) => ROUTES.map(([method, path]) => [description, method, path, headersOf] as const),
    );

    const send = (port: number, [method, path]: [string, string], headers: Headers = {}): Promise<JsonResponse> =>
      request(port, path, { method, headers: { "content-type": "application/json", ...headers }, body: REQUESTS[`${method} ${path}`] });

    it.each(REJECTED)("should return 403 for %s on %s %s", async (_description, method, path, headersOf) => {
      const before = await versionOf(port);

      const response = await send(port, [method, path], headersOf(port));

      expect(response.status).toBe(403);
      expect(await versionOf(port)).toBe(before);
    });

    it.each([
      ["/api/actions/list_items", JSON.stringify({ actor: "test", params: {} })],
      ["/api/agui", JSON.stringify({ messages: [{ id: "m1", role: "user", content: "olá" }] })],
      ["/mcp", JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list" })],
    ])("should return 415 for a POST %s without Content-Type: application/json and run nothing", async (path, body) => {
      const before = await versionOf(port);
      const headers = { accept: "application/json, text/event-stream", "mcp-protocol-version": MCP_PROTOCOL_VERSION };

      const missing = await request(port, path, { method: "POST", headers, body });
      const other = await request(port, path, { method: "POST", headers: { ...headers, "content-type": "text/plain" }, body });

      expect([missing.status, other.status]).toEqual([415, 415]);
      expect(await versionOf(port)).toBe(before);
    });
  });
});

describe("MCP window routing and no-window refusal", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess | undefined;

  afterEach(async () => {
    await server?.kill();
    server = undefined;
  });

  it("should return no-window before bootstrap, route to the most recent owner-used window, and leave legacy state unchanged", async () => {
    const profile = fresh();
    server = await startPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), env: isolatedEnv() });
    const port = server.port();

    const legacyBefore = ((await getState(port)).json() as Envelope).state;

    const init = await mcpCall(port, INITIALIZE);
    const list = await mcpCall(port, { jsonrpc: "2.0", id: 2, method: "tools/list" });
    expect(init.status).toBe(200);
    expect(list.status).toBe(200);

    const noWindow = await callTool(port, "filter_items", { guidelineKind: "business" });
    expect(noWindow.status).toBe(200);
    expect(String(noWindow.headers["content-type"])).toMatch(/^application\/json/);
    expect(noWindow.json()).toMatchObject({
      jsonrpc: "2.0",
      id: 2,
      result: {
        isError: true,
        content: [{ type: "text", text: expect.any(String) }],
      },
    });
    expect(JSON.parse(String(toolResult(noWindow).text))).toEqual({
      error: { code: "no-window", message: "No active panel window" },
    });
    expect(((await getState(port)).json() as Envelope).state).toEqual(legacyBefore);

    const first = (await getState(port, { bootstrap: true })).json() as { windowId: string };
    const second = (await getState(port, { bootstrap: true })).json() as { windowId: string };
    expect((await postAction(port, "open_item", { id: "checks.aligned-check" }, "ui", second.windowId)).status).toBe(200);
    expect((await postAction(port, "open_item", { id: "checks.dirty-timeout" }, "ui", first.windowId)).status).toBe(200);

    const secondStream = openEvents(port, undefined, { windowId: second.windowId });
    try {
      const secondBefore = (JSON.parse((await secondStream.nextNamed("snapshot")).data) as Envelope).state;

      expect((await getState(port, { windowId: second.windowId })).status).toBe(200);
      expect((await postAction(port, "filter_items", { search: "aligned" }, "test", second.windowId)).status).toBe(200);
      const afterSynthetic = (JSON.parse((await secondStream.nextNamed("state_changed")).data) as Envelope).state;

      const filtered = await callTool(port, "filter_items", { guidelineKind: "business" });
      expect(filtered.status).toBe(200);
      expect(toolResult(filtered).isError).toBe(false);
      expect(await secondStream.idle(200)).toBeUndefined();

      const overridden = await callTool(port, "open_item", { id: "guidelines.arch-rule" }, { "x-panel-window": second.windowId });
      expect(overridden.status).toBe(200);
      expect(toolResult(overridden).isError).toBe(false);
      expect(await secondStream.idle(200)).toBeUndefined();
      expect(((await getState(port, { windowId: second.windowId })).json() as Envelope).state).toEqual(afterSynthetic);
      expect(secondBefore.selectedId).toBe("checks.aligned-check");

      const firstStream = openEvents(port, undefined, { windowId: first.windowId });
      try {
        const reconnected = (JSON.parse((await firstStream.nextNamed("snapshot")).data) as Envelope).state;
        expect(reconnected).toMatchObject({
          lastActor: "mcp",
          selectedId: "guidelines.arch-rule",
          filter: { guidelineKind: "business" },
        });
      } finally {
        firstStream.close();
      }

      const legacyAfter = ((await getState(port)).json() as Envelope).state;
      expect({
        version: legacyAfter.version,
        filter: legacyAfter.filter,
        selectedId: legacyAfter.selectedId,
      }).toEqual({
        version: legacyBefore.version,
        filter: legacyBefore.filter,
        selectedId: legacyBefore.selectedId,
      });
    } finally {
      secondStream.close();
    }
  });
});
