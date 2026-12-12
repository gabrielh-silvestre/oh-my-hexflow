import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import type { AppContext } from "./app-context.ts";
import { snapshotEnvelope } from "./app-context.ts";
import { dispatchAction, flushActionBroadcast } from "./dispatcher.ts";
import { handleMcpPostSdk } from "./mcp-server.ts";
import { handleAgui } from "./agui.ts";
import { canonicalPath } from "./path-canonical.ts";
import { readJsonBody, requestGuard, requiresJsonBody } from "./http-guard.ts";
const serverDir = path.dirname(fileURLToPath(import.meta.url));
const panelDir = path.resolve(serverDir, "../..");
const distDir = path.join(panelDir, "dist");
const distIndex = path.join(distDir, "index.html");
const distRootCanonical = (): string => canonicalPath(distDir);

function distContentType(filePath: string): string {
  const ext = path.extname(filePath).toLowerCase();
  switch (ext) {
    case ".js":
    case ".mjs":
      return "text/javascript";
    case ".css":
      return "text/css";
    case ".svg":
      return "image/svg+xml";
    case ".html":
      return "text/html; charset=utf-8";
    case ".json":
      return "application/json";
    case ".woff":
      return "font/woff";
    case ".woff2":
      return "font/woff2";
    case ".png":
      return "image/png";
    case ".ico":
      return "image/x-icon";
    case ".map":
      return "application/json";
    default:
      return "application/octet-stream";
  }
}

function serveDistFile(
  pathname: string,
  method: string,
  res: http.ServerResponse,
): boolean {
  if (pathname === "/" || pathname === "") {
    return false;
  }
  const relative = pathname.replace(/^\/+/, "");
  const filePath = path.resolve(distDir, relative);
  const distRoot = distRootCanonical();
  const fileCanon = canonicalPath(filePath);
  if (fileCanon !== distRoot && !fileCanon.startsWith(distRoot + path.sep)) {
    res.writeHead(404);
    res.end();
    return true;
  }
  let stat: fs.Stats;
  try {
    stat = fs.lstatSync(filePath);
    if (stat.isSymbolicLink()) {
      stat = fs.statSync(filePath);
    }
  } catch {
    res.writeHead(404);
    res.end();
    return true;
  }
  if (!stat.isFile()) {
    res.writeHead(404);
    res.end();
    return true;
  }
  const contentType = distContentType(filePath);
  res.writeHead(200, {
    "Content-Type": contentType,
    ...(method === "HEAD" ? { "Content-Length": String(stat.size) } : {}),
  });
  if (method === "HEAD") {
    res.end();
  } else {
    res.end(fs.readFileSync(filePath));
  }
  return true;
}

function sendJson(res: http.ServerResponse, status: number, body: unknown): void {
  res.writeHead(status, { "Content-Type": "application/json" });
  res.end(JSON.stringify(body));
}

export function createHttpServer(ctx: AppContext): http.Server {
  return http.createServer(async (req, res) => {
    try {
      const url = new URL(req.url ?? "/", `http://${req.headers.host ?? "127.0.0.1"}`);
      const pathname = url.pathname;
      const guard = requestGuard(req, ctx.effectivePort);
      if (!guard.ok) {
        sendJson(res, guard.status, guard.body);
        return;
      }

      if (req.method === "POST" && !requiresJsonBody(req)) {
        sendJson(res, 415, {
          error: { code: "unsupported-media-type", message: "Content-Type must be application/json" },
        });
        return;
      }

      if (pathname === "/health" && req.method === "GET") {
        sendJson(res, 200, {
          ok: true,
          tenant: ctx.paths.tenant,
          version: ctx.state.version,
          dbPath: ctx.paths.effectiveDbPath,
          dbStatus: ctx.dbStatus,
        });
        return;
      }

      if (pathname === "/api/state" && req.method === "GET") {
        const prevDbStatus = ctx.dbStatus;
        await ctx.refresh();
        if (prevDbStatus !== ctx.dbStatus) {
          const dbMsg = `event: db_status\ndata: ${JSON.stringify({ dbStatus: ctx.dbStatus })}\n\n`;
          for (const send of ctx.sseClients) {
            send(dbMsg);
          }
        }
        sendJson(res, 200, snapshotEnvelope(ctx));
        return;
      }

      if (pathname.startsWith("/api/actions/") && req.method === "POST") {
        const name = pathname.slice("/api/actions/".length);
        const body = (await readJsonBody(req)) as Record<string, unknown>;
        const actor = body.actor;
        if (actor !== "ui" && actor !== "test") {
          sendJson(res, 400, {
            error: {
              code: "invalid-input",
              message: "actor must be ui or test",
              details: { actor },
            },
          });
          return;
        }
        const dispatched = await dispatchAction(
          ctx,
          name,
          actor,
          body.params === undefined ? {} : body.params,
        );
        const result = dispatched.result;
        if ("error" in result) {
          const code = (result.error as { code: string }).code;
          const status =
            code === "invalid-input"
              ? 400
              : code === "item-not-found"
                ? 404
                : code === "history-unavailable"
                  ? 400
                  : code === "unknown-action"
                    ? 404
                    : 400;
          sendJson(res, status, result);
          return;
        }
        sendJson(res, 200, result);
        flushActionBroadcast(dispatched.emitBroadcast);
        return;
      }

      if (pathname === "/api/events" && req.method === "GET") {
        res.writeHead(200, {
          "Content-Type": "text/event-stream",
          "Cache-Control": "no-cache",
          Connection: "keep-alive",
        });
        const snap = snapshotEnvelope(ctx);
        res.write(`event: snapshot\ndata: ${JSON.stringify(snap)}\n\n`);
        const send = (chunk: string) => {
          try {
            res.write(chunk);
          } catch {
            ctx.sseClients.delete(send);
          }
        };
        ctx.sseClients.add(send);
        req.on("close", () => ctx.sseClients.delete(send));
        return;
      }

      if (pathname === "/api/agui" && req.method === "POST") {
        const body = await readJsonBody(req);
        await handleAgui(ctx, req, res, body);
        return;
      }

      if (pathname === "/mcp") {
        if (req.method === "GET" || req.method === "DELETE") {
          res.writeHead(405);
          res.end();
          return;
        }
        if (req.method === "POST") {
          await handleMcpPostSdk(ctx, req, res);
          return;
        }
      }

      if (
        (req.method === "GET" || req.method === "HEAD") &&
        serveDistFile(pathname, req.method, res)
      ) {
        return;
      }

      if (pathname === "/" && req.method === "GET") {
        if (!fs.existsSync(distIndex)) {
          sendJson(res, 503, {
            error: { code: "spa-not-built", message: "SPA not built" },
          });
          return;
        }
        const distRoot = distRootCanonical();
        const indexCanon = canonicalPath(distIndex);
        if (
          indexCanon !== distRoot &&
          !indexCanon.startsWith(distRoot + path.sep)
        ) {
          res.writeHead(404);
          res.end();
          return;
        }
        let stat: fs.Stats;
        try {
          stat = fs.lstatSync(distIndex);
          if (stat.isSymbolicLink()) {
            stat = fs.statSync(distIndex);
          }
        } catch {
          res.writeHead(404);
          res.end();
          return;
        }
        if (!stat.isFile()) {
          res.writeHead(404);
          res.end();
          return;
        }
        const html = fs.readFileSync(distIndex, "utf8");
        res.writeHead(200, { "Content-Type": "text/html" });
        res.end(html);
        return;
      }

      res.writeHead(404);
      res.end();
    } catch (e) {
      sendJson(res, 500, { error: { code: "internal", message: String(e) } });
    }
  });
}