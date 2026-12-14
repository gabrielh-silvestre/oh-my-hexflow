import { spawn, type ChildProcess } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { OMHL_BIN } from "../../fixtures/omhl.ts";
import { PANEL_DIR } from "./paths.ts";

export type PanelArgs = { projectDir?: string; dbPath?: string; port?: number | string };

export function panelArgs(args: PanelArgs): string[] {
  const flat: string[] = [];
  if (args.projectDir !== undefined) flat.push("--project-dir", args.projectDir);
  if (args.dbPath !== undefined) flat.push("--db", args.dbPath);
  if (args.port !== undefined) flat.push("--port", String(args.port));
  return flat;
}

// A fake HOME keeps the server away from the owner's ~/.local/share/omhl/omhl.db even on a wrong fallback.
export function isolatedEnv(extra: Record<string, string | undefined> = {}): NodeJS.ProcessEnv {
  const fakeHome = fs.mkdtempSync(path.join(os.tmpdir(), "omhl-panel-home-"));
  fs.rmdirSync(fakeHome);
  const env: NodeJS.ProcessEnv = { PATH: process.env.PATH, HOME: fakeHome, OMHL_BIN, ...extra };
  for (const key of Object.keys(env)) {
    if (env[key] === undefined) delete env[key];
  }
  return env;
}

export class StartupError extends Error {
  readonly code: unknown;
  readonly messageText: unknown;

  constructor(error: { code: unknown; message: unknown }) {
    super(`startup error ${JSON.stringify(error)}`);
    this.name = "StartupError";
    this.code = error.code;
    this.messageText = error.message;
  }
}

export type ServerStarted = { tenant: string; port: number; dbPath: string };

export type PanelExit = { code: number | null; stdout: string; stderr: string };

export type PanelProcess = {
  pid: number;
  started: Promise<ServerStarted>;
  exited: Promise<PanelExit>;
  port(): number;
  stderrLines(): string[];
  stderrText(): string;
  stdoutText(): string;
  logs(event: string): unknown[];
  waitForLog(event: string, predicate?: (line: unknown) => boolean): Promise<unknown>;
  kill(): Promise<void>;
};

const START_TIMEOUT_MS = 60000;

// A test runner that is stopped does not run the afterAll hooks; these hooks keep a detached server from outliving the run.
const liveGroups = new Set<number>();

function killLiveGroups(): void {
  for (const pid of liveGroups) {
    try {
      process.kill(-pid, "SIGKILL");
    } catch {
      // Already gone.
    }
  }
  liveGroups.clear();
}

process.once("exit", killLiveGroups);
process.once("SIGTERM", killLiveGroups);
process.once("SIGINT", killLiveGroups);

export function spawnPanel(options: { args: string[]; env: NodeJS.ProcessEnv }): PanelProcess {
  const child = spawn(path.join(PANEL_DIR, "node_modules", ".bin", "tsx"), ["src/server/cli.ts", ...options.args], {
    cwd: PANEL_DIR,
    env: options.env,
    stdio: ["ignore", "pipe", "pipe"],
    detached: true,
  });
  liveGroups.add(child.pid!);

  let stdout = "";
  let stderr = "";
  let pendingStderr = "";
  let exit: PanelExit | undefined;
  let startedInfo: ServerStarted | undefined;
  const logWaiters: Array<{ event: string; predicate?: (line: unknown) => boolean; resolve: (line: unknown) => void }> = [];

  let resolveStart: (info: ServerStarted) => void = () => {};
  let rejectStart: (error: unknown) => void = () => {};
  const started = new Promise<ServerStarted>((resolve, reject) => {
    resolveStart = resolve;
    rejectStart = reject;
  });
  const startTimer = setTimeout(
    () => rejectStart(new Error(`no server_started line within ${START_TIMEOUT_MS}ms\nstderr:\n${stderr}`)),
    START_TIMEOUT_MS,
  );
  // Startup-failure tests await the exit instead of the start, and must not see this rejection as unhandled.
  started.catch(() => undefined);

  function readStderrLine(line: unknown): void {
    notify(line);
    if (startedInfo || !isRecord(line)) return;
    if (line.event === "server_started" && typeof line.port === "number") {
      startedInfo = { tenant: String(line.tenant), port: line.port, dbPath: String(line.dbPath) };
      clearTimeout(startTimer);
      resolveStart(startedInfo);
    } else if (isRecord(line.error)) {
      const error = line.error as { code?: unknown; message?: unknown };
      clearTimeout(startTimer);
      rejectStart(new StartupError({ code: error.code, message: error.message }));
    }
  }

  child.stderr!.on("data", (chunk: Buffer) => {
    stderr += chunk.toString();
    pendingStderr += chunk.toString();
    const lastNewline = pendingStderr.lastIndexOf("\n");
    if (lastNewline === -1) return;
    const complete = pendingStderr.slice(0, lastNewline + 1);
    pendingStderr = pendingStderr.slice(lastNewline + 1);
    for (const line of stderrLinesOf(complete)) readStderrLine(line);
  });
  child.stdout!.on("data", (chunk: Buffer) => {
    stdout += chunk.toString();
  });

  function notify(line: unknown): void {
    if (!isRecord(line)) return;
    for (const waiter of [...logWaiters]) {
      if (waiter.event === line.event && (!waiter.predicate || waiter.predicate(line))) {
        logWaiters.splice(logWaiters.indexOf(waiter), 1);
        waiter.resolve(line);
      }
    }
  }

  const exited = new Promise<PanelExit>((resolve) => {
    child.on("exit", (code, signal) => {
      // The pipes deliver their last chunks after the exit event.
      setTimeout(() => {
        exit = { code, stdout, stderr };
        if (!startedInfo) {
          for (const line of stderrLinesOf(pendingStderr)) readStderrLine(line);
          clearTimeout(startTimer);
          rejectStart(new Error(`server exited with ${code ?? signal} before server_started\nstderr:\n${stderr}`));
        }
        resolve(exit);
      }, 100);
    });
  });

  return {
    pid: child.pid ?? 0,
    started,
    exited,
    port: () => {
      if (!startedInfo) throw new Error("server_started was not read yet");
      return startedInfo.port;
    },
    stderrLines: () => stderrLinesOf(stderr),
    stderrText: () => stderr,
    stdoutText: () => stdout,
    logs: (event) => stderrLinesOf(stderr).filter((line) => isRecord(line) && line.event === event),
    waitForLog: (event, predicate) =>
      new Promise((resolve) => {
        logWaiters.push({ event, predicate, resolve });
        for (const line of stderrLinesOf(stderr)) notify(line);
      }),
    kill: async () => {
      if (exit) return;
      exit = { code: null, stdout, stderr };
      liveGroups.delete(child.pid!);
      try {
        process.kill(-child.pid!, "SIGKILL");
      } catch {
        child.kill("SIGKILL");
      }
      await exited;
    },
  };
}

function stderrLinesOf(text: string): unknown[] {
  return text
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line !== "")
    .map((line) => {
      try {
        return JSON.parse(line);
      } catch {
        return line;
      }
    });
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export async function startPanel(options: { args: string[]; env: NodeJS.ProcessEnv }): Promise<PanelProcess> {
  const server = spawnPanel(options);
  await server.started;
  return server;
}

export type JsonResponse = {
  status: number;
  headers: http.IncomingHttpHeaders;
  text: string;
  json: () => unknown;
};

export type RawResponse = { status: number; headers: http.IncomingHttpHeaders; res: http.IncomingMessage };

export type RequestOptions = {
  method?: string;
  headers?: Record<string, string | string[] | undefined>;
  body?: string;
  // Called inside the socket read of the response head, so it records the arrival before any promise settles.
  onHeaders?: (status: number) => void;
};

// node:http instead of fetch: the MCP guard tests need a literal Host and Origin header.
export function rawRequest(port: number, requestPath: string, options: RequestOptions = {}): Promise<RawResponse> {
  const headers: http.OutgoingHttpHeaders = {};
  for (const [key, value] of Object.entries(options.headers ?? {})) {
    if (value !== undefined) headers[key] = value;
  }
  if (options.body !== undefined) headers["content-length"] ??= String(Buffer.byteLength(options.body));
  return new Promise((resolve, reject) => {
    const req = http.request(
      { host: "127.0.0.1", port, method: options.method ?? "GET", path: requestPath, headers },
      (res) => {
        options.onHeaders?.(res.statusCode ?? 0);
        resolve({ status: res.statusCode ?? 0, headers: res.headers, res });
      },
    );
    req.on("error", reject);
    req.end(options.body);
  });
}

export async function request(port: number, requestPath: string, options: RequestOptions = {}): Promise<JsonResponse> {
  const { status, headers, res } = await rawRequest(port, requestPath, options);
  const chunks: Buffer[] = [];
  for await (const chunk of res) chunks.push(chunk as Buffer);
  const text = Buffer.concat(chunks).toString("utf8");
  return {
    status,
    headers,
    text,
    json: () => JSON.parse(text),
  };
}

export function jsonHeaders(
  extra: Record<string, string | string[] | undefined> = {},
): Record<string, string | string[] | undefined> {
  return { "content-type": "application/json", ...extra };
}

export type GetStateOptions = {
  windowId?: string;
  bootstrap?: boolean;
  clone?: boolean;
};

export async function getState(port: number, options: GetStateOptions = {}): Promise<JsonResponse> {
  const params = new URLSearchParams();
  if (options.bootstrap) params.set("bootstrap", "1");
  if (options.clone) params.set("clone", "1");
  const query = params.toString();
  const requestPath = query === "" ? "/api/state" : `/api/state?${query}`;
  const headers = jsonHeaders(options.windowId === undefined ? {} : { "x-panel-window": options.windowId });
  return request(port, requestPath, { headers });
}

export async function getHealth(port: number): Promise<JsonResponse> {
  return request(port, "/health", { headers: jsonHeaders() });
}

export async function postAction(
  port: number,
  name: string,
  params: Record<string, unknown> = {},
  actor: "ui" | "test" = "test",
  windowId?: string,
): Promise<JsonResponse> {
  const headers = jsonHeaders(windowId === undefined ? {} : { "x-panel-window": windowId });
  return request(port, `/api/actions/${name}`, {
    method: "POST",
    headers,
    body: JSON.stringify({ actor, params }),
  });
}

export const MCP_PROTOCOL_VERSION = "2025-11-25";

export function mcpHeaders(
  port: number,
  overrides: Record<string, string | undefined> = {},
): Record<string, string | undefined> {
  const headers: Record<string, string | undefined> = {
    host: `127.0.0.1:${port}`,
    accept: "application/json, text/event-stream",
    "content-type": "application/json",
    "mcp-protocol-version": MCP_PROTOCOL_VERSION,
    ...overrides,
  };
  for (const key of Object.keys(headers)) {
    if (headers[key] === undefined) delete headers[key];
  }
  return headers;
}

export async function mcpCall(
  port: number,
  payload: unknown,
  options: { method?: string; headers?: Record<string, string | undefined> } = {},
): Promise<JsonResponse> {
  return request(port, "/mcp", {
    method: options.method ?? "POST",
    headers: mcpHeaders(port, options.headers),
    body: payload === undefined ? undefined : JSON.stringify(payload),
  });
}

export async function callTool(
  port: number,
  name: string,
  args: Record<string, unknown>,
  headers: Record<string, string | undefined> = {},
): Promise<JsonResponse> {
  return mcpCall(
    port,
    { jsonrpc: "2.0", id: 2, method: "tools/call", params: { name, arguments: args } },
    { headers },
  );
}

export function toolResult(response: JsonResponse): { content: unknown; isError: unknown; text: unknown } {
  const result = (response.json() as { result?: { content?: unknown; isError?: unknown } }).result ?? {};
  const content = result.content;
  const text = Array.isArray(content) ? content[0]?.text : undefined;
  return { content, isError: result.isError, text };
}

export async function postAgui(
  port: number,
  messages: Array<{ role: string; content: string }>,
  windowId?: string,
): Promise<SseEvent[]> {
  const headers = jsonHeaders(windowId === undefined ? {} : { "x-panel-window": windowId });
  const { res } = await rawRequest(port, "/api/agui", {
    method: "POST",
    headers,
    body: JSON.stringify({ threadId: "panel-tests", messages }),
  });
  return collectEvents(res);
}

export type SseEvent = { event: string | null; data: string };

export async function collectEvents(res: http.IncomingMessage): Promise<SseEvent[]> {
  const events: SseEvent[] = [];
  const parser = createSseParser((event) => events.push(event));
  for await (const chunk of res) parser.push(chunk as Buffer);
  parser.end();
  return events;
}

export function parseSseBlock(block: string[]): SseEvent | null {
  let event: string | null = null;
  const data: string[] = [];
  for (const line of block) {
    if (line.startsWith("event:")) event = line.slice("event:".length).trim();
    if (line.startsWith("data:")) data.push(line.slice("data:".length).replace(/^ /, ""));
  }
  if (data.length === 0) return null;
  return { event, data: data.join("\n") };
}

export function createSseParser(emit: (event: SseEvent) => void): { push: (chunk: Buffer) => void; end: () => void } {
  let buffer = "";
  let block: string[] = [];
  const feed = (flush: boolean) => {
    const lines = buffer.split("\n");
    buffer = flush ? "" : lines.pop() ?? "";
    for (const line of lines) {
      const clean = line.endsWith("\r") ? line.slice(0, -1) : line;
      if (clean === "") {
        const event = parseSseBlock(block);
        block = [];
        if (event) emit(event);
      } else {
        block.push(clean);
      }
    }
  };
  return {
    push: (chunk) => {
      buffer += chunk.toString("utf8");
      feed(false);
    },
    end: () => feed(true),
  };
}

export type EventStream = {
  received: SseEvent[];
  next: (timeoutMs?: number) => Promise<SseEvent>;
  nextNamed: (event: string) => Promise<SseEvent>;
  idle: (ms: number, ignoreEvents?: string[]) => Promise<SseEvent | undefined>;
  close: () => void;
};

export type OpenEventsOptions = {
  windowId?: string;
};

// onArrival runs when the bytes of an event reach this process, before any test code awaits for the event.
export function openEvents(
  port: number,
  onArrival?: (event: SseEvent) => void,
  options: OpenEventsOptions = {},
): EventStream {
  const queue: SseEvent[] = [];
  const waiters: Array<(event: SseEvent | undefined) => void> = [];
  const received: SseEvent[] = [];

  const parser = createSseParser((event) => {
    received.push(event);
    onArrival?.(event);
    const waiter = waiters.shift();
    if (waiter) waiter(event);
    else queue.push(event);
  });

  const requestPath =
    options.windowId === undefined ? "/api/events" : `/api/events?window=${encodeURIComponent(options.windowId)}`;
  const req = http.request(
    { host: "127.0.0.1", port, path: requestPath, headers: { accept: "text/event-stream" } },
    (res) => {
      res.on("data", (chunk: Buffer) => parser.push(chunk));
    },
  );
  req.on("error", () => {});
  req.end();

  const take = (timeoutMs: number) =>
    new Promise<SseEvent | undefined>((resolve) => {
      const queued = queue.shift();
      if (queued) {
        resolve(queued);
        return;
      }
      const timer = setTimeout(() => {
        const index = waiters.indexOf(settled);
        if (index !== -1) waiters.splice(index, 1);
        resolve(undefined);
      }, timeoutMs);
      const settled = (event: SseEvent | undefined) => {
        clearTimeout(timer);
        resolve(event);
      };
      waiters.push(settled);
    });

  return {
    received,
    next: (timeoutMs = 10000) => take(timeoutMs).then((event) => event ?? Promise.reject(new Error("no SSE event in time"))),
    nextNamed: async (event) => {
      for (;;) {
        const next = await take(20000);
        if (!next) throw new Error(`no SSE event "${event}" in time`);
        if (next.event === event) return next;
      }
    },
    idle: (ms, ignoreEvents = []) => {
      if (ignoreEvents.length === 0) return take(ms);
      const ignored = new Set(ignoreEvents);
      const deadline = Date.now() + ms;
      return (async () => {
        for (;;) {
          const remaining = deadline - Date.now();
          if (remaining <= 0) return undefined;
          const event = await take(remaining);
          if (!event) return undefined;
          if (!ignored.has(event.event ?? "")) return event;
        }
      })();
    },
    close: () => req.destroy(),
  };
}

export type WireRequest = { method: string; path: string; body?: string; headers?: Record<string, string> };

export type WireResponse = { status: number; text: string; json: () => unknown };

// One socket, every request written before any response is read: the server takes them in this order, all pending at once.
export function sendTogether(port: number, requests: WireRequest[]): Promise<WireResponse[]> {
  const wire = requests
    .map((request) => {
      const headers = [`${request.method} ${request.path} HTTP/1.1`, `host: 127.0.0.1:${port}`, "content-type: application/json", "connection: keep-alive"];
      for (const [key, value] of Object.entries(request.headers ?? {})) {
        headers.push(`${key}: ${value}`);
      }
      if (request.body !== undefined) headers.push(`content-length: ${Buffer.byteLength(request.body)}`);
      return [headers.join("\r\n"), "", request.body ?? ""].join("\r\n");
    })
    .join("");
  const expected = requests.length;
  return new Promise((resolve, reject) => {
    const socket = net.connect({ host: "127.0.0.1", port });
    const responses: WireResponse[] = [];
    let buffer = Buffer.alloc(0);
    socket.setTimeout(20000, () => socket.destroy(new Error(`no response to ${expected - responses.length} of the requests sent together`)));
    socket.on("error", reject);
    socket.on("connect", () => socket.write(wire));
    socket.on("data", (chunk: Buffer) => {
      buffer = Buffer.concat([buffer, chunk]);
      try {
        while (responses.length < expected) {
          const headEnd = buffer.indexOf("\r\n\r\n");
          if (headEnd === -1) return;
          const head = buffer.subarray(0, headEnd).toString("utf8");
          const body = /^transfer-encoding:\s*chunked/im.test(head)
            ? takeChunked(buffer.subarray(headEnd + 4))
            : takeSized(buffer.subarray(headEnd + 4), Number(/^content-length:\s*(\d+)$/im.exec(head)?.[1] ?? NaN));
          if (!body) return;
          buffer = body.rest;
          responses.push({ status: Number(/^HTTP\/1\.1 (\d+)/.exec(head)?.[1]), text: body.text.toString("utf8"), json: () => JSON.parse(body.text.toString("utf8")) });
        }
      } catch (error) {
        socket.destroy();
        reject(error);
        return;
      }
      socket.end();
      resolve(responses);
    });
  });
}

type Taken = { text: Buffer; rest: Buffer };

function takeSized(data: Buffer, length: number): Taken | undefined {
  if (!Number.isInteger(length)) throw new Error(`a response sent together with others declares neither content-length nor chunked encoding:\n${data.toString("utf8").slice(0, 200)}`);
  if (data.length < length) return undefined;
  return { text: data.subarray(0, length), rest: data.subarray(length) };
}

function takeChunked(data: Buffer): Taken | undefined {
  const parts: Buffer[] = [];
  let offset = 0;
  for (;;) {
    const lineEnd = data.indexOf("\r\n", offset);
    if (lineEnd === -1) return undefined;
    const size = Number.parseInt(data.subarray(offset, lineEnd).toString("utf8"), 16);
    const end = lineEnd + 2 + size + 2;
    if (data.length < end) return undefined;
    if (size === 0) return { text: Buffer.concat(parts), rest: data.subarray(end) };
    parts.push(data.subarray(lineEnd + 2, lineEnd + 2 + size));
    offset = end;
  }
}

export async function freePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const probe = http.createServer();
    probe.on("error", reject);
    probe.listen(0, "127.0.0.1", () => {
      const address = probe.address();
      const port = typeof address === "object" && address ? address.port : 0;
      probe.close(() => resolve(port));
    });
  });
}
