import {
  useCallback,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type CSSProperties,
} from "react";
import { createPortal } from "react-dom";
import {
  Background,
  BackgroundVariant,
  ReactFlow,
  ReactFlowProvider,
  useNodesState,
  useReactFlow,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import {
  toReactFlowElements,
  type RecordFlowNode,
} from "./graph/adapter";
import { layoutGraph } from "./graph/layout";
import { RecordNode } from "./graph/RecordNode";
import {
  applyManualPositions,
  buildGraphSessionKey,
  clearManualPositions,
  recordManualPosition,
  type NodePosition,
} from "./graph/session";
import {
  fetchGraphSnapshot,
  fetchRevisionsForItem,
  fetchTrailForWorkItem,
  postGraphAction,
  type GraphSnapshot,
} from "../api.ts";
import type {
  ColorState,
  GraphEdge,
  GraphNode,
  GraphProjection,
  Liveness,
  RecordType,
  RetroSuggestion,
  TrailData,
  ZoomFrame,
} from "../state/types-graph.ts";
import type { TimelineEntry } from "../state/types.ts";
import { timelineDiffOpLabel, timelineEnumLabel } from "../labels.ts";

export type GraphViewProps = {
  active: boolean;
  windowId: string | null;
  stateVersion: number;
  lastActor: string | null;
  layout: "desktop" | "phone";
  highlightedIds: string[];
  focusId: string | null;
  detailHost: HTMLElement | null;
  onRequestDetail: (opener: HTMLElement | null) => void;
  onDismissDetail: () => void;
  onFocusApplied: () => void;
  onOpenInConfig: (id: string) => void;
  onAskAgent: (suggestion: RetroSuggestion) => void;
  onExitGraph: () => void;
};

const TYPE_SINGULAR_LABELS: Record<RecordType, string> = {
  "work-item": "Work item",
  premise: "Premissa",
  decision: "Decisão",
  gap: "Lacuna",
  divergence: "Divergência",
  "pull-request": "Pull request",
  "harness-adjustment": "Ajuste de harness",
  guideline: "Diretriz",
  check: "Check",
  native: "Nativo",
  workflow: "Workflow",
};

const TYPE_PLURAL_LABELS: Record<RecordType, string> = {
  "work-item": "work items",
  premise: "premissas",
  decision: "decisões",
  gap: "lacunas",
  divergence: "divergências",
  "pull-request": "pull requests",
  "harness-adjustment": "ajustes no harness",
  guideline: "diretrizes",
  check: "checks",
  native: "nativos",
  workflow: "workflow",
};

const LIVENESS_OPTS: Array<{ value: Liveness; label: string }> = [
  { value: "live", label: "Ativos" },
  { value: "closed", label: "Fechados" },
  { value: "abandoned", label: "Abandonados" },
  { value: "retired", label: "Aposentados" },
];

const LEGEND_TYPES: RecordType[] = [
  "work-item",
  "premise",
  "decision",
  "gap",
  "divergence",
  "pull-request",
  "harness-adjustment",
  "guideline",
  "check",
  "native",
  "workflow",
];

const TRAIL_CLUSTER_ANCHORS: Partial<Record<RecordType, { x: number; y: number }>> = {
  premise: { x: 205, y: 145 },
  divergence: { x: 555, y: 145 },
  decision: { x: 205, y: 415 },
  gap: { x: 555, y: 415 },
  guideline: { x: 645, y: 280 },
  check: { x: 115, y: 280 },
  native: { x: 380, y: 90 },
  workflow: { x: 380, y: 470 },
  "pull-request": { x: 115, y: 145 },
  "harness-adjustment": { x: 645, y: 145 },
};

const CANVAS_W = 760;
const CANVAS_H = 560;
const TRAIL_CENTER = { x: 380, y: 280 };

function colorForState(state: ColorState): string {
  if (state === "warn") return "var(--graph-warn)";
  if (state === "bad") return "var(--graph-bad)";
  return "var(--graph-info)";
}

function shapeClass(type: RecordType): string {
  return `graph-shape graph-shape-${type.replace(/[^a-z0-9]+/g, "-")}`;
}

function livenessStateLabel(liveness: Liveness): string {
  if (liveness === "live") return "ABERTO";
  if (liveness === "closed") return "FECHADO";
  if (liveness === "abandoned") return "ABANDONADO";
  return "APOSENTADO";
}

function countPhrase(count: number, type: RecordType): string {
  if (count === 1) {
    return `1 ${TYPE_SINGULAR_LABELS[type].toLowerCase()}`;
  }
  return `${count} ${TYPE_PLURAL_LABELS[type]}`;
}

function nodeBox(type: RecordType, isTrailCenter = false): { w: number; h: number } {
  if (isTrailCenter && type === "work-item") return { w: 54, h: 50 };
  if (type === "work-item") return { w: 30, h: 28 };
  return { w: 14, h: 14 };
}

function layoutPanorama(
  nodes: GraphNode[],
  width: number,
  height: number,
): Map<string, { x: number; y: number }> {
  const padX = 36;
  const padY = 36;
  const innerW = Math.max(1, width - padX * 2);
  const innerH = Math.max(1, height - padY * 2);
  const cols = Math.max(1, Math.ceil(Math.sqrt((nodes.length * innerW) / innerH)));
  const rows = Math.max(1, Math.ceil(nodes.length / cols));
  const cellW = innerW / cols;
  const cellH = innerH / rows;
  const out = new Map<string, { x: number; y: number }>();
  nodes.forEach((n, i) => {
    const col = i % cols;
    const row = Math.floor(i / cols);
    out.set(n.id, {
      x: padX + cellW * col + cellW / 2,
      y: padY + cellH * row + cellH / 2,
    });
  });
  return out;
}

type TrailCluster = {
  type: RecordType;
  label: string;
  labelPos: { x: number; y: number };
  nodes: GraphNode[];
};

function layoutTrail(
  centerId: string,
  nodes: GraphNode[],
): {
  positions: Map<string, { x: number; y: number }>;
  clusters: TrailCluster[];
} {
  const positions = new Map<string, { x: number; y: number }>();
  positions.set(centerId, TRAIL_CENTER);

  const byType = new Map<RecordType, GraphNode[]>();
  for (const n of nodes) {
    if (n.id === centerId) continue;
    const list = byType.get(n.type) ?? [];
    list.push(n);
    byType.set(n.type, list);
  }

  const clusters: TrailCluster[] = [];
  let fallbackIdx = 0;

  for (const [type, group] of byType) {
    const anchor = TRAIL_CLUSTER_ANCHORS[type] ?? {
      x: TRAIL_CENTER.x + Math.cos(fallbackIdx * 1.1) * 220,
      y: TRAIL_CENTER.y + Math.sin(fallbackIdx++ * 1.1) * 160,
    };

    const count = group.length;
    let minY = anchor.y;
    let maxY = anchor.y;

    if (count === 1) {
      positions.set(group[0]!.id, { x: anchor.x, y: anchor.y });
    } else {
      // Distribute across concentric rings so nodes do not overlap even for 60+ items.
      const rings: GraphNode[][] = [];
      let remaining = [...group];
      let ringIdx = 0;
      while (remaining.length > 0) {
        const radius = 28 + ringIdx * 20;
        const capacity = Math.max(6, Math.floor((2 * Math.PI * radius) / 20));
        rings.push(remaining.slice(0, capacity));
        remaining = remaining.slice(capacity);
        ringIdx += 1;
      }
      rings.forEach((ringNodes, rIdx) => {
        const radius = 28 + rIdx * 20;
        ringNodes.forEach((n, idx) => {
          const angle = (idx / ringNodes.length) * Math.PI * 2 - Math.PI / 2;
          const x = Math.max(20, Math.min(CANVAS_W - 20, anchor.x + Math.cos(angle) * radius));
          const y = Math.max(36, Math.min(CANVAS_H - 32, anchor.y + Math.sin(angle) * radius));
          if (y < minY) minY = y;
          if (y > maxY) maxY = y;
          positions.set(n.id, { x, y });
        });
      });
    }

    const isBottom = anchor.y > TRAIL_CENTER.y;
    clusters.push({
      type,
      label: countPhrase(count, type),
      labelPos: {
        x: anchor.x,
        y: isBottom
          ? Math.min(CANVAS_H - 10, maxY + 22)
          : Math.max(18, minY - 18),
      },
      nodes: group,
    });
  }

  return { positions, clusters };
}

type RevisionPayload = {
  id: string;
  entries: TimelineEntry[];
  occurredImpact: Array<{
    afterSeq: number;
    items: Array<{ id: string; type: RecordType; via: string }>;
  }>;
};

function detailHostContainer(detailHost: HTMLElement | null): HTMLElement | null {
  if (!detailHost) return null;
  return (
    (detailHost.closest('[data-testid="detail-panel"]') as HTMLElement | null) ??
    detailHost.parentElement?.parentElement ??
    detailHost.parentElement ??
    detailHost
  );
}

function readDetailHostOpen(detailHost: HTMLElement | null): boolean {
  if (!detailHost) return false;
  let cur: HTMLElement | null = detailHost;
  while (cur && cur !== document.body) {
    if (
      cur.hasAttribute("hidden") ||
      cur.hasAttribute("inert") ||
      cur.getAttribute("aria-hidden") === "true"
    ) {
      return false;
    }
    if (typeof window !== "undefined") {
      const cs = window.getComputedStyle(cur);
      if (cs.display === "none" || cs.visibility === "hidden") {
        return false;
      }
    }
    cur = cur.parentElement;
  }
  return true;
}

function useDetailHostOpen(detailHost: HTMLElement | null): boolean {
  const subscribe = useCallback(
    (onStoreChange: () => void) => {
      if (!detailHost || typeof MutationObserver === "undefined") {
        return () => {};
      }
      const targets: HTMLElement[] = [];
      let cur: HTMLElement | null = detailHost;
      while (cur && cur !== document.body) {
        targets.push(cur);
        cur = cur.parentElement;
      }
      const container = detailHostContainer(detailHost);
      if (container && !targets.includes(container)) {
        targets.push(container);
      }
      const observer = new MutationObserver(() => onStoreChange());
      for (const target of targets) {
        observer.observe(target, {
          attributes: true,
          attributeFilter: ["class", "style", "hidden", "aria-hidden", "inert", "data-open"],
        });
      }
      return () => observer.disconnect();
    },
    [detailHost],
  );
  const getSnapshot = useCallback(() => readDetailHostOpen(detailHost), [detailHost]);
  return useSyncExternalStore(subscribe, getSnapshot, () => false);
}

export function GraphView({
  active,
  windowId,
  stateVersion,
  lastActor,
  layout,
  highlightedIds,
  focusId,
  detailHost,
  onRequestDetail,
  onDismissDetail,
  onFocusApplied,
  onOpenInConfig,
  onAskAgent,
  onExitGraph,
}: GraphViewProps) {
  const wideLayout = layout === "desktop";
  const [snapshot, setSnapshot] = useState<GraphSnapshot | null>(null);
  const [vision, setVision] = useState<"trail" | "panorama">("trail");
  const [trailLens, setTrailLens] = useState<"retro" | "chrono">("retro");
  const [trail, setTrail] = useState<TrailData | null>(null);
  const [revisions, setRevisions] = useState<RevisionPayload | null>(null);
  const [openGroupType, setOpenGroupType] = useState<RecordType | null>(null);
  const [hiddenTypes, setHiddenTypes] = useState<Set<RecordType>>(new Set());
  const [loading, setLoading] = useState(false);
  const hasInitializedRef = useRef(false);
  const appliedFocusRef = useRef<string | null>(null);
  const syncSeqRef = useRef(0);
  const lastSyncedVersionRef = useRef<number | null>(null);
  const prevZoomTopRef = useRef<ZoomFrame | null>(null);
  const prevStackLenRef = useRef(0);
  const suppressRevisionsRef = useRef(false);
  const trailIdRef = useRef<string | null>(null);
  const desiredTrailIdRef = useRef<string | null>(null);
  const trailInFlightRef = useRef<string | null>(null);
  const revisionsIdRef = useRef<string | null>(null);
  const visionRef = useRef(vision);
  trailIdRef.current = trail?.workItem.id ?? null;
  revisionsIdRef.current = revisions?.id ?? null;
  visionRef.current = vision;

  const ensureTrailLoaded = useCallback(async (targetId: string) => {
    desiredTrailIdRef.current = targetId;
    if (trailIdRef.current === targetId || trailInFlightRef.current === targetId) {
      return;
    }
    trailInFlightRef.current = targetId;
    try {
      const res = await fetchTrailForWorkItem(targetId);
      if (desiredTrailIdRef.current === targetId && "trail" in res) {
        setTrail(res.trail);
      }
    } finally {
      if (trailInFlightRef.current === targetId) {
        trailInFlightRef.current = null;
      }
    }
  }, []);

  const reload = useCallback(async (): Promise<GraphSnapshot | null> => {
    if (!windowId) return null;
    setLoading(true);
    const data = await fetchGraphSnapshot();
    setLoading(false);
    if (data) setSnapshot(data);
    return data;
  }, [windowId]);

  const syncFromServer = useCallback(
    async (initial = false) => {
      const seq = ++syncSeqRef.current;
      const snap = await reload();
      if (seq !== syncSeqRef.current || !snap) return;

      const stack = snap.zoomStack ?? [];
      const topFrame = stack.length > 0 ? stack[stack.length - 1]! : null;
      const prevTop = prevZoomTopRef.current;
      const popped = !initial && stack.length < prevStackLenRef.current;
      const topChanged =
        initial ||
        prevTop?.kind !== topFrame?.kind ||
        prevTop?.id !== topFrame?.id;

      if (topFrame?.kind === "trail") {
        suppressRevisionsRef.current = false;
        await ensureTrailLoaded(topFrame.id);
        if (seq !== syncSeqRef.current) return;
        setRevisions(null);
        if (prevTop?.kind !== "revisions" || trailIdRef.current !== topFrame.id) {
          setOpenGroupType(null);
        }
        if (initial || visionRef.current === "trail") {
          setVision("trail");
        }
      } else if (topFrame?.kind === "revisions") {
        const bgTrail =
          [...stack].reverse().find((f) => f.kind === "trail")?.id ??
          snap.defaultTrailId ??
          null;
        if (bgTrail) {
          void ensureTrailLoaded(bgTrail);
        } else if (!trailIdRef.current) {
          setVision("panorama");
        }
        if (lastActor === "embedded-agent") {
          suppressRevisionsRef.current = false;
        }
        if (suppressRevisionsRef.current || (popped && prevTop?.kind === "revisions")) {
          setRevisions(null);
          if (bgTrail && visionRef.current === "trail") setVision("trail");
        } else if (topChanged || revisionsIdRef.current !== topFrame.id) {
          const revRes = (await fetchRevisionsForItem(
            topFrame.id,
          )) as RevisionPayload & { error?: unknown };
          if (seq !== syncSeqRef.current) return;
          if (!revRes.error && revRes.entries) {
            setRevisions(revRes);
          }
        }
      } else if (initial || prevTop !== null) {
        suppressRevisionsRef.current = false;
        setRevisions(null);
        if (prevTop?.kind !== "revisions") {
          setOpenGroupType(null);
        }
        const defaultId = snap.defaultTrailId ?? null;
        if (defaultId) {
          await ensureTrailLoaded(defaultId);
          if (seq !== syncSeqRef.current) return;
          if (initial) {
            setVision("trail");
          }
        } else {
          desiredTrailIdRef.current = null;
          setTrail(null);
          setVision("panorama");
        }
      }

      prevZoomTopRef.current = topFrame;
      prevStackLenRef.current = stack.length;
    },
    [reload, ensureTrailLoaded, lastActor],
  );

  const selectNode = useCallback(
    async (id: string, explicitOpener?: HTMLElement | null) => {
      const nodeEl = document.querySelector(
        `[data-testid="graph-node-${CSS.escape(id)}"]`,
      );
      const opener =
        explicitOpener ??
        (nodeEl instanceof HTMLElement
          ? nodeEl
          : document.activeElement instanceof HTMLElement &&
              document.activeElement !== document.body
            ? document.activeElement
            : null);
      onRequestDetail(opener);
      suppressRevisionsRef.current = false;
      const res = (await postGraphAction("select_node", { id })) as {
        error?: unknown;
        projection?: GraphProjection;
      };
      const latest = !res.error ? await reload() : snapshot;
      const node =
        res.projection?.nodes.find((n) => n.id === id) ??
        latest?.projection.nodes.find((n) => n.id === id) ??
        snapshot?.projection.nodes.find((n) => n.id === id);

      if (node?.type === "work-item") {
        setVision("trail");
        const trailRes = await postGraphAction("open_trail", { id });
        if (
          trailRes &&
          typeof trailRes === "object" &&
          "trail" in (trailRes as object)
        ) {
          setTrail((trailRes as { trail: TrailData }).trail);
        }
        setRevisions(null);
        setOpenGroupType(null);
      } else {
        if (!trail) {
          setVision("panorama");
        }
        const revRes = (await postGraphAction("open_revisions", {
          id,
        })) as RevisionPayload & { error?: unknown };
        if (!revRes.error && revRes.entries) {
          setRevisions(revRes);
        }
      }
      await reload();
    },
    [onRequestDetail, reload, snapshot, trail],
  );

  const bindGraphShell = useCallback(
    (el: HTMLElement | null) => {
      if (!el || !active || !windowId) return;
      if (focusId) {
        if (appliedFocusRef.current === focusId) return;
        appliedFocusRef.current = focusId;
        hasInitializedRef.current = true;
        lastSyncedVersionRef.current = stateVersion;
        void (async () => {
          await reload();
          await selectNode(focusId);
          onFocusApplied();
        })();
        return;
      }
      if (hasInitializedRef.current) {
        if (lastSyncedVersionRef.current !== stateVersion) {
          lastSyncedVersionRef.current = stateVersion;
          void syncFromServer(false);
        }
        return;
      }
      hasInitializedRef.current = true;
      lastSyncedVersionRef.current = stateVersion;
      void syncFromServer(true);
    },
    [
      active,
      windowId,
      stateVersion,
      focusId,
      reload,
      selectNode,
      syncFromServer,
      onFocusApplied,
    ],
  );

  const onFilterLiveness = async (liveness: Liveness, on: boolean) => {
    if (!snapshot) return;
    const current = new Set(snapshot.filter.liveness);
    if (on) current.add(liveness);
    else current.delete(liveness);
    await postGraphAction("filter_graph", { liveness: [...current] });
    await reload();
  };

  const onToggleType = (type: RecordType, checked: boolean) => {
    setHiddenTypes((prev) => {
      const next = new Set(prev);
      if (checked) next.delete(type);
      else next.add(type);
      return next;
    });
  };

  const zoomBack = async () => {
    suppressRevisionsRef.current = true;
    setRevisions(null);
    onDismissDetail();
    await postGraphAction("zoom_back", {});
    await reload();
  };

  const projection = snapshot?.projection ?? null;
  const selectedId = snapshot?.selectedId ?? null;

  const typeCounts = useMemo(() => {
    const counts = new Map<RecordType, number>();
    for (const n of projection?.nodes ?? []) {
      counts.set(n.type, (counts.get(n.type) ?? 0) + 1);
    }
    return counts;
  }, [projection?.nodes]);

  const trailSubgraph = useMemo(() => {
    if (vision !== "trail" || !trail) return null;
    const wiId = trail.workItem.id;
    const projNodes = projection?.nodes ?? [];
    const projEdges = projection?.edges ?? [];
    const nodeById = new Map<string, GraphNode>();

    nodeById.set(wiId, trail.workItem);
    for (const n of projNodes) {
      if (n.workItem === wiId || n.id === wiId) {
        nodeById.set(n.id, n);
      }
    }
    for (const e of projEdges) {
      if (nodeById.has(e.from) || nodeById.has(e.to)) {
        const otherId = nodeById.has(e.from) ? e.to : e.from;
        if (!nodeById.has(otherId)) {
          const found = projNodes.find((n) => n.id === otherId);
          if (found && (found.type === "guideline" || found.type === "check" || found.type === "native")) {
            nodeById.set(found.id, found);
          }
        }
      }
    }
    if (nodeById.size <= 1) {
      for (const row of trail.chronological) {
        if (!nodeById.has(row.id)) {
          nodeById.set(row.id, {
            id: row.id,
            type: row.type,
            workItem: wiId,
            liveness: trail.workItem.liveness,
            revisionCount: 1,
            createdAt: row.at,
            updatedAt: row.at,
            colorState: "info",
          });
        }
      }
    }

    const visibleNodes = [...nodeById.values()].filter(
      (n) => !hiddenTypes.has(n.type),
    );
    const visibleIds = new Set(visibleNodes.map((n) => n.id));
    const edges: GraphEdge[] = [];
    const edgeKeys = new Set<string>();

    for (const e of projEdges) {
      if (visibleIds.has(e.from) && visibleIds.has(e.to)) {
        edges.push(e);
        edgeKeys.add(`${e.from}\0${e.to}`);
        edgeKeys.add(`${e.to}\0${e.from}`);
      }
    }
    for (const n of visibleNodes) {
      if (n.id === wiId) continue;
      if (visibleIds.has(wiId) && !edgeKeys.has(`${n.id}\0${wiId}`)) {
        edges.push({
          from: n.id,
          to: wiId,
          kind: "field",
          label: "work_item",
          retired: false,
        });
      }
    }

    const { positions, clusters } = layoutTrail(wiId, visibleNodes);
    return { nodes: visibleNodes, edges, positions, clusters };
  }, [vision, trail, projection, hiddenTypes]);

  const panoramaSubgraph = useMemo(() => {
    const visibleNodes = (projection?.nodes ?? []).filter(
      (n) => !hiddenTypes.has(n.type),
    );
    const visibleIds = new Set(visibleNodes.map((n) => n.id));
    const edges = (projection?.edges ?? []).filter(
      (e) => visibleIds.has(e.from) && visibleIds.has(e.to),
    );
    const positions = layoutPanorama(visibleNodes, CANVAS_W, CANVAS_H);
    return { nodes: visibleNodes, edges, positions };
  }, [projection, hiddenTypes]);

  const activeCanvas =
    vision === "trail" && trailSubgraph
      ? {
          nodes: trailSubgraph.nodes,
          edges: trailSubgraph.edges,
          positions: trailSubgraph.positions,
          clusters: trailSubgraph.clusters,
          centerId: trail?.workItem.id ?? null,
        }
      : {
          nodes: panoramaSubgraph.nodes,
          edges: panoramaSubgraph.edges,
          positions: panoramaSubgraph.positions,
          clusters: [] as TrailCluster[],
          centerId: null,
        };

  const canZoomBack = snapshot?.canZoomBack ?? false;

  const selectedNode =
    selectedId && projection
      ? projection.nodes.find((n) => n.id === selectedId) ?? null
      : null;

  const detailNode = useMemo(() => {
    if (revisions) {
      const fromProj = projection?.nodes.find((n) => n.id === revisions.id);
      if (fromProj) return fromProj;
      const row = trail?.chronological.find((c) => c.id === revisions.id);
      if (row) {
        return {
          id: revisions.id,
          type: row.type,
          workItem: trail?.workItem.id ?? null,
          liveness: trail?.workItem.liveness ?? "live",
          revisionCount: revisions.entries.length,
          createdAt: row.at,
          updatedAt: row.at,
          colorState: "info" as ColorState,
        };
      }
      return {
        id: revisions.id,
        type: "decision" as RecordType,
        workItem: null,
        liveness: "live" as Liveness,
        revisionCount: revisions.entries.length,
        createdAt: null,
        updatedAt: null,
        colorState: "info" as ColorState,
      };
    }
    return selectedNode;
  }, [revisions, projection, trail, selectedNode]);

  if (!active) return null;

  const mobileGroupTypes = LEGEND_TYPES.filter(
    (t) => (typeCounts.get(t) ?? 0) > 0,
  );

  const workItemTitle = trail?.workItem.title ?? trail?.workItem.id ?? "";

  const detailHostOpen = useDetailHostOpen(detailHost);
  const sessionKey = buildGraphSessionKey({
    windowId,
    vision,
    trailRoot: trail?.workItem.id ?? null,
    trailLens,
  });

  const detailContent = (
    <div className="graph-detail" data-testid="graph-detail">
      {revisions && detailNode ? (
        <>
          <div className="graph-detail-head">
            <span className="graph-section-label">
              {TYPE_SINGULAR_LABELS[detailNode.type]} ·{" "}
              {livenessStateLabel(detailNode.liveness)}
            </span>
            <h2>{detailNode.title ?? detailNode.id}</h2>
            {(detailNode.type === "guideline" ||
              detailNode.type === "check") && (
              <button
                type="button"
                className="btn graph-link-btn"
                data-testid="open-in-config"
                onClick={() => onOpenInConfig(detailNode.id)}
              >
                Abrir na configuração
              </button>
            )}
          </div>
          <RevisionPanel
            revisions={revisions}
            onOpenInConfig={onOpenInConfig}
          />
        </>
      ) : trail ? (
        <>
          <div className="graph-detail-head">
            <span className="graph-section-label">
              WORK ITEM · {livenessStateLabel(trail.workItem.liveness)}
            </span>
            <h2>{workItemTitle}</h2>
            <p className="graph-detail-counts">
              {formatTrailCounts(trail)}
            </p>
          </div>
          <TrailPanel
            trail={trail}
            lens={trailLens}
            setLens={setTrailLens}
            onAskAgent={onAskAgent}
          />
          <p className="graph-detail-hint">
            Clique num ponto para abrir o histórico dele.
          </p>
        </>
      ) : (
        <p className="graph-detail-hint">
          Escolha um nó no grafo ou use &quot;Ver no grafo&quot; na lista.
        </p>
      )}
    </div>
  );

  return (
    <section
      className="graph-view"
      data-testid="graph-view-active"
      ref={bindGraphShell}
    >
      {wideLayout && (
        <button
          type="button"
          className="graph-back-btn"
          data-testid="graph-back"
          onClick={() => {
            if (detailHostOpen) {
              if (revisions || canZoomBack) {
                void zoomBack();
              } else {
                onDismissDetail();
              }
            } else if (vision === "trail" && trail && canZoomBack) {
              void zoomBack();
            } else {
              onDismissDetail();
              onExitGraph();
            }
          }}
        >
          ← Voltar
        </button>
      )}
      {!wideLayout && (
        <button
          type="button"
          className="graph-back-btn"
          data-testid="graph-back"
          onClick={() => {
            if (detailHostOpen && revisions) {
              void zoomBack();
            } else if (openGroupType) {
              setOpenGroupType(null);
              if (revisions) {
                suppressRevisionsRef.current = true;
                setRevisions(null);
              }
            } else {
              onDismissDetail();
              onExitGraph();
            }
          }}
        >
          ← Voltar
        </button>
      )}

      <div className="graph-view-inner">
        {wideLayout && (
          <GraphToolsSidebar
            vision={vision}
            setVision={setVision}
            typeCounts={typeCounts}
            hiddenTypes={hiddenTypes}
            onToggleType={onToggleType}
            snapshot={snapshot}
            onFilterLiveness={onFilterLiveness}
          />
        )}

        {wideLayout ? (
          <div className="graph-canvas-wrap">
            {vision === "trail" && trail && (
              <div className="graph-canvas-title">
                Rastro · {workItemTitle}
              </div>
            )}
            {vision === "trail" &&
              trail &&
              !detailHostOpen &&
              trail.suggestions.length > 0 && (
                <div className="graph-retro">
                  {trail.suggestions.map((s, i) => (
                    <div key={i} className="graph-suggestion">
                      <strong>Sugestão: {s.group || s.kind}</strong>
                      <p>{s.text}</p>
                      <button
                        type="button"
                        className="btn graph-ask-btn"
                        data-testid="retro-ask-agent"
                        onClick={() => onAskAgent(s)}
                      >
                        Pedir ao agente
                      </button>
                    </div>
                  ))}
                </div>
              )}
            <DesktopGraphCanvas
              sessionKey={sessionKey}
              nodes={activeCanvas.nodes}
              edges={activeCanvas.edges}
              selectedId={selectedId}
              highlightedIds={highlightedIds}
              centerId={activeCanvas.centerId}
              centerLabel={vision === "trail" && trail ? workItemTitle : undefined}
              onSelectNode={(id) => void selectNode(id)}
            />
            {loading && <div className="graph-loading">Atualizando…</div>}
          </div>
        ) : (
          <div
            className="graph-mobile-groups"
            data-testid="graph-mobile-groups"
          >
            {trail ? (
              <MobileTrailGroups
                trail={trail}
                projectionNodes={projection?.nodes ?? []}
                lens={trailLens}
                setLens={setTrailLens}
                openGroupType={openGroupType}
                onOpenGroup={setOpenGroupType}
                onSelectRecord={(id) => void selectNode(id)}
                onAskAgent={onAskAgent}
              />
            ) : openGroupType ? (
              <>
                <h2 className="graph-mobile-group-heading">
                  {countPhrase(
                    (projection?.nodes ?? []).filter(
                      (n) => n.type === openGroupType,
                    ).length,
                    openGroupType,
                  )}
                </h2>
                <div className="graph-mobile-records">
                  {(projection?.nodes ?? [])
                    .filter((n) => n.type === openGroupType)
                    .map((rec) => (
                      <button
                        key={rec.id}
                        type="button"
                        className="graph-mobile-record"
                        data-testid={`graph-node-${rec.id}`}
                        onClick={(e) => void selectNode(rec.id, e.currentTarget)}
                      >
                        <span
                          className={shapeClass(rec.type)}
                          style={{ background: colorForState(rec.colorState) }}
                          aria-hidden="true"
                        />
                        <span className="graph-mobile-record-title">
                          {rec.title ?? rec.id}
                        </span>
                        <span className="graph-mobile-chevron" aria-hidden="true">
                          ›
                        </span>
                      </button>
                    ))}
                </div>
              </>
            ) : (
              mobileGroupTypes.map((type) => (
                <button
                  key={type}
                  type="button"
                  className="graph-mobile-card"
                  data-testid={`graph-group-${type}`}
                  onClick={() => setOpenGroupType(type)}
                >
                  <span className={shapeClass(type)} aria-hidden="true" />
                  <span className="graph-mobile-card-text">
                    <strong>
                      {typeCounts.get(type)} {TYPE_PLURAL_LABELS[type]}
                    </strong>
                    <span>Toque para abrir</span>
                  </span>
                  <span className="graph-mobile-chevron">›</span>
                </button>
              ))
            )}
          </div>
        )}
      </div>
      {detailHost && detailHostOpen ? createPortal(detailContent, detailHost) : null}
    </section>
  );
}

function formatTrailCounts(trail: TrailData): string {
  const order: RecordType[] = [
    "premise",
    "decision",
    "divergence",
    "gap",
    "guideline",
    "check",
    "native",
    "pull-request",
    "harness-adjustment",
  ];
  const parts: string[] = [];
  for (const t of order) {
    const n = trail.counts[t] ?? 0;
    if (n > 0) parts.push(countPhrase(n, t));
  }
  return parts.join(" · ");
}

function divergenceResolutionSummary(trail: TrailData): string {
  const counts = { open: 0, fixed: 0, accepted: 0, other: 0 };
  for (const d of trail.retro.divergences) {
    if (d.resolution === "open") counts.open += 1;
    else if (d.resolution === "fixed-in-code" || d.resolution === "fixed") counts.fixed += 1;
    else if (d.resolution === "accepted") counts.accepted += 1;
    else counts.other += 1;
  }
  const parts: string[] = [];
  if (counts.open > 0) parts.push(`⚠ ${counts.open} aberta${counts.open > 1 ? "s" : ""}`);
  if (counts.fixed > 0) parts.push(`${counts.fixed} corrigida${counts.fixed > 1 ? "s" : ""}`);
  if (counts.accepted > 0) parts.push(`${counts.accepted} aceita${counts.accepted > 1 ? "s" : ""}`);
  if (parts.length === 0) return "Nenhuma divergência registrada";
  return parts.join(" · ");
}

function GraphToolsSidebar({
  vision,
  setVision,
  typeCounts,
  hiddenTypes,
  onToggleType,
  snapshot,
  onFilterLiveness,
}: {
  vision: "trail" | "panorama";
  setVision: (v: "trail" | "panorama") => void;
  typeCounts: Map<RecordType, number>;
  hiddenTypes: Set<RecordType>;
  onToggleType: (type: RecordType, checked: boolean) => void;
  snapshot: GraphSnapshot | null;
  onFilterLiveness: (lv: Liveness, on: boolean) => void;
}) {
  return (
    <aside className="graph-sidebar" aria-label="Filtros e legenda">
      <div className="graph-vision-toggle" data-testid="graph-vision-toggle">
        <span className="graph-section-label">VISÃO</span>
        <div className="graph-segment" role="group">
          <button
            type="button"
            className={vision === "trail" ? "on" : ""}
            onClick={() => setVision("trail")}
          >
            Rastro
          </button>
          <button
            type="button"
            className={vision === "panorama" ? "on" : ""}
            onClick={() => setVision("panorama")}
          >
            Panorama
          </button>
        </div>
      </div>

      <div data-testid="graph-legend" className="graph-legend">
        <span className="graph-section-label">TIPO É A FORMA</span>
        <ul className="graph-legend-types">
          {LEGEND_TYPES.map((type) => (
            <li key={type}>
              <input
                type="checkbox"
                checked={!hiddenTypes.has(type)}
                onChange={(e) => onToggleType(type, e.target.checked)}
                aria-label={TYPE_SINGULAR_LABELS[type]}
              />
              <span className={shapeClass(type)} aria-hidden="true" />
              <span>{TYPE_SINGULAR_LABELS[type]}</span>
              <span className="graph-legend-count">
                {typeCounts.get(type) ?? 0}
              </span>
            </li>
          ))}
        </ul>

        <span className="graph-section-label">LIGAÇÕES</span>
        <ul className="graph-legend-edges">
          <li>
            <span className="graph-edge-sample solid" aria-hidden="true" />
            <span>relação ou campo</span>
          </li>
          <li>
            <span className="graph-edge-sample citation" aria-hidden="true" />
            <span>citação no texto</span>
          </li>
        </ul>
      </div>

      <div
        className="graph-filter-liveness"
        data-testid="graph-filter-liveness"
      >
        <span className="graph-section-label">MOSTRAR</span>
        {LIVENESS_OPTS.map(({ value, label }) => (
          <label key={value} className="graph-check">
            <input
              type="checkbox"
              checked={snapshot?.filter.liveness.includes(value) ?? false}
              onChange={(e) => void onFilterLiveness(value, e.target.checked)}
            />
            {label}
          </label>
        ))}
      </div>
    </aside>
  );
}

function GraphEdges({
  edges,
  positions,
}: {
  edges: GraphEdge[];
  positions: Map<string, { x: number; y: number }>;
}) {
  return (
    <g className="graph-edges">
      {edges.map((edge, i) => {
        const from = positions.get(edge.from);
        const to = positions.get(edge.to);
        if (!from || !to) return null;
        return (
          <line
            key={`${edge.from}-${edge.to}-${i}`}
            x1={from.x}
            y1={from.y}
            x2={to.x}
            y2={to.y}
            className={
              edge.kind === "citation"
                ? "graph-edge citation"
                : "graph-edge solid"
            }
          />
        );
      })}
    </g>
  );
}

function TrailPanel({
  trail,
  lens,
  setLens,
  onAskAgent,
}: {
  trail: TrailData;
  lens: "retro" | "chrono";
  setLens: (l: "retro" | "chrono") => void;
  onAskAgent: (suggestion: RetroSuggestion) => void;
}) {
  const divCount = trail.counts.divergence ?? trail.retro.divergences.length;
  const amendmentCount =
    trail.retro.amendments.approved.length + trail.retro.amendments.pending.length;
  const noCritCount = trail.retro.noCriterion.length;
  const openGapsCount = trail.retro.openGaps.length;

  return (
    <div className="graph-trail">
      <CardTrailLens lens={lens} setLens={setLens} />
      {lens === "retro" ? (
        <div className="graph-retro">
          {divCount > 0 && (
            <div className="graph-retro-card">
              <strong>
                {countPhrase(divCount, "divergence")} ·{" "}
                {amendmentCount === 1 ? "1 emenda" : `${amendmentCount} emendas`}
              </strong>
              <p>{divergenceResolutionSummary(trail)}</p>
            </div>
          )}
          {(noCritCount > 0 || openGapsCount > 0) && (
            <div className="graph-retro-card warn">
              <strong>
                ⚠{" "}
                {noCritCount > 0
                  ? `${countPhrase(noCritCount, "gap")} sem critério`
                  : `${countPhrase(openGapsCount, "gap")} ${openGapsCount === 1 ? "aberta" : "abertas"}`}
              </strong>
              <p>
                {noCritCount > 0
                  ? "Respondidas sem uma diretriz que as apoie."
                  : "Aguardando resposta."}
              </p>
            </div>
          )}
          {trail.suggestions.map((s, i) => (
            <div key={i} className="graph-suggestion">
              <strong>Sugestão: {s.group || s.kind}</strong>
              <p>{s.text}</p>
              <button
                type="button"
                className="btn graph-ask-btn"
                data-testid="retro-ask-agent"
                onClick={() => onAskAgent(s)}
              >
                Pedir ao agente
              </button>
            </div>
          ))}
          {divCount === 0 &&
            noCritCount === 0 &&
            openGapsCount === 0 &&
            trail.suggestions.length === 0 && (
              <p className="graph-detail-hint">Nenhuma sugestão do retro.</p>
            )}
        </div>
      ) : (
        <ol className="graph-chrono">
          {trail.chronological.map((row) => (
            <li key={`${row.seq}-${row.id}`}>
              {row.at} · {TYPE_SINGULAR_LABELS[row.type]} · {row.event} · {row.id}
            </li>
          ))}
        </ol>
      )}
    </div>
  );
}

function CardTrailLens({
  lens,
  setLens,
}: {
  lens: "retro" | "chrono";
  setLens: (l: "retro" | "chrono") => void;
}) {
  return (
    <div className="graph-lens-tabs" role="tablist">
      <button
        type="button"
        role="tab"
        aria-selected={lens === "retro"}
        data-testid="trail-lens-retro"
        className={lens === "retro" ? "on" : ""}
        onClick={() => setLens("retro")}
      >
        Lente do retro
      </button>
      <button
        type="button"
        role="tab"
        aria-selected={lens === "chrono"}
        data-testid="trail-lens-chrono"
        className={lens === "chrono" ? "on" : ""}
        onClick={() => setLens("chrono")}
      >
        Cronológico
      </button>
    </div>
  );
}

function buildGroupRecords(
  trail: TrailData,
  projectionNodes: GraphNode[],
  groupType: RecordType,
): Array<{ id: string; type: RecordType; title: string; colorState: ColorState }> {
  const nodeMap = new Map(projectionNodes.map((n) => [n.id, n]));
  const noCritIds =
    groupType === "gap" && trail.retro.noCriterion.length > 0
      ? new Set(trail.retro.noCriterion.map((item) => item.gap))
      : null;

  const seen = new Set<string>();
  const records: Array<{
    id: string;
    type: RecordType;
    title: string;
    colorState: ColorState;
  }> = [];

  for (const row of trail.chronological) {
    if (row.type !== groupType) continue;
    if (noCritIds && !noCritIds.has(row.id)) continue;
    if (seen.has(row.id)) continue;
    seen.add(row.id);
    const node = nodeMap.get(row.id);
    records.push({
      id: row.id,
      type: groupType,
      title: node?.title ?? row.id,
      colorState: node?.colorState ?? "info",
    });
  }

  if (noCritIds) {
    for (const id of noCritIds) {
      if (seen.has(id)) continue;
      seen.add(id);
      const node = nodeMap.get(id);
      records.push({
        id,
        type: "gap",
        title: node?.title ?? id,
        colorState: node?.colorState ?? "info",
      });
    }
  }

  return records;
}

function MobileTrailGroups({
  trail,
  projectionNodes,
  lens,
  setLens,
  openGroupType,
  onOpenGroup,
  onSelectRecord,
  onAskAgent,
}: {
  trail: TrailData;
  projectionNodes: GraphNode[];
  lens: "retro" | "chrono";
  setLens: (l: "retro" | "chrono") => void;
  openGroupType: RecordType | null;
  onOpenGroup: (type: RecordType) => void;
  onSelectRecord: (id: string) => void;
  onAskAgent: (suggestion: RetroSuggestion) => void;
}) {
  const divCount = trail.counts.divergence ?? trail.retro.divergences.length;
  const noCritCount = trail.retro.noCriterion.length;
  const gapCount = trail.counts.gap ?? trail.retro.openGaps.length;
  const premiseCount =
    trail.counts.premise ??
    new Set(trail.chronological.filter((c) => c.type === "premise").map((c) => c.id)).size;
  const decisionCount =
    trail.counts.decision ??
    new Set(trail.chronological.filter((c) => c.type === "decision").map((c) => c.id)).size;

  const groups: Array<{
    title: string;
    detail: string | null;
    type: RecordType;
  }> = [
    {
      title: countPhrase(divCount, "divergence"),
      detail: divergenceResolutionSummary(trail),
      type: "divergence",
    },
    {
      title:
        noCritCount > 0
          ? `${countPhrase(noCritCount, "gap")} sem critério`
          : countPhrase(gapCount, "gap"),
      detail:
        noCritCount > 0
          ? "respondidas sem diretriz que as apoie"
          : `${trail.retro.openGaps.length} ${trail.retro.openGaps.length === 1 ? "aberta" : "abertas"}`,
      type: "gap",
    },
    {
      title: countPhrase(premiseCount, "premise"),
      detail: null,
      type: "premise",
    },
    {
      title: countPhrase(decisionCount, "decision"),
      detail: null,
      type: "decision",
    },
  ];

  const activeGroup = openGroupType
    ? groups.find((g) => g.type === openGroupType) ?? null
    : null;

  if (activeGroup) {
    const records = buildGroupRecords(trail, projectionNodes, activeGroup.type);
    return (
      <>
        <h2 className="graph-mobile-group-heading">{activeGroup.title}</h2>
        <div className="graph-mobile-records">
          {records.length === 0 ? (
            <p className="graph-detail-hint">Nenhum registro neste grupo.</p>
          ) : (
            records.map((rec) => (
              <button
                key={rec.id}
                type="button"
                className="graph-mobile-record"
                data-testid={`graph-node-${rec.id}`}
                onClick={() => onSelectRecord(rec.id)}
              >
                <span
                  className={shapeClass(rec.type)}
                  style={{ background: colorForState(rec.colorState) }}
                  aria-hidden="true"
                />
                <span className="graph-mobile-record-title">{rec.title}</span>
                <span className="graph-mobile-chevron" aria-hidden="true">
                  ›
                </span>
              </button>
            ))
          )}
        </div>
      </>
    );
  }

  const workItemTitle = trail.workItem.title ?? trail.workItem.id;

  return (
    <>
      <div className="graph-mobile-header">
        <span className="graph-section-label">RASTRO DO WORK ITEM</span>
        <h2>{workItemTitle}</h2>
      </div>
      <CardTrailLens lens={lens} setLens={setLens} />
      {lens === "retro" ? (
        <>
          {groups.map((g) => (
            <button
              key={g.type}
              type="button"
              className="graph-mobile-card"
              data-testid={`graph-group-${g.type}`}
              onClick={() => onOpenGroup(g.type)}
            >
              <span className={shapeClass(g.type)} aria-hidden="true" />
              <span className="graph-mobile-card-text">
                <strong>{g.title}</strong>
                {g.detail && <span>{g.detail}</span>}
              </span>
              <span className="graph-mobile-chevron" aria-hidden="true">
                ›
              </span>
            </button>
          ))}
          {trail.suggestions.map((s, idx) => (
            <div key={idx} className="graph-suggestion">
              <strong>Sugestão do retro</strong>
              <p>{s.text}</p>
              <button
                type="button"
                className="btn graph-ask-btn"
                data-testid="retro-ask-agent"
                onClick={() => onAskAgent(s)}
              >
                Pedir ao agente
              </button>
            </div>
          ))}
        </>
      ) : (
        <ol className="graph-chrono">
          {trail.chronological.map((row) => (
            <li key={`${row.seq}-${row.id}`}>
              {row.at} · {TYPE_SINGULAR_LABELS[row.type]} · {row.event} · {row.id}
            </li>
          ))}
        </ol>
      )}
    </>
  );
}

function RevisionPanel({
  revisions,
  onOpenInConfig,
}: {
  revisions: RevisionPayload;
  onOpenInConfig: (id: string) => void;
}) {
  return (
    <div className="graph-revisions">
      <h3>Histórico de revisões</h3>
      <ol>
        {revisions.entries.map((entry, i) => (
          <li key={`${entry.seq}-${i}`}>
            {entry.at} · {timelineEnumLabel(entry.kind)} · seq {entry.seq}
            {entry.diff.map((d, j) => (
              <span key={j} className="graph-diff">
                {" "}
                {timelineDiffOpLabel(d.op)} {d.path}
              </span>
            ))}
          </li>
        ))}
      </ol>
      {revisions.occurredImpact.length > 0 && (
        <div className="graph-impact">
          <h4>Impacto nos itens</h4>
          <ul>
            {revisions.occurredImpact.flatMap((block) =>
              block.items.map((item) => (
                <li key={`${block.afterSeq}-${item.id}`}>
                  <button
                    type="button"
                    className="linkish"
                    onClick={() => onOpenInConfig(item.id)}
                  >
                    {item.id}
                  </button>{" "}
                  via {item.via}
                </li>
              )),
            )}
          </ul>
        </div>
      )}
    </div>
  );
}

const NODE_TYPES = { record: RecordNode };
const ZOOM_MIN = 0.7;
const ZOOM_MAX = 1.6;
const ZOOM_STEP = 0.15;

function zoomDurationMs(): number {
  if (typeof window === "undefined" || typeof document === "undefined") return 0;
  const raw = getComputedStyle(document.documentElement)
    .getPropertyValue("--motion-zoom")
    .trim();
  if (!raw) return 260;
  const parsed = Number.parseFloat(raw);
  return Number.isFinite(parsed) ? parsed : 260;
}

function DesktopGraphCanvas(props: {
  sessionKey: string;
  nodes: GraphNode[];
  edges: GraphEdge[];
  selectedId: string | null;
  highlightedIds: string[];
  centerId: string | null;
  centerLabel?: string;
  onSelectNode: (id: string) => void;
}) {
  return (
    <ReactFlowProvider>
      <DesktopGraphCanvasInner key={props.sessionKey} {...props} />
    </ReactFlowProvider>
  );
}

function DesktopGraphCanvasInner({
  nodes: rawNodes,
  edges: rawEdges,
  selectedId,
  highlightedIds,
  centerId,
  centerLabel,
  onSelectNode,
}: {
  sessionKey: string;
  nodes: GraphNode[];
  edges: GraphEdge[];
  selectedId: string | null;
  highlightedIds: string[];
  centerId: string | null;
  centerLabel?: string;
  onSelectNode: (id: string) => void;
}) {
  const { fitView, getZoom, zoomTo } = useReactFlow();
  const manualPositionsRef = useRef<Map<string, NodePosition>>(new Map());
  const topologyKey = useMemo(() => {
    const nKey = rawNodes.map((n) => `${n.id}:${n.type}`).join(",");
    const eKey = rawEdges
      .map((e) => `${e.from}->${e.to}:${e.kind}`)
      .join(",");
    return `${centerId ?? ""}|${nKey}|${eKey}`;
  }, [rawNodes, rawEdges, centerId]);

  const initialNodes = useMemo(() => {
    const { nodes: adaptedNodes, edges: adaptedEdges } = toReactFlowElements({
      nodes: rawNodes,
      edges: rawEdges,
      selectedId,
      highlightedIds,
      centerId,
      centerLabel,
      onSelectNode,
    });
    return layoutGraph(adaptedNodes, adaptedEdges);
  }, []); // initial mount only; topology updates below preserve manual positions

  const [rfNodes, setRfNodes, onNodesChange] = useNodesState<RecordFlowNode>(initialNodes);
  const [prevTopologyKey, setPrevTopologyKey] = useState(topologyKey);

  if (prevTopologyKey !== topologyKey) {
    setPrevTopologyKey(topologyKey);
    const { nodes: adaptedNodes, edges: adaptedEdges } = toReactFlowElements({
      nodes: rawNodes,
      edges: rawEdges,
      selectedId,
      highlightedIds,
      centerId,
      centerLabel,
      onSelectNode,
    });
    const laidOut = layoutGraph(adaptedNodes, adaptedEdges);
    setRfNodes(applyManualPositions(laidOut, manualPositionsRef.current));
  }

  const rawNodeById = useMemo(
    () => new Map(rawNodes.map((n) => [n.id, n])),
    [rawNodes],
  );

  // Derive display nodes and edges from the latest projection while keeping rfNodes coordinates.
  const displayNodes = useMemo(() => {
    const hlSet = new Set(highlightedIds);
    return rfNodes.map((n) => {
      const latestRecord = rawNodeById.get(n.id) ?? n.data.record;
      const isCenter = centerId === n.id;
      return {
        ...n,
        data: {
          ...n.data,
          record: latestRecord,
          selected: selectedId === n.id,
          highlighted: hlSet.has(n.id),
          isCenter,
          centerLabel: isCenter ? centerLabel : undefined,
          onSelect: onSelectNode,
        },
      };
    });
  }, [rfNodes, rawNodeById, selectedId, highlightedIds, centerId, centerLabel, onSelectNode]);

  const displayEdges = useMemo(
    () =>
      toReactFlowElements({
        nodes: rawNodes,
        edges: rawEdges,
        selectedId: null,
        highlightedIds: [],
        centerId,
        centerLabel,
        onSelectNode,
      }).edges,
    [rawNodes, rawEdges, centerId, centerLabel, onSelectNode],
  );

  const handleZoomIn = useCallback(() => {
    const next = Math.min(ZOOM_MAX, Number((getZoom() + ZOOM_STEP).toFixed(2)));
    void zoomTo(next, { duration: zoomDurationMs() });
  }, [getZoom, zoomTo]);

  const handleZoomOut = useCallback(() => {
    const next = Math.max(ZOOM_MIN, Number((getZoom() - ZOOM_STEP).toFixed(2)));
    void zoomTo(next, { duration: zoomDurationMs() });
  }, [getZoom, zoomTo]);

  const handleFit = useCallback(() => {
    clearManualPositions(manualPositionsRef.current);
    const { nodes: adaptedNodes, edges: adaptedEdges } = toReactFlowElements({
      nodes: rawNodes,
      edges: rawEdges,
      selectedId,
      highlightedIds,
      centerId,
      centerLabel,
      onSelectNode,
    });
    setRfNodes(layoutGraph(adaptedNodes, adaptedEdges));
    requestAnimationFrame(() => {
      void fitView({
        maxZoom: 1,
        minZoom: ZOOM_MIN,
        padding: 0.15,
        duration: zoomDurationMs(),
      });
    });
  }, [
    rawNodes,
    rawEdges,
    selectedId,
    highlightedIds,
    centerId,
    centerLabel,
    onSelectNode,
    setRfNodes,
    fitView,
  ]);

  return (
    <div
      className="graph-canvas"
      data-testid="graph-canvas"
      role="region"
      aria-label="Grafo de registros"
    >
      <ReactFlow
        nodes={displayNodes}
        edges={displayEdges}
        onNodesChange={onNodesChange}
        onNodeDrag={(_event, node) =>
          recordManualPosition(manualPositionsRef.current, node.id, node.position)
        }
        onNodeDragStop={(_event, node) =>
          recordManualPosition(manualPositionsRef.current, node.id, node.position)
        }
        nodeTypes={NODE_TYPES}
        minZoom={ZOOM_MIN}
        maxZoom={ZOOM_MAX}
        fitView
        fitViewOptions={{ maxZoom: 1, minZoom: ZOOM_MIN, padding: 0.15 }}
        nodesDraggable
        nodesConnectable={false}
        elementsSelectable={false}
        panOnDrag
        zoomOnScroll
        proOptions={{ hideAttribution: true }}
      >
        <Background
          variant={BackgroundVariant.Dots}
          gap={22}
          size={1.5}
          color="var(--graph-grid)"
        />
      </ReactFlow>
      {rawNodes.length === 0 && (
        <div className="graph-empty-state" data-testid="graph-empty-state">
          Nenhum registro visível com os filtros atuais.
        </div>
      )}
      <div className="graph-zoom-controls">
        <button
          type="button"
          className="graph-zoom-btn"
          data-testid="graph-zoom-in"
          onClick={handleZoomIn}
          aria-label="Aumentar zoom"
        >
          +
        </button>
        <button
          type="button"
          className="graph-zoom-btn"
          data-testid="graph-zoom-out"
          onClick={handleZoomOut}
          aria-label="Diminuir zoom"
        >
          −
        </button>
        <button
          type="button"
          className="graph-zoom-btn graph-zoom-fit"
          data-testid="graph-fit"
          onClick={handleFit}
          aria-label="Ajustar visualização"
        >
          Fit
        </button>
      </div>
    </div>
  );
}
