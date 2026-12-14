import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import type { AppContext } from "./app-context.ts";
import {
  addressedSnapshotEnvelope,
  dispatchAddressedAction,
  ensureWindowSseSet,
  legacySnapshotEnvelope,
  passiveTimelineEnvelope,
} from "./app-context.ts";
import { dispatchAction, flushActionBroadcast } from "./dispatcher.ts";
import { handleMcpPostSdk } from "./mcp-server.ts";
import { handleAgui } from "./agui.ts";
import { handleGraphHttp } from "./routes-graph.ts";
import { handleRequestHttp } from "./routes-requests.ts";
import { canonicalPath } from "./path-canonical.ts";
import { readJsonBody, requestGuard, requiresJsonBody } from "./http-guard.ts";
import {
  cloneWithoutSource,
  readBootstrapFlags,
  readPanelWindowHeader,
  readSseWindowQuery,
  WINDOW_INVALID,
  WINDOW_NOT_FOUND,
} from "./window-request.ts";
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

function sendActionResult(
  res: http.ServerResponse,
  dispatched: Awaited<ReturnType<typeof dispatchAction>>,
): void {
  const result = dispatched.result;
  if ("error" in result) {
    const code = (result.error as { code: string }).code;
    const status =
      code === "invalid-input"
        ? 400
        : code === "item-not-found" ||
            code === "not-in-snapshot" ||
            code === "not-found"
          ? 404
          : code === "history-unavailable"
            ? 400
            : code === "draft-incomplete"
            ? 422
            : code === "unknown-action"
              ? 404
              : 400;
    sendJson(res, status, result);
    return;
  }
  sendJson(res, 200, result);
  flushActionBroadcast(dispatched.emitBroadcast);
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
          error: {
            code: "unsupported-media-type",
            message: "Content-Type must be application/json",
          },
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
        const flags = readBootstrapFlags(url);
        if (!flags.ok) {
          sendJson(res, 400, flags.body);
          return;
        }
        const header = readPanelWindowHeader(req);
        if (!header.ok) {
          sendJson(res, 400, header.body);
          return;
        }
        const { bootstrap, clone } = flags;
        const windowHeader = header.value;
        if (cloneWithoutSource(bootstrap, clone, windowHeader)) {
          sendJson(res, 400, WINDOW_INVALID);
          return;
        }
        if (!bootstrap && !windowHeader) {
          sendJson(res, 200, legacySnapshotEnvelope(ctx));
          return;
        }
        if (bootstrap) {
          if (clone && windowHeader) {
            const cloned = ctx.windowRegistry.bootstrap(ctx.publication, {
              tenant: ctx.paths.tenant,
              windowId: windowHeader,
              clone: true,
            });
            ctx.releaseUnreferenced();
            if (!cloned) {
              sendJson(res, 404, WINDOW_NOT_FOUND);
              return;
            }
            sendJson(res, 200, addressedSnapshotEnvelope(cloned));
            return;
          }
          const win = ctx.windowRegistry.bootstrap(ctx.publication, {
            tenant: ctx.paths.tenant,
            windowId: windowHeader ?? undefined,
            clone: false,
          });
          ctx.releaseUnreferenced();
          sendJson(res, 200, addressedSnapshotEnvelope(win!));
          return;
        }
        const win = ctx.windowRegistry.get(windowHeader!);
        ctx.releaseUnreferenced();
        if (!win) {
          sendJson(res, 404, WINDOW_NOT_FOUND);
          return;
        }
        sendJson(res, 200, addressedSnapshotEnvelope(win));
        return;
      }

      if (pathname.startsWith("/api/actions/") && req.method === "POST") {
        const name = pathname.slice("/api/actions/".length);
        const header = readPanelWindowHeader(req);
        if (!header.ok) {
          sendJson(res, 400, header.body);
          return;
        }
        let addressedWin = null;
        if (header.value !== null) {
          const win = ctx.windowRegistry.get(header.value);
          ctx.releaseUnreferenced();
          if (!win) {
            sendJson(res, 404, WINDOW_NOT_FOUND);
            return;
          }
          addressedWin = win;
        }
        const body = (await readJsonBody(req)) as Record<string, unknown>;
        const actor = body.actor;
        if (
          actor !== "ui" &&
          actor !== "test" &&
          actor !== "embedded-agent" &&
          actor !== "mcp"
        ) {
          sendJson(res, 400, {
            error: {
              code: "invalid-input",
              message: "actor must be ui, test, embedded-agent, or mcp",
              details: { actor },
            },
          });
          return;
        }
        if (addressedWin && actor === "ui" && name !== "refresh") {
          ctx.windowRegistry.markOwnerUse(addressedWin.windowId);
        }
        if (name === "refresh" || name === "set_live_mode") {
          if (!addressedWin) {
            sendJson(res, 400, { error: { code: "invalid-input", message: "Invalid window request" } });
            return;
          }
          const params = body.params === undefined ? {} : body.params;
          if (!params || typeof params !== "object" || Array.isArray(params)) {
            sendJson(res, 400, { error: { code: "invalid-input", message: `Invalid ${name} params` } });
            return;
          }
          const values = params as Record<string, unknown>;
          if (name === "set_live_mode") {
            if (Object.keys(values).length !== 1 || typeof values.liveMode !== "boolean") {
              sendJson(res, 400, { error: { code: "invalid-input", message: "Invalid set_live_mode params" } });
              return;
            }
            addressedWin.navigation.liveMode = values.liveMode;
            addressedWin.navigation.version += 1;
            addressedWin.navigation.lastActor = actor;
            addressedWin.navigation.updatedAt = new Date().toISOString();
            const envelope = addressedSnapshotEnvelope(addressedWin);
            const clients = ensureWindowSseSet(ctx, addressedWin.windowId);
            const message = `event: state_changed\ndata: ${JSON.stringify(envelope)}\n\n`;
            for (const send of clients) send(message);
            sendJson(res, 200, { liveMode: values.liveMode, stateVersion: addressedWin.navigation.version });
            return;
          }
          if (Object.keys(values).some((key) => key !== "automatic") || (values.automatic !== undefined && typeof values.automatic !== "boolean")) {
            sendJson(res, 400, { error: { code: "invalid-input", message: "Invalid refresh params" } });
            return;
          }
          const automatic = values.automatic === true;
          if (automatic && !addressedWin.navigation.liveMode) {
            sendJson(res, 400, { error: { code: "invalid-input", message: "Automatic refresh requires live mode" } });
            return;
          }
          if (!automatic && actor === "ui") ctx.windowRegistry.markOwnerUse(addressedWin.windowId);
          const result = await ctx.runRefresh(addressedWin, automatic);
          if (!result.ok) {
            sendJson(res, 503, { error: { code: result.code, message: "Refresh failed" } });
            return;
          }
          sendJson(res, 200, result.envelope);
          return;
        }
        const dispatched = addressedWin
          ? await dispatchAddressedAction(
              ctx,
              addressedWin,
              name,
              actor,
              body.params === undefined ? {} : body.params,
            )
          : await dispatchAction(
              ctx,
              name,
              actor,
              body.params === undefined ? {} : body.params,
            );
        sendActionResult(res, dispatched);
        return;
      }

      if (pathname === "/api/timeline" && req.method === "GET") {
        const header = readPanelWindowHeader(req);
        if (!header.ok) {
          sendJson(res, 400, header.body);
          return;
        }
        if (header.value === null) {
          sendJson(res, 400, WINDOW_INVALID);
          return;
        }
        const win = ctx.windowRegistry.get(header.value);
        ctx.releaseUnreferenced();
        if (!win) {
          sendJson(res, 404, WINDOW_NOT_FOUND);
          return;
        }
        sendJson(res, 200, passiveTimelineEnvelope(win));
        return;
      }

      if (pathname === "/api/events" && req.method === "GET") {
        const windowQuery = readSseWindowQuery(url);
        if (!windowQuery.ok) {
          sendJson(res, 400, windowQuery.body);
          return;
        }
        if (windowQuery.value === null) {
          res.writeHead(200, {
            "Content-Type": "text/event-stream",
            "Cache-Control": "no-cache",
            Connection: "keep-alive",
          });
          const snap = legacySnapshotEnvelope(ctx);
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
        const win = ctx.windowRegistry.get(windowQuery.value);
        ctx.releaseUnreferenced();
        if (!win) {
          sendJson(res, 404, WINDOW_NOT_FOUND);
          return;
        }
        res.writeHead(200, {
          "Content-Type": "text/event-stream",
          "Cache-Control": "no-cache",
          Connection: "keep-alive",
        });
        const snap = addressedSnapshotEnvelope(win);
        res.write(`event: snapshot\ndata: ${JSON.stringify(snap)}\n\n`);
        const clients = ensureWindowSseSet(ctx, win.windowId);
        const send = (chunk: string) => {
          try {
            res.write(chunk);
          } catch {
            clients.delete(send);
          }
        };
        clients.add(send);
        ctx.writePendingSse(win, send);
        req.on("close", () => clients.delete(send));
        return;
      }

      if (pathname === "/api/agui" && req.method === "POST") {
        const header = readPanelWindowHeader(req);
        if (!header.ok) {
          sendJson(res, 400, header.body);
          return;
        }
        if (header.value === null) {
          sendJson(res, 400, WINDOW_INVALID);
          return;
        }
        const aguiWin = ctx.windowRegistry.get(header.value);
        ctx.releaseUnreferenced();
        if (!aguiWin) {
          sendJson(res, 404, WINDOW_NOT_FOUND);
          return;
        }
        ctx.windowRegistry.markOwnerUse(header.value);
        const body = await readJsonBody(req);
        await handleAgui(ctx, aguiWin, req, res, body);
        return;
      }

      if (
        handleGraphHttp(
          req,
          res,
          ctx,
          pathname,
          req.method ?? "GET",
        )
      ) {
        return;
      }

      if (
        handleRequestHttp(
          req,
          res,
          ctx,
          pathname,
          req.method ?? "GET",
        )
      ) {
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
