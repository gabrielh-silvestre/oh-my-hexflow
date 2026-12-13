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
import { nodeExistsInDb } from "./db-read.ts";
import {
  validateActionParams,
  actionExists,
  isActionParamsObject,
} from "./action-validate.ts";

export type Actor = "ui" | "embedded-agent" | "mcp" | "test";

export type PanelRuntime = {
  state: PanelState;
  fullConfig: PanelConfig;
  sqliteCtx: SqliteContext | null;
  dbStatus: string;
  enqueue: <T>(fn: () => Promise<T>) => Promise<T>;
  broadcast: (state: PanelState, config: PanelConfig) => void;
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

function planAction(
  runtime: PanelRuntime,
  name: string,
  params: Record<string, unknown>,
): PlanResult {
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

  const start = Date.now();
  let emitBroadcast: (() => void) | undefined;

  const result = await runtime.enqueue(async () => {
    const planned = planAction(runtime, name, params);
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

function planOpenItem(
  runtime: PanelRuntime,
  params: Record<string, unknown>,
): PlanResult {
  const id = params.id;
  if (typeof id !== "string" || !id) {
    return { ok: false, error: invalidInput("open_item requires id", { id }) };
  }
  const item = runtime.fullConfig.items.find((i) => i.id === id);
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

function planOpenTimeline(
  runtime: PanelRuntime,
  params: Record<string, unknown>,
): PlanResult {
  const id = params.id;
  if (typeof id !== "string" || !id) {
    return {
      ok: false,
      error: invalidInput("open_timeline requires id", { id }),
    };
  }
  const item = runtime.fullConfig.items.find((i) => i.id === id);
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
  const inDb =
    runtime.sqliteCtx && nodeExistsInDb(runtime.sqliteCtx, id);
  if (!item && !inDb) {
    return {
      ok: false,
      error: { error: { code: "item-not-found", message: `Item not found: ${id}` } },
    };
  }
  if (!runtime.sqliteCtx || runtime.dbStatus !== "ok") {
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
  const tl = openTimeline(runtime.sqliteCtx, id);
  const nextState: PanelState = {
    ...stateWithoutTimeline(runtime.state),
    selectedId: id,
    activeView: "timeline",
    activeTimeline: { id, data: tl },
  };
  return { ok: true, nextState, payload: { ...tl } };
}

function planHighlight(
  runtime: PanelRuntime,
  params: Record<string, unknown>,
): PlanResult {
  const ids = params.ids;
  if (!Array.isArray(ids) || !ids.every((x) => typeof x === "string")) {
    return {
      ok: false,
      error: invalidInput("highlight_items requires ids array", { ids }),
    };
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