import type { PanelConfig, PanelState } from "./state/types.ts";
import type {
  GraphFilter,
  GraphProjection,
  TrailData,
  ZoomFrame,
} from "./state/types-graph.ts";

const WINDOW_STORAGE_KEY = "omhl.panel.windowId";
const BROADCAST_CHANNEL = "omhl.panel.window";
const PROBE_WAIT_MS = 250;

export type AddressedEnvelope = {
  state: PanelState & {
    activeTimeline?: string | PanelState["activeTimeline"] | null;
  };
  config: PanelConfig;
  windowId: string;
  shownSeq?: number;
  liveMode?: boolean;
  refreshFailure?: { code: string };
};

export type PendingEventPayload = {
  windowId: string;
  maxSeq: number | null;
  pendingRecords: number | null;
};

export type RefreshFailedPayload = {
  windowId: string;
  refreshFailure: { code: string };
};

export type PassiveTimelineResponse = {
  windowId: string;
  stateVersion: number;
  timeline: { id: string; data: unknown } | null;
};

type WindowErrorBody = { error: { code: string; message: string } };

let currentWindowId: string | null = null;
let sessionPersistEnabled = true;
let broadcastAvailable = true;
let windowRebindHandler: ((envelope: AddressedEnvelope) => void) | null = null;

export function setPanelWindowRebindHandler(
  handler: ((envelope: AddressedEnvelope) => void) | null,
): void {
  windowRebindHandler = handler;
}

function readStoredWindowId(): string | null {
  try {
    return sessionStorage.getItem(WINDOW_STORAGE_KEY);
  } catch {
    sessionPersistEnabled = false;
    return null;
  }
}

function writeStoredWindowId(id: string): void {
  currentWindowId = id;
  if (!sessionPersistEnabled) return;
  try {
    sessionStorage.setItem(WINDOW_STORAGE_KEY, id);
  } catch {
    sessionPersistEnabled = false;
  }
}

function clearStoredWindowId(): void {
  try {
    sessionStorage.removeItem(WINDOW_STORAGE_KEY);
  } catch {
    sessionPersistEnabled = false;
  }
}

function isWindowNotFound(res: Response, body: unknown): boolean {
  if (res.status !== 404) return false;
  if (!body || typeof body !== "object") return false;
  const err = (body as WindowErrorBody).error;
  return err?.code === "window-not-found";
}

async function probeWindowInUse(windowId: string): Promise<boolean> {
  if (!broadcastAvailable) return false;
  let channel: BroadcastChannel;
  try {
    channel = new BroadcastChannel(BROADCAST_CHANNEL);
  } catch {
    broadcastAvailable = false;
    return false;
  }
  const requestId = crypto.randomUUID();
  return new Promise((resolve) => {
    let settled = false;
    const finish = (inUse: boolean) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      channel.removeEventListener("message", onMessage);
      channel.close();
      resolve(inUse);
    };
    const onMessage = (ev: MessageEvent) => {
      const data = ev.data;
      if (!data || typeof data !== "object") return;
      const msg = data as Record<string, unknown>;
      if (msg.type !== "in-use") return;
      if (msg.windowId !== windowId) return;
      if (msg.requestId !== requestId) return;
      finish(true);
    };
    channel.addEventListener("message", onMessage);
    channel.postMessage({ type: "probe", windowId, requestId });
    const timer = setTimeout(() => finish(false), PROBE_WAIT_MS);
  });
}

export function startWindowBroadcastListener(boundWindowId: string): () => void {
  if (!broadcastAvailable) return () => {};
  let channel: BroadcastChannel;
  try {
    channel = new BroadcastChannel(BROADCAST_CHANNEL);
  } catch {
    broadcastAvailable = false;
    return () => {};
  }
  const onMessage = (ev: MessageEvent) => {
    const data = ev.data;
    if (!data || typeof data !== "object") return;
    const msg = data as Record<string, unknown>;
    if (msg.type !== "probe") return;
    if (msg.windowId !== boundWindowId) return;
    if (typeof msg.requestId !== "string") return;
    channel.postMessage({
      type: "in-use",
      windowId: boundWindowId,
      requestId: msg.requestId,
    });
  };
  channel.addEventListener("message", onMessage);
  return () => {
    channel.removeEventListener("message", onMessage);
    channel.close();
  };
}

async function fetchBootstrap(options: {
  windowId?: string;
  clone?: boolean;
}): Promise<AddressedEnvelope> {
  const params = new URLSearchParams({ bootstrap: "1" });
  if (options.clone) params.set("clone", "1");
  const headers: Record<string, string> = {};
  if (options.windowId) headers["X-Panel-Window"] = options.windowId;
  const res = await fetch(`/api/state?${params}`, { headers });
  const body = await res.json();
  if (isWindowNotFound(res, body)) {
    const fresh = await fetch("/api/state?bootstrap=1");
    const freshBody = await fresh.json();
    if (!fresh.ok) throw new Error("bootstrap failed");
    return freshBody as AddressedEnvelope;
  }
  if (!res.ok) throw new Error("bootstrap failed");
  return body as AddressedEnvelope;
}

function isDocumentReloadNavigation(): boolean {
  const nav = performance.getEntriesByType("navigation")[0] as
    | PerformanceNavigationTiming
    | undefined;
  return nav?.type === "reload" || nav?.type === "back_forward";
}

export async function bootstrapBrowserWindow(): Promise<AddressedEnvelope> {
  const saved = readStoredWindowId();
  const documentReload = isDocumentReloadNavigation();
  let useClone = false;
  let headerId: string | undefined;

  if (saved) {
    let channelInUse = false;
    if (broadcastAvailable) {
      channelInUse = await probeWindowInUse(saved);
    }
    if (!broadcastAvailable) {
      useClone = true;
      headerId = saved;
    } else if (channelInUse) {
      useClone = true;
      headerId = saved;
    } else if (documentReload) {
      headerId = saved;
    }
  }

  const envelope = await fetchBootstrap({
    windowId: headerId,
    clone: useClone,
  });
  writeStoredWindowId(envelope.windowId);
  return envelope;
}

export async function rebootstrapAfterStaleId(): Promise<AddressedEnvelope> {
  clearStoredWindowId();
  currentWindowId = null;
  const envelope = await fetchBootstrap({});
  writeStoredWindowId(envelope.windowId);
  return envelope;
}

export function getPanelWindowId(): string | null {
  return currentWindowId ?? readStoredWindowId();
}

export function panelHeaders(): Record<string, string> {
  const id = getPanelWindowId();
  if (!id) return {};
  return { "X-Panel-Window": id };
}

export function panelStateFromEnvelope(envelope: AddressedEnvelope): PanelState {
  const raw = envelope.state;
  const activeTimeline = raw.activeTimeline;
  let mapped: PanelState["activeTimeline"] = null;
  if (typeof activeTimeline === "string") {
    mapped = { id: activeTimeline, data: null };
  } else if (
    activeTimeline &&
    typeof activeTimeline === "object" &&
    "id" in activeTimeline
  ) {
    mapped = activeTimeline as PanelState["activeTimeline"];
  }
  const { activeTimeline: _drop, ...rest } = raw;
  return { ...(rest as PanelState), activeTimeline: mapped };
}

export function envelopeFromAddressed(raw: AddressedEnvelope): {
  state: PanelState;
  config: PanelConfig;
} {
  return {
    state: panelStateFromEnvelope(raw),
    config: raw.config,
  };
}

async function handleStaleWindowResponse(
  res: Response,
  body: unknown,
): Promise<boolean> {
  if (!isWindowNotFound(res, body)) return false;
  const fresh = await rebootstrapAfterStaleId();
  windowRebindHandler?.(fresh);
  return true;
}

export async function fetchAddressedState(): Promise<AddressedEnvelope | null> {
  const id = getPanelWindowId();
  if (!id) return null;
  const res = await fetch("/api/state", {
    headers: { "X-Panel-Window": id },
  });
  const body = await res.json();
  if (await handleStaleWindowResponse(res, body)) return null;
  if (!res.ok) return null;
  return body as AddressedEnvelope;
}

export async function postAction(
  name: string,
  params: Record<string, unknown> = {},
): Promise<unknown> {
  const res = await fetch(`/api/actions/${name}`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      ...panelHeaders(),
    },
    body: JSON.stringify({ actor: "ui", params }),
  });
  const body = await res.json();
  await handleStaleWindowResponse(res, body);
  return body;
}

async function postAddressedActionRaw(
  name: string,
  params: Record<string, unknown>,
): Promise<{ status: number; body: unknown }> {
  const res = await fetch(`/api/actions/${name}`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      ...panelHeaders(),
    },
    body: JSON.stringify({ actor: "ui", params }),
  });
  const body = await res.json();
  await handleStaleWindowResponse(res, body);
  return { status: res.status, body };
}

export async function postSetLiveMode(
  liveMode: boolean,
): Promise<{ status: number; body: unknown }> {
  return postAddressedActionRaw("set_live_mode", { liveMode });
}

export async function postRefreshRequest(
  automatic: boolean,
): Promise<{ status: number; body: unknown }> {
  const params = automatic ? { automatic: true } : {};
  return postAddressedActionRaw("refresh", params);
}

const LIVE_WATERMARK_KEY = "omhl.panel.liveRefreshMax";

export function readLiveRefreshWatermark(windowId: string): number | null {
  try {
    const raw = sessionStorage.getItem(`${LIVE_WATERMARK_KEY}:${windowId}`);
    if (raw === null) return null;
    const n = Number(raw);
    return Number.isFinite(n) ? n : null;
  } catch {
    return null;
  }
}

export function writeLiveRefreshWatermark(
  windowId: string,
  maxSeq: number,
): void {
  try {
    sessionStorage.setItem(`${LIVE_WATERMARK_KEY}:${windowId}`, String(maxSeq));
  } catch {
    /* page memory fallback handled by callers */
  }
}

export async function fetchPassiveTimeline(): Promise<PassiveTimelineResponse | null> {
  const res = await fetch("/api/timeline", { headers: panelHeaders() });
  const body = await res.json();
  if (await handleStaleWindowResponse(res, body)) return null;
  if (!res.ok) return null;
  return body as PassiveTimelineResponse;
}

export async function fetchHealth(): Promise<{ dbStatus?: string }> {
  const res = await fetch("/health");
  return res.json();
}

export type GraphSnapshot = {
  windowId: string;
  shownSeq?: number;
  filter: GraphFilter;
  selectedId: string | null;
  projection: GraphProjection;
  canZoomBack?: boolean;
  zoomStack?: ZoomFrame[];
  defaultTrailId?: string | null;
};

export async function fetchGraphSnapshot(): Promise<GraphSnapshot | null> {
  const res = await fetch("/api/graph", { headers: panelHeaders() });
  const body = await res.json();
  if (await handleStaleWindowResponse(res, body)) return null;
  if (!res.ok) return null;
  return body as GraphSnapshot;
}

export async function fetchTrailForWorkItem(
  id: string,
): Promise<{ trail: TrailData } | { error: { code: string; message: string } }> {
  const params = new URLSearchParams({ id });
  const res = await fetch(`/api/window/trail?${params}`, {
    headers: panelHeaders(),
  });
  const body = await res.json();
  await handleStaleWindowResponse(res, body);
  return body as { trail: TrailData } | { error: { code: string; message: string } };
}

export async function fetchRevisionsForItem(
  id: string,
): Promise<Record<string, unknown>> {
  const params = new URLSearchParams({ id });
  const res = await fetch(`/api/window/revisions?${params}`, {
    headers: panelHeaders(),
  });
  const body = await res.json();
  await handleStaleWindowResponse(res, body);
  return body as Record<string, unknown>;
}

export async function postGraphAction(
  name: string,
  params: Record<string, unknown> = {},
): Promise<unknown> {
  return postAction(name, params);
}

export type ConnectEventsCallbacks = {
  onEnvelope: (envelope: { state: PanelState; config: PanelConfig }) => void;
  onAddressedEnvelope?: (envelope: AddressedEnvelope) => void;
  onPending?: (payload: PendingEventPayload) => void;
  onRefreshFailed?: (payload: RefreshFailedPayload) => void;
  onDbStatus: (status: string) => void;
  onReconnect?: () => void;
  onWindowRebound?: (envelope: AddressedEnvelope) => void;
  onServerUnreachable?: () => void;
  onServerReachable?: () => void;
};

const UNREACHABLE_AFTER_MS = 5000;
const RETRY_WHILE_DOWN_MS = 2000;
const RETRY_DURING_GRACE_MS = 500;

export function connectEvents(callbacks: ConnectEventsCallbacks): () => void {
  let es: EventSource | null = null;
  let generation = 0;
  let recoveryInFlight = false;
  let retryTimer: ReturnType<typeof setTimeout> | null = null;
  let unreachableSince: number | null = null;
  let unreachableAnnounced = false;

  const clearRetry = () => {
    if (retryTimer !== null) {
      clearTimeout(retryTimer);
      retryTimer = null;
    }
  };

  const noteHttpResponse = (): void => {
    unreachableSince = null;
    unreachableAnnounced = false;
    callbacks.onServerReachable?.();
  };

  const noteNetworkFailure = (): void => {
    if (unreachableSince === null) {
      unreachableSince = Date.now();
    }
    if (
      !unreachableAnnounced &&
      Date.now() - unreachableSince >= UNREACHABLE_AFTER_MS
    ) {
      unreachableAnnounced = true;
      callbacks.onServerUnreachable?.();
    }
  };

  const scheduleRecoveryOpen = (): void => {
    const delay =
      unreachableSince !== null &&
      Date.now() - unreachableSince >= UNREACHABLE_AFTER_MS
        ? RETRY_WHILE_DOWN_MS
        : unreachableSince !== null
          ? Math.min(
              RETRY_DURING_GRACE_MS,
              Math.max(
                50,
                UNREACHABLE_AFTER_MS - (Date.now() - unreachableSince),
              ),
            )
          : RETRY_DURING_GRACE_MS;
    retryTimer = setTimeout(() => open(), delay);
  };

  const open = (): void => {
    const windowId = getPanelWindowId();
    if (!windowId) return;
    es?.close();
    clearRetry();
    const gen = ++generation;
    es = new EventSource(
      `/api/events?window=${encodeURIComponent(windowId)}`,
    );
    es.onopen = () => {
      if (gen === generation) callbacks.onReconnect?.();
    };
    es.onerror = () => {
      if (gen !== generation) return;
      es?.close();
      es = null;
      if (recoveryInFlight) return;
      recoveryInFlight = true;
      void (async () => {
        try {
          const id = getPanelWindowId();
          if (!id) {
            noteNetworkFailure();
            scheduleRecoveryOpen();
            return;
          }
          let res: Response | null = null;
          try {
            res = await fetch("/api/state", {
              headers: { "X-Panel-Window": id },
            });
          } catch {
            res = null;
          }
          if (!res) {
            noteNetworkFailure();
            scheduleRecoveryOpen();
            return;
          }
          noteHttpResponse();
          let body: unknown = null;
          try {
            body = await res.json();
          } catch {
            body = null;
          }
          if (res.status === 200 && body) {
            const env = body as AddressedEnvelope;
            callbacks.onEnvelope(envelopeFromAddressed(env));
            open();
            return;
          }
          if (isWindowNotFound(res, body)) {
            const fresh = await rebootstrapAfterStaleId();
            callbacks.onWindowRebound?.(fresh);
            callbacks.onEnvelope(envelopeFromAddressed(fresh));
            open();
            return;
          }
          scheduleRecoveryOpen();
        } finally {
          recoveryInFlight = false;
        }
      })();
    };
    const envelopeHandler = (ev: MessageEvent) => {
      if (gen !== generation) return;
      if (ev.type === "snapshot" || ev.type === "state_changed") {
        const raw = JSON.parse(ev.data) as AddressedEnvelope;
        callbacks.onAddressedEnvelope?.(raw);
        callbacks.onEnvelope(envelopeFromAddressed(raw));
      }
    };
    es.addEventListener("snapshot", envelopeHandler);
    es.addEventListener("state_changed", envelopeHandler);
    es.addEventListener("pending", (ev: MessageEvent) => {
      if (gen !== generation) return;
      callbacks.onPending?.(JSON.parse(ev.data) as PendingEventPayload);
    });
    es.addEventListener("refresh_failed", (ev: MessageEvent) => {
      if (gen !== generation) return;
      callbacks.onRefreshFailed?.(JSON.parse(ev.data) as RefreshFailedPayload);
    });
    es.addEventListener("db_status", (ev: MessageEvent) => {
      if (gen !== generation) return;
      const data = JSON.parse(ev.data) as { dbStatus?: string };
      if (typeof data.dbStatus === "string") {
        callbacks.onDbStatus(data.dbStatus);
      }
    });
  };

  open();
  return () => {
    generation++;
    clearRetry();
    es?.close();
    es = null;
  };
}