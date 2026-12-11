import type {
  PanelConfig,
  PanelFilter,
  PanelState,
} from "../../web/src/state/types.ts";
import { DEFAULT_FILTER } from "../../web/src/state/types.ts";
import { applyFilter, computeCounts } from "./filter.ts";
import { logEvent } from "./log.ts";
import { openTimeline } from "./timeline.ts";
import type { SqliteContext } from "./sqlite.ts";
import { nodeExistsInDb } from "./db-read.ts";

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

function filteredConfig(
  runtime: PanelRuntime,
  filter: PanelFilter,
): PanelConfig {
  const items = applyFilter(runtime.fullConfig.items, filter);
  return { items, counts: computeCounts(items) };
}

function validateFilterPatch(
  patch: Record<string, unknown>,
): { ok: true } | { ok: false; details: unknown } {
  const allowed = new Set([
    "type",
    "origin",
    "alignment",
    "search",
    "blockingOnly",
    "event",
    "guidelineKind",
    "reset",
  ]);
  const rejected: string[] = [];
  for (const k of Object.keys(patch)) {
    if (!allowed.has(k)) rejected.push(k);
  }
  if (rejected.length) {
    return { ok: false, details: { rejected } };
  }
  return { ok: true };
}

function invalidInput(
  message: string,
  details: unknown,
): ActionResult {
  return { error: { code: "invalid-input", message, details } };
}

function commitSuccess(runtime: PanelRuntime, actor: Actor): void {
  runtime.state = {
    ...runtime.state,
    version: runtime.state.version + 1,
    lastActor: actor,
    updatedAt: new Date().toISOString(),
  };
  const config = filteredConfig(runtime, runtime.state.filter);
  runtime.broadcast(runtime.state, config);
}

export async function dispatchAction(
  runtime: PanelRuntime,
  name: string,
  actor: Actor,
  params: Record<string, unknown>,
): Promise<ActionResult> {
  const start = Date.now();
  const result = await runtime.enqueue(async () => {
    switch (name) {
      case "list_items":
        return execListItems(runtime, params);
      case "filter_items":
        return execFilterItems(runtime, params);
      case "open_item":
        return execOpenItem(runtime, params);
      case "list_misaligned":
        return execListMisaligned(runtime);
      case "open_timeline":
        return execOpenTimeline(runtime, params);
      case "highlight_items":
        return execHighlight(runtime, params);
      default:
        return {
          error: { code: "unknown-action", message: `Unknown action: ${name}` },
        };
    }
  });

  const ok = !("error" in result);
  if (ok) {
    commitSuccess(runtime, actor);
  }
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
  if (ok) {
    const config = filteredConfig(runtime, runtime.state.filter);
    return { ...result, stateVersion: runtime.state.version };
  }
  return result;
}

function execListItems(
  runtime: PanelRuntime,
  params: Record<string, unknown>,
): ActionResult {
  const v = validateFilterPatch(params);
  if (!v.ok) {
    return invalidInput("Invalid list_items params", v.details);
  }
  runtime.state = {
    ...runtime.state,
    activeView: "config",
    filter: { ...runtime.state.filter, ...(params as Partial<PanelFilter>) },
  };
  const config = filteredConfig(runtime, runtime.state.filter);
  return { items: config.items, counts: config.counts };
}

function execFilterItems(
  runtime: PanelRuntime,
  params: Record<string, unknown>,
): ActionResult {
  const v = validateFilterPatch(params);
  if (!v.ok) {
    return invalidInput("Invalid filter_items params", v.details);
  }
  if (params.reset === true) {
    runtime.state = { ...runtime.state, filter: { ...DEFAULT_FILTER } };
  }
  const patch = { ...params };
  delete patch.reset;
  runtime.state = {
    ...runtime.state,
    activeView: "config",
    filter: { ...runtime.state.filter, ...(patch as Partial<PanelFilter>) },
  };
  const config = filteredConfig(runtime, runtime.state.filter);
  return {
    filter: runtime.state.filter,
    items: config.items,
    counts: config.counts,
  };
}

function execListMisaligned(runtime: PanelRuntime): ActionResult {
  runtime.state = {
    ...runtime.state,
    activeView: "config",
    filter: { ...runtime.state.filter, alignment: "misaligned" },
  };
  const config = filteredConfig(runtime, runtime.state.filter);
  return { items: config.items, counts: config.counts };
}

function execOpenItem(
  runtime: PanelRuntime,
  params: Record<string, unknown>,
): ActionResult {
  const id = params.id;
  if (typeof id !== "string" || !id) {
    return invalidInput("open_item requires id", { id });
  }
  const item = runtime.fullConfig.items.find((i) => i.id === id);
  if (!item) {
    return { error: { code: "item-not-found", message: `Item not found: ${id}` } };
  }
  runtime.state = {
    ...runtime.state,
    selectedId: id,
    activeView: "config",
  };
  return { item };
}

function execOpenTimeline(
  runtime: PanelRuntime,
  params: Record<string, unknown>,
): ActionResult {
  const id = params.id;
  if (typeof id !== "string" || !id) {
    return invalidInput("open_timeline requires id", { id });
  }
  const item = runtime.fullConfig.items.find((i) => i.id === id);
  if (item && !item.historyAvailable) {
    return {
      error: {
        code: "history-unavailable",
        message: `History unavailable for ${id}`,
      },
    };
  }
  const inDb =
    runtime.sqliteCtx && nodeExistsInDb(runtime.sqliteCtx, id);
  if (!item && !inDb) {
    return { error: { code: "item-not-found", message: `Item not found: ${id}` } };
  }
  if (!runtime.sqliteCtx || runtime.dbStatus !== "ok") {
    return {
      error: {
        code: "history-unavailable",
        message: "Database not available for timeline",
      },
    };
  }
  runtime.state = {
    ...runtime.state,
    selectedId: id,
    activeView: "timeline",
  };
  const tl = openTimeline(runtime.sqliteCtx, id);
  return { ...tl };
}

function execHighlight(
  runtime: PanelRuntime,
  params: Record<string, unknown>,
): ActionResult {
  const ids = params.ids;
  if (!Array.isArray(ids) || !ids.every((x) => typeof x === "string")) {
    return invalidInput("highlight_items requires ids array", { ids });
  }
  const reason =
    params.reason === undefined
      ? null
      : typeof params.reason === "string"
        ? params.reason
        : null;
  runtime.state = {
    ...runtime.state,
    highlightedIds: ids as string[],
    highlightReason: reason,
  };
  return { highlightedIds: runtime.state.highlightedIds };
}

export function createFifoQueue(): <T>(fn: () => Promise<T>) => Promise<T> {
  let chain: Promise<unknown> = Promise.resolve();
  return <T>(fn: () => Promise<T>) => {
    const next = chain.then(fn);
    chain = next.catch(() => {});
    return next;
  };
}