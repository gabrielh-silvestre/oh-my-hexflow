import type { DbStatus, PanelConfig, PanelState } from "../../web/src/state/types.ts";
import { DEFAULT_FILTER } from "../../web/src/state/types.ts";
import type { ResolvedPaths } from "./resolve.ts";
import { sqlitePrecheck, closeSqlite, type SqliteContext } from "./sqlite.ts";
import { buildStartupSnapshot } from "./build-config.ts";
import { enrichServerSnapshotConfig } from "./config-reading.ts";
import { readTenantMaxSeq } from "./db-read.ts";
import { cleanupCopy } from "./db-copy.ts";
import type { RetainedCopy, ServerSnapshot } from "./snapshot.ts";
import {
  createFifoQueue,
  dispatchAction,
  type Actor,
  type DispatchResult,
  type PanelRuntime,
} from "./dispatcher.ts";
import { configForFilter } from "./filter.ts";
import { openTimeline } from "./timeline.ts";
import { nodeExistsInDb } from "./db-read.ts";
import { openReadOnlyCopy } from "./sqlite.ts";
import {
  applyPanelStateToNavigation,
  createWindowRegistry,
  panelStateFromNavigation,
  type PanelWindow,
  type WindowNavigation,
  type WindowRegistry,
} from "./window-registry.ts";

export type AddressedPanelState = Omit<PanelState, "activeTimeline"> & {
  activeTimeline: string | null;
};

export type AddressedStateEnvelope = {
  state: AddressedPanelState;
  config: PanelConfig;
  windowId: string;
  shownSeq?: number;
  liveMode?: true;
  refreshFailure?: { code: string };
};

function activeTimelineIdForEnvelope(state: PanelState): string | null {
  const timeline = state.activeTimeline as PanelState["activeTimeline"] | string;
  if (timeline === null) {
    return state.activeView === "timeline" ? state.selectedId : null;
  }
  if (typeof timeline === "string") return timeline;
  return timeline.id;
}

function addressedStateFromNavigation(nav: WindowNavigation): AddressedPanelState {
  const state = panelStateFromNavigation(nav);
  return {
    ...state,
    activeTimeline: activeTimelineIdForEnvelope(state),
  };
}

export type PendingWire = {
  windowId: string;
  maxSeq: number | null;
  pendingRecords: number | null;
};

const GRAPH_NAV = Symbol("graphNav");

export function windowGraphNavigation(
  runtime: PanelRuntime,
): WindowNavigation | null {
  const nav = (runtime as Record<symbol, WindowNavigation | undefined>)[GRAPH_NAV];
  return nav ?? null;
}

export type AppContext = PanelRuntime & {
  paths: ResolvedPaths;
  effectivePort: number;
  sseClients: Set<(data: string) => void>;
  windowSseClients: Map<string, Set<(data: string) => void>>;
  publication: ServerSnapshot;
  retainedCopy: RetainedCopy | null;
  windowRegistry: WindowRegistry;
  shutdown: () => void;
  refresh: () => Promise<PanelConfig>;
  runRefresh: (win: PanelWindow, automatic: boolean) => Promise<{ ok: true; envelope: AddressedStateEnvelope } | { ok: false; code: string }>;
  releaseUnreferenced: () => void;
  pendingPayloadForWindow: (win: PanelWindow) => PendingWire;
  writePendingSse: (win: PanelWindow, send: (chunk: string) => void) => void;
  broadcastPendingSamples: () => void;
};

export async function createAppContext(
  paths: ResolvedPaths,
): Promise<AppContext> {
  const pre = sqlitePrecheck(paths.effectiveDbPath, paths.tenant);
  let sqliteCtx: SqliteContext | null = pre.ok ? pre.ctx : null;
  const startupDbStatus: DbStatus = pre.ok ? "ok" : pre.status;

  const initialState: PanelState = {
    version: 1,
    lastActor: null,
    updatedAt: new Date().toISOString(),
    tenant: paths.tenant,
    activeView: "config",
    selectedId: null,
    highlightedIds: [],
    highlightReason: null,
    filter: { ...DEFAULT_FILTER },
    activeTimeline: null,
  };

  const sseClients = new Set<(data: string) => void>();
  const windowSseClients = new Map<string, Set<(data: string) => void>>();

  const broadcast = (state: PanelState, config: PanelConfig) => {
    const envelope = JSON.stringify({ state, config });
    const msg = `event: state_changed\ndata: ${envelope}\n\n`;
    for (const send of sseClients) {
      send(msg);
    }
  };

  const windowRegistry = createWindowRegistry();

  const built = await buildStartupSnapshot(
    paths.projectRoot,
    paths.effectiveDbPath,
    paths.omhlDataRoot,
    paths.tenant,
    sqliteCtx,
    startupDbStatus,
  );
  const publication = {
    ...built,
    ...(await enrichServerSnapshotConfig(paths.projectRoot, built)),
  };

  let toreDown = false;
  let refreshTail: Promise<void> = Promise.resolve();
  let completedRuns = 0;
  let lastRun: { ok: true } | { ok: false; code: string } | null = null;
  const failureEventRun = new Map<string, number>();
  const retained = new Set<ServerSnapshot>();
  retained.add(publication);
  const cleanupUnreferenced = () => {
    const referenced = new Set<ServerSnapshot>([ctx.publication]);
    for (const win of windowRegistry.all()) referenced.add(win.adoptedSnapshot);
    for (const candidate of retained) {
      if (!referenced.has(candidate) && candidate.retainedCopy) {
        cleanupCopy(candidate.retainedCopy.tmpDir, candidate.retainedCopy.copyPath);
        retained.delete(candidate);
      }
    }
  };
  let pollCtx: SqliteContext | null = null;
  let pollTimer: ReturnType<typeof setInterval> | null = null;
  let latestPollMax: number | null = null;
  let pollSampled = false;

  const pendingPayloadForWindow = (win: PanelWindow): PendingWire => {
    if (!pollSampled || latestPollMax === null) {
      return { windowId: win.windowId, maxSeq: null, pendingRecords: null };
    }
    const maxSeq = latestPollMax;
    const shown = win.adoptedSnapshot.shownSeq;
    if (shown === null) {
      return { windowId: win.windowId, maxSeq, pendingRecords: null };
    }
    return {
      windowId: win.windowId,
      maxSeq,
      pendingRecords: Math.max(0, maxSeq - shown),
    };
  };

  const writePendingSse = (win: PanelWindow, send: (chunk: string) => void) => {
    const payload = pendingPayloadForWindow(win);
    send(`event: pending\ndata: ${JSON.stringify(payload)}\n\n`);
  };

  const broadcastPendingSamples = () => {
    for (const win of windowRegistry.all()) {
      const clients = windowSseClients.get(win.windowId);
      if (!clients || clients.size === 0) continue;
      const payload = pendingPayloadForWindow(win);
      const msg = `event: pending\ndata: ${JSON.stringify(payload)}\n\n`;
      for (const send of clients) send(msg);
    }
  };

  const samplePollMax = () => {
    if (toreDown) return;
    if (!pollCtx) {
      const opened = sqlitePrecheck(paths.effectiveDbPath, paths.tenant);
      if (!opened.ok) {
        latestPollMax = null;
        pollSampled = true;
        broadcastPendingSamples();
        return;
      }
      pollCtx = opened.ctx;
    }
    try {
      latestPollMax = readTenantMaxSeq(pollCtx);
      pollSampled = true;
    } catch {
      closeSqlite(pollCtx);
      pollCtx = null;
      latestPollMax = null;
      pollSampled = true;
    }
    broadcastPendingSamples();
  };

  const shutdown = () => {
    if (toreDown) return;
    toreDown = true;
    if (pollTimer !== null) {
      clearInterval(pollTimer);
      pollTimer = null;
    }
    closeSqlite(pollCtx);
    pollCtx = null;
    for (const snapshot of retained) {
      if (snapshot.retainedCopy) cleanupCopy(snapshot.retainedCopy.tmpDir, snapshot.retainedCopy.copyPath);
    }
    retained.clear();
    ctx.retainedCopy = null;
    closeSqlite(sqliteCtx);
    sqliteCtx = null;
    ctx.sqliteCtx = null;
  };

  const ctx: AppContext = {
    paths,
    effectivePort: 0,
    state: initialState,
    fullConfig: publication.config,
    sqliteCtx,
    dbStatus: startupDbStatus,
    enqueue: createFifoQueue(),
    broadcast,
    sseClients,
    windowSseClients,
    publication,
    retainedCopy: publication.retainedCopy,
    windowRegistry,
    shutdown,
    async refresh() {
      return ctx.fullConfig;
    },
    async runRefresh(win, automatic) {
      let release!: () => void;
      const completedBeforeWait = completedRuns;
      const previous = refreshTail;
      refreshTail = new Promise<void>((resolve) => { release = resolve; });
      await previous;
      try {
        const precheck = sqlitePrecheck(paths.effectiveDbPath, paths.tenant);
        if (!precheck.ok) return failRefresh(win, precheck.status);
        if (completedRuns > completedBeforeWait && lastRun) {
          if (!lastRun.ok) return failRefresh(win, lastRun.code);
          const latestSeq = readTenantMaxSeq(precheck.ctx);
          if (ctx.publication.shownSeq === null || latestSeq === null || latestSeq <= ctx.publication.shownSeq) {
            closeSqlite(precheck.ctx);
            win.adoptedSnapshot = ctx.publication;
            win.navigation.shownSeq = ctx.publication.shownSeq;
            win.refreshFailure = null;
            win.navigation.version += 1;
            win.navigation.updatedAt = new Date().toISOString();
            const clients = windowSseClients.get(win.windowId);
            if (clients) {
              const msg = `event: state_changed\ndata: ${JSON.stringify(addressedSnapshotEnvelope(win))}\n\n`;
              for (const send of clients) send(msg);
            }
            lastRun = { ok: true };
            return { ok: true as const, envelope: addressedSnapshotEnvelope(win) };
          }
        }
        let candidate: ServerSnapshot;
        try {
          const built = await buildStartupSnapshot(paths.projectRoot, paths.effectiveDbPath, paths.omhlDataRoot, paths.tenant, precheck.ctx, "ok");
          candidate = {
            ...built,
            ...(await enrichServerSnapshotConfig(paths.projectRoot, built)),
          };
        } finally {
          closeSqlite(precheck.ctx);
        }
        if (!candidate.retainedCopy) return failRefresh(win, "db-copy-failed");
        const refusalCode = candidate.config.globalRefusal?.refusalCode;
        if (["cli-timeout", "cli-invalid-output", "db-copy-failed"].includes(refusalCode ?? "")) {
          cleanupCopy(candidate.retainedCopy.tmpDir, candidate.retainedCopy.copyPath);
          return failRefresh(win, refusalCode!);
        }
        ctx.publication = candidate;
        ctx.fullConfig = candidate.config;
        ctx.retainedCopy = candidate.retainedCopy;
        retained.add(candidate);
        const adopters = new Set<PanelWindow>([win, ...windowRegistry.all().filter((w) => w.navigation.liveMode)]);
        for (const adopter of adopters) {
          const timeline = adopter.navigation.activeTimeline;
          adopter.adoptedSnapshot = candidate;
          adopter.navigation.shownSeq = candidate.shownSeq;
          if (timeline && typeof timeline !== "string" && candidate.retainedCopy) {
            let historyCtx: SqliteContext | null = null;
            try {
              historyCtx = openReadOnlyCopy(candidate.retainedCopy.copyPath, paths.tenant);
              if (nodeExistsInDb(historyCtx, timeline.id)) {
                const data = openTimeline(historyCtx, timeline.id);
                adopter.navigation.activeTimeline = {
                  id: timeline.id,
                  data: {
                    ...data,
                    entries: data.entries.filter((entry) => candidate.shownSeq === null || entry.seq <= candidate.shownSeq),
                    afterChanges: data.afterChanges.filter((entry) => candidate.shownSeq === null || entry.seq <= candidate.shownSeq),
                  },
                };
              } else {
                adopter.navigation.activeTimeline = null;
                adopter.navigation.activeView = "config";
              }
            } catch {
              adopter.navigation.activeTimeline = null;
              adopter.navigation.activeView = "config";
            } finally {
              closeSqlite(historyCtx);
            }
          }
          adopter.refreshFailure = null;
          adopter.navigation.version += 1;
          adopter.navigation.updatedAt = new Date().toISOString();
          const clients = windowSseClients.get(adopter.windowId);
          if (clients) {
            const msg = `event: state_changed\ndata: ${JSON.stringify(addressedSnapshotEnvelope(adopter))}\n\n`;
            for (const send of clients) send(msg);
          }
        }
        cleanupUnreferenced();
        lastRun = { ok: true };
        return { ok: true as const, envelope: addressedSnapshotEnvelope(win) };
      } catch {
        return failRefresh(win, "db-unreadable-wal");
      } finally {
        completedRuns += 1;
        release();
      }
    },
    releaseUnreferenced: cleanupUnreferenced,
    pendingPayloadForWindow,
    writePendingSse,
    broadcastPendingSamples,
  };

  pollTimer = setInterval(samplePollMax, 2000);
  samplePollMax();

  function failRefresh(win: PanelWindow, code: string) {
    const runNumber = lastRun && !lastRun.ok ? completedRuns : completedRuns + 1;
    lastRun = { ok: false, code };
    win.refreshFailure = { code };
    const clients = windowSseClients.get(win.windowId);
    if (clients && failureEventRun.get(win.windowId) !== runNumber) {
      failureEventRun.set(win.windowId, runNumber);
      const msg = `event: refresh_failed\ndata: ${JSON.stringify({ windowId: win.windowId, refreshFailure: win.refreshFailure })}\n\n`;
      for (const send of clients) send(msg);
    }
    return { ok: false as const, code };
  }

  return ctx;
}

export function viewConfig(ctx: AppContext): PanelConfig {
  return configForFilter(ctx.fullConfig, ctx.state.filter);
}

export function legacySnapshotEnvelope(
  ctx: AppContext,
): { state: PanelState; config: PanelConfig } {
  return { state: ctx.state, config: viewConfig(ctx) };
}

/** Legacy publication reads (t01 POC envelope) for unaddressed HTTP only. */
export const snapshotEnvelope = legacySnapshotEnvelope;

export const MCP_NO_WINDOW = {
  error: { code: "no-window", message: "No active panel window" },
} as const;

export function addressedSnapshotEnvelope(
  win: PanelWindow,
): AddressedStateEnvelope {
  const state = addressedStateFromNavigation(win.navigation);
  const config = configForFilter(win.adoptedSnapshot.config, win.navigation.filter);
  const envelope: AddressedStateEnvelope = {
    state,
    config,
    windowId: win.windowId,
  };
  if (win.adoptedSnapshot.shownSeq !== null) {
    envelope.shownSeq = win.adoptedSnapshot.shownSeq;
  }
  if (win.navigation.liveMode) envelope.liveMode = true;
  if (win.refreshFailure) envelope.refreshFailure = win.refreshFailure;
  return envelope;
}

export function windowRuntime(ctx: AppContext, win: PanelWindow): PanelRuntime {
  const nav = win.navigation;
  return {
    get state() {
      return panelStateFromNavigation(nav);
    },
    set state(next: PanelState) {
      applyPanelStateToNavigation(nav, next);
    },
    fullConfig: win.adoptedSnapshot.config,
    sqliteCtx: ctx.sqliteCtx,
    dbStatus: ctx.dbStatus,
    enqueue: ctx.enqueue,
    broadcast(_state: PanelState, _config: PanelConfig) {
      const envelope = addressedSnapshotEnvelope(win);
      const msg = `event: state_changed\ndata: ${JSON.stringify(envelope)}\n\n`;
      const clients = ctx.windowSseClients.get(win.windowId);
      if (!clients) return;
      for (const send of clients) {
        send(msg);
      }
    },
    snapshot: {
      adoptedConfig: win.adoptedSnapshot.config,
      shownSeq: win.adoptedSnapshot.shownSeq,
      retainedCopy: win.adoptedSnapshot.retainedCopy,
      liveSqlite: ctx.sqliteCtx,
      graphProjection: win.adoptedSnapshot.graphProjection,
      citationIndex: win.adoptedSnapshot.citationIndex,
    },
    paths: ctx.paths,
    windowId: win.windowId,
    [GRAPH_NAV]: nav,
  } as PanelRuntime & {
    paths: ResolvedPaths;
    windowId: string;
    [GRAPH_NAV]: WindowNavigation;
  };
}

export async function dispatchWindowAction(
  ctx: AppContext,
  win: PanelWindow,
  name: string,
  actor: Actor,
  params: unknown,
): Promise<DispatchResult> {
  return dispatchAction(windowRuntime(ctx, win), name, actor, params);
}

export async function dispatchMcpAction(
  ctx: AppContext,
  name: string,
  params: unknown,
): Promise<DispatchResult | null> {
  const win = ctx.windowRegistry.mostRecent();
  if (!win) return null;
  return dispatchAction(windowRuntime(ctx, win), name, "mcp", params);
}

export async function dispatchAddressedAction(
  ctx: AppContext,
  win: PanelWindow,
  name: string,
  actor: Actor,
  params: unknown,
): Promise<DispatchResult> {
  const dispatched = await dispatchAction(
    windowRuntime(ctx, win),
    name,
    actor,
    params,
  );
  return dispatched;
}

export function passiveTimelineEnvelope(win: PanelWindow): {
  windowId: string;
  stateVersion: number;
  timeline: { id: string; data: unknown } | null;
} {
  const tl = win.navigation.activeTimeline;
  if (tl === null) {
    return {
      windowId: win.windowId,
      stateVersion: win.navigation.version,
      timeline: null,
    };
  }
  if (typeof tl === "string") {
    return {
      windowId: win.windowId,
      stateVersion: win.navigation.version,
      timeline: null,
    };
  }
  return {
    windowId: win.windowId,
    stateVersion: win.navigation.version,
    timeline: { id: tl.id, data: tl.data },
  };
}

export function ensureWindowSseSet(
  ctx: AppContext,
  windowId: string,
): Set<(data: string) => void> {
  let set = ctx.windowSseClients.get(windowId);
  if (!set) {
    set = new Set();
    ctx.windowSseClients.set(windowId, set);
  }
  return set;
}
