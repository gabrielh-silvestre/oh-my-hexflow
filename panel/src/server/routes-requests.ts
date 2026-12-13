import type http from "node:http";
import type { AppContext } from "./app-context.ts";
import type { Actor, DispatchResult, PanelRuntime } from "./dispatcher.ts";

const REQUEST_ACTIONS = new Set([
  "summarize_item",
  "preview_change_request",
  "note_change_request",
  "run_change_request",
  "mark_stalled_failed",
]);

export function isRequestAction(name: string): boolean {
  return REQUEST_ACTIONS.has(name);
}

function requestsNotReady(
  detail: string,
): { error: { code: string; message: string } } {
  return {
    error: {
      code: "not-implemented",
      message: `Change-request routes are not implemented yet (${detail})`,
    },
  };
}

export async function dispatchRequestAction(
  _runtime: PanelRuntime,
  name: string,
  _actor: Actor,
  _params: Record<string, unknown>,
): Promise<DispatchResult> {
  if (!isRequestAction(name)) {
    return {
      result: {
        error: { code: "unknown-action", message: `Unknown action: ${name}` },
      },
    };
  }
  return { result: requestsNotReady(name) };
}

function sendJson(res: http.ServerResponse, status: number, body: unknown): void {
  res.writeHead(status, { "Content-Type": "application/json" });
  res.end(JSON.stringify(body));
}

export function handleRequestHttp(
  _req: http.IncomingMessage,
  res: http.ServerResponse,
  _ctx: AppContext,
  pathname: string,
  method: string,
): boolean {
  if (method === "GET" && pathname.startsWith("/api/change-requests")) {
    sendJson(res, 501, requestsNotReady(pathname));
    return true;
  }
  return false;
}