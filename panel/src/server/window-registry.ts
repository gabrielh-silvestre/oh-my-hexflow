import { randomUUID } from "node:crypto";
import type {
  GraphFilter,
  PanelState,
  ZoomFrame,
} from "../../web/src/state/types.ts";
import { DEFAULT_FILTER } from "../../web/src/state/types.ts";
import type { ServerSnapshot } from "./snapshot.ts";

const WINDOW_TTL_MS = 86_400_000;

export type WindowNavigation = PanelState & {
  zoomStack: ZoomFrame[];
  graphFilter: GraphFilter | null;
  trailLens: "retro";
  liveMode: boolean;
  shownSeq: number | null;
  lastUsedSeq: number;
};

export type PanelWindow = {
  readonly windowId: string;
  navigation: WindowNavigation;
  adoptedSnapshot: ServerSnapshot;
  refreshFailure: { code: string } | null;
};

export type WindowRegistry = {
  bootstrap(
    publication: ServerSnapshot,
    options: { tenant: string; windowId?: string; clone?: boolean },
  ): PanelWindow | undefined;
  get(windowId: string): PanelWindow | undefined;
  markOwnerUse(windowId: string): void;
  mostRecent(): PanelWindow | undefined;
  all(): PanelWindow[];
};

type InternalWindow = PanelWindow & {
  lastOwnerUseAt: number;
};

export function panelStateFromNavigation(nav: WindowNavigation): PanelState {
  return {
    version: nav.version,
    lastActor: nav.lastActor,
    updatedAt: nav.updatedAt,
    tenant: nav.tenant,
    activeView: nav.activeView,
    selectedId: nav.selectedId,
    highlightedIds: nav.highlightedIds,
    highlightReason: nav.highlightReason,
    filter: nav.filter,
    activeTimeline: nav.activeTimeline,
  };
}

export function applyPanelStateToNavigation(
  nav: WindowNavigation,
  state: PanelState,
): void {
  nav.version = state.version;
  nav.lastActor = state.lastActor;
  nav.updatedAt = state.updatedAt;
  nav.tenant = state.tenant;
  nav.activeView = state.activeView;
  nav.selectedId = state.selectedId;
  nav.highlightedIds = state.highlightedIds;
  nav.highlightReason = state.highlightReason;
  nav.filter = state.filter;
  nav.activeTimeline = state.activeTimeline;
}

function cloneActiveTimeline(
  timeline: WindowNavigation["activeTimeline"],
): WindowNavigation["activeTimeline"] {
  if (timeline === null) return null;
  if (typeof timeline === "string") {
    return timeline as WindowNavigation["activeTimeline"];
  }
  return { id: timeline.id, data: timeline.data };
}

function freshNavigation(tenant: string, nowMs: number): WindowNavigation {
  return {
    version: 1,
    lastActor: null,
    updatedAt: new Date(nowMs).toISOString(),
    tenant,
    activeView: "config",
    selectedId: null,
    highlightedIds: [],
    highlightReason: null,
    filter: { ...DEFAULT_FILTER },
    activeTimeline: null,
    zoomStack: [],
    graphFilter: null,
    trailLens: "retro",
    liveMode: false,
    shownSeq: null,
    lastUsedSeq: 0,
  };
}

function cloneNavigationFrom(
  source: WindowNavigation,
  tenant: string,
  nowMs: number,
): WindowNavigation {
  return {
    version: 1,
    lastActor: null,
    updatedAt: new Date(nowMs).toISOString(),
    tenant,
    activeView: source.activeView,
    selectedId: source.selectedId,
    highlightedIds: [...source.highlightedIds],
    highlightReason: source.highlightReason,
    filter: { ...source.filter },
    activeTimeline: cloneActiveTimeline(source.activeTimeline),
    zoomStack: [],
    graphFilter: source.graphFilter,
    trailLens: source.trailLens,
    liveMode: source.liveMode,
    shownSeq: null,
    lastUsedSeq: 0,
  };
}

export function createWindowRegistry(now: () => number = Date.now): WindowRegistry {
  const windows = new Map<string, InternalWindow>();
  let recencyCounter = 0;

  const isEligible = (w: InternalWindow): boolean =>
    now() - w.lastOwnerUseAt < WINDOW_TTL_MS;

  const purgeExpired = (): void => {
    for (const [id, w] of windows) {
      if (!isEligible(w)) windows.delete(id);
    }
  };

  const adoptPublication = (w: InternalWindow, publication: ServerSnapshot): void => {
    if (w.adoptedSnapshot !== publication) {
      w.refreshFailure = null;
    }
    w.adoptedSnapshot = publication;
    w.navigation.shownSeq = publication.shownSeq;
  };

  const recordOwnerUse = (w: InternalWindow): void => {
    w.lastOwnerUseAt = now();
    recencyCounter += 1;
    w.navigation.lastUsedSeq = recencyCounter;
  };

  const register = (
    navigation: WindowNavigation,
    publication: ServerSnapshot,
  ): PanelWindow => {
    const windowId = randomUUID();
    const entry: InternalWindow = {
      windowId,
      navigation,
      adoptedSnapshot: publication,
      refreshFailure: null,
      lastOwnerUseAt: now(),
    };
    windows.set(windowId, entry);
    recordOwnerUse(entry);
    adoptPublication(entry, publication);
    return entry;
  };

  return {
    bootstrap(publication, options) {
      purgeExpired();
      const { tenant, windowId, clone } = options;

      if (clone) {
        if (!windowId) return undefined;
        const source = windows.get(windowId);
        if (!source || !isEligible(source)) return undefined;
        const navigation = cloneNavigationFrom(source.navigation, tenant, now());
        return register(navigation, publication);
      }

      if (windowId) {
        const existing = windows.get(windowId);
        if (existing && isEligible(existing)) {
          adoptPublication(existing, publication);
          recordOwnerUse(existing);
          return existing;
        }
        const navigation = freshNavigation(tenant, now());
        return register(navigation, publication);
      }

      const navigation = freshNavigation(tenant, now());
      return register(navigation, publication);
    },

    get(windowId) {
      purgeExpired();
      const w = windows.get(windowId);
      if (!w || !isEligible(w)) return undefined;
      return w;
    },

    markOwnerUse(windowId) {
      purgeExpired();
      const w = windows.get(windowId);
      if (!w || !isEligible(w)) return;
      recordOwnerUse(w);
    },

    mostRecent() {
      purgeExpired();
      let best: InternalWindow | undefined;
      for (const w of windows.values()) {
        if (!isEligible(w)) continue;
        if (!best || w.navigation.lastUsedSeq > best.navigation.lastUsedSeq) {
          best = w;
        }
      }
      return best;
    },
    all() {
      purgeExpired();
      return [...windows.values()];
    },
  };
}
