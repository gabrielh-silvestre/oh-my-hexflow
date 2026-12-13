import type http from "node:http";

export const WINDOW_INVALID = {
  error: { code: "invalid-input", message: "Invalid window request" },
} as const;

export const WINDOW_NOT_FOUND = {
  error: { code: "window-not-found", message: "Window not found" },
} as const;

function headerValues(raw: string | string[] | undefined): string[] {
  if (raw === undefined) return [];
  const parts = Array.isArray(raw) ? raw : [raw];
  return parts.flatMap((v) => v.split(",").map((s) => s.trim()));
}

export function readPanelWindowHeader(
  req: http.IncomingMessage,
): { ok: true; value: string | null } | { ok: false; body: typeof WINDOW_INVALID } {
  const values = headerValues(req.headers["x-panel-window"]);
  if (values.length === 0) return { ok: true, value: null };
  if (values.length > 1 || values[0] === "") {
    return { ok: false, body: WINDOW_INVALID };
  }
  return { ok: true, value: values[0]! };
}

export function readBootstrapFlags(
  url: URL,
): | { ok: true; bootstrap: boolean; clone: boolean }
  | { ok: false; body: typeof WINDOW_INVALID } {
  const bootstrapKeys = url.searchParams.getAll("bootstrap");
  const cloneKeys = url.searchParams.getAll("clone");
  if (bootstrapKeys.length > 1 || cloneKeys.length > 1) {
    return { ok: false, body: WINDOW_INVALID };
  }
  const bootstrapRaw = bootstrapKeys[0];
  const cloneRaw = cloneKeys[0];
  if (bootstrapRaw !== undefined && bootstrapRaw !== "1") {
    return { ok: false, body: WINDOW_INVALID };
  }
  if (cloneRaw !== undefined && cloneRaw !== "1") {
    return { ok: false, body: WINDOW_INVALID };
  }
  const bootstrap = bootstrapRaw === "1";
  const clone = cloneRaw === "1";
  if (clone && !bootstrap) {
    return { ok: false, body: WINDOW_INVALID };
  }
  return { ok: true, bootstrap, clone };
}

export function readSseWindowQuery(
  url: URL,
): { ok: true; value: string | null } | { ok: false; body: typeof WINDOW_INVALID } {
  const keys = url.searchParams.getAll("window");
  if (keys.length === 0) return { ok: true, value: null };
  if (keys.length > 1 || keys[0] === "") {
    return { ok: false, body: WINDOW_INVALID };
  }
  return { ok: true, value: keys[0]! };
}

export function cloneWithoutSource(
  bootstrap: boolean,
  clone: boolean,
  windowHeader: string | null,
): boolean {
  return clone && bootstrap && !windowHeader;
}