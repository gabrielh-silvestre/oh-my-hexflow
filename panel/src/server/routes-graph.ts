import type http from "node:http";
import type {
  GraphFilter,
  RecordType,
  RetroSuggestion,
  TrailData,
} from "../../web/src/state/types.ts";
import type { AppContext } from "./app-context.ts";
import type { Actor, DispatchResult, PanelRuntime } from "./dispatcher.ts";
import { readTenantMaxSeq, nodeExistsInDb } from "./db-read.ts";
import { runOmhlJson } from "./omhl-cli.ts";
import {
  DEFAULT_GRAPH_FILTER,
  graphNodeById,
  projectGraphForView,
} from "./graph.ts";
import type { GraphProjection } from "../../web/src/state/types.ts";
import {
  readPanelWindowHeader,
  WINDOW_INVALID,
  WINDOW_NOT_FOUND,
} from "./window-request.ts";
import type { PanelWindow } from "./window-registry.ts";
import type { ServerSnapshot } from "./snapshot.ts";
import { openReadOnlyCopy, closeSqlite, type SqliteContext } from "./sqlite.ts";
import { openRevisionHistory } from "./timeline.ts";
import type { WindowNavigation } from "./window-registry.ts";
import { windowGraphNavigation } from "./app-context.ts";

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

function bumpNav(nav: WindowNavigation, actor: Actor): void {
  nav.version += 1;
  nav.lastActor = actor;
  nav.updatedAt = new Date().toISOString();
}

function snapshotSqlite(runtime: PanelRuntime): SqliteContext | null {
  const copy = runtime.snapshot?.retainedCopy;
  if (!copy) return null;
  try {
    return openReadOnlyCopy(copy.copyPath, runtime.state.tenant);
  } catch {
    return null;
  }
}

async function pendingRecords(runtime: PanelRuntime): Promise<number | null> {
  const shown = runtime.snapshot?.shownSeq;
  if (shown === null || shown === undefined) return null;
  const live = runtime.snapshot?.liveSqlite ?? null;
  if (!live) return null;
  const max = readTenantMaxSeq(live);
  return Math.max(0, max - shown);
}

function notInSnapshot(id: string, pending: number | null) {
  return {
    error: {
      code: "not-in-snapshot",
      message: `Item not in snapshot: ${id}`,
      details: { id, pendingRecords: pending },
    },
  };
}

function fullProjection(runtime: PanelRuntime): GraphProjection | null {
  const snap = runtime.snapshot as
    | (NonNullable<PanelRuntime["snapshot"]> & {
        graphProjection?: GraphProjection;
      })
    | undefined;
  return snap?.graphProjection ?? null;
}

function idInSnapshot(runtime: PanelRuntime, id: string): boolean {
  if (runtime.snapshot?.adoptedConfig.items.some((i) => i.id === id)) {
    return true;
  }
  const projection = fullProjection(runtime);
  return projection?.nodes.some((n) => n.id === id) ?? false;
}

function filterForWindow(
  nav: WindowNavigation,
  snapshot: ServerSnapshot,
): GraphFilter {
  return nav.graphFilter ?? snapshot.graphProjection.defaultFilter;
}

function projectionForNavigation(
  snapshot: ServerSnapshot,
  nav: WindowNavigation,
  selectedId: string | null = nav.selectedId,
): GraphProjection {
  return projectGraphForView(
    snapshot.graphProjection,
    filterForWindow(nav, snapshot),
    selectedId,
  );
}

function graphHttpStatus(
  code: string,
  options?: { trail?: boolean },
): number {
  if (code === "not-in-snapshot" || code === "window-not-found") return 404;
  if (code === "history-unavailable") return options?.trail ? 503 : 400;
  if (code === "no-window" || code === "invalid-input") return 400;
  return 400;
}

function addressedWindow(
  ctx: AppContext,
  req: http.IncomingMessage,
): { ok: true; win: PanelWindow } | { ok: false; status: number; body: unknown } {
  const header = readPanelWindowHeader(req);
  if (!header.ok) {
    return { ok: false, status: 400, body: header.body };
  }
  if (header.value === null) {
    return { ok: false, status: 400, body: WINDOW_INVALID };
  }
  const win = ctx.windowRegistry.get(header.value);
  ctx.releaseUnreferenced();
  if (!win) {
    return { ok: false, status: 404, body: WINDOW_NOT_FOUND };
  }
  return { ok: true, win };
}

function workItemInSnapshot(runtime: PanelRuntime, wi: string): boolean {
  const snap = runtime.snapshot as {
    graphProjection?: { nodes: { id: string }[] };
  };
  if (snap?.graphProjection?.nodes.some((n) => n.id === wi)) return true;
  const historyCtx = snapshotSqlite(runtime);
  if (!historyCtx) return false;
  try {
    return nodeExistsInDb(historyCtx, wi);
  } finally {
    closeSqlite(historyCtx);
  }
}

type TrailBuildResult =
  | TrailData
  | { error: { code: string; message: string } };

async function buildTrail(
  runtime: PanelRuntime,
  wi: string,
  projectRoot: string,
  copyPath: string,
): Promise<TrailBuildResult> {
  const shownSeq = runtime.snapshot?.shownSeq ?? null;
  const retroArgs = [
    "report",
    "retro",
    wi,
    "--format",
    "json",
    "--db",
    copyPath,
    "--project-dir",
    projectRoot,
  ];
  const retroRes = await runOmhlJson(retroArgs);
  if (!retroRes.ok) {
    return {
      error: {
        code: retroRes.refusalCode,
        message: retroRes.message,
      },
    };
  }

  const recArgs = [
    "report",
    "recurrences",
    "--format",
    "json",
    "--db",
    copyPath,
    "--project-dir",
    projectRoot,
  ];
  const recRes = await runOmhlJson(recArgs);

  const graphProj = (runtime.snapshot as {
    graphProjection?: import("../../web/src/state/types.ts").GraphProjection;
  })?.graphProjection;
  const workItemNode =
    graphProj && graphNodeById(graphProj, wi)
      ? graphNodeById(graphProj, wi)!
      : {
          id: wi,
          type: "work-item" as const,
          workItem: null,
          liveness: "live" as const,
          revisionCount: null,
          createdAt: null,
          updatedAt: null,
          colorState: "info" as const,
        };

  const retroPayload = retroRes.data as Record<string, unknown>;
  const retro =
    (retroPayload.retro as Record<string, unknown> | undefined) ?? retroPayload;
  const suggestions: RetroSuggestion[] = [];
  if (recRes.ok) {
    const recData = recRes.data as Record<string, unknown>;
    if (Array.isArray(recData.recurrences)) {
      for (const r of recData.recurrences as Array<Record<string, unknown>>) {
        const workItems = Array.isArray(r.work_items)
          ? r.work_items.map((w) => String(w))
          : [];
        if (workItems.includes(wi) || workItems.includes(`work-items.${wi}`)) {
          suggestions.push({
            group: String(r.kind ?? ""),
            kind: "recurring-premise",
            text: String(r.text ?? ""),
            source: "report-recurrences",
          });
        }
      }
    } else if (Array.isArray(recData.groups)) {
      for (const g of recData.groups as Array<Record<string, unknown>>) {
        suggestions.push({
          group: String(g.group ?? ""),
          kind: "recurring-premise",
          text: String(g.text ?? g.premise ?? ""),
          source: "report-recurrences",
        });
      }
    }
  }

  let chronological: TrailData["chronological"] = [];
  const counts: Partial<Record<RecordType, number>> = {};
  const historyCtx = snapshotSqlite(runtime);
  if (historyCtx) {
    try {
      type Row = {
        seq: number;
        at: string;
        lineage_key: string;
        type: string;
        body: string;
      };
      const { allQuery } = await import("./sqlite.ts");
      const { parseBody } = await import("./db-read.ts");
      const cap = shownSeq ?? Number.MAX_SAFE_INTEGER;
      const rows = allQuery<Row>(
        historyCtx,
        `SELECT seq, lineage_key, type, body, at FROM records
         WHERE tenant = ? AND lineage_kind = 'node' AND seq <= ?
         ORDER BY seq ASC`,
        [historyCtx.tenant, cap],
      );
      const latestByKey = new Map<string, Row>();
      for (const row of rows) {
        latestByKey.set(row.lineage_key, row);
      }
      for (const row of latestByKey.values()) {
        const data =
          (parseBody(row.body).data as Record<string, unknown> | undefined) ??
          {};
        if (data.work_item === wi) {
          const t = row.type as RecordType;
          counts[t] = (counts[t] ?? 0) + 1;
        }
      }
      const related: Row[] = [];
      for (const row of rows) {
        const data =
          (parseBody(row.body).data as Record<string, unknown> | undefined) ??
          {};
        if (data.work_item === wi) related.push(row);
      }
      const seen = new Set<string>();
      for (const row of related) {
        if (seen.has(row.lineage_key)) continue;
        seen.add(row.lineage_key);
        const revs = rows.filter((r) => r.lineage_key === row.lineage_key);
        const first = revs[0]!;
        chronological.push({
          seq: first.seq,
          at: first.at,
          id: row.lineage_key,
          type: row.type as RecordType,
          event: "created",
        });
        const last = revs[revs.length - 1]!;
        if (last.seq !== first.seq) {
          chronological.push({
            seq: last.seq,
            at: last.at,
            id: row.lineage_key,
            type: row.type as RecordType,
            event: "revised",
          });
        }
      }
      chronological.sort((a, b) => a.seq - b.seq);
    } finally {
      closeSqlite(historyCtx);
    }
  }

  const verifications =
    graphProj?.verificationMarks.filter((m) => m.workItem === wi) ?? [];

  return {
    workItem: workItemNode,
    span: { from: wi, to: wi },
    counts,
    retro: {
      divergences:
        (retro.divergences as TrailData["retro"]["divergences"]) ?? [],
      amendments:
        (retro.amendments as TrailData["retro"]["amendments"]) ?? {
          approved: [],
          pending: [],
        },
      noCriterion:
        (retro.no_criterion as TrailData["retro"]["noCriterion"]) ?? [],
      openGaps: (retro.open_gaps as string[]) ?? [],
    },
    suggestions,
    chronological,
    verifications,
  };
}

export async function dispatchGraphAction(
  runtime: PanelRuntime,
  name: string,
  actor: Actor,
  params: Record<string, unknown>,
): Promise<DispatchResult> {
  if (!isGraphAction(name)) {
    return {
      result: {
        error: { code: "unknown-action", message: `Unknown action: ${name}` },
      },
    };
  }

  const nav = windowGraphNavigation(runtime);
  if (!nav) {
    return {
      result: {
        error: {
          code: "no-window",
          message: "Graph actions require a panel window",
        },
      },
    };
  }

  const emit = () => {
    runtime.broadcast(runtime.state, runtime.fullConfig);
  };

  switch (name) {
    case "open_trail": {
      const id = params.id;
      if (typeof id !== "string" || !id) {
        return {
          result: {
            error: {
              code: "invalid-input",
              message: "open_trail requires id",
            },
          },
        };
      }
      if (!workItemInSnapshot(runtime, id)) {
        const pending = await pendingRecords(runtime);
        return { result: notInSnapshot(id, pending) };
      }
      const copy = runtime.snapshot?.retainedCopy;
      if (!copy) {
        return {
          result: {
            error: { code: "history-unavailable", message: "No snapshot copy" },
          },
        };
      }
      const trail = await buildTrail(
        runtime,
        id,
        (runtime as { paths?: { projectRoot: string } }).paths?.projectRoot ??
          process.cwd(),
        copy.copyPath,
      );
      if (trail && typeof trail === "object" && "error" in trail) {
        return {
          result: trail as { error: { code: string; message: string } },
        };
      }
      nav.zoomStack = [...nav.zoomStack, { kind: "trail", id }];
      bumpNav(nav, actor);
      runtime.state = { ...runtime.state };
      return {
        result: { trail, stateVersion: nav.version },
        emitBroadcast: emit,
      };
    }
    case "open_revisions": {
      const id = params.id;
      if (typeof id !== "string" || !id) {
        return {
          result: {
            error: {
              code: "invalid-input",
              message: "open_revisions requires id",
            },
          },
        };
      }
      const rev = await readWindowRevisions(runtime, id);
      if ("error" in rev) {
        return { result: rev };
      }
      nav.zoomStack = [...nav.zoomStack, { kind: "revisions", id }];
      bumpNav(nav, actor);
      runtime.state = { ...runtime.state };
      return {
        result: { ...rev.history, stateVersion: nav.version },
        emitBroadcast: emit,
      };
    }
    case "zoom_back": {
      if (nav.zoomStack.length === 0) {
        return { result: { zoomStack: [], stateVersion: nav.version } };
      }
      nav.zoomStack = nav.zoomStack.slice(0, -1);
      bumpNav(nav, actor);
      runtime.state = { ...runtime.state };
      return {
        result: { zoomStack: nav.zoomStack, stateVersion: nav.version },
        emitBroadcast: emit,
      };
    }
    case "filter_graph": {
      const full = fullProjection(runtime);
      const current =
        nav.graphFilter ??
        full?.defaultFilter ??
        DEFAULT_GRAPH_FILTER;
      const next: GraphFilter = { ...current, ...(params as Partial<GraphFilter>) };
      nav.graphFilter = next;
      bumpNav(nav, actor);
      runtime.state = { ...runtime.state };
      return {
        result: { graphFilter: next, stateVersion: nav.version },
        emitBroadcast: emit,
      };
    }
    case "select_node": {
      const id = params.id;
      if (typeof id !== "string" || !id) {
        return {
          result: {
            error: {
              code: "invalid-input",
              message: "select_node requires id",
            },
          },
        };
      }
      if (!idInSnapshot(runtime, id)) {
        const pending = await pendingRecords(runtime);
        return { result: notInSnapshot(id, pending) };
      }
      const full = fullProjection(runtime);
      if (!full) {
        return {
          result: {
            error: {
              code: "history-unavailable",
              message: "No graph projection in snapshot",
            },
          },
        };
      }
      const snap = runtime.snapshot;
      const projection =
        snap && "graphProjection" in snap && snap.graphProjection
          ? projectGraphForView(
              full,
              nav.graphFilter ?? full.defaultFilter,
              id,
            )
          : full;
      nav.selectedId = id;
      bumpNav(nav, actor);
      runtime.state = { ...runtime.state, selectedId: id };
      return {
        result: { selectedId: id, stateVersion: nav.version, projection },
        emitBroadcast: emit,
      };
    }
    case "highlight_nodes": {
      const ids = params.ids;
      if (!Array.isArray(ids) || !ids.every((x) => typeof x === "string")) {
        return {
          result: {
            error: {
              code: "invalid-input",
              message: "highlight_nodes requires ids array",
            },
          },
        };
      }
      for (const hid of ids as string[]) {
        if (!idInSnapshot(runtime, hid)) {
          const pending = await pendingRecords(runtime);
          return { result: notInSnapshot(hid, pending) };
        }
      }
      const reason =
        params.reason === undefined
          ? null
          : typeof params.reason === "string"
            ? params.reason
            : null;
      nav.highlightedIds = ids as string[];
      nav.highlightReason = reason;
      bumpNav(nav, actor);
      runtime.state = {
        ...runtime.state,
        highlightedIds: nav.highlightedIds,
        highlightReason: reason,
      };
      return {
        result: {
          highlightedIds: nav.highlightedIds,
          stateVersion: nav.version,
        },
        emitBroadcast: emit,
      };
    }
    default:
      return {
        result: {
          error: { code: "unknown-action", message: `Unknown action: ${name}` },
        },
      };
  }
}

function sendJson(res: http.ServerResponse, status: number, body: unknown): void {
  res.writeHead(status, { "Content-Type": "application/json" });
  res.end(JSON.stringify(body));
}

export function handleGraphHttp(
  req: http.IncomingMessage,
  res: http.ServerResponse,
  ctx: AppContext,
  pathname: string,
  method: string,
): boolean {
  if (method === "GET" && pathname === "/api/graph") {
    void serveGraphGet(req, res, ctx);
    return true;
  }
  if (method === "GET" && pathname === "/api/window/trail") {
    void serveTrailGet(req, res, ctx);
    return true;
  }
  if (method === "GET" && pathname === "/api/window/revisions") {
    void serveRevisionsGet(req, res, ctx);
    return true;
  }
  if (pathname.startsWith("/api/graph")) {
    sendJson(res, 404, {
      error: { code: "not-found", message: "Unknown graph path" },
    });
    return true;
  }
  return false;
}

function pickDefaultTrailId(full: GraphProjection | undefined): string | null {
  if (!full) return null;
  const workItems = full.nodes.filter((n) => n.type === "work-item");
  const open = workItems
    .filter((n) => n.liveness === "live")
    .sort((a, b) => (b.lastActivitySeq ?? 0) - (a.lastActivitySeq ?? 0));
  if (open.length > 0) return open[0]!.id;
  const closed = workItems
    .filter((n) => n.liveness === "closed")
    .sort((a, b) => (b.lastActivitySeq ?? 0) - (a.lastActivitySeq ?? 0));
  return closed[0]?.id ?? null;
}

async function serveGraphGet(
  req: http.IncomingMessage,
  res: http.ServerResponse,
  ctx: AppContext,
): Promise<void> {
  const addressed = addressedWindow(ctx, req);
  if (!addressed.ok) {
    sendJson(res, addressed.status, addressed.body);
    return;
  }
  const { win } = addressed;
  const filter = filterForWindow(win.navigation, win.adoptedSnapshot);
  const projection = projectionForNavigation(win.adoptedSnapshot, win.navigation);
  const defaultTrailId = pickDefaultTrailId(
    (win.adoptedSnapshot as { graphProjection?: GraphProjection })
      .graphProjection,
  );
  sendJson(res, 200, {
    windowId: win.windowId,
    shownSeq: win.adoptedSnapshot.shownSeq,
    filter,
    selectedId: win.navigation.selectedId,
    projection,
    canZoomBack: win.navigation.zoomStack.length > 0,
    zoomStack: win.navigation.zoomStack,
    defaultTrailId,
  });
}

async function serveTrailGet(
  req: http.IncomingMessage,
  res: http.ServerResponse,
  ctx: AppContext,
): Promise<void> {
  const addressed = addressedWindow(ctx, req);
  if (!addressed.ok) {
    sendJson(res, addressed.status, addressed.body);
    return;
  }
  const { win } = addressed;
  const url = new URL(req.url ?? "", "http://localhost");
  const id = url.searchParams.get("id");
  if (!id) {
    sendJson(res, 400, {
      error: { code: "invalid-input", message: "trail requires id query" },
    });
    return;
  }
  const runtime = runtimeForWindow(ctx, win);
  if (!workItemInSnapshot(runtime, id)) {
    const pending = await pendingRecords(runtime);
    sendJson(
      res,
      graphHttpStatus("not-in-snapshot"),
      notInSnapshot(id, pending),
    );
    return;
  }
  const copy = win.adoptedSnapshot.retainedCopy;
  if (!copy) {
    sendJson(res, graphHttpStatus("history-unavailable", { trail: true }), {
      error: { code: "history-unavailable", message: "No snapshot copy" },
    });
    return;
  }
  const trail = await buildTrail(
    runtime,
    id,
    ctx.paths.projectRoot,
    copy.copyPath,
  );
  if (trail && typeof trail === "object" && "error" in trail) {
    sendJson(res, 400, trail);
    return;
  }
  sendJson(res, 200, { trail });
}

async function readWindowRevisions(
  runtime: PanelRuntime,
  id: string,
): Promise<
  | { history: ReturnType<typeof openRevisionHistory> }
  | { error: { code: string; message: string; details?: unknown } }
> {
  const inConfig = runtime.snapshot?.adoptedConfig.items.some(
    (i) => i.id === id,
  );
  const historyCtx = snapshotSqlite(runtime);
  const inDb = historyCtx ? nodeExistsInDb(historyCtx, id) : false;
  if (historyCtx) closeSqlite(historyCtx);
  if (!inConfig && !inDb) {
    const pending = await pendingRecords(runtime);
    return notInSnapshot(id, pending);
  }
  const ctx = snapshotSqlite(runtime);
  if (!ctx) {
    return {
      error: { code: "history-unavailable", message: "No snapshot copy" },
    };
  }
  try {
    return {
      history: openRevisionHistory(
        ctx,
        id,
        runtime.snapshot?.shownSeq ?? null,
      ),
    };
  } finally {
    closeSqlite(ctx);
  }
}

async function serveRevisionsGet(
  req: http.IncomingMessage,
  res: http.ServerResponse,
  ctx: AppContext,
): Promise<void> {
  const addressed = addressedWindow(ctx, req);
  if (!addressed.ok) {
    sendJson(res, addressed.status, addressed.body);
    return;
  }
  const { win } = addressed;
  const url = new URL(req.url ?? "", "http://localhost");
  const id = url.searchParams.get("id");
  if (!id) {
    sendJson(res, 400, {
      error: { code: "invalid-input", message: "revisions requires id query" },
    });
    return;
  }
  const runtime = runtimeForWindow(ctx, win);
  const rev = await readWindowRevisions(runtime, id);
  if ("error" in rev) {
    const status =
      rev.error.code === "history-unavailable"
        ? graphHttpStatus("history-unavailable", { trail: true })
        : graphHttpStatus(rev.error.code);
    sendJson(res, status, rev);
    return;
  }
  sendJson(res, 200, rev.history);
}

function runtimeForWindow(
  ctx: AppContext,
  win: PanelWindow,
): PanelRuntime & { paths: AppContext["paths"] } {
  return {
    state: win.navigation as unknown as PanelRuntime["state"],
    fullConfig: win.adoptedSnapshot.config,
    sqliteCtx: ctx.sqliteCtx,
    dbStatus: ctx.dbStatus,
    enqueue: ctx.enqueue,
    broadcast: () => {},
    snapshot: {
      adoptedConfig: win.adoptedSnapshot.config,
      shownSeq: win.adoptedSnapshot.shownSeq,
      retainedCopy: win.adoptedSnapshot.retainedCopy,
      liveSqlite: ctx.sqliteCtx,
      graphProjection: win.adoptedSnapshot.graphProjection,
    },
    paths: ctx.paths,
  } as PanelRuntime & { paths: AppContext["paths"] };
}