import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { StreamableHTTPServerTransport } from "@modelcontextprotocol/sdk/server/streamableHttp.js";
import { InitializeRequestSchema } from "@modelcontextprotocol/sdk/types.js";
import type http from "node:http";
import * as z from "zod/v4";
import type { AppContext } from "./app-context.ts";
import { dispatchAction, flushActionBroadcast } from "./dispatcher.ts";

const optionalString = z.string().optional();
const optionalBool = z.boolean().optional();
const optionalNullableString = z.union([z.string(), z.null()]).optional();

const filterShape = {
  type: z
    .enum(["all", "check", "guideline", "native", "workflow"])
    .optional(),
  origin: z.enum(["all", "file", "db-only", "file-only"]).optional(),
  alignment: z.enum(["all", "aligned", "misaligned"]).optional(),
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
    const actionResult = (await dispatchAction(
      ctx,
      name,
      "mcp",
      args,
    )) as Record<string, unknown>;
    if (!("error" in actionResult)) {
      flushActionBroadcast(ctx);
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

function readBody(req: http.IncomingMessage): Promise<unknown> {
  return new Promise((resolve, reject) => {
    const chunks: Buffer[] = [];
    req.on("data", (c) => chunks.push(c));
    req.on("end", () => {
      const raw = Buffer.concat(chunks).toString("utf8");
      if (!raw.trim()) {
        resolve(undefined);
        return;
      }
      try {
        resolve(JSON.parse(raw));
      } catch (e) {
        reject(e);
      }
    });
  });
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

  const parsedBody = await readBody(req);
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