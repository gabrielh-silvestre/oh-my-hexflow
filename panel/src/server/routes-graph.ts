import type http from "node:http";
import type { AppContext } from "./app-context.ts";
import type { Actor, DispatchResult, PanelRuntime } from "./dispatcher.ts";

const GRAPH_ACTIONS = new Set([
  "open_trail",
  "open_revisions",
  "zoom_back",
  "filter_graph",
  "select_node",
  "highlight_nodes",
]);

export function isGraphAction(name: string): boolean {
  return GRAPH_ACTIONS.has(name);
}

function graphNotReady(
  detail: string,
): { error: { code: string; message: string } } {
  return {
    error: {
      code: "not-implemented",
      message: `Graph routes are not implemented yet (${detail})`,
    },
  };
}

export async function dispatchGraphAction(
  _runtime: PanelRuntime,
  name: string,
  _actor: Actor,
  _params: Record<string, unknown>,
): Promise<DispatchResult> {
  if (!isGraphAction(name)) {
    return {
      result: {
        error: { code: "unknown-action", message: `Unknown action: ${name}` },
      },
    };
  }
  return { result: graphNotReady(name) };
}

function sendJson(res: http.ServerResponse, status: number, body: unknown): void {
  res.writeHead(status, { "Content-Type": "application/json" });
  res.end(JSON.stringify(body));
}

export function handleGraphHttp(
  req: http.IncomingMessage,
  res: http.ServerResponse,
  _ctx: AppContext,
  pathname: string,
  method: string,
): boolean {
  if (method === "GET" && pathname === "/api/window/trail") {
    sendJson(res, 501, graphNotReady("trail"));
    return true;
  }
  if (pathname.startsWith("/api/graph")) {
    sendJson(res, 501, graphNotReady(pathname));
    return true;
  }
  return false;
}