import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { StreamableHTTPServerTransport } from "@modelcontextprotocol/sdk/server/streamableHttp.js";
import { InitializeRequestSchema } from "@modelcontextprotocol/sdk/types.js";
import type http from "node:http";
import * as z from "zod/v4";
import type { AppContext } from "./app-context.ts";
import { dispatchAction, flushActionBroadcast } from "./dispatcher.ts";
import { readJsonBody } from "./http-guard.ts";
import { FILTER_INPUT_PROPERTIES } from "./mcp-tools.ts";

const optionalString = z.string().optional();
const optionalBool = z.boolean().optional();
const optionalNullableString = z.union([z.string(), z.null()]).optional();

const filterShape = {
  type: z.enum(FILTER_INPUT_PROPERTIES.type.enum).optional(),
  origin: z.enum(FILTER_INPUT_PROPERTIES.origin.enum).optional(),
  alignment: z.enum(FILTER_INPUT_PROPERTIES.alignment.enum).optional(),
  search: optionalString,
  blockingOnly: optionalBool,
  event: optionalNullableString,
  guidelineKind: z.enum(["business", "architecture"]).nullable().optional(),
};

function toolResultFromAction(actionResult: Record<string, unknown>) {
  const isError = "error" in actionResult;
  return {
    content: [{ type: "text" as const, text: JSON.stringify(actionResult) }],
    isError,
  };
}

export function createMcpServer(ctx: AppContext): McpServer {
  const server = new McpServer(
    { name: "omhl-panel", version: "0.1.0" },
    { capabilities: { tools: {} } },
  );

  const run = async (
    name: string,
    args: Record<string, unknown>,
  ): Promise<ReturnType<typeof toolResultFromAction>> => {
    const dispatched = await dispatchAction(ctx, name, "mcp", args);
    const actionResult = dispatched.result as Record<string, unknown>;
    if (!("error" in actionResult)) {
      flushActionBroadcast(dispatched.emitBroadcast);
    }
    return toolResultFromAction(actionResult);
  };

  server.registerTool(
    "list_items",
    { description: "List items", inputSchema: filterShape },
    async (args) => run("list_items", args as Record<string, unknown>),
  );
  server.registerTool(
    "filter_items",
    {
      description: "Filter items",
      inputSchema: { ...filterShape, reset: optionalBool },
    },
    async (args) => run("filter_items", args as Record<string, unknown>),
  );
  server.registerTool(
    "open_item",
    {
      description: "Open one item",
      inputSchema: { id: z.string() },
    },
    async (args) => run("open_item", args as Record<string, unknown>),
  );
  server.registerTool(
    "list_misaligned",
    { description: "List misaligned items", inputSchema: {} },
    async () => run("list_misaligned", {}),
  );
  server.registerTool(
    "open_timeline",
    {
      description: "Open timeline",
      inputSchema: { id: z.string() },
    },
    async (args) => run("open_timeline", args as Record<string, unknown>),
  );
  server.registerTool(
    "highlight_items",
    {
      description: "Highlight items",
      inputSchema: {
        ids: z.array(z.string()),
        reason: optionalString,
      },
    },
    async (args) => run("highlight_items", args as Record<string, unknown>),
  );

  return server;
}

export async function handleMcpPostSdk(
  ctx: AppContext,
  req: http.IncomingMessage,
  res: http.ServerResponse,
): Promise<void> {
  const accept = req.headers.accept ?? "";
  if (
    !accept.includes("application/json") ||
    !accept.includes("text/event-stream")
  ) {
    res.writeHead(406);
    res.end();
    return;
  }
  const proto = req.headers["mcp-protocol-version"];
  if (proto !== undefined && proto !== "2025-11-25") {
    res.writeHead(400);
    res.end();
    return;
  }

  const parsedBody = await readJsonBody(req, undefined);
  const server = createMcpServer(ctx);
  const transport = new StreamableHTTPServerTransport({
    sessionIdGenerator: undefined,
    enableJsonResponse: true,
  });

  server.server.setRequestHandler(InitializeRequestSchema, async () => ({
    protocolVersion: "2025-11-25",
    capabilities: { tools: {} },
    serverInfo: { name: "omhl-panel", version: "0.1.0" },
  }));

  await server.connect(transport);
  await transport.handleRequest(req, res, parsedBody);

  res.on("close", () => {
    void transport.close();
    void server.close();
  });
}