import type http from "node:http";

function parseLocalHost(
  host: string,
): { name: "127.0.0.1" | "localhost"; port: number } | null {
  const match = host.match(/^(127\.0\.0\.1|localhost):(\d+)$/);
  if (!match) return null;
  return {
    name: match[1] as "127.0.0.1" | "localhost",
    port: Number.parseInt(match[2]!, 10),
  };
}

export function requestGuard(
  req: http.IncomingMessage,
  port: number,
): { ok: true } | { ok: false; status: number; body: unknown } {
  const host = req.headers.host ?? "";
  const parsed = parseLocalHost(host);
  if (!parsed) {
    return { ok: false, status: 403, body: { error: "forbidden host" } };
  }
  if (port > 0 && parsed.port !== port) {
    return { ok: false, status: 403, body: { error: "forbidden host" } };
  }
  const origin = req.headers.origin;
  if (origin !== undefined) {
    if (origin === "null") {
      return { ok: false, status: 403, body: { error: "forbidden origin" } };
    }
    const originMatch = origin.match(/^http:\/\/(127\.0\.0\.1|localhost):(\d+)$/);
    if (!originMatch) {
      return { ok: false, status: 403, body: { error: "forbidden origin" } };
    }
    if (port > 0 && Number.parseInt(originMatch[2]!, 10) !== port) {
      return { ok: false, status: 403, body: { error: "forbidden origin" } };
    }
  }
  return { ok: true };
}

export function readJsonBody(
  req: http.IncomingMessage,
  emptyFallback: unknown = {},
): Promise<unknown> {
  return new Promise((resolve, reject) => {
    const chunks: Buffer[] = [];
    req.on("data", (c) => chunks.push(c));
    req.on("end", () => {
      const raw = Buffer.concat(chunks).toString("utf8");
      if (!raw.trim()) {
        resolve(emptyFallback);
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

export function requiresJsonBody(req: http.IncomingMessage): boolean {
  const raw = req.headers["content-type"] ?? "";
  const type = raw.split(";")[0]?.trim().toLowerCase() ?? "";
  return type === "application/json";
}