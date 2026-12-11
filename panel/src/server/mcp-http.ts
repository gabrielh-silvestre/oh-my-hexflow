import type http from "node:http";
import { handleMcpPostSdk } from "./mcp-server.ts";

export { requestGuard as mcpGuard } from "./http-guard.ts";

export async function handleMcpPost(
  ctx: import("./app-context.ts").AppContext,
  req: http.IncomingMessage,
  res: http.ServerResponse,
): Promise<void> {
  await handleMcpPostSdk(ctx, req, res);
}