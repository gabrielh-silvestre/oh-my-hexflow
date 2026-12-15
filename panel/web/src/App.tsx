import type { ConfigItem } from "./state/types-requests.ts";
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
  type RefObject,
} from "react";
import {
  applyEnvelope,
  resetClientVersion,
  type ClientStoreState,
} from "./state/reducer.ts";
import type {
  AfterChange,
  Item,
  PanelConfig,
  PanelFilter,
  PanelState,
  TimelineEntry,
} from "./state/types.ts";
import { DEFAULT_FILTER } from "./state/types.ts";
import {
  bootstrapBrowserWindow,
  connectEvents,
  envelopeFromAddressed,
  fetchHealth,
  fetchPassiveTimeline,
  getPanelWindowId,
  panelHeaders,
  postAction,
  postRefreshRequest,
  postSetLiveMode,
  readLiveRefreshWatermark,
  setPanelWindowRebindHandler,
  startWindowBroadcastListener,
  writeLiveRefreshWatermark,
  type AddressedEnvelope,
  type PendingEventPayload,
} from "./api.ts";
import {
  actorLabel,
  alignmentLabel,
  blockingLabel,
  dbStatusBanner,
  detailTypeLabel,
  eventLaneTitle,
  eventOptionLabel,
  filterAlignmentLabel,
  filterAlignmentOptionLabel,
  filterGuidelineKindLabel,
  filterGuidelineKindOptionLabel,
  filterOriginLabel,
  filterOriginOptionLabel,
  filterTypeLabel,
  filterTypeSegmentLabel,
  guidelineKindLabel,
  originDetailLabel,
  originLabel,
  timelineDiffOpLabel,
  timelineEnumLabel,
  transpositionLabel,
} from "./labels.ts";
import {
  eventItemsForView,
  itemEvent,
  laneLevels,
  orderedEvents,
} from "./eventsLayout.ts";
import { valueDiffRows } from "./valueDiff.ts";
import { GraphView } from "./components/GraphView.tsx";
import {
  ChangeRequestPanel,
  type RetroIntent,
} from "./components/ChangeRequestPanel.tsx";
import type { RetroSuggestion } from "./state/types-graph.ts";
import { toggleTheme } from "./theme.ts";
import { refreshChangeRequestQueue } from "./requestsApi.ts";

const initialStore: ClientStoreState = {
  lastSeenVersion: 0,
  state: null,
  config: null,
};

const LIST_GROUP_TYPES = [
  "check",
  "native",
  "guideline",
  "workflow",
] as const satisfies readonly Item["type"][];

function listGroupLabel(type: Item["type"]): string {
  const map: Record<Item["type"], string> = {
    check: "Checks",
    native: "Nativos",
    guideline: "Diretrizes",
    workflow: "Workflow",
  };
  return map[type];
}

const AGENT_WELCOME_TEXT =
  "Eu opero esta mesma tela: filtro, abro itens, destaco e mostro a linha do tempo. Tudo só leitura.";

const AGENT_DEBOUNCE_MS = 800;

type AgentChatItem =
  | { kind: "user"; text: string }
  | { kind: "assistant"; text: string }
  | { kind: "tool"; toolCallId: string; toolCallName: string; text: string }
  | { kind: "error"; text: string };

function agentSendableMessages(
  items: AgentChatItem[],
): Array<{ role: "user" | "assistant"; content: string }> {
  return items
    .filter(
      (i): i is { kind: "user" | "assistant"; text: string } =>
        i.kind === "user" || i.kind === "assistant",
    )
    .map((i) => ({ role: i.kind, content: i.text }));
}

function agentUserMessageCount(items: AgentChatItem[]): number {
  return items.filter((i) => i.kind === "user").length;
}

function agentToolNoteText(toolCallName: string, id?: string): string {
  switch (toolCallName) {
    case "list_items":
      return "Listou os itens";
    case "filter_items":
      return "Filtrou a lista";
    case "open_item":
      return id ? `Abriu ${id}` : "Abriu um item";
    case "highlight_items":
      return "Destacou itens";
    case "list_misaligned":
      return "Mostrou os desalinhados";
    case "open_timeline":
      return id
        ? `Abriu a linha do tempo de ${id}`
        : "Abriu a linha do tempo";
    case "select_node":
      return id ? `Selecionou ${id} no grafo` : "Selecionou um nó no grafo";
    case "open_trail":
      return id ? `Abriu o rastro de ${id}` : "Abriu um rastro";
    case "open_revisions":
      return id ? `Abriu revisões de ${id}` : "Abriu revisões";
    case "zoom_back":
      return "Voltou um nível no grafo";
    case "filter_graph":
      return "Filtrou o grafo";
    case "highlight_nodes":
      return "Destacou nós no grafo";
    default:
      return "Usou uma ferramenta";
  }
}

const ALIGNMENT_CALLOUTS: Partial<
  Record<Item["alignment"], { title: string; text: string }>
> = {
  "not-loaded": {
    title: "Não carregado",
    text: "O arquivo mudou e o banco ainda tem a versão anterior. Rode omhl load para levar o arquivo ao banco.",
  },
  "deleted-in-file": {
    title: "Apagado no arquivo",
    text: "O arquivo foi apagado, mas o item continua no banco. O próximo omhl load retira o item; para mantê-lo, restaure o arquivo.",
  },
  "invalid-file": {
    title: "Arquivo inválido",
    text: "O omhl não consegue ler o arquivo. Corrija o arquivo; até lá vale o valor do banco.",
  },
  "skipped-retired": {
    title: "Ignorado (retirado)",
    text: "O item está retirado no banco e o omhl ignora o arquivo.",
  },
  "provenance-unavailable": {
    title: "Procedência indisponível",
    text: "O omhl recusou a leitura dos arquivos; a tela mostra os valores sem dizer de onde vêm.",
  },
  "file-only": {
    title: "Só arquivo",
    text: "O item vem só do arquivo e não tem registro no banco.",
  },
  "db-only": {
    title: "Só banco",
    text: "Nenhum arquivo declara este item; ele vive só no banco.",
  },
};

function formatAfter(after: string[] | undefined): string {
  return after && after.length > 0 ? after.join(", ") : "—";
}

function confirmationText(confirmation: unknown): string {
  if (typeof confirmation === "string" && confirmation) {
    return confirmation;
  }
  if (
    confirmation &&
    typeof confirmation === "object" &&
    "by" in confirmation
  ) {
    return String((confirmation as { by: unknown }).by);
  }
  return "—";
}

function filtersMatchDefault(filter: PanelFilter): boolean {
  return (
    filter.type === DEFAULT_FILTER.type &&
    filter.origin === DEFAULT_FILTER.origin &&
    filter.alignment === DEFAULT_FILTER.alignment &&
    filter.search === DEFAULT_FILTER.search &&
    filter.blockingOnly === DEFAULT_FILTER.blockingOnly &&
    filter.event === DEFAULT_FILTER.event &&
    filter.guidelineKind === DEFAULT_FILTER.guidelineKind
  );
}

function filterOnlyMisalignedView(filter: PanelFilter): boolean {
  return (
    filter.alignment === "misaligned" &&
    filter.type === DEFAULT_FILTER.type &&
    filter.origin === DEFAULT_FILTER.origin &&
    filter.search === DEFAULT_FILTER.search &&
    !filter.blockingOnly &&
    filter.event === DEFAULT_FILTER.event &&
    filter.guidelineKind === DEFAULT_FILTER.guidelineKind
  );
}

function emptyFilterExplanation(filter: PanelFilter): string {
  if (filtersMatchDefault(filter)) {
    return "Nenhum item neste tenant.";
  }
  const parts: string[] = [];
  if (filter.search.trim()) {
    parts.push(`busca «${filter.search.trim()}»`);
  }
  if (filter.type !== DEFAULT_FILTER.type) {
    parts.push(`tipo ${filterTypeLabel(filter.type)}`);
  }
  if (filter.origin !== DEFAULT_FILTER.origin) {
    parts.push(`origem ${filterOriginLabel(filter.origin)}`);
  }
  if (filter.alignment !== DEFAULT_FILTER.alignment) {
    parts.push(`alinhamento ${filterAlignmentLabel(filter.alignment)}`);
  }
  if (filter.blockingOnly) {
    parts.push("somente bloqueantes");
  }
  if (filter.event) {
    parts.push(`evento ${eventOptionLabel(filter.event)}`);
  }
  if (filter.guidelineKind) {
    parts.push(`diretriz ${filterGuidelineKindLabel(filter.guidelineKind)}`);
  }
  return `Nenhum item corresponde a: ${parts.join(", ")}.`;
}

function isMisaligned(item: Item): boolean {
  return item.alignment !== "aligned";
}

const ACTION_ALIGNMENTS = new Set<Item["alignment"]>([
  "not-loaded",
  "deleted-in-file",
  "invalid-file",
  "provenance-unavailable",
]);

function isDbOnlyGuideline(item: Item): boolean {
  return (
    item.type === "guideline" &&
    (item.origin === "db-only" || item.alignment === "db-only")
  );
}

function itemNeedsAction(item: Item): boolean {
  if (isDbOnlyGuideline(item)) return false;
  return ACTION_ALIGNMENTS.has(item.alignment);
}

function rowStatusBadge(item: Item): {
  className: string;
  label: string;
} {
  if (isDbOnlyGuideline(item)) {
    return { className: "info", label: "só no banco" };
  }
  if (item.alignment === "aligned") {
    return { className: "ok", label: "alinhado" };
  }
  const label = alignmentLabel(item.alignment);
  if (item.alignment === "provenance-unavailable" || item.alignment === "invalid-file") {
    return { className: "bad", label: label ?? item.alignment };
  }
  if (
    item.alignment === "file-only" ||
    item.alignment === "skipped-retired" ||
    item.alignment === "db-only"
  ) {
    return {
      className: "info",
      label: label ?? alignmentLabel("db-only") ?? "—",
    };
  }
  return { className: "warn", label: label ?? item.alignment };
}

function badgeClass(alignment: Item["alignment"]): string {
  if (alignment === "aligned") return "ok";
  if (alignment === "db-only") return "info";
  if (alignment === "provenance-unavailable" || alignment === "invalid-file") {
    return "bad";
  }
  if (alignment === "file-only" || alignment === "skipped-retired") {
    return "info";
  }
  return "warn";
}

function stripeStyle(selected: boolean): string {
  return selected ? "var(--accent)" : "var(--line-strong)";
}

const DESKTOP_LAYOUT_QUERY = "(min-width: 761px)";

function subscribeDesktopLayout(onChange: () => void): () => void {
  const mq = window.matchMedia(DESKTOP_LAYOUT_QUERY);
  mq.addEventListener("change", onChange);
  return () => mq.removeEventListener("change", onChange);
}

function desktopLayoutSnapshot(): boolean {
  return window.matchMedia(DESKTOP_LAYOUT_QUERY).matches;
}

type LeftTab = "request" | "agent";
type RightTab = "summary" | "values" | "timeline";
type PhoneSheet = "request" | "agent" | "detail" | null;

const LEFT_TAB_KEY = "omhl.panel.leftTab";
const RIGHT_TAB_KEY = "omhl.panel.rightTab";
const LEFT_WIDTH_KEY = "omhl.panel.leftWidth";
const RIGHT_WIDTH_KEY = "omhl.panel.rightWidth";
const DEFAULT_LEFT_WIDTH = 380;
const DEFAULT_RIGHT_WIDTH = 440;
const MIN_LEFT_WIDTH = 280;
const MIN_RIGHT_WIDTH = 320;
const MIN_CENTER_WIDTH = 480;

function readLeftTab(): LeftTab {
  try {
    const v = window.localStorage.getItem(LEFT_TAB_KEY);
    return v === "agent" ? "agent" : "request";
  } catch {
    return "request";
  }
}

function writeLeftTab(tab: LeftTab): void {
  try {
    window.localStorage.setItem(LEFT_TAB_KEY, tab);
  } catch {
    // Ignore storage write failures.
  }
}

function readRightTab(): RightTab {
  try {
    const v = window.localStorage.getItem(RIGHT_TAB_KEY);
    if (v === "values" || v === "timeline") return v;
    return "summary";
  } catch {
    return "summary";
  }
}

function writeRightTab(tab: RightTab): void {
  try {
    window.localStorage.setItem(RIGHT_TAB_KEY, tab);
  } catch {
    // Ignore storage write failures.
  }
}

const EDGE_BAR_WIDTH = 56;
const PANEL_MARGINS = 32;

function maxSoloPanelWidth(minWidth: number): number {
  if (typeof window === "undefined" || window.innerWidth <= 760) {
    return minWidth;
  }
  return Math.max(
    minWidth,
    window.innerWidth - EDGE_BAR_WIDTH - PANEL_MARGINS - MIN_CENTER_WIDTH,
  );
}

function readPanelWidth(key: string, fallback: number, minWidth: number): number {
  try {
    const raw = window.localStorage.getItem(key);
    if (!raw) return fallback;
    const n = Number(raw);
    if (!Number.isFinite(n) || n <= 0) return fallback;
    const maxWidth = maxSoloPanelWidth(minWidth);
    const clamped = Math.min(maxWidth, Math.max(minWidth, n));
    if (clamped !== n) {
      writePanelWidth(key, clamped);
    }
    return clamped;
  } catch {
    return fallback;
  }
}

function reconcileDesktopWidths(
  leftW: number,
  rightW: number,
  isLeftOpen: boolean,
  isDetailOpen: boolean,
  availableShellW: number,
): { nextLeft: number; nextRight: number } {
  const budget = Math.max(
    0,
    availableShellW - EDGE_BAR_WIDTH - PANEL_MARGINS - MIN_CENTER_WIDTH,
  );
  let nextLeft = Math.min(
    Math.max(leftW, MIN_LEFT_WIDTH),
    Math.max(MIN_LEFT_WIDTH, budget),
  );
  let nextRight = Math.min(
    Math.max(rightW, MIN_RIGHT_WIDTH),
    Math.max(MIN_RIGHT_WIDTH, budget),
  );
  if (isLeftOpen && isDetailOpen) {
    let excess = nextLeft + nextRight - budget;
    if (excess > 0) {
      if (nextLeft >= nextRight) {
        const shrinkLeft = Math.min(excess, nextLeft - MIN_LEFT_WIDTH);
        nextLeft -= shrinkLeft;
        excess -= shrinkLeft;
        if (excess > 0) {
          nextRight -= Math.min(excess, nextRight - MIN_RIGHT_WIDTH);
        }
      } else {
        const shrinkRight = Math.min(excess, nextRight - MIN_RIGHT_WIDTH);
        nextRight -= shrinkRight;
        excess -= shrinkRight;
        if (excess > 0) {
          nextLeft -= Math.min(excess, nextLeft - MIN_LEFT_WIDTH);
        }
      }
    }
  }
  return { nextLeft, nextRight };
}

function writePanelWidth(key: string, width: number): void {
  try {
    window.localStorage.setItem(key, String(Math.round(width)));
  } catch {
    // Ignore storage write failures.
  }
}

export function App() {
  const isDesktop = useSyncExternalStore(
    subscribeDesktopLayout,
    desktopLayoutSnapshot,
    () => true,
  );
  const layout: "desktop" | "phone" = isDesktop ? "desktop" : "phone";
  const [store, setStore] = useState(initialStore);
  const [dbStatus, setDbStatus] = useState("ok");
  const [timeline, setTimeline] = useState<unknown>(null);
  const [agentMessages, setAgentMessages] = useState<AgentChatItem[]>([]);
  const [agentInput, setAgentInput] = useState("");
  const [agentThinking, setAgentThinking] = useState(false);
  const [eventsView, setEventsView] = useState(false);
  const [leftTab, setLeftTab] = useState<LeftTab>(() => readLeftTab());
  const [detailTab, setDetailTab] = useState<RightTab>(() => readRightTab());
  const [leftOpen, setLeftOpen] = useState(false);
  const [detailOpen, setDetailOpen] = useState(false);
  const [leftWidth, setLeftWidth] = useState(() =>
    readPanelWidth(LEFT_WIDTH_KEY, DEFAULT_LEFT_WIDTH, MIN_LEFT_WIDTH),
  );
  const [rightWidth, setRightWidth] = useState(() =>
    readPanelWidth(RIGHT_WIDTH_KEY, DEFAULT_RIGHT_WIDTH, MIN_RIGHT_WIDTH),
  );
  const [phoneSheet, setPhoneSheet] = useState<PhoneSheet>(null);
  const [bootstrapping, setBootstrapping] = useState(true);
  const [serverDown, setServerDown] = useState(false);
  const [mobileFiltersOpen, setMobileFiltersOpen] = useState(false);
  const [retroIntent, setRetroIntent] = useState<RetroIntent>(null);
  const [graphUiOpen, setGraphUiOpen] = useState(() => desktopLayoutSnapshot());
  const [graphFocusId, setGraphFocusId] = useState<string | null>(null);
  const [detailMountEl, setDetailMountEl] = useState<HTMLElement | null>(null);
  const [graphDetailHost, setGraphDetailHost] = useState<HTMLElement | null>(
    null,
  );
  const shellRef = useRef<HTMLDivElement | null>(null);
  const leftPanelRef = useRef<HTMLElement | null>(null);
  const detailPanelRef = useRef<HTMLElement | null>(null);
  const phoneSheetRef = useRef<HTMLElement | null>(null);
  const leftOpenerRef = useRef<HTMLElement | null>(null);
  const detailOpenerRef = useRef<HTMLElement | null>(null);
  const phoneOpenerRef = useRef<HTMLElement | null>(null);
  const pendingLeftFocusRef = useRef(false);
  const pendingDetailFocusRef = useRef(false);
  const pendingPhoneFocusRef = useRef(false);
  const pendingLeftRestoreRef = useRef<{ opener: HTMLElement | null; fallback: string } | null>(null);
  const pendingDetailRestoreRef = useRef<{ opener: HTMLElement | null; fallback: string } | null>(null);
  const pendingPhoneRestoreRef = useRef<{ opener: HTMLElement | null; fallback: string } | null>(null);
  const aguiAbort = useRef<AbortController | null>(null);
  const aguiGeneration = useRef(0);
  const timelinePairLoadedRef = useRef<string | null>(null);
  const mobileBootstrapRestoreRef = useRef(false);
  const passiveTimelineInFlightRef = useRef<string | null>(null);
  const stopBroadcastRef = useRef<(() => void) | null>(null);
  const stopEventsRef = useRef<(() => void) | null>(null);
  const timelineShownVersionRef = useRef<{
    id: string;
    stateVersion: number;
  } | null>(null);
  const uiOpenTimelineIdRef = useRef<string | null>(null);
  const selectedIdRef = useRef<string | null>(null);
  const agentInputRef = useRef<HTMLTextAreaElement>(null);
  const agentMsgsRef = useRef<HTMLDivElement>(null);
  const agentMessagesRef = useRef(agentMessages);
  const agentDebounceRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const agentRunInFlightRef = useRef(false);
  const lastPostUserCountRef = useRef(0);
  const streamingAssistantIndexRef = useRef<number | null>(null);
  const flushAgentPostRef = useRef<() => Promise<void>>(async () => {});
  const [uiTimelineOpen, setUiTimelineOpen] = useState(false);
  const [windowWire, setWindowWire] = useState<{
    windowId: string;
    shownSeq: number | undefined;
    liveMode: boolean;
    refreshFailureCode: string | null;
  } | null>(null);
  const [pendingSample, setPendingSample] =
    useState<PendingEventPayload | null>(null);
  const refreshInFlightRef = useRef(false);
  const liveWatermarkMemoryRef = useRef(new Map<string, number>());
  const pendingSampleRef = useRef<PendingEventPayload | null>(null);
  const windowWireRef = useRef(windowWire);

  const timelinePayloadFromResult = useCallback((r: unknown): unknown => {
    if (!r || typeof r !== "object" || "error" in (r as object)) return r;
    const { stateVersion: _sv, ...rest } = r as Record<string, unknown>;
    return rest;
  }, []);

  const tryApplyTimeline = useCallback(
    (id: string, stateVersion: number, r: unknown): boolean => {
      const shown = timelineShownVersionRef.current;
      if (
        shown &&
        shown.id === id &&
        stateVersion <= shown.stateVersion
      ) {
        return false;
      }
      const payload = timelinePayloadFromResult(r);
      if (payload && typeof payload === "object" && "error" in payload) {
        setTimeline({ error: payload });
      } else if (payload && typeof payload === "object") {
        setTimeline(payload);
      }
      timelineShownVersionRef.current = { id, stateVersion };
      return true;
    },
    [timelinePayloadFromResult],
  );

  const openTimelineFromUi = useCallback(
    (id: string) => {
      setUiTimelineOpen(true);
      uiOpenTimelineIdRef.current = id;
      const item = store.config?.items.find((i) => i.id === id);
      if (item && !item.historyAvailable) {
        timelinePairLoadedRef.current = `timeline:${id}`;
        setTimeline({ historyUnavailable: true });
        void postAction("open_timeline", { id });
        return;
      }
      void postAction("open_timeline", { id }).then((r) => {
        uiOpenTimelineIdRef.current = null;
        if (selectedIdRef.current !== id) return;
        const stateVersion =
          r &&
          typeof r === "object" &&
          typeof (r as { stateVersion?: unknown }).stateVersion === "number"
            ? (r as { stateVersion: number }).stateVersion
            : null;
        if (stateVersion === null) return;
        if (!tryApplyTimeline(id, stateVersion, r)) return;
        timelinePairLoadedRef.current = `timeline:${id}@${stateVersion}`;
      });
    },
    [tryApplyTimeline, store.config?.items],
  );

  const refreshHealth = useCallback(async () => {
    const health = await fetchHealth();
    setDbStatus(health.dbStatus ?? "ok");
  }, []);

  const apply = useCallback(
    (envelope: { state: PanelState; config: PanelConfig }) => {
      setStore((s) => applyEnvelope(s, envelope));
      void refreshChangeRequestQueue();
    },
    [],
  );

  // Crossing 760px into phone closes any active phone sheet while preserving view & selection.
  // eslint-disable-next-line no-restricted-syntax -- responds to media-query layout crossing
  useEffect(() => {
    if (layout === "phone") {
      setPhoneSheet(null);
    }
  }, [layout]);

  // Escape closes the active phone sheet or desktop detail panel without a new history entry.
  // eslint-disable-next-line no-restricted-syntax -- global Escape listener for active phone sheet or desktop detail
  useEffect(() => {
    if (layout === "phone" && phoneSheet) {
      const onKeyDown = (e: KeyboardEvent) => {
        if (e.key === "Escape") {
          e.preventDefault();
          closePhoneSheet();
        }
      };
      window.addEventListener("keydown", onKeyDown);
      return () => window.removeEventListener("keydown", onKeyDown);
    }
    if (layout === "desktop" && detailOpen) {
      const onKeyDown = (e: KeyboardEvent) => {
        if (e.key === "Escape" && !e.defaultPrevented) {
          if (leftOpen && leftPanelRef.current?.contains(document.activeElement)) {
            return;
          }
          e.preventDefault();
          closeDesktopDetail();
        }
      };
      window.addEventListener("keydown", onKeyDown);
      return () => window.removeEventListener("keydown", onKeyDown);
    }
    return undefined;
  }, [layout, phoneSheet, detailOpen, leftOpen]);

  const syncWindowWire = useCallback((envelope: AddressedEnvelope) => {
    const bound = getPanelWindowId();
    if (bound !== envelope.windowId) return;
    setWindowWire({
      windowId: envelope.windowId,
      shownSeq:
        "shownSeq" in envelope && typeof envelope.shownSeq === "number"
          ? envelope.shownSeq
          : undefined,
      liveMode: envelope.liveMode === true,
      refreshFailureCode: envelope.refreshFailure?.code ?? null,
    });
  }, []);

  const applyAddressed = useCallback(
    (envelope: AddressedEnvelope) => {
      syncWindowWire(envelope);
      apply(envelopeFromAddressed(envelope));
    },
    [apply, syncWindowWire],
  );

  const liveRefreshWatermark = useCallback((windowId: string): number | null => {
    const stored = readLiveRefreshWatermark(windowId);
    if (stored !== null) return stored;
    return liveWatermarkMemoryRef.current.get(windowId) ?? null;
  }, []);

  const saveLiveRefreshWatermark = useCallback((windowId: string, maxSeq: number) => {
    writeLiveRefreshWatermark(windowId, maxSeq);
    liveWatermarkMemoryRef.current.set(windowId, maxSeq);
  }, []);

  const maybeAutomaticRefresh = useCallback(
    async (liveMode: boolean, pending: PendingEventPayload | null, windowId: string) => {
      if (!liveMode || !pending || pending.windowId !== windowId) return;
      if (pending.pendingRecords === null || pending.pendingRecords <= 0) return;
      if (pending.maxSeq === null) return;
      const watermark = liveRefreshWatermark(windowId);
      if (watermark !== null && pending.maxSeq <= watermark) return;
      if (refreshInFlightRef.current) return;
      refreshInFlightRef.current = true;
      saveLiveRefreshWatermark(windowId, pending.maxSeq);
      try {
        const res = await postRefreshRequest(true);
        if (
          res.status === 200 &&
          res.body &&
          typeof res.body === "object" &&
          "state" in (res.body as object)
        ) {
          applyAddressed(res.body as AddressedEnvelope);
        }
      } finally {
        refreshInFlightRef.current = false;
        const latest = pendingSampleRef.current;
        const wire = windowWireRef.current;
        if (latest && wire?.liveMode) {
          void maybeAutomaticRefresh(wire.liveMode, latest, wire.windowId);
        }
      }
    },
    [applyAddressed, liveRefreshWatermark, saveLiveRefreshWatermark],
  );

  const handleWindowRebind = useCallback(
    (envelope: AddressedEnvelope) => {
      setStore((s) => resetClientVersion(s));
      setTimeline(null);
      timelinePairLoadedRef.current = null;
      timelineShownVersionRef.current = null;
      passiveTimelineInFlightRef.current = null;
      setPendingSample(null);
      pendingSampleRef.current = null;
      aguiAbort.current?.abort();
      aguiGeneration.current += 1;
      applyAddressed(envelope);
      stopBroadcastRef.current?.();
      stopBroadcastRef.current = startWindowBroadcastListener(
        envelope.windowId,
      );
    },
    [applyAddressed],
  );

  // eslint-disable-next-line no-restricted-syntax -- legacy effect, removed in the useEffect refactor
  useEffect(() => {
    let closed = false;

    setPanelWindowRebindHandler((envelope) => {
      if (!closed) handleWindowRebind(envelope);
    });

    const boot = async () => {
      setBootstrapping(true);
      setServerDown(false);
      setStore((s) => resetClientVersion(s));
      setTimeline(null);
      aguiAbort.current?.abort();
      aguiGeneration.current += 1;
      let envelope: AddressedEnvelope;
      try {
        envelope = await bootstrapBrowserWindow();
      } catch {
        if (!closed) {
          setServerDown(true);
          setBootstrapping(false);
        }
        return;
      }
      if (closed) return;
      setBootstrapping(false);
      applyAddressed(envelope);
      stopBroadcastRef.current?.();
      stopBroadcastRef.current = startWindowBroadcastListener(
        envelope.windowId,
      );
      stopEventsRef.current?.();
      stopEventsRef.current = connectEvents({
        onEnvelope: (env) => {
          if (!closed) apply(env);
        },
        onAddressedEnvelope: (env) => {
          if (!closed) syncWindowWire(env);
        },
        onPending: (payload) => {
          if (closed) return;
          const bound = getPanelWindowId();
          if (!bound || payload.windowId !== bound) return;
          pendingSampleRef.current = payload;
          setPendingSample(payload);
          const wire = windowWireRef.current;
          if (wire && wire.windowId === bound && wire.liveMode) {
            void maybeAutomaticRefresh(wire.liveMode, payload, bound);
          }
        },
        onRefreshFailed: (payload) => {
          if (closed) return;
          const bound = getPanelWindowId();
          if (!bound || payload.windowId !== bound) return;
          setWindowWire((prev) =>
            prev && prev.windowId === bound
              ? { ...prev, refreshFailureCode: payload.refreshFailure.code }
              : prev,
          );
        },
        onDbStatus: (status) => {
          if (!closed) setDbStatus(status);
        },
        onReconnect: () => {
          if (!closed) {
            setStore((s) => resetClientVersion(s));
            aguiAbort.current?.abort();
            aguiGeneration.current += 1;
            void refreshHealth();
          }
        },
        onWindowRebound: (env) => {
          if (!closed) handleWindowRebind(env);
        },
        onServerUnreachable: () => {
          if (!closed) setServerDown(true);
        },
        onServerReachable: () => {
          if (!closed) setServerDown(false);
        },
      });
      await refreshHealth();
    };
    void boot();
    return () => {
      closed = true;
      setPanelWindowRebindHandler(null);
      stopEventsRef.current?.();
      stopEventsRef.current = null;
      stopBroadcastRef.current?.();
      stopBroadcastRef.current = null;
    };
  }, [
    apply,
    applyAddressed,
    handleWindowRebind,
    maybeAutomaticRefresh,
    refreshHealth,
    syncWindowWire,
  ]);

  // eslint-disable-next-line no-restricted-syntax -- legacy effect, removed in the useEffect refactor
  useEffect(() => {
    windowWireRef.current = windowWire;
  }, [windowWire]);

  const state = store.state;
  const config = store.config;

  // eslint-disable-next-line no-restricted-syntax -- legacy effect, removed in the useEffect refactor
  useEffect(() => {
    selectedIdRef.current = state?.selectedId ?? null;
  }, [state?.selectedId]);

  // eslint-disable-next-line no-restricted-syntax -- legacy effect, removed in the useEffect refactor
  useEffect(() => {
    if (state?.activeView !== "timeline") {
      setUiTimelineOpen(false);
    }
  }, [state?.activeView]);

  // eslint-disable-next-line no-restricted-syntax -- legacy effect, removed in the useEffect refactor
  useEffect(() => {
    setEventsView(false);
  }, [state?.version]);

  // eslint-disable-next-line no-restricted-syntax -- legacy effect, removed in the useEffect refactor
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      setMobileFiltersOpen(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const timelineViewActive =
    state?.activeView === "timeline" ||
    (uiTimelineOpen && !!state?.selectedId) ||
    (detailTab === "timeline" &&
      !!state?.selectedId &&
      !graphUiOpen &&
      (state?.activeView as string) !== "graph");

  // eslint-disable-next-line no-restricted-syntax -- legacy effect, removed in the useEffect refactor
  useEffect(() => {
    if (!state || !config) {
      setTimeline(null);
      timelinePairLoadedRef.current = null;
      timelineShownVersionRef.current = null;
      return;
    }
    if (!timelineViewActive || !state.selectedId) {
      setTimeline(null);
      if (!timelineViewActive) {
        timelinePairLoadedRef.current = null;
        timelineShownVersionRef.current = null;
      }
      return;
    }
    const fetchKey = `timeline:${state.selectedId}@${state.version}`;
    const activeForSelection =
      state.activeTimeline?.id === state.selectedId
        ? state.activeTimeline
        : null;
    if (activeForSelection?.data != null) {
      if (timelinePairLoadedRef.current !== fetchKey) {
        if (
          tryApplyTimeline(
            state.selectedId,
            state.version,
            activeForSelection.data,
          )
        ) {
          timelinePairLoadedRef.current = fetchKey;
        }
      }
      return;
    }
    const item = config.items.find((i) => i.id === state.selectedId);
    if (item && !item.historyAvailable) {
      setTimeline({ historyUnavailable: true });
      timelinePairLoadedRef.current = fetchKey;
      return;
    }
    if (
      activeForSelection &&
      activeForSelection.data == null &&
      passiveTimelineInFlightRef.current !== fetchKey
    ) {
      passiveTimelineInFlightRef.current = fetchKey;
      void fetchPassiveTimeline().then((res) => {
        passiveTimelineInFlightRef.current = null;
        if (!res) return;
        if (selectedIdRef.current !== state.selectedId) return;
        if (res.windowId !== getPanelWindowId()) return;
        if (res.stateVersion !== state.version) return;
        if (!res.timeline || res.timeline.id !== state.selectedId) return;
        if (tryApplyTimeline(state.selectedId, res.stateVersion, res.timeline.data)) {
          timelinePairLoadedRef.current = fetchKey;
        }
      });
    } else if (
      !activeForSelection &&
      timelinePairLoadedRef.current !== fetchKey &&
      uiOpenTimelineIdRef.current !== state.selectedId
    ) {
      openTimelineFromUi(state.selectedId);
    }
  }, [
    timelineViewActive,
    state?.selectedId,
    state?.activeTimeline,
    state?.version,
    config,
    tryApplyTimeline,
    openTimelineFromUi,
    state,
  ]);

  const leaveTimelineToTab = useCallback(
    (tab: "values" | "summary") => {
      setUiTimelineOpen(false);
      setDetailTab(tab);
      if (state?.activeView === "timeline" && state.selectedId) {
        void postAction("open_item", { id: state.selectedId });
      }
    },
    [state?.activeView, state?.selectedId],
  );

  const [agentPostScheduled, setAgentPostScheduled] = useState(false);

  const scrollAgentMsgsToBottom = useCallback(() => {
    queueMicrotask(() => {
      const el = agentMsgsRef.current;
      if (el) el.scrollTop = el.scrollHeight;
    });
  }, []);

  const commitAgentMessages = useCallback(
    (updater: (m: AgentChatItem[]) => AgentChatItem[]) => {
      setAgentMessages((m) => {
        const next = updater(m);
        agentMessagesRef.current = next;
        scrollAgentMsgsToBottom();
        return next;
      });
    },
    [scrollAgentMsgsToBottom],
  );

  const showAgentThinking = useCallback(
    (visible: boolean) => {
      setAgentThinking(visible);
      scrollAgentMsgsToBottom();
    },
    [scrollAgentMsgsToBottom],
  );

  const clearAgentDebounce = useCallback(() => {
    if (agentDebounceRef.current) {
      clearTimeout(agentDebounceRef.current);
      agentDebounceRef.current = null;
    }
    setAgentPostScheduled(false);
  }, []);

  const handleAguiEvent = useCallback(
    (ev: Record<string, unknown>, runGen: number) => {
      if (ev.type === "TEXT_MESSAGE_START") {
        streamingAssistantIndexRef.current = null;
      }
      if (ev.type === "TEXT_MESSAGE_CONTENT" && typeof ev.delta === "string") {
        showAgentThinking(false);
        const delta = ev.delta;
        commitAgentMessages((m) => {
          const idx = streamingAssistantIndexRef.current;
          if (idx !== null && m[idx]?.kind === "assistant") {
            const next = [...m];
            const cur = next[idx];
            if (cur.kind === "assistant") {
              next[idx] = { kind: "assistant", text: cur.text + delta };
            }
            return next;
          }
          const next: AgentChatItem[] = [
            ...m,
            { kind: "assistant", text: delta },
          ];
          streamingAssistantIndexRef.current = next.length - 1;
          return next;
        });
      }
      if (
        runGen === aguiGeneration.current &&
        ev.type === "STATE_SNAPSHOT" &&
        ev.snapshot
      ) {
        const snap = ev.snapshot as AddressedEnvelope | {
          state: PanelState;
          config: PanelConfig;
        };
        if (
          "windowId" in snap &&
          typeof snap.windowId === "string" &&
          snap.windowId === getPanelWindowId()
        ) {
          applyAddressed(snap as AddressedEnvelope);
        } else if (!getPanelWindowId()) {
          apply(snap as { state: PanelState; config: PanelConfig });
        }
      }
      if (ev.type === "TOOL_CALL_START") {
        const toolCallId = String(ev.toolCallId ?? "");
        const toolCallName = String(ev.toolCallName ?? "");
        commitAgentMessages((m) => [
          ...m,
          {
            kind: "tool",
            toolCallId,
            toolCallName,
            text: agentToolNoteText(toolCallName),
          },
        ]);
      }
      if (ev.type === "TOOL_CALL_ARGS" && typeof ev.delta === "string") {
        const toolCallId = String(ev.toolCallId ?? "");
        try {
          const parsed = JSON.parse(ev.delta) as { id?: unknown };
          if (typeof parsed.id === "string") {
            commitAgentMessages((m) =>
              m.map((item) => {
                if (item.kind !== "tool" || item.toolCallId !== toolCallId) {
                  return item;
                }
                return {
                  ...item,
                  text: agentToolNoteText(item.toolCallName, parsed.id),
                };
              }),
            );
          }
        } catch {
          /* ignore partial JSON */
        }
      }
      if (ev.type === "RUN_ERROR") {
        showAgentThinking(false);
        streamingAssistantIndexRef.current = null;
        const errText =
          ev.code === "missing-llm-credentials"
            ? "Credenciais de LLM não configuradas para o agente embutido."
            : typeof ev.message === "string"
              ? ev.message
              : "Erro ao executar o agente.";
        commitAgentMessages((m) => [...m, { kind: "error", text: errText }]);
      }
    },
    [apply, applyAddressed, commitAgentMessages, showAgentThinking],
  );

  const flushAgentPost = useCallback(async () => {
    const items = agentMessagesRef.current;
    const userCount = agentUserMessageCount(items);
    if (userCount <= lastPostUserCountRef.current) return;

    const messages = agentSendableMessages(items).slice(-20);
    if (messages.length === 0) return;

    clearAgentDebounce();
    lastPostUserCountRef.current = userCount;
    agentRunInFlightRef.current = true;
    showAgentThinking(true);
    streamingAssistantIndexRef.current = null;

    const ac = new AbortController();
    aguiAbort.current = ac;
    const runGen = aguiGeneration.current;

    try {
      const res = await fetch("/api/agui", {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          ...panelHeaders(),
        },
        body: JSON.stringify({ messages }),
        signal: ac.signal,
      });
      const reader = res.body?.getReader();
      if (!reader) return;
      const dec = new TextDecoder();
      let buf = "";
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        if (runGen !== aguiGeneration.current) break;
        buf += dec.decode(value, { stream: true });
        const parts = buf.split("\n\n");
        buf = parts.pop() ?? "";
        for (const block of parts) {
          const line = block.split("\n").find((l) => l.startsWith("data: "));
          if (!line) continue;
          const ev = JSON.parse(line.slice(6)) as Record<string, unknown>;
          handleAguiEvent(ev, runGen);
        }
      }
    } catch (e) {
      if ((e as Error).name !== "AbortError") {
        showAgentThinking(false);
      }
    } finally {
      agentRunInFlightRef.current = false;
      showAgentThinking(false);
      streamingAssistantIndexRef.current = null;
      const pendingUsers = agentUserMessageCount(agentMessagesRef.current);
      if (pendingUsers > lastPostUserCountRef.current) {
        void flushAgentPostRef.current();
      }
    }
  }, [clearAgentDebounce, handleAguiEvent, showAgentThinking]);

  flushAgentPostRef.current = flushAgentPost;

  const scheduleAgentPost = useCallback(() => {
    clearAgentDebounce();
    setAgentPostScheduled(true);
    agentDebounceRef.current = setTimeout(() => {
      agentDebounceRef.current = null;
      setAgentPostScheduled(false);
      if (!agentRunInFlightRef.current) {
        void flushAgentPostRef.current();
      }
    }, AGENT_DEBOUNCE_MS);
  }, [clearAgentDebounce]);

  const enqueueAgentSend = useCallback(
    (text: string) => {
      const trimmed = text.trim();
      if (!trimmed) return;
      commitAgentMessages((m) => [...m, { kind: "user", text: trimmed }]);
      setAgentInput("");
      queueMicrotask(() => {
        const el = agentInputRef.current;
        if (el) resizeAgentTextarea(el);
      });
      scheduleAgentPost();
    },
    [commitAgentMessages, scheduleAgentPost],
  );

  const resetAgentChat = useCallback(() => {
    aguiAbort.current?.abort();
    aguiGeneration.current += 1;
    clearAgentDebounce();
    agentRunInFlightRef.current = false;
    lastPostUserCountRef.current = 0;
    streamingAssistantIndexRef.current = null;
    showAgentThinking(false);
    agentMessagesRef.current = [];
    setAgentMessages([]);
    setAgentInput("");
    queueMicrotask(() => {
      const el = agentInputRef.current;
      if (el) resizeAgentTextarea(el);
    });
  }, [clearAgentDebounce, showAgentThinking]);

  const runExplicitRefresh = useCallback(async () => {
    const res = await postRefreshRequest(false);
    if (
      res.status === 200 &&
      res.body &&
      typeof res.body === "object" &&
      "state" in (res.body as object)
    ) {
      applyAddressed(res.body as AddressedEnvelope);
    }
  }, [applyAddressed]);

  const retryServerConnection = useCallback(async () => {
    setServerDown(false);
    setBootstrapping(true);
    try {
      const envelope = await bootstrapBrowserWindow();
      applyAddressed(envelope);
      stopBroadcastRef.current?.();
      stopBroadcastRef.current = startWindowBroadcastListener(envelope.windowId);
      stopEventsRef.current?.();
      stopEventsRef.current = connectEvents({
        onEnvelope: (env) => apply(env),
        onAddressedEnvelope: (env) => syncWindowWire(env),
        onPending: (payload) => {
          const bound = getPanelWindowId();
          if (!bound || payload.windowId !== bound) return;
          pendingSampleRef.current = payload;
          setPendingSample(payload);
          const wire = windowWireRef.current;
          if (wire && wire.windowId === bound && wire.liveMode) {
            void maybeAutomaticRefresh(wire.liveMode, payload, bound);
          }
        },
        onRefreshFailed: (payload) => {
          const bound = getPanelWindowId();
          if (!bound || payload.windowId !== bound) return;
          setWindowWire((prev) =>
            prev && prev.windowId === bound
              ? { ...prev, refreshFailureCode: payload.refreshFailure.code }
              : prev,
          );
        },
        onDbStatus: (status) => setDbStatus(status),
        onReconnect: () => {
          setStore((s) => resetClientVersion(s));
          aguiAbort.current?.abort();
          aguiGeneration.current += 1;
          void refreshHealth();
        },
        onWindowRebound: (env) => handleWindowRebind(env),
        onServerUnreachable: () => setServerDown(true),
        onServerReachable: () => setServerDown(false),
      });
      await refreshHealth();
    } catch {
      setServerDown(true);
    } finally {
      setBootstrapping(false);
    }
  }, [
    apply,
    applyAddressed,
    handleWindowRebind,
    maybeAutomaticRefresh,
    refreshHealth,
    syncWindowWire,
  ]);

  const onLiveSwitchToggle = useCallback(async () => {
    const wire = windowWireRef.current;
    const windowId = getPanelWindowId();
    if (!wire || !windowId || wire.windowId !== windowId) return;
    const next = !wire.liveMode;
    const res = await postSetLiveMode(next);
    if (res.status !== 200) return;
    setWindowWire((prev) =>
      prev && prev.windowId === windowId ? { ...prev, liveMode: next } : prev,
    );
    if (next) {
      const pending = pendingSampleRef.current;
      if (pending && pending.windowId === windowId) {
        await maybeAutomaticRefresh(true, pending, windowId);
      }
    }
  }, [maybeAutomaticRefresh]);

  const focusInside = useCallback((container: HTMLElement | null) => {
    if (!container) return;
    const target = container.querySelector<HTMLElement>(
      'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
    );
    (target ?? container).focus();
  }, []);

  // Keep desktop side panel widths within the center minimum budget.
  // eslint-disable-next-line no-restricted-syntax -- sync side panel widths with viewport/open-panel budget
  useEffect(() => {
    if (layout !== "desktop") return;
    const applyBudget = () => {
      const shellW = shellRef.current?.clientWidth || window.innerWidth;
      if (shellW <= 760) return;
      const { nextLeft, nextRight } = reconcileDesktopWidths(
        leftWidth,
        rightWidth,
        leftOpen,
        detailOpen,
        shellW,
      );
      if (nextLeft !== leftWidth) {
        setLeftWidth(nextLeft);
        writePanelWidth(LEFT_WIDTH_KEY, nextLeft);
      }
      if (nextRight !== rightWidth) {
        setRightWidth(nextRight);
        writePanelWidth(RIGHT_WIDTH_KEY, nextRight);
      }
    };
    applyBudget();
    window.addEventListener("resize", applyBudget);
    return () => window.removeEventListener("resize", applyBudget);
  }, [layout, leftOpen, detailOpen, leftWidth, rightWidth]);

  // Move focus inside newly opened desktop/phone panels or restore opener focus after close commits.
  // eslint-disable-next-line no-restricted-syntax -- post-commit DOM focus management for opened/closed panels
  useEffect(() => {
    if (leftOpen && pendingLeftFocusRef.current) {
      pendingLeftFocusRef.current = false;
      focusInside(leftPanelRef.current);
    } else if (!leftOpen && pendingLeftRestoreRef.current) {
      const { opener, fallback } = pendingLeftRestoreRef.current;
      pendingLeftRestoreRef.current = null;
      if (opener && opener.isConnected && opener.offsetParent !== null) {
        opener.focus();
      } else {
        document.querySelector<HTMLElement>(`[data-testid="${fallback}"]`)?.focus();
      }
    }
  }, [leftOpen, focusInside]);

  // eslint-disable-next-line no-restricted-syntax -- post-commit DOM focus management for opened/closed detail panel
  useEffect(() => {
    if (detailOpen && pendingDetailFocusRef.current) {
      pendingDetailFocusRef.current = false;
      focusInside(detailPanelRef.current);
    } else if (!detailOpen && pendingDetailRestoreRef.current) {
      const { opener, fallback } = pendingDetailRestoreRef.current;
      pendingDetailRestoreRef.current = null;
      if (opener && opener.isConnected && opener.offsetParent !== null) {
        opener.focus();
      } else {
        document.querySelector<HTMLElement>(`[data-testid="${fallback}"]`)?.focus();
      }
    }
  }, [detailOpen, focusInside]);

  // eslint-disable-next-line no-restricted-syntax -- post-commit DOM focus management for opened/closed phone sheet
  useEffect(() => {
    if (phoneSheet && pendingPhoneFocusRef.current) {
      pendingPhoneFocusRef.current = false;
      focusInside(phoneSheetRef.current);
    } else if (!phoneSheet && pendingPhoneRestoreRef.current) {
      const { opener, fallback } = pendingPhoneRestoreRef.current;
      pendingPhoneRestoreRef.current = null;
      if (opener && opener.isConnected && opener.offsetParent !== null) {
        opener.focus();
      } else {
        document.querySelector<HTMLElement>(`[data-testid="${fallback}"]`)?.focus();
      }
    }
  }, [phoneSheet, focusInside]);

  if (serverDown) {
    return (
      <div className="screen-full" data-testid="server-down-screen">
        <p>O servidor do painel está offline. Verifique se o processo está em execução.</p>
        <button
          type="button"
          className="btn"
          data-testid="server-retry"
          onClick={() => void retryServerConnection()}
        >
          Tentar reconectar
        </button>
      </div>
    );
  }

  if (bootstrapping || !state || !config) {
    return (
      <div className="screen-full" data-testid="loading-screen">
        Carregando painel…
      </div>
    );
  }

  const errBanner = dbStatus !== "ok" ? dbStatusBanner(dbStatus) : null;
  const globalProv = config.globalRefusal;
  const highlightCount = state.highlightedIds.length;

  const onFilterChange = (patch: Record<string, unknown>) => {
    void postAction("filter_items", patch);
  };

  const selectLeftTab = (tab: LeftTab) => {
    setLeftTab(tab);
    if (layout === "desktop") {
      writeLeftTab(tab);
    }
  };

  const selectRightTab = (tab: RightTab) => {
    setDetailTab(tab);
    if (layout === "desktop") {
      writeRightTab(tab);
    }
    if (tab === "timeline" && state.selectedId) {
      openTimelineFromUi(state.selectedId);
    } else if (tab !== "timeline" && timelineViewActive) {
      leaveTimelineToTab(tab);
    }
  };

  const openDesktopLeft = (tab?: LeftTab, opener?: HTMLElement | null) => {
    if (opener) leftOpenerRef.current = opener;
    if (tab) selectLeftTab(tab);
    pendingLeftFocusRef.current = true;
    setLeftOpen(true);
  };

  const closeDesktopLeft = () => {
    const fallback = leftTab === "agent" ? "agent-toggle" : "request-toggle";
    pendingLeftRestoreRef.current = { opener: leftOpenerRef.current, fallback };
    leftOpenerRef.current = null;
    setLeftOpen(false);
  };

  const openDesktopDetail = (opener?: HTMLElement | null) => {
    if (opener !== undefined) detailOpenerRef.current = opener;
    if (detailOpen) {
      pendingDetailFocusRef.current = false;
      requestAnimationFrame(() => focusInside(detailPanelRef.current));
      return;
    }
    pendingDetailFocusRef.current = true;
    setDetailOpen(true);
  };

  const closeDesktopDetail = () => {
    pendingDetailRestoreRef.current = {
      opener: detailOpenerRef.current,
      fallback: "detail-toggle",
    };
    detailOpenerRef.current = null;
    setDetailOpen(false);
  };

  const openPhoneSheet = (
    sheet: Exclude<PhoneSheet, null>,
    opener?: HTMLElement | null,
  ) => {
    if (opener !== undefined) phoneOpenerRef.current = opener;
    if (phoneSheet === sheet) {
      pendingPhoneFocusRef.current = false;
      requestAnimationFrame(() => focusInside(phoneSheetRef.current));
      return;
    }
    pendingPhoneFocusRef.current = true;
    setPhoneSheet(sheet);
  };

  const closePhoneSheet = () => {
    const prev = phoneSheet;
    const fallback =
      prev === "agent"
        ? "agent-toggle"
        : prev === "request"
          ? "request-toggle"
          : "detail-toggle";
    pendingPhoneRestoreRef.current = { opener: phoneOpenerRef.current, fallback };
    phoneOpenerRef.current = null;
    setPhoneSheet(null);
  };

  const startResize = (side: "left" | "right", e: React.PointerEvent) => {
    if (layout !== "desktop") return;
    e.preventDefault();
    const startX = e.clientX;
    const startW = side === "left" ? leftWidth : rightWidth;
    const shellEl = shellRef.current;
    const shellW = shellEl ? shellEl.clientWidth : window.innerWidth;
    const edgeBarW = 56;
    const otherW =
      side === "left"
        ? detailOpen
          ? rightWidth
          : 0
        : leftOpen
          ? leftWidth
          : 0;
    const panelMargins = 32;
    const maxW = Math.max(
      side === "left" ? MIN_LEFT_WIDTH : MIN_RIGHT_WIDTH,
      shellW - edgeBarW - otherW - panelMargins - MIN_CENTER_WIDTH,
    );
    const minW = side === "left" ? MIN_LEFT_WIDTH : MIN_RIGHT_WIDTH;

    const onMove = (ev: PointerEvent) => {
      const delta = side === "left" ? ev.clientX - startX : startX - ev.clientX;
      const clamped = Math.min(maxW, Math.max(minW, startW + delta));
      if (side === "left") {
        setLeftWidth(clamped);
        writePanelWidth(LEFT_WIDTH_KEY, clamped);
      } else {
        setRightWidth(clamped);
        writePanelWidth(RIGHT_WIDTH_KEY, clamped);
      }
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  const onOpenItem = (id: string, opener?: HTMLElement | null) => {
    setRetroIntent(null);
    setGraphUiOpen(false);
    setUiTimelineOpen(false);
    if (layout === "desktop") {
      openDesktopDetail(opener);
    } else {
      openPhoneSheet("detail", opener);
    }
    void postAction("open_item", { id });
  };

  const openGraphFocused = (id: string) => {
    setEventsView(false);
    setUiTimelineOpen(false);
    setGraphUiOpen(true);
    setGraphFocusId(id);
    setPhoneSheet(null);
  };

  const exitGraphView = () => {
    setGraphUiOpen(false);
    setGraphFocusId(null);
  };

  const askAgentFromRetro = (suggestion: RetroSuggestion) => {
    setRetroIntent({ text: suggestion.text, kind: suggestion.kind });
    setGraphUiOpen(false);
    setGraphFocusId(null);
    if (layout === "desktop") {
      selectLeftTab("request");
      setLeftOpen(true);
    } else {
      setPhoneSheet("request");
    }
  };

  const onMisaligned = () => {
    setEventsView(false);
    setUiTimelineOpen(false);
    selectRightTab("summary");
    void postAction("list_misaligned", {});
  };

  const selectedInList =
    state.selectedId !== null
      ? config.items.find((i) => i.id === state.selectedId) ?? null
      : null;

  const hiddenSelectionActive =
    state.selectedId !== null && selectedInList === null;
  const hiddenNoticeInDetail =
    hiddenSelectionActive &&
    ((layout === "desktop" && detailOpen) ||
      (layout === "phone" && phoneSheet === "detail"));
  const hiddenNoticeAboveList =
    hiddenSelectionActive && !hiddenNoticeInDetail;

  const sendAgent = () => {
    if (layout === "desktop") {
      selectLeftTab("agent");
      setLeftOpen(true);
    } else {
      setPhoneSheet("agent");
    }
    enqueueAgentSend(agentInput);
  };

  const agentNewChatDisabled =
    agentMessages.length === 0 &&
    !agentRunInFlightRef.current &&
    !agentPostScheduled &&
    agentUserMessageCount(agentMessages) <= lastPostUserCountRef.current;

  const listEmpty = config.items.length === 0;
  const emptyMisaligned = listEmpty && filterOnlyMisalignedView(state.filter);
  const emptyDefault = listEmpty && !emptyMisaligned;

  const panelWindowId = windowWire?.windowId ?? getPanelWindowId();
  const graphViewActive =
    graphUiOpen || (state.activeView as string) === "graph";
  const navTabSelected = graphViewActive
    ? "graph"
    : eventsView
      ? "events"
      : "list";

  const actionCount = config.items.filter(itemNeedsAction).length;
  const typeCounts = {
    guideline: config.items.filter((i) => i.type === "guideline").length,
    check: config.items.filter((i) => i.type === "check").length,
    native: config.items.filter((i) => i.type === "native").length,
    workflow: config.items.filter((i) => i.type === "workflow").length,
  };

  const syncBase =
    dbStatus === "ok"
      ? `banco ok · v${state.version}`
      : `banco com problema · v${state.version}`;
  const syncStatus =
    state.lastActor !== null
      ? `${syncBase} · mudou por ${actorLabel(state.lastActor)}`
      : syncBase;

  const showFilterReset = !filtersMatchDefault(state.filter);

  const eventViewItems = eventItemsForView(config.items);

  const liveModeOn = windowWire?.liveMode === true;
  const refreshFailureCode = windowWire?.refreshFailureCode ?? null;
  const boundWindowId = windowWire?.windowId ?? getPanelWindowId();
  let pendingCount: number | null = null;
  if (
    windowWire &&
    !liveModeOn &&
    pendingSample &&
    boundWindowId &&
    pendingSample.windowId === boundWindowId
  ) {
    if (
      pendingSample.maxSeq !== null &&
      windowWire.shownSeq !== undefined
    ) {
      pendingCount = Math.max(0, pendingSample.maxSeq - windowWire.shownSeq);
    }
  }
  const pendingNoticeText =
    pendingCount !== null && pendingCount > 0
      ? `${pendingCount} registros novos no banco`
      : null;

  const renderAgentSidebar = (onClose: () => void) => (
    <aside className="agent" data-testid="agent-sidebar">
      <div className="agent-drawer">
        <AgentHeader
          collapsed={false}
          onClose={onClose}
          onNewChat={resetAgentChat}
          newChatDisabled={agentNewChatDisabled}
        />
        <AgentChannels />
        <div
          className="msgs"
          data-testid="agent-messages"
          ref={agentMsgsRef}
        >
          <AgentWelcome />
          {agentMessages.map((m, i) => {
            if (m.kind === "tool") {
              return (
                <div
                  key={`${m.toolCallId}-${i}`}
                  className="agent-tool-note"
                  data-testid="agent-tool-note"
                >
                  {m.text}
                </div>
              );
            }
            const isUser = m.kind === "user";
            const isAssistant = m.kind === "assistant" || m.kind === "error";
            return (
              <div
                key={i}
                className={`msg ${isUser ? "user" : "bot"}`}
                data-testid={
                  isUser ? "agent-message-user" : "agent-message-assistant"
                }
              >
                {isAssistant ? <AgentMarkdown text={m.text} /> : m.text}
              </div>
            );
          })}
          {agentThinking && (
            <div className="agent-thinking" data-testid="agent-thinking">
              Pensando
            </div>
          )}
        </div>
        {agentMessages.length === 0 && (
          <AgentSuggestions onSend={enqueueAgentSend} />
        )}
      </div>
      <div className="agent-bottom-bar">
        <span className="agent-bottom-label">Agente</span>
        <AgentCompose
          agentInput={agentInput}
          setAgentInput={setAgentInput}
          agentInputRef={agentInputRef}
          sendAgent={sendAgent}
        />
      </div>
    </aside>
  );

  const renderDetailContent = () => {
    if (graphViewActive) {
      return <div className="detail-panel-graph" ref={setGraphDetailHost} />;
    }
    if (state.selectedId) {
      return (
        <ItemDetail
          selectedId={state.selectedId}
          item={selectedInList}
          allItems={config.items}
          timeline={timeline}
          timelineViewActive={timelineViewActive}
          detailTab={detailTab}
          detailMountRef={setDetailMountEl}
          showHiddenNotice={hiddenNoticeInDetail}
          onCloseMobile={closePhoneSheet}
          onLeaveTimeline={(tab) => selectRightTab(tab)}
          onOpenTimeline={() => selectRightTab("timeline")}
          onOpenItem={onOpenItem}
          onOpenInGraph={openGraphFocused}
          onResetFilters={() => onFilterChange({ ...DEFAULT_FILTER })}
        />
      );
    }
    return (
      <section
        className="detail col detail-empty-state"
        data-testid="detail-empty"
      >
        Selecione um item da lista para ver arquivo × banco, resumo e linha do
        tempo.
      </section>
    );
  };

  return (
    <div className="app">
      <header data-testid="project-header" className="top">
        <div className="brand">
          <div className="logo">hx</div>
          Painel OMHL
        </div>
        <div className="tenant">
          tenant <b>{state.tenant}</b>
        </div>
        <nav className="tabs" role="tablist">
          <button
            type="button"
            className="tab"
            role="tab"
            aria-selected={navTabSelected === "list"}
            data-testid="tab-list"
            onClick={() => {
              setEventsView(false);
              setUiTimelineOpen(false);
              exitGraphView();
              onFilterChange({ alignment: "all" });
            }}
          >
            Lista
          </button>
          <button
            type="button"
            className="tab"
            role="tab"
            aria-selected={navTabSelected === "events"}
            data-testid="tab-events"
            onClick={() => {
              setEventsView(true);
              setUiTimelineOpen(false);
              exitGraphView();
            }}
          >
            Por evento
          </button>
          <button
            type="button"
            className="tab"
            role="tab"
            aria-selected={navTabSelected === "graph"}
            data-testid="tab-graph"
            onClick={() => {
              setEventsView(false);
              setUiTimelineOpen(false);
              setGraphUiOpen(true);
              setGraphFocusId(null);
            }}
          >
            Grafo
          </button>
        </nav>
        <div className="spacer" />
        <div className="refresh-controls" data-testid="refresh-controls">
          {pendingNoticeText && (
            <span className="pending-notice" data-testid="pending-notice">
              {pendingNoticeText}
            </span>
          )}
          {refreshFailureCode ? (
            <div
              className="refresh-failure"
              role="alert"
              data-testid="refresh-failure-alert"
            >
              {`Não foi possível atualizar. Motivo: ${refreshFailureCode}.`}
              <button
                type="button"
                className="btn"
                name="Tentar de novo"
                onClick={() => void runExplicitRefresh()}
              >
                Tentar de novo
              </button>
            </div>
          ) : (
            <button
              type="button"
              className="btn"
              name="Atualizar"
              data-testid="refresh-explicit"
              onClick={() => void runExplicitRefresh()}
            >
              Atualizar
            </button>
          )}
          <button
            type="button"
            className="live-switch"
            role="switch"
            aria-checked={liveModeOn}
            aria-label="Modo satisfatório"
            data-testid="live-mode-switch"
            onClick={() => void onLiveSwitchToggle()}
          >
            Modo satisfatório
          </button>
        </div>
        <SyncStatus text={syncStatus} dbOk={dbStatus === "ok"} />
        <button
          type="button"
          className="iconbtn"
          data-testid="theme-toggle"
          aria-label="Alternar tema"
          onClick={() => toggleTheme()}
        >
          ◐
        </button>
      </header>

      <div className="banners">
        {errBanner && (
          <div className="banner warn" data-testid="error-banner">
            <span className="ic">!</span>
            {errBanner}
          </div>
        )}
        {globalProv && (
          <div className="banner bad" data-testid="provenance-banner">
            <span className="ic">✕</span>
            <div>
              {globalProv.message}
              {globalProv.issues.length > 0 && (
                <ul>
                  {globalProv.issues.map((iss) => (
                    <li key={iss.path}>
                      {iss.path} · {iss.message}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </div>
        )}
        {highlightCount > 0 && (
          <div className="banner hl" data-testid="highlight-banner">
            <span className="ic">★</span>
            Destacado pelo agente (
            <span data-testid="highlight-count">{highlightCount}</span>
            ){" "}
            <span data-testid="highlight-reason">
              {state.highlightReason ?? ""}
            </span>
          </div>
        )}
      </div>

      <div className="shell" data-layout={layout} ref={shellRef}>
        {layout === "desktop" && (
          <nav className="edge-bar" aria-label="Painéis laterais">
            <button
              type="button"
              className={`edge-btn${leftOpen && leftTab === "request" ? " active" : ""}`}
              data-testid="request-toggle"
              aria-label="Pedido"
              aria-pressed={leftOpen && leftTab === "request"}
              onClick={(e) => {
                if (leftOpen && leftTab === "request") {
                  closeDesktopLeft();
                } else {
                  openDesktopLeft("request", e.currentTarget);
                }
              }}
            >
              ✎
            </button>
            <button
              type="button"
              className={`edge-btn${leftOpen && leftTab === "agent" ? " active" : ""}`}
              data-testid="agent-toggle"
              aria-label="Agente"
              aria-pressed={leftOpen && leftTab === "agent"}
              onClick={(e) => {
                if (leftOpen && leftTab === "agent") {
                  closeDesktopLeft();
                } else {
                  openDesktopLeft("agent", e.currentTarget);
                }
              }}
            >
              ✦
            </button>
            <button
              type="button"
              className={`edge-btn${detailOpen ? " active" : ""}`}
              data-testid="detail-toggle"
              aria-label="Detalhe"
              aria-pressed={detailOpen}
              onClick={(e) => {
                if (detailOpen) {
                  closeDesktopDetail();
                } else {
                  openDesktopDetail(e.currentTarget);
                }
              }}
            >
              ▤
            </button>
          </nav>
        )}
      <div
        className={`body${graphViewActive ? " body-graph" : ""}`}
      >
        {layout === "desktop" && (
          <aside
            ref={leftPanelRef}
            className={`side-panel left-panel${leftOpen ? " is-open" : ""}`}
            data-testid="left-panel"
            tabIndex={-1}
            style={{ width: `${leftWidth}px` }}
            hidden={!leftOpen}
          >
            <div className="side-panel-head">
              <div className="pill-tabs" role="tablist" aria-label="Painel esquerdo">
                <button
                  type="button"
                  role="tab"
                  className="pill-tab"
                  aria-selected={leftTab === "request"}
                  data-testid="request-tab"
                  onClick={() => selectLeftTab("request")}
                >
                  Pedido
                </button>
                <button
                  type="button"
                  role="tab"
                  className="pill-tab"
                  aria-selected={leftTab === "agent"}
                  data-testid="agent-tab"
                  onClick={() => selectLeftTab("agent")}
                >
                  Agente
                </button>
              </div>
              <button
                type="button"
                className="iconbtn panel-close-btn"
                data-testid="left-panel-close"
                aria-label="Fechar painel esquerdo"
                onClick={closeDesktopLeft}
              >
                ✕
              </button>
            </div>
            <div className="side-panel-body">
              <div className="side-tab-pane" hidden={leftTab !== "request"}>
                <ChangeRequestPanel
                  windowId={panelWindowId}
                  selectedItem={retroIntent ? null : selectedInList}
                  existingIds={config.items.map((i) => i.id)}
                  retroIntent={retroIntent}
                  onClearIntent={() => setRetroIntent(null)}
                  detailMount={detailMountEl}
                />
              </div>
              <div className="side-tab-pane" hidden={leftTab !== "agent"}>
                {renderAgentSidebar(closeDesktopLeft)}
              </div>
            </div>
            <div
              className="resize-handle resize-handle-left"
              data-testid="left-panel-resize"
              role="separator"
              aria-orientation="vertical"
              aria-label="Redimensionar painel esquerdo"
              onPointerDown={(e) => startResize("left", e)}
              onDoubleClick={() => {
                setLeftWidth(DEFAULT_LEFT_WIDTH);
                writePanelWidth(LEFT_WIDTH_KEY, DEFAULT_LEFT_WIDTH);
              }}
            />
          </aside>
        )}
        <main
          className="col main"
          inert={layout === "phone" && phoneSheet !== null}
        >
          {graphViewActive ? (
            <GraphView
              active
              windowId={panelWindowId}
              stateVersion={state.version}
              lastActor={state.lastActor}
              layout={layout}
              highlightedIds={state.highlightedIds}
              focusId={graphFocusId}
              detailHost={graphDetailHost}
              onRequestDetail={(opener) => {
                if (layout === "desktop") openDesktopDetail(opener);
                else openPhoneSheet("detail", opener);
              }}
              onDismissDetail={() => {
                if (layout === "desktop") closeDesktopDetail();
                else closePhoneSheet();
              }}
              onFocusApplied={() => setGraphFocusId(null)}
              onOpenInConfig={onOpenItem}
              onAskAgent={askAgentFromRetro}
              onExitGraph={exitGraphView}
            />
          ) : (
            <>
          <TopAnswerBar
            actionCount={actionCount}
            typeCounts={typeCounts}
            onMisaligned={onMisaligned}
          />
          <Filters
            filter={state.filter}
            showReset={showFilterReset}
            mobileOpen={mobileFiltersOpen}
            onMobileToggle={() => setMobileFiltersOpen((o) => !o)}
            onFilterChange={onFilterChange}
          />
          <div className="list-area">
            {hiddenNoticeAboveList && (
              <HiddenSelectionNotice
                onReset={() => onFilterChange({ ...DEFAULT_FILTER })}
              />
            )}
            {emptyMisaligned && (
              <div data-testid="empty-state" className="empty">
                Tudo alinhado: nenhum item deste tenant precisa de ação.
              </div>
            )}
            {emptyDefault && (
              <div data-testid="empty-state" className="empty">
                <p>{emptyFilterExplanation(state.filter)}</p>
                {showFilterReset && (
                  <button
                    type="button"
                    className="chip-reset"
                    data-testid="empty-filter-reset"
                    onClick={() => onFilterChange({ ...DEFAULT_FILTER })}
                  >
                    Limpar filtros
                  </button>
                )}
              </div>
            )}
            {eventsView ? (
              <EventsView
                items={eventViewItems}
                selectedId={state.selectedId}
                highlightedIds={state.highlightedIds}
                onOpen={onOpenItem}
              />
            ) : (
              !emptyMisaligned &&
              !emptyDefault && (
                <div className="list" data-testid="item-list">
                  {LIST_GROUP_TYPES.map((type) => {
                    const groupItems = config.items.filter((i) => i.type === type);
                    if (groupItems.length === 0) return null;
                    return (
                      <section key={type} className="group">
                        <h3>
                          {listGroupLabel(type)}
                          <span className="count">{groupItems.length}</span>
                        </h3>
                        <ul className="rows">
                          {groupItems.map((item) => (
                            <ItemRow
                              key={item.id}
                              item={item}
                              selected={state.selectedId === item.id}
                              highlighted={state.highlightedIds.includes(item.id)}
                              onOpen={(opener) => onOpenItem(item.id, opener)}
                            />
                          ))}
                        </ul>
                      </section>
                    );
                  })}
                </div>
              )
            )}
          </div>
            </>
          )}
        </main>

        {layout === "desktop" && (
          <aside
            ref={detailPanelRef}
            className={`side-panel detail-panel${detailOpen ? " is-open" : ""}`}
            data-testid="detail-panel"
            tabIndex={-1}
            style={{ width: `${rightWidth}px` }}
            hidden={!detailOpen}
          >
            <div
              className="resize-handle resize-handle-right"
              data-testid="detail-panel-resize"
              role="separator"
              aria-orientation="vertical"
              aria-label="Redimensionar painel direito"
              onPointerDown={(e) => startResize("right", e)}
              onDoubleClick={() => {
                setRightWidth(DEFAULT_RIGHT_WIDTH);
                writePanelWidth(RIGHT_WIDTH_KEY, DEFAULT_RIGHT_WIDTH);
              }}
            />
            <div className="detail-panel-head">
              <span className="detail-panel-title">Detalhe</span>
              <button
                type="button"
                className="iconbtn panel-close-btn"
                data-testid="detail-close"
                aria-label="Fechar detalhe"
                onClick={closeDesktopDetail}
              >
                ✕
              </button>
            </div>
            <div className="side-panel-body">{renderDetailContent()}</div>
          </aside>
        )}
      </div>
      {layout === "phone" && (
        <>
          <section
            ref={phoneSheetRef}
            className="phone-sheet"
            data-testid="phone-sheet"
            tabIndex={-1}
            hidden={!phoneSheet}
          >
            <div className="phone-sheet-head">
              <span className="phone-sheet-title">
                {phoneSheet === "request"
                  ? "Pedido"
                  : phoneSheet === "agent"
                    ? "Agente"
                    : "Detalhe"}
              </span>
              <button
                type="button"
                className="iconbtn panel-close-btn"
                data-testid={
                  phoneSheet === "request"
                    ? "request-close"
                    : phoneSheet === "agent"
                      ? "agent-close"
                      : "detail-close"
                }
                aria-label="Fechar"
                onClick={closePhoneSheet}
              >
                ✕
              </button>
            </div>
            <div className="phone-sheet-body">
              <div className="side-tab-pane" hidden={phoneSheet !== "request"}>
                <ChangeRequestPanel
                  windowId={panelWindowId}
                  selectedItem={retroIntent ? null : selectedInList}
                  existingIds={config.items.map((i) => i.id)}
                  retroIntent={retroIntent}
                  onClearIntent={() => setRetroIntent(null)}
                  detailMount={detailMountEl}
                />
              </div>
              <div className="side-tab-pane" hidden={phoneSheet !== "agent"}>
                {renderAgentSidebar(closePhoneSheet)}
              </div>
              <div className="side-tab-pane" hidden={phoneSheet !== "detail"}>
                {renderDetailContent()}
              </div>
            </div>
          </section>
          <nav
            className="phone-bottom-bar"
            data-testid="phone-bottom-bar"
            aria-label="Navegação inferior"
          >
            <button
              type="button"
              className={`phone-bar-btn${phoneSheet === null && !graphViewActive ? " active" : ""}`}
              data-testid="list-toggle"
              onClick={() => {
                if (phoneSheet) closePhoneSheet();
                if (graphViewActive) exitGraphView();
              }}
            >
              Lista
            </button>
            <button
              type="button"
              className={`phone-bar-btn${phoneSheet === "request" ? " active" : ""}`}
              data-testid="request-toggle"
              aria-pressed={phoneSheet === "request"}
              onClick={(e) => {
                if (phoneSheet === "request") closePhoneSheet();
                else openPhoneSheet("request", e.currentTarget);
              }}
            >
              Pedido
            </button>
            <button
              type="button"
              className={`phone-bar-btn${phoneSheet === "agent" ? " active" : ""}`}
              data-testid="agent-toggle"
              aria-pressed={phoneSheet === "agent"}
              onClick={(e) => {
                if (phoneSheet === "agent") closePhoneSheet();
                else openPhoneSheet("agent", e.currentTarget);
              }}
            >
              Agente
            </button>
            <button
              type="button"
              className={`phone-bar-btn${phoneSheet === "detail" ? " active" : ""}`}
              data-testid="detail-toggle"
              aria-pressed={phoneSheet === "detail"}
              onClick={(e) => {
                if (phoneSheet === "detail") closePhoneSheet();
                else openPhoneSheet("detail", e.currentTarget);
              }}
            >
              Detalhe
            </button>
          </nav>
        </>
      )}
      </div>
    </div>
  );
}

function SyncStatus({
  text,
  dbOk,
}: {
  text: string;
  dbOk: boolean;
}) {
  return (
    <div className="sync" data-testid="sync-status">
      <span className={`dot ${dbOk ? "" : "warn"}`} />
      {text}
    </div>
  );
}

function TopAnswerBar({
  actionCount,
  typeCounts,
  onMisaligned,
}: {
  actionCount: number;
  typeCounts: {
    guideline: number;
    check: number;
    native: number;
    workflow: number;
  };
  onMisaligned: () => void;
}) {
  const answerClass = actionCount === 0 ? "ok" : "warn";
  const answerText =
    actionCount === 0
      ? "✔ Nada pede ação"
      : actionCount === 1
        ? "⚠ 1 item pede ação"
        : `⚠ ${actionCount} itens pedem ação`;
  const wfLabel =
    typeCounts.workflow === 1
      ? "1 arquivo de fluxo"
      : `${typeCounts.workflow} arquivo(s) de fluxo`;
  return (
    <div className="top-answer-bar">
      {actionCount === 0 ? (
        <p className={`top-answer ${answerClass}`} data-testid="top-answer">
          {answerText}
        </p>
      ) : (
        <button
          type="button"
          className={`top-answer ${answerClass}`}
          data-testid="top-answer"
          onClick={onMisaligned}
        >
          {answerText}
        </button>
      )}
      <p className="top-counts" data-testid="top-counts">
        {typeCounts.guideline} diretrizes · {typeCounts.check} checks ·{" "}
        {typeCounts.native} nativos · {wfLabel}
      </p>
    </div>
  );
}

function Filters({
  filter,
  showReset,
  mobileOpen,
  onMobileToggle,
  onFilterChange,
}: {
  filter: PanelFilter;
  showReset: boolean;
  mobileOpen: boolean;
  onMobileToggle: () => void;
  onFilterChange: (patch: Record<string, unknown>) => void;
}) {
  const types = ["all", "check", "guideline", "native", "workflow"] as const;
  return (
    <>
      <button
        type="button"
        className="mobile-filters-toggle"
        data-testid="mobile-filters-toggle"
        aria-expanded={mobileOpen}
        onClick={onMobileToggle}
      >
        Filtros
      </button>
      <div
        className={`toolbar filters filters-bar${mobileOpen ? " filters-expanded" : ""}`}
        data-testid="filters-bar"
      >
      <div className="seg" role="group" aria-label="Tipo" data-testid="filter-type">
        {types.map((v) => (
          <button
            key={v}
            type="button"
            data-testid={`filter-type-${v}`}
            aria-pressed={filter.type === v}
            onClick={() => onFilterChange({ type: v })}
          >
            {filterTypeSegmentLabel(v)}
          </button>
        ))}
      </div>
      <div className="filter-selects">
      <select
        className="sel"
        data-testid="filter-origin"
        value={filter.origin}
        onChange={(e) => onFilterChange({ origin: e.target.value })}
      >
        {["all", "file", "db-only", "file-only"].map((v) => (
          <option key={v} value={v}>
            {filterOriginOptionLabel(v)}
          </option>
        ))}
      </select>
      <select
        className="sel"
        data-testid="filter-alignment"
        value={filter.alignment}
        onChange={(e) => onFilterChange({ alignment: e.target.value })}
      >
        {["all", "aligned", "misaligned"].map((v) => (
          <option key={v} value={v}>
            {filterAlignmentOptionLabel(v)}
          </option>
        ))}
      </select>
      {filter.type === "check" && (
        <select
          className="sel"
          data-testid="filter-event"
          value={filter.event ?? ""}
          onChange={(e) =>
            onFilterChange({
              event: e.target.value === "" ? null : e.target.value,
            })
          }
        >
          <option value="">Qualquer evento</option>
          <option value="before-commit">{eventOptionLabel("before-commit")}</option>
          <option value="before-push">{eventOptionLabel("before-push")}</option>
          <option value="before-merge">{eventOptionLabel("before-merge")}</option>
          <option value="before-publishing-review-comments">
            {eventOptionLabel("before-publishing-review-comments")}
          </option>
        </select>
      )}
      {filter.type === "guideline" && (
        <select
          className="sel"
          data-testid="filter-guideline-kind"
          value={filter.guidelineKind ?? ""}
          onChange={(e) =>
            onFilterChange({
              guidelineKind: e.target.value === "" ? null : e.target.value,
            })
          }
        >
          <option value="">{filterGuidelineKindOptionLabel("")}</option>
          <option value="business">
            {filterGuidelineKindOptionLabel("business")}
          </option>
          <option value="architecture">
            {filterGuidelineKindOptionLabel("architecture")}
          </option>
        </select>
      )}
      </div>
      <div className="filter-inline">
        {filter.type === "check" && (
          <label
            className={`toggle ${filter.blockingOnly ? "on" : ""}`}
            aria-pressed={filter.blockingOnly}
          >
            <input
              data-testid="filter-blocking-only"
              type="checkbox"
              checked={filter.blockingOnly}
              onChange={(e) =>
                onFilterChange({ blockingOnly: e.target.checked })
              }
            />
            Só bloqueantes
          </label>
        )}
        <label className="search">
          <input
            data-testid="filter-search"
            type="text"
            placeholder="Buscar por id"
            value={filter.search}
            onChange={(e) => onFilterChange({ search: e.target.value })}
          />
        </label>
      </div>
      {showReset && (
        <button
          type="button"
          className="chip-reset"
          data-testid="filter-reset"
          onClick={() => onFilterChange({ ...DEFAULT_FILTER })}
        >
          Limpar filtros
        </button>
      )}
    </div>
    </>
  );
}

function EventsView({
  items,
  selectedId,
  highlightedIds,
  onOpen,
}: {
  items: Item[];
  selectedId: string | null;
  highlightedIds: string[];
  onOpen: (id: string) => void;
}) {
  if (items.length === 0) {
    return (
      <div data-testid="events-view">
        <EventsEmpty />
      </div>
    );
  }
  const events = orderedEvents([
    ...new Set(items.map((i) => itemEvent(i)!)),
  ]);
  return (
    <div data-testid="events-view">
      {events.map((event) => {
        const laneItems = items.filter((i) => itemEvent(i) === event);
        const blocking = laneItems.filter(
          (i) => (i.fileValue ?? i.dbValue)?.data.blocking === true,
        ).length;
        const cols = laneLevels(laneItems, event);
        const title = eventLaneTitle(event);
        const known = [
          "before-commit",
          "before-push",
          "before-merge",
          "before-publishing-review-comments",
        ].includes(event);
        return (
          <EventLane
            key={event}
            event={event}
            title={title}
            known={known}
            laneItems={laneItems}
            blocking={blocking}
            cols={cols}
            selectedId={selectedId}
            highlightedIds={highlightedIds}
            onOpen={onOpen}
          />
        );
      })}
    </div>
  );
}

function EventsEmpty() {
  return (
    <div className="empty" data-testid="events-empty">
      Nenhum check com evento na lista atual.
    </div>
  );
}

function EventLane({
  event,
  title,
  known,
  laneItems,
  blocking,
  cols,
  selectedId,
  highlightedIds,
  onOpen,
}: {
  event: string;
  title: string;
  known: boolean;
  laneItems: Item[];
  blocking: number;
  cols: Item[][];
  selectedId: string | null;
  highlightedIds: string[];
  onOpen: (id: string) => void;
}) {
  const n = laneItems.length;
  const summary = `${n} check${n === 1 ? "" : "s"} · ${blocking} bloqueante${blocking === 1 ? "" : "s"}`;
  return (
    <div className="lane" data-testid={`event-lane-${event}`}>
      <h4>
        <span data-testid="event-lane-title">{known ? title : event}</span>
        <span className="pill">{event}</span>
      </h4>
      <p data-testid="event-lane-summary">{summary}</p>
      <p className="lane-order-hint">
        Da esquerda para a direita, a ordem que a relação after impõe.
      </p>
      <div className="chain">
        {cols.map((col, ci) => (
          <MotionLaneColumns
            key={ci}
            col={col}
            ci={ci}
            selectedId={selectedId}
            highlightedIds={highlightedIds}
            onOpen={onOpen}
          />
        ))}
      </div>
    </div>
  );
}

function MotionLaneColumns({
  col,
  ci,
  selectedId,
  highlightedIds,
  onOpen,
}: {
  col: Item[];
  ci: number;
  selectedId: string | null;
  highlightedIds: string[];
  onOpen: (id: string) => void;
}) {
  return (
    <>
      {ci > 0 && <div className="arrow">→</div>}
      <div className="par" data-testid="event-column">
        {col.map((item) => (
          <EventNode
            key={item.id}
            item={item}
            selected={selectedId === item.id}
            highlighted={highlightedIds.includes(item.id)}
            onOpen={() => onOpen(item.id)}
          />
        ))}
      </div>
    </>
  );
}

function EventNode({
  item,
  selected,
  highlighted,
  onOpen,
}: {
  item: Item;
  selected: boolean;
  highlighted: boolean;
  onOpen: () => void;
}) {
  const blocking =
    (item.fileValue ?? item.dbValue)?.data.blocking === true;
  const align = alignmentLabel(item.alignment);
  const cls = [
    "node",
    isMisaligned(item) ? "mis" : "",
    selected ? "sel" : "",
    highlighted ? "hl" : "",
  ]
    .filter(Boolean)
    .join(" ");
  return (
    <button
      type="button"
      className={cls}
      data-testid={`event-node-${item.id}`}
      onClick={onOpen}
    >
      <div className="nid">{item.id}</div>
      <div className="s">
        {originLabel(item.origin)}
        {blocking ? " · bloqueante" : ""}
        {align && isMisaligned(item) ? ` · ${align}` : ""}
      </div>
    </button>
  );
}

function FieldAfter({ value }: { value: string[] }) {
  if (value.length === 0) {
    return (
      <span className="field-pill" data-testid="field-after">
        —
      </span>
    );
  }
  return (
    <span data-testid="field-after">
      {value.map((id, i) => (
        <span key={id}>
          {i > 0 ? ", " : null}
          <span className="field-pill">{id}</span>
        </span>
      ))}
    </span>
  );
}

function ItemRow({
  item,
  selected,
  highlighted,
  onOpen,
}: {
  item: Item;
  selected: boolean;
  highlighted: boolean;
  onOpen: (opener?: HTMLElement | null) => void;
}) {
  const display = item.fileValue ?? item.dbValue;
  const data = display?.data ?? {};
  const when = (data.when as Record<string, unknown> | undefined)?.event;
  const blocking = data.blocking;
  const after = display?.after ?? [];
  const kind = data.kind;
  const force = data.force;
  const transposition = data.transposition;
  const confirmation =
    item.fileValue?.data.transposition_confirmed_by ??
    item.dbValue?.data.transposition_confirmed_by;
  const blurb =
    typeof data.how === "string"
      ? data.how
      : typeof data.text === "string"
        ? data.text
        : null;
  const status = rowStatusBadge(item);

  return (
    <li
      data-testid={`item-row-${item.id}`}
      className={`row ${selected ? "sel" : ""} ${highlighted ? "hl" : ""}`}
      onClick={(e) => onOpen(e.currentTarget)}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          onOpen(e.currentTarget);
        }
      }}
      role="button"
      tabIndex={0}
      aria-selected={selected}
    >
      <span
        className="stripe"
        style={{ background: stripeStyle(selected) }}
      />
      <div className="row-main">
        <div className="id">{item.id}</div>
        {blurb && <div className="text">{blurb}</div>}
        <div className="meta">
          {item.type === "check" && (
            <>
              {when !== undefined && (
                <span className="kv">
                  <span className="k">evento</span>
                  <span className="field-pill" data-testid="field-event">
                    {typeof when === "string"
                      ? eventOptionLabel(when)
                      : String(when)}
                  </span>
                </span>
              )}
              {blocking !== undefined && (
                <span className="kv">
                  <span className="k">bloqueia</span>
                  <span
                    className={`field-pill${blocking === true ? " block-true" : ""}`}
                    data-testid="field-blocking"
                  >
                    {blockingLabel(blocking)}
                  </span>
                </span>
              )}
              <span className="kv">
                <span className="k">depois de</span>
                <FieldAfter value={after} />
              </span>
            </>
          )}
          {item.type === "guideline" && (
            <>
              {kind !== undefined && (
                <span className="kv">
                  <span className="k">tipo</span>
                  <span className="field-pill" data-testid="field-kind">
                    {String(kind)}
                  </span>
                </span>
              )}
              {force !== undefined && (
                <span className="kv">
                  <span className="k">vigência</span>
                  <span className="field-pill" data-testid="field-force">
                    {String(force)}
                  </span>
                </span>
              )}
              {transposition !== undefined && (
                <span className="kv">
                  <span className="k">transposição</span>
                  <span className="field-pill" data-testid="field-transposition">
                    {String(transposition)}
                  </span>
                </span>
              )}
              <span className="kv">
                <span className="k">confirmada por</span>
                <span className="field-pill" data-testid="field-confirmation">
                  {confirmationText(confirmation)}
                </span>
              </span>
            </>
          )}
        </div>
      </div>
      <div className="badges">
        <span
          className={`b ${status.className}`}
          data-testid="row-status-badge"
        >
          {status.label}
        </span>
        {highlighted && (
          <span className="b hl" data-testid="highlight-badge">
            Destacado pelo agente
          </span>
        )}
      </div>
    </li>
  );
}

function ItemDetail({
  selectedId,
  item,
  allItems,
  timeline,
  timelineViewActive,
  detailTab,
  detailMountRef,
  showHiddenNotice,
  onCloseMobile,
  onLeaveTimeline,
  onOpenTimeline,
  onOpenItem,
  onOpenInGraph,
  onResetFilters,
}: {
  selectedId: string;
  item: Item | null;
  allItems: Item[];
  timeline: unknown;
  timelineViewActive: boolean;
  detailTab: RightTab;
  detailMountRef?: (el: HTMLElement | null) => void;
  showHiddenNotice: boolean;
  onCloseMobile: () => void;
  onLeaveTimeline: (tab: "values" | "summary") => void;
  onOpenTimeline: () => void;
  onOpenItem: (id: string) => void;
  onOpenInGraph: (id: string) => void;
  onResetFilters: () => void;
}) {
  const activeTab = timelineViewActive ? "timeline" : detailTab;
  return (
    <section
      className="detail col"
      data-testid="item-detail"
      ref={detailMountRef}
    >
      <div className="dhead">
        {item && <div className="t">{detailTypeLabel(item.type)}</div>}
        <h2>{item?.id ?? selectedId}</h2>
        {item && (
          <div className="badges">
            <span className={`b ${badgeClass(item.alignment)}`}>
              {alignmentLabel(item.alignment) ?? originDetailLabel(item.origin)}
            </span>
            <span className={`b ${item.origin === "db-only" ? "info" : "plain"}`}>
              {originDetailLabel(item.origin)}
            </span>
            <span className="b plain">
              {item.historyAvailable ? "com histórico" : "sem histórico"}
            </span>
          </div>
        )}
        <div className="detail-graph-bridge">
          <button
            type="button"
            className="btn"
            data-testid="open-in-graph"
            onClick={() => onOpenInGraph(selectedId)}
          >
            Ver no grafo
          </button>
        </div>
        <div className="dtabs" role="tablist">
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "summary"}
            data-testid="detail-tab-summary"
            onClick={() => onLeaveTimeline("summary")}
          >
            Resumo
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "values"}
            data-testid="detail-tab-values"
            onClick={() => onLeaveTimeline("values")}
          >
            Arquivo × banco
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "timeline"}
            data-testid="detail-tab-timeline"
            onClick={onOpenTimeline}
          >
            Linha do tempo
          </button>
        </div>
      </div>
      <div className="dbody">
        {timelineViewActive ? (
          <TimelineView data={timeline} onOpenItem={onOpenItem} />
        ) : !item && showHiddenNotice ? (
          <HiddenSelectionNotice onReset={onResetFilters} />
        ) : !item ? null : detailTab === "summary" ? (
          <ItemSummary item={item} allItems={allItems} onOpenItem={onOpenItem} />
        ) : (
          <ValuesTab item={item} />
        )}
      </div>
    </section>
  );
}

function ValuesTab({ item }: { item: Item }) {
  const callout =
    item.alignment !== "aligned"
      ? ALIGNMENT_CALLOUTS[item.alignment]
      : undefined;
  return (
    <>
      {callout && (
        <ChatCallout testId="alignment-callout" title={callout.title} text={callout.text} />
      )}
      {item.fileError && (
        <div className="callout bad">
          <b>{item.fileError.code}</b>
          {item.fileError.message}
        </div>
      )}
      <ValueDiffBlock item={item} />
    </>
  );
}

function ChatCallout({
  testId,
  title,
  text,
}: {
  testId: string;
  title: string;
  text: string;
}) {
  return (
    <div className="callout warn" data-testid={testId}>
      <b>{title}</b>
      {text}
    </div>
  );
}

function nativeReasonLabel(reason: string | undefined): string {
  if (reason === "undeclared") return "check nativo não declarado em [native].checks";
  if (reason === "run-overridden") return "comando substituído em [run] do workflow.toml";
  return "o omhl render recusou ou não trouxe o bloco deste check";
}

function ItemSummary({
  item,
  allItems,
  onOpenItem,
}: {
  item: Item;
  allItems: Item[];
  onOpenItem: (id: string) => void;
}) {
  const display = item.fileValue ?? item.dbValue;
  const data = display?.data ?? {};
  const after = display?.after ?? [];
  const beforeIds = allItems
    .filter((i) => {
      const a = (i.fileValue ?? i.dbValue)?.after ?? [];
      return a.includes(item.id);
    })
    .map((i) => i.id)
    .sort();

  const confirmation =
    item.fileValue?.data.transposition_confirmed_by ??
    item.dbValue?.data.transposition_confirmed_by;

  const eventRaw = (data.when as Record<string, unknown> | undefined)?.event;
  const eventLabel =
    typeof eventRaw === "string"
      ? eventOptionLabel(eventRaw) !== eventRaw
        ? eventOptionLabel(eventRaw)
        : eventRaw
      : "—";

  // Natives carry no file text; their reading comes from the rendered block or names why it is absent.
  const reading = (item as Partial<ConfigItem>).reading;
  const textField =
    item.type === "native"
      ? reading?.description
        ? reading.description
        : `Sem texto: ${nativeReasonLabel(reading?.nativeReason)}.`
      : item.type === "check" && reading?.description
        ? reading.description
        : typeof data.how === "string"
        ? data.how
        : typeof data.text === "string"
          ? data.text
          : null;

  return (
    <div data-testid="item-summary">
      {textField !== null && (
        <div className="prose" data-testid="summary-text">
          {textField}
        </div>
      )}
      <dl className="facts">
        {(item.type === "check" || item.type === "native") && (
          <>
            <dt>Quando</dt>
            <dd data-testid="summary-event">{eventRaw ? eventLabel : "—"}</dd>
            <dt>Bloqueia</dt>
            <dd data-testid="summary-blocking">
              {data.blocking === true
                ? "sim"
                : data.blocking === false
                  ? "não"
                  : "—"}
            </dd>
            <dt>Como roda</dt>
            <dd data-testid="summary-run">
              {Array.isArray(data.run) && data.run.length > 0 ? (
                <code>{(data.run as string[]).join(" ")}</code>
              ) : item.type === "native" ? (
                "definido pelo omhl"
              ) : (
                "check de texto: o agente executa e o humano atesta"
              )}
            </dd>
            {typeof data.timeout_secs === "number" && (
              <>
                <dt>Tempo máximo</dt>
                <dd data-testid="summary-timeout">
                  {data.timeout_secs} s
                </dd>
              </>
            )}
          </>
        )}
      {item.type === "guideline" && (
        <>
          <dt>Tipo</dt>
          <dd data-testid="summary-kind">
            {typeof data.kind === "string"
              ? guidelineKindLabel(data.kind)
              : "—"}
          </dd>
          <dt>Vigência</dt>
          <dd data-testid="summary-force">
            {data.force === "in-force"
              ? "em vigor"
              : data.force === "retired"
                ? "retirada"
                : "—"}
          </dd>
          <dt>Transposição</dt>
          <dd data-testid="summary-transposition">
            {typeof data.transposition === "string"
              ? transpositionLabel(data.transposition)
              : "—"}
          </dd>
          <dt>Confirmada por</dt>
          <dd data-testid="summary-confirmation">
            {confirmationText(confirmation)}
          </dd>
        </>
      )}
      {item.type === "workflow" && (
        <>
          <dt>Situação</dt>
          <dd data-testid="summary-workflow-status">
            {item.workflowStatus?.status === "ok"
              ? "válido"
              : item.workflowStatus?.status === "missing"
                ? "ausente"
                : item.workflowStatus?.status === "invalid"
                  ? `inválido: ${item.workflowStatus.error ?? ""}`
                  : "—"}
          </dd>
        </>
      )}
      </dl>
      {(item.type === "check" || item.type === "native") && (
        <div className="sec">
          <h5>Ordem</h5>
          <div className="depline">
            <span className="k">roda depois de</span>
            <span data-testid="summary-after">
              {after.length > 0 ? (
                <AfterButtons ids={after} onOpenItem={onOpenItem} />
              ) : (
                "—"
              )}
            </span>
          </div>
          <div className="depline ord-after">
            <span className="k">antes de</span>
            <span data-testid="summary-before">
              {beforeIds.length > 0 ? (
                <AfterButtons ids={beforeIds} onOpenItem={onOpenItem} />
              ) : (
                "—"
              )}
            </span>
          </div>
        </div>
      )}
      <ValueDiffBlock item={item} />
    </div>
  );
}

function HiddenSelectionNotice({ onReset }: { onReset: () => void }) {
  return (
    <div data-testid="hidden-selection-notice" className="callout warn">
      <p>O item selecionado não aparece na lista com os filtros atuais.</p>
      <button
        type="button"
        className="chip-reset"
        data-testid="hidden-selection-reset"
        onClick={onReset}
      >
        Limpar filtros
      </button>
    </div>
  );
}

function ValueDiffBlock({ item }: { item: Item }) {
  const both = item.fileValue && item.dbValue;
  const diffRows =
    both !== false && item.fileValue && item.dbValue
      ? valueDiffRows(item.fileValue, item.dbValue)
      : [];
  const factRows: Array<{ path: string; file: string; db: string }> = [
    {
      path: "origem",
      file: item.fileValue ? originDetailLabel(item.origin) : "—",
      db: item.dbValue ? originDetailLabel(item.origin) : "—",
    },
    {
      path: "alinhamento",
      file: alignmentLabel(item.alignment) ?? item.alignment,
      db: alignmentLabel(item.alignment) ?? item.alignment,
    },
  ];
  const tableRows = [...factRows, ...diffRows];
  const rawPayload = {
    file: item.fileValue,
    db: item.dbValue,
  };
  if (!both && !item.fileValue && !item.dbValue) {
    return null;
  }
  return (
    <>
      <table className="cmp" data-testid="value-diff-table">
        <caption>Arquivo × banco</caption>
        <thead>
          <tr>
            <th>Campo</th>
            <th>Arquivo</th>
            <th>Banco</th>
          </tr>
        </thead>
        <tbody>
          {tableRows.map((row) => (
            <tr
              key={row.path}
              className={diffRows.some((d) => d.path === row.path) ? "diff" : ""}
              data-testid="value-diff-row"
            >
              <td>{row.path}</td>
              <td>{row.file}</td>
              <td>{row.db}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <details data-testid="detail-raw-json">
        <summary>Ver o JSON</summary>
        <pre className="mono">{JSON.stringify(rawPayload, null, 2)}</pre>
      </details>
    </>
  );
}

function AfterButtons({
  ids,
  onOpenItem,
}: {
  ids: string[];
  onOpenItem: (id: string) => void;
}) {
  return (
    <span className="depline">
      {ids.map((id) => (
        <button
          key={id}
          type="button"
          className="link"
          onClick={() => onOpenItem(id)}
        >
          {id}
        </button>
      ))}
    </span>
  );
}

function formatTimelineDate(iso: string): string {
  const t = Date.parse(iso);
  return Number.isNaN(t) ? iso : new Date(t).toLocaleString("pt-BR");
}

function formatTimelineDiffValue(value: unknown): string {
  if (value === null || value === undefined) return "—";
  if (Array.isArray(value)) {
    if (value.length === 0) return "—";
    return value.map((v) => formatTimelineDiffValue(v)).join(" ");
  }
  if (typeof value === "string") {
    const labeled = timelineEnumLabel(value);
    return labeled.startsWith('"') && labeled.endsWith('"') ? value : labeled;
  }
  if (typeof value === "number" || typeof value === "boolean") {
    return String(value);
  }
  return timelineEnumLabel(value);
}

function timelineAuthorPills(author: TimelineEntry["author"]) {
  return (
    <div className="who">
      <span className="pill">{author.agent}</span>
      {author.model ? <span>{author.model}</span> : null}
      <span className="via">via {author.client}</span>
    </div>
  );
}

function TimelineView({
  data,
  onOpenItem,
}: {
  data: unknown;
  onOpenItem: (id: string) => void;
}) {
  if (!data) {
    return null;
  }
  if (
    data &&
    typeof data === "object" &&
    "historyUnavailable" in data &&
    (data as { historyUnavailable: boolean }).historyUnavailable
  ) {
    return (
      <div data-testid="timeline-panel">
        Histórico indisponível para itens só arquivo.
      </div>
    );
  }
  const d = data as {
    retired?: boolean;
    retirementMode?: string | null;
    supersededBy?: string[];
    entries?: TimelineEntry[];
    afterChanges?: AfterChange[];
  };
  type Row =
    | { kind: "entry"; seq: number; entry: TimelineEntry }
    | { kind: "after"; seq: number; change: AfterChange };
  const rows: Row[] = [
    ...(d.entries ?? []).map((entry) => ({
      kind: "entry" as const,
      seq: entry.seq,
      entry,
    })),
    ...(d.afterChanges ?? []).map((change) => ({
      kind: "after" as const,
      seq: change.seq,
      change,
    })),
  ].sort((a, b) => b.seq - a.seq);

  const afterSummary = (d.afterChanges ?? [])
    .map((c) => {
      const verb =
        c.kind === "added"
          ? "passa a rodar depois de"
          : "deixa de rodar depois de";
      return `${timelineEnumLabel(c.kind)} ${c.to} (${verb})`;
    })
    .join("; ");

  return (
    <div data-testid="timeline-panel">
      {d.retired && (
        <TimelineRetirementMeta
          retirementMode={d.retirementMode}
          supersededBy={d.supersededBy ?? []}
        />
      )}
      {(() => {
        const n = (d.entries ?? []).length;
        const m = (d.afterChanges ?? []).length;
        let line = `${n} registro${n === 1 ? "" : "s"}`;
        if (m > 0) line += ` · ${m} na relação after`;
        return <h5 className="tl-head">{line}</h5>;
      })()}
      <div className="tl">
        {rows.map((row) =>
          row.kind === "entry" ? (
            <TimelineEntryRow
              key={`e-${row.entry.seq}`}
              entry={row.entry}
            />
          ) : (
            <div
              key={`a-${row.change.seq}-${row.change.to}`}
              className={`ev ${row.change.kind === "added" ? "added" : "retirement"}`}
            >
              <div className="h">
                <b>after {timelineEnumLabel(row.change.kind)}</b>
                <span className="when">
                  #{row.change.seq} · {formatTimelineDate(row.change.at)}
                </span>
              </div>
              {timelineAuthorPills(row.change.author)}
              <div className="after-line">
                {row.change.kind === "added"
                  ? "passa a rodar depois de"
                  : "deixa de rodar depois de"}{" "}
                <button
                  type="button"
                  className="link"
                  onClick={() => onOpenItem(row.change.to)}
                >
                  {row.change.to}
                </button>
              </div>
            </div>
          ),
        )}
      </div>
      <div data-testid="timeline-after-changes" hidden>
        {afterSummary || "—"}
      </div>
    </div>
  );
}

function TimelineEntryRow({ entry }: { entry: TimelineEntry }) {
  return (
    <div
      className={`ev ${entry.kind}`}
      data-testid={`timeline-entry-${entry.seq}`}
    >
      <div className="h">
        <b>{timelineEnumLabel(entry.kind)}</b>
        <span className="when">
          #{entry.seq} · {formatTimelineDate(entry.at)}
        </span>
      </div>
      {timelineAuthorPills(entry.author)}
      {entry.diff.length > 0 && (
        <ul className="diffs">
          {entry.diff.map((diff) => (
            <li key={`${entry.seq}-${diff.path}`}>
              <span className="p">
                {diff.path}{" "}
                <span className="op">{timelineDiffOpLabel(diff.op)}</span>
              </span>
              <span className="v">
                {diff.op !== "add" && (
                  <span className="del">{formatTimelineDiffValue(diff.before)}</span>
                )}
                {diff.op === "replace" ? " → " : ""}
                {diff.op !== "remove" && (
                  <span className="ins">{formatTimelineDiffValue(diff.after)}</span>
                )}
              </span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function TimelineRetirementMeta({
  retirementMode,
  supersededBy,
}: {
  retirementMode?: string | null;
  supersededBy: string[];
}) {
  return (
    <div data-testid="timeline-retirement-meta">
      {retirementMode && <span>{timelineEnumLabel(retirementMode)}</span>}
      {supersededBy.length > 0 && (
        <span> Substituída por: {supersededBy.join(", ")}</span>
      )}
    </div>
  );
}

function AgentHeader({
  collapsed: _collapsed,
  onClose,
  onNewChat,
  newChatDisabled,
}: {
  collapsed: boolean;
  onClose: () => void;
  onNewChat: () => void;
  newChatDisabled: boolean;
}) {
  return (
    <div className="ahead">
      <div className="av">AI</div>
      <div className="agent-titles">
        <b>Agente</b>
        <small>opera esta mesma tela, só leitura</small>
      </div>
      <button
        type="button"
        className="agent-new-chat"
        data-testid="agent-new-chat"
        title="Apagar a conversa e começar outra"
        disabled={newChatDisabled}
        onClick={onNewChat}
      >
        Nova conversa
      </button>
      <span className="spacer" />
    </div>
  );
}

function AgentChannels() {
  return (
    <div className="channels">
      Mesmo estado por <span className="pill">REST</span>
      <span className="pill">MCP /mcp</span>
      <span className="pill">AG-UI</span>
    </div>
  );
}

function safeMarkdownHref(href: string): string | null {
  try {
    const url = new URL(href, "https://example.invalid");
    if (url.protocol === "http:" || url.protocol === "https:") {
      return url.href;
    }
  } catch {
    /* ignore */
  }
  return null;
}

type MdInline =
  | { kind: "text"; value: string }
  | { kind: "strong"; value: string }
  | { kind: "em"; value: string }
  | { kind: "code"; value: string }
  | { kind: "link"; text: string; href: string };

function parseMdInline(input: string): MdInline[] {
  const out: MdInline[] = [];
  let i = 0;
  const pushText = (t: string) => {
    if (t) out.push({ kind: "text", value: t });
  };
  while (i < input.length) {
    if (input.startsWith("**", i)) {
      const end = input.indexOf("**", i + 2);
      if (end !== -1) {
        out.push({ kind: "strong", value: input.slice(i + 2, end) });
        i = end + 2;
        continue;
      }
    }
    if (input.startsWith("*", i) && !input.startsWith("**", i)) {
      const end = input.indexOf("*", i + 1);
      if (end !== -1) {
        out.push({ kind: "em", value: input.slice(i + 1, end) });
        i = end + 1;
        continue;
      }
    }
    if (input[i] === "`") {
      const end = input.indexOf("`", i + 1);
      if (end !== -1) {
        out.push({ kind: "code", value: input.slice(i + 1, end) });
        i = end + 1;
        continue;
      }
    }
    if (input[i] === "[") {
      const closeLabel = input.indexOf("]", i + 1);
      if (closeLabel !== -1 && input[closeLabel + 1] === "(") {
        const closeUrl = input.indexOf(")", closeLabel + 2);
        if (closeUrl !== -1) {
          const text = input.slice(i + 1, closeLabel);
          const href = input.slice(closeLabel + 2, closeUrl);
          const safe = safeMarkdownHref(href);
          if (safe) {
            out.push({ kind: "link", text, href: safe });
            i = closeUrl + 1;
            continue;
          }
        }
      }
    }
    const nextSpecial = (() => {
      const marks = ["**", "*", "`", "["];
      const idxs = marks
        .map((m) => input.indexOf(m, i))
        .filter((n) => n !== -1);
      return idxs.length ? Math.min(...idxs) : -1;
    })();
    if (nextSpecial === -1) {
      pushText(input.slice(i));
      break;
    }
    pushText(input.slice(i, nextSpecial));
    i = nextSpecial;
  }
  return out;
}

function renderMdInline(nodes: MdInline[]): ReactNode {
  return nodes.map((n, idx) => {
    if (n.kind === "text") return <span key={idx}>{n.value}</span>;
    if (n.kind === "strong") return <strong key={idx}>{n.value}</strong>;
    if (n.kind === "em") return <em key={idx}>{n.value}</em>;
    if (n.kind === "code") return <code key={idx}>{n.value}</code>;
    return (
      <a
        key={idx}
        href={n.href}
        rel="noopener noreferrer"
        target="_blank"
      >
        {n.text}
      </a>
    );
  });
}

function AgentMarkdown({ text }: { text: string }) {
  const lines = text.split("\n");
  const blocks: ReactNode[] = [];
  let listItems: ReactNode[] = [];

  const flushList = (key: string) => {
    if (listItems.length === 0) return;
    blocks.push(
      <ul key={key} className="agent-md-list">
        {listItems}
      </ul>,
    );
    listItems = [];
  };

  lines.forEach((line, lineIdx) => {
    const trimmed = line.trimEnd();
    if (trimmed === "") {
      flushList(`list-${lineIdx}`);
      blocks.push(<div key={`sp-${lineIdx}`} className="agent-md-spacer" />);
      return;
    }
    const bullet = /^\s*[-*]\s+(.+)$/.exec(trimmed);
    if (bullet) {
      listItems.push(
        <li key={`li-${lineIdx}`}>{renderMdInline(parseMdInline(bullet[1]))}</li>,
      );
      return;
    }
    flushList(`list-${lineIdx}`);
    blocks.push(
      <p key={`p-${lineIdx}`} className="agent-md-p">
        {renderMdInline(parseMdInline(trimmed))}
      </p>,
    );
  });
  flushList("list-end");

  return <div className="agent-md">{blocks}</div>;
}

function AgentWelcome() {
  return (
    <div className="msg bot" data-testid="agent-welcome">
      {AGENT_WELCOME_TEXT}
    </div>
  );
}

function AgentSuggestions({ onSend }: { onSend: (text: string) => void }) {
  const suggestions = [
    "O que está desalinhado?",
    "Quais checks bloqueiam o push?",
    "Mostre a linha do tempo do item aberto",
  ];
  return (
    <SuggestWrap>
      {suggestions.map((s) => (
        <button
          key={s}
          type="button"
          data-testid="agent-suggestion"
          onClick={() => onSend(s)}
        >
          {s}
        </button>
      ))}
    </SuggestWrap>
  );
}

function SuggestWrap({ children }: { children: ReactNode }) {
  return <div className="suggest">{children}</div>;
}

function resizeAgentTextarea(el: HTMLTextAreaElement) {
  el.style.height = "auto";
  const lineHeight = 20;
  const maxRows = 4;
  const rows = Math.min(
    maxRows,
    Math.max(1, Math.ceil(el.scrollHeight / lineHeight)),
  );
  el.rows = rows;
  el.style.height = `${rows * lineHeight + 16}px`;
}

function AgentCompose({
  agentInput,
  setAgentInput,
  agentInputRef,
  sendAgent,
}: {
  agentInput: string;
  setAgentInput: (v: string) => void;
  agentInputRef: RefObject<HTMLTextAreaElement | null>;
  sendAgent: () => void;
}) {
  const bindInputRef = (el: HTMLTextAreaElement | null) => {
    agentInputRef.current = el;
    if (el) resizeAgentTextarea(el);
  };

  return (
    <div className="compose">
      <textarea
        ref={bindInputRef}
        data-testid="agent-input"
        placeholder="Pergunte ao agente"
        rows={1}
        value={agentInput}
        onChange={(e) => {
          setAgentInput(e.target.value);
          resizeAgentTextarea(e.target);
        }}
        onKeyDown={(e) => {
          if (e.key !== "Enter") return;
          if (e.shiftKey || e.nativeEvent.isComposing) return;
          e.preventDefault();
          sendAgent();
        }}
      />
      <button type="button" data-testid="agent-send" onClick={sendAgent}>
        Enviar
      </button>
    </div>
  );
}