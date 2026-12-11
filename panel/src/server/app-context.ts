import type { DbStatus, PanelConfig, PanelState } from "../../web/src/state/types.ts";
import { DEFAULT_FILTER } from "../../web/src/state/types.ts";
import type { ResolvedPaths } from "./resolve.ts";
import { logEvent } from "./log.ts";
import { sqlitePrecheck, closeSqlite, type SqliteContext } from "./sqlite.ts";
import { refreshConfig } from "./build-config.ts";
import {
  createFifoQueue,
  type PanelRuntime,
} from "./dispatcher.ts";
import { applyFilter, computeCounts } from "./filter.ts";

export type AppContext = PanelRuntime & {
  paths: ResolvedPaths;
  effectivePort: number;
  sseClients: Set<(data: string) => void>;
  updateFullConfig: (config: PanelConfig, dbStatus: DbStatus) => void;
  refresh: () => Promise<PanelConfig>;
};

export async function createAppContext(
  paths: ResolvedPaths,
): Promise<AppContext> {
  const pre = sqlitePrecheck(paths.effectiveDbPath, paths.tenant);
  let sqliteCtx: SqliteContext | null = pre.ok ? pre.ctx : null;
  const dbStatus: DbStatus = pre.ok ? "ok" : pre.status;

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
  };

  let fullConfig: PanelConfig = { items: [], counts: { total: 0, aligned: 0, misaligned: 0, provenanceUnavailable: 0 } };

  const sseClients = new Set<(data: string) => void>();

  const broadcast = (state: PanelState, config: PanelConfig) => {
    const envelope = JSON.stringify({ state, config });
    const msg = `event: state_changed\ndata: ${envelope}\n\n`;
    for (const send of sseClients) {
      send(msg);
    }
  };

  const ctx: AppContext = {
    paths,
    effectivePort: 0,
    state: initialState,
    fullConfig,
    sqliteCtx,
    dbStatus,
    enqueue: createFifoQueue(),
    broadcast,
    sseClients,
    updateFullConfig(config, status) {
      fullConfig = config;
      ctx.fullConfig = config;
      ctx.dbStatus = status;
    },
    async refresh() {
      const pre2 = sqlitePrecheck(paths.effectiveDbPath, paths.tenant);
      closeSqlite(sqliteCtx);
      sqliteCtx = pre2.ok ? pre2.ctx : null;
      ctx.sqliteCtx = sqliteCtx;
      const status: DbStatus = pre2.ok ? "ok" : pre2.status;
      try {
        const result = await refreshConfig(
          paths.projectRoot,
          paths.effectiveDbPath,
          paths.omhlDataRoot,
          paths.tenant,
          sqliteCtx,
          status,
        );
        ctx.updateFullConfig(result.config, result.dbStatus);
        return result.config;
      } catch (e) {
        const msg = String(e);
        if (
          msg.includes("SQLITE_BUSY") ||
          msg.includes("database is locked")
        ) {
          logEvent({ event: "sqlite_read_error", code: "db-busy" });
          ctx.updateFullConfig(ctx.fullConfig, "db-busy");
          return ctx.fullConfig;
        }
        throw e;
      }
    },
  };

  await ctx.refresh();
  return ctx;
}

export function viewConfig(ctx: AppContext): PanelConfig {
  const items = applyFilter(ctx.fullConfig.items, ctx.state.filter);
  return { items, counts: computeCounts(items) };
}

export function snapshotEnvelope(ctx: AppContext): { state: PanelState; config: PanelConfig } {
  return { state: ctx.state, config: viewConfig(ctx) };
}