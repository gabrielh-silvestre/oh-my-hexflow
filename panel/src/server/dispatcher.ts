import type {
  PanelConfig,
  PanelFilter,
  PanelState,
} from "../../web/src/state/types.ts";
import { DEFAULT_FILTER } from "../../web/src/state/types.ts";
import { configForFilter, normalizeFilter } from "./filter.ts";
import { logEvent } from "./log.ts";
import { openTimeline } from "./timeline.ts";
import type { SqliteContext } from "./sqlite.ts";
import { openReadOnlyCopy } from "./sqlite.ts";
import { nodeExistsInDb, readTenantMaxSeq } from "./db-read.ts";
import type { RetainedCopy } from "./snapshot.ts";
import {
  validateActionParams,
  actionExists,
  isActionParamsObject,
} from "./action-validate.ts";
import { dispatchGraphAction, isGraphAction } from "./routes-graph.ts";
import {
  dispatchRequestAction,
  isRequestAction,
} from "./routes-requests.ts";

export type Actor = "ui" | "embedded-agent" | "mcp" | "test";

export type SnapshotScope = {
  adoptedConfig: PanelConfig;
  shownSeq: number | null;
  retainedCopy: RetainedCopy | null;
  liveSqlite: SqliteContext | null;
};

export type PanelRuntime = {
  state: PanelState;
  fullConfig: PanelConfig;
  sqliteCtx: SqliteContext | null;
  dbStatus: string;
  enqueue: <T>(fn: () => Promise<T>) => Promise<T>;
  broadcast: (state: PanelState, config: PanelConfig) => void;
  snapshot?: SnapshotScope;
};

type ActionResult =
  | Record<string, unknown>
  | { error: { code: string; message: string; details?: unknown } };

type PlanResult =
  | { ok: true; nextState: PanelState; payload: Record<string, unknown> }
  | { ok: false; error: ActionResult };

export type DispatchResult = {
  result: ActionResult;
  emitBroadcast?: () => void;
};

export function flushActionBroadcast(emit?: () => void): void {
  emit?.();
}

function invalidInput(
  message: string,
  details: unknown,
): ActionResult {
  return { error: { code: "invalid-input", message, details } };
}

function bumpVersion(state: PanelState, actor: Actor): PanelState {
  return {
    ...state,
    version: state.version + 1,
    lastActor: actor,
    updatedAt: new Date().toISOString(),
  };
}

function stateWithoutTimeline(state: PanelState): PanelState {
  return { ...state, activeTimeline: null };
}

function planConfigView(
  runtime: PanelRuntime,
  nextFilter: PanelFilter,
  extraPayload: Record<string, unknown> = {},
): PlanResult {
  const nextState: PanelState = {
    ...stateWithoutTimeline(runtime.state),
    activeView: "config",
    filter: nextFilter,
  };
  const config = configForFilter(runtime.fullConfig, nextFilter);
  return {
    ok: true,
    nextState,
    payload: {
      items: config.items,
      counts: config.counts,
      ...extraPayload,
    },
  };
}

function adoptedItems(runtime: PanelRuntime) {
  return runtime.snapshot?.adoptedConfig.items ?? runtime.fullConfig.items;
}

export function findItemInAdoptedSnapshot(
  runtime: PanelRuntime,
  id: string,
) {
  return adoptedItems(runtime).find((i) => i.id === id);
}

function itemInAdoptedSnapshot(runtime: PanelRuntime, id: string) {
  return adoptedItems(runtime).some((i) => i.id === id);
}

async function pendingRecordsForRefusal(
  runtime: PanelRuntime,
): Promise<number | null> {
  const shownSeq = runtime.snapshot?.shownSeq;
  if (shownSeq === null || shownSeq === undefined) return null;
  const live = runtime.snapshot?.liveSqlite ?? runtime.sqliteCtx;
  if (!live || runtime.dbStatus !== "ok") return null;
  const max = readTenantMaxSeq(live);
  return Math.max(0, max - shownSeq);
}

function notInSnapshotRefusal(
  id: string,
  pendingRecords: number | null,
): ActionResult {
  return {
    error: {
      code: "not-in-snapshot",
      message: `Item not in snapshot: ${id}`,
      details: { id, pendingRecords },
    },
  };
}

export async function refuseNotInSnapshot(
  runtime: PanelRuntime,
  id: string,
): Promise<ActionResult | null> {
  if (!runtime.snapshot) return null;
  if (itemInAdoptedSnapshot(runtime, id)) return null;
  const pendingRecords = await pendingRecordsForRefusal(runtime);
  return notInSnapshotRefusal(id, pendingRecords);
}

function timelineSqlite(runtime: PanelRuntime): SqliteContext | null {
  const copy = runtime.snapshot?.retainedCopy;
  if (copy) {
    return openReadOnlyCopy(copy.copyPath, runtime.state.tenant);
  }
  return runtime.sqliteCtx;
}

function capTimelinePayload<
  T extends {
    entries: { seq: number }[];
    afterChanges: { seq: number }[];
  },
>(tl: T, shownSeq: number | null): T {
  if (shownSeq === null) return tl;
  return {
    ...tl,
    entries: tl.entries.filter((e) => e.seq <= shownSeq),
    afterChanges: tl.afterChanges.filter((e) => e.seq <= shownSeq),
  };
}

async function planAction(
  runtime: PanelRuntime,
  name: string,
  params: Record<string, unknown>,
): Promise<PlanResult> {
  switch (name) {
    case "list_items":
      return planListItems(runtime, params);
    case "filter_items":
      return planFilterItems(runtime, params);
    case "open_item":
      return planOpenItem(runtime, params);
    case "list_misaligned":
      return planListMisaligned(runtime);
    case "open_timeline":
      return planOpenTimeline(runtime, params);
    case "highlight_items":
      return planHighlight(runtime, params);
    default:
      return {
        ok: false,
        error: {
          error: { code: "unknown-action", message: `Unknown action: ${name}` },
        },
      };
  }
}

export async function dispatchAction(
  runtime: PanelRuntime,
  name: string,
  actor: Actor,
  params: unknown,
): Promise<DispatchResult> {
  if (!actionExists(name)) {
    return {
      result: {
        error: { code: "unknown-action", message: `Unknown action: ${name}` },
      },
    };
  }
  if (!isActionParamsObject(params)) {
    return {
      result: invalidInput(`Invalid ${name} params`, {
        expected: "object",
        received: typeof params,
      }),
    };
  }
  const validation = validateActionParams(name, params);
  if (!validation.ok) {
    return {
      result: invalidInput(`Invalid ${name} params`, validation.details),
    };
  }

  if (isGraphAction(name)) {
    return dispatchGraphAction(runtime, name, actor, params);
  }
  if (isRequestAction(name)) {
    return dispatchRequestAction(runtime, name, actor, params);
  }

  const start = Date.now();
  let emitBroadcast: (() => void) | undefined;

  const result = await runtime.enqueue(async () => {
    const planned = await planAction(runtime, name, params);
    if (!planned.ok) {
      return planned.error;
    }
    const versioned = bumpVersion(planned.nextState, actor);
    const committedConfig = configForFilter(
      runtime.fullConfig,
      versioned.filter,
    );
    runtime.state = versioned;
    emitBroadcast = () => runtime.broadcast(versioned, committedConfig);
    return {
      ...planned.payload,
      stateVersion: versioned.version,
    };
  });

  const ok = !("error" in result);
  const errorCode =
    "error" in result ? (result.error as { code: string }).code : undefined;
  logEvent({
    event: "action_executed",
    action: name,
    actor,
    version: runtime.state.version,
    durationMs: Date.now() - start,
    ok,
    ...(errorCode ? { errorCode } : {}),
  });
  return {
    result,
    emitBroadcast: ok ? emitBroadcast : undefined,
  };
}

function planListItems(
  runtime: PanelRuntime,
  params: Record<string, unknown>,
): PlanResult {
  const nextFilter = {
    ...runtime.state.filter,
    ...(params as Partial<PanelFilter>),
  };
  return planConfigView(runtime, nextFilter);
}

function planFilterItems(
  runtime: PanelRuntime,
  params: Record<string, unknown>,
): PlanResult {
  let filter = runtime.state.filter;
  if (params.reset === true) {
    filter = { ...DEFAULT_FILTER };
  }
  const patch = { ...params };
  delete patch.reset;
  const merged = { ...filter, ...(patch as Partial<PanelFilter>) };
  const nextFilter = normalizeFilter(merged, patch as Partial<PanelFilter>);
  return planConfigView(runtime, nextFilter, { filter: nextFilter });
}

function planListMisaligned(runtime: PanelRuntime): PlanResult {
  const merged = { ...runtime.state.filter, alignment: "misaligned" as const };
  const nextFilter = normalizeFilter(merged, {});
  return planConfigView(runtime, nextFilter);
}

async function planOpenItem(
  runtime: PanelRuntime,
  params: Record<string, unknown>,
): Promise<PlanResult> {
  const id = params.id;
  if (typeof id !== "string" || !id) {
    return { ok: false, error: invalidInput("open_item requires id", { id }) };
  }
  const refusal = await refuseNotInSnapshot(runtime, id);
  if (refusal) {
    return { ok: false, error: refusal };
  }
  const item = adoptedItems(runtime).find((i) => i.id === id);
  if (!item) {
    return {
      ok: false,
      error: { error: { code: "item-not-found", message: `Item not found: ${id}` } },
    };
  }
  const nextState: PanelState = {
    ...stateWithoutTimeline(runtime.state),
    selectedId: id,
    activeView: "config",
  };
  return { ok: true, nextState, payload: { item } };
}

async function planOpenTimeline(
  runtime: PanelRuntime,
  params: Record<string, unknown>,
): Promise<PlanResult> {
  const id = params.id;
  if (typeof id !== "string" || !id) {
    return {
      ok: false,
      error: invalidInput("open_timeline requires id", { id }),
    };
  }
  const item = adoptedItems(runtime).find((i) => i.id === id);
  const scoped = runtime.snapshot !== undefined;
  const historyCtx = timelineSqlite(runtime);
  const inDb = historyCtx ? nodeExistsInDb(historyCtx, id) : false;

  if (scoped && !runtime.snapshot?.retainedCopy) {
    const refusal = await refuseNotInSnapshot(runtime, id);
    if (refusal) {
      return { ok: false, error: refusal };
    }
  } else if (scoped && runtime.snapshot?.retainedCopy) {
    if (!item && !inDb) {
      const pendingRecords = await pendingRecordsForRefusal(runtime);
      return {
        ok: false,
        error: notInSnapshotRefusal(id, pendingRecords),
      };
    }
  }

  if (item && !item.historyAvailable) {
    return {
      ok: false,
      error: {
        error: {
          code: "history-unavailable",
          message: "Histórico indisponível para itens só arquivo.",
        },
      },
    };
  }
  if (!item && !inDb) {
    return {
      ok: false,
      error: { error: { code: "item-not-found", message: `Item not found: ${id}` } },
    };
  }
  if (!historyCtx || runtime.dbStatus !== "ok") {
    return {
      ok: false,
      error: {
        error: {
          code: "history-unavailable",
          message: "Database not available for timeline",
        },
      },
    };
  }
  let tl = openTimeline(historyCtx, id);
  tl = capTimelinePayload(
    tl,
    runtime.snapshot?.shownSeq ?? null,
  );
  const nextState: PanelState = {
    ...stateWithoutTimeline(runtime.state),
    selectedId: id,
    activeView: "timeline",
    activeTimeline: { id, data: tl },
  };
  return { ok: true, nextState, payload: { ...tl } };
}

async function planHighlight(
  runtime: PanelRuntime,
  params: Record<string, unknown>,
): Promise<PlanResult> {
  const ids = params.ids;
  if (!Array.isArray(ids) || !ids.every((x) => typeof x === "string")) {
    return {
      ok: false,
      error: invalidInput("highlight_items requires ids array", { ids }),
    };
  }
  for (const id of ids as string[]) {
    const refusal = await refuseNotInSnapshot(runtime, id);
    if (refusal) {
      return { ok: false, error: refusal };
    }
  }
  const reason =
    params.reason === undefined
      ? null
      : typeof params.reason === "string"
        ? params.reason
        : null;
  const nextState: PanelState = {
    ...stateWithoutTimeline(runtime.state),
    highlightedIds: ids as string[],
    highlightReason: reason,
  };
  return {
    ok: true,
    nextState,
    payload: { highlightedIds: nextState.highlightedIds },
  };
}

export function createFifoQueue(): <T>(fn: () => Promise<T>) => Promise<T> {
  let chain: Promise<unknown> = Promise.resolve();
  return <T>(fn: () => Promise<T>) => {
    const next = chain.then(fn);
    chain = next.catch(() => {});
    return next;
  };
}