import type http from "node:http";
import { handleMcpPostSdk } from "./mcp-server.ts";

export function mcpGuard(
  req: http.IncomingMessage,
  port: number,
): { ok: true } | { ok: false; status: number; body: unknown } {
  const host = req.headers.host ?? "";
  const validHost =
    host === `127.0.0.1:${port}` || host === `localhost:${port}`;
  if (!validHost) {
    return { ok: false, status: 403, body: { error: "forbidden host" } };
  }
  const origin = req.headers.origin;
  if (origin !== undefined) {
    if (origin === "null") {
      return { ok: false, status: 403, body: { error: "forbidden origin" } };
    }
    const valid =
      origin === `http://127.0.0.1:${port}` ||
      origin === `http://localhost:${port}`;
    if (!valid) {
      return { ok: false, status: 403, body: { error: "forbidden origin" } };
    }
  }
  return { ok: true };
}

export async function handleMcpPost(
  ctx: import("./app-context.ts").AppContext,
  req: http.IncomingMessage,
  res: http.ServerResponse,
): Promise<void> {
  await handleMcpPostSdk(ctx, req, res);
}