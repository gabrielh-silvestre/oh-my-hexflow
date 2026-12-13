import {
  useCallback,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import {
  fetchGraphSnapshot,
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
  TrailData,
} from "../state/types-graph.ts";
import type { TimelineEntry } from "../state/types.ts";
import { timelineDiffOpLabel, timelineEnumLabel } from "../labels.ts";

export type GraphViewProps = {
  active: boolean;
  windowId: string | null;
  wideLayout: boolean;
  highlightedIds: string[];
  focusId: string | null;
  onFocusApplied: () => void;
  onOpenInConfig: (id: string) => void;
  onAskAgent: (prompt: string) => void;
  onExitGraph: () => void;
};

const TYPE_LABELS: Record<RecordType, string> = {
  "work-item": "Work items",
  premise: "Premissas",
  decision: "Decisões",
  gap: "Lacunas",
  divergence: "Divergências",
  "pull-request": "Pull requests",
  "harness-adjustment": "Ajustes no harness",
  guideline: "Diretrizes",
  check: "Checks",
  native: "Nativos",
  workflow: "Workflow",
};

const LIVENESS_OPTS: Liveness[] = ["live", "closed", "abandoned", "retired"];

const LEGEND_TYPES: RecordType[] = [
  "work-item",
  "premise",
  "decision",
  "divergence",
  "gap",
  "guideline",
  "check",
  "native",
  "workflow",
];

function colorForState(state: ColorState): string {
  if (state === "warn") return "var(--warn)";
  if (state === "bad") return "var(--bad)";
  return "var(--info)";
}

function shapeClass(type: RecordType): string {
  return `graph-shape graph-shape-${type.replace(/[^a-z0-9]+/g, "-")}`;
}

function layoutPositions(
  nodes: GraphNode[],
  width: number,
  height: number,
): Map<string, { x: number; y: number }> {
  const cols = Math.max(1, Math.ceil(Math.sqrt(nodes.length)));
  const cellW = width / cols;
  const rows = Math.ceil(nodes.length / cols);
  const cellH = height / Math.max(rows, 1);
  const out = new Map<string, { x: number; y: number }>();
  nodes.forEach((n, i) => {
    const col = i % cols;
    const row = Math.floor(i / cols);
    out.set(n.id, {
      x: cellW * col + cellW / 2,
      y: cellH * row + cellH / 2,
    });
  });
  return out;
}

type RevisionPayload = {
  id: string;
  entries: TimelineEntry[];
  occurredImpact: Array<{
    afterSeq: number;
    items: Array<{ id: string; type: RecordType; via: string }>;
  }>;
};

export function GraphView({
  active,
  windowId,
  wideLayout,
  highlightedIds,
  focusId,
  onFocusApplied,
  onOpenInConfig,
  onAskAgent,
  onExitGraph,
}: GraphViewProps) {
  const [snapshot, setSnapshot] = useState<GraphSnapshot | null>(null);
  const [vision, setVision] = useState<"trail" | "panorama">("trail");
  const [trailLens, setTrailLens] = useState<"retro" | "chrono">("retro");
  const [trail, setTrail] = useState<TrailData | null>(null);
  const [revisions, setRevisions] = useState<RevisionPayload | null>(null);
  const [loading, setLoading] = useState(false);
  const loadTokenRef = useRef<string | null>(null);

  const reload = useCallback(async () => {
    if (!windowId) return;
    setLoading(true);
    const data = await fetchGraphSnapshot();
    setLoading(false);
    if (data) setSnapshot(data);
  }, [windowId]);

  const selectNode = useCallback(
    async (id: string) => {
      setVision("trail");
      const res = (await postGraphAction("select_node", { id })) as {
        error?: unknown;
        projection?: GraphProjection;
      };
      if (!res.error) await reload();
      const node =
        res.projection?.nodes.find((n) => n.id === id) ??
        snapshot?.projection.nodes.find((n) => n.id === id);
      if (node?.type === "work-item") {
        const trailRes = await postGraphAction("open_trail", { id });
        if (
          trailRes &&
          typeof trailRes === "object" &&
          "trail" in (trailRes as object)
        ) {
          setTrail((trailRes as { trail: TrailData }).trail);
        }
        setRevisions(null);
      } else {
        const revRes = (await postGraphAction("open_revisions", {
          id,
        })) as RevisionPayload & { error?: unknown };
        if (!revRes.error && revRes.entries) {
          setRevisions(revRes);
        }
        setTrail(null);
      }
    },
    [reload, snapshot?.projection.nodes],
  );

  const bindGraphShell = useCallback(
    (el: HTMLElement | null) => {
      if (!el || !active || !windowId) return;
      const token = `${windowId}:${focusId ?? ""}:${highlightedIds.join(",")}`;
      if (loadTokenRef.current === token) return;
      loadTokenRef.current = token;
      void (async () => {
        await reload();
        if (focusId) {
          await selectNode(focusId);
          onFocusApplied();
        }
      })();
    },
    [
      active,
      windowId,
      focusId,
      highlightedIds,
      reload,
      selectNode,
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

  const zoomBack = async () => {
    await postGraphAction("zoom_back", {});
    setTrail(null);
    setRevisions(null);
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

  const positions = useMemo(
    () =>
      layoutPositions(
        projection?.nodes ?? [],
        760,
        560,
      ),
    [projection?.nodes],
  );

  const showPanorama = vision === "panorama";

  if (!active) return null;

  const selectedNode =
    selectedId && projection
      ? projection.nodes.find((n) => n.id === selectedId) ?? null
      : null;

  const mobileGroupTypes = LEGEND_TYPES.filter(
    (t) => (typeCounts.get(t) ?? 0) > 0,
  );

  return (
    <section
      className="graph-view"
      data-testid="graph-view-active"
      ref={bindGraphShell}
    >
      {!wideLayout && (
        <button
          type="button"
          className="graph-back-btn"
          data-testid="graph-back"
          onClick={() => onExitGraph()}
        >
          ← Voltar
        </button>
      )}

      <div className="graph-view-inner">
        {wideLayout && (
          <aside className="graph-sidebar" aria-label="Filtros e legenda">
            <div
              className="graph-vision-toggle"
              data-testid="graph-vision-toggle"
            >
              <span className="graph-section-label">Visão</span>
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
              <span className="graph-section-label">Tipo é a forma</span>
              <ul className="graph-legend-types">
                {LEGEND_TYPES.map((type) => (
                  <li key={type}>
                    <span
                      className={shapeClass(type)}
                      aria-hidden="true"
                    />
                    <span>{TYPE_LABELS[type]}</span>
                    <span className="graph-legend-count">
                      {typeCounts.get(type) ?? 0}
                    </span>
                  </li>
                ))}
              </ul>
              <span className="graph-section-label">Cor é a situação</span>
              <ul className="graph-legend-states">
                <li>
                  <span className="graph-state-dot warn" /> Em atenção
                </li>
                <li>
                  <span className="graph-state-dot bad" /> Problema
                </li>
                <li>
                  <span className="graph-state-dot info" /> Neutro
                </li>
              </ul>
            </div>

            <div
              className="graph-filter-liveness"
              data-testid="graph-filter-liveness"
            >
              <span className="graph-section-label">Vigor</span>
              {LIVENESS_OPTS.map((lv) => (
                <label key={lv} className="graph-check">
                  <input
                    type="checkbox"
                    checked={snapshot?.filter.liveness.includes(lv) ?? false}
                    onChange={(e) => void onFilterLiveness(lv, e.target.checked)}
                  />
                  {lv}
                </label>
              ))}
            </div>
          </aside>
        )}

        {wideLayout ? (
          <div className="graph-canvas-wrap">
            {showPanorama && (
              <button
                type="button"
                className="graph-back-inline"
                onClick={() => void zoomBack()}
              >
                ← Voltar
              </button>
            )}
            <svg
              className="graph-canvas"
              data-testid="graph-canvas"
              viewBox="0 0 760 560"
              role="img"
              aria-label="Grafo de registros"
            >
              <GraphEdges edges={projection?.edges ?? []} positions={positions} />
              {(projection?.nodes ?? []).map((node) => {
                const pos = positions.get(node.id);
                if (!pos) return null;
                const hl = highlightedIds.includes(node.id);
                return (
                  <g
                    key={node.id}
                    transform={`translate(${pos.x}, ${pos.y})`}
                    className={node.dimmed ? "dimmed" : undefined}
                  >
                    <title>{node.id}</title>
                    <foreignObject x={-14} y={-14} width={28} height={28}>
                      <button
                        type="button"
                        className={`graph-node-btn ${shapeClass(node.type)} ${
                          selectedId === node.id ? "selected" : ""
                        } ${hl ? "highlighted" : ""}`}
                        style={
                          {
                            "--node-color": colorForState(node.colorState),
                          } as CSSProperties
                        }
                        onClick={() => void selectNode(node.id)}
                        aria-label={node.id}
                      />
                    </foreignObject>
                  </g>
                );
              })}
            </svg>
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
                lens={trailLens}
                setLens={setTrailLens}
                onAskAgent={onAskAgent}
              />
            ) : (
              mobileGroupTypes.map((type) => (
                <button
                  key={type}
                  type="button"
                  className="graph-mobile-card"
                  onClick={() => {
                    const first = projection?.nodes.find((n) => n.type === type);
                    if (first) void selectNode(first.id);
                  }}
                >
                  <span className={shapeClass(type)} aria-hidden="true" />
                  <span className="graph-mobile-card-text">
                    <strong>
                      {typeCounts.get(type)} {TYPE_LABELS[type]}
                    </strong>
                    <span>Toque para abrir o primeiro</span>
                  </span>
                  <span className="graph-mobile-chevron">›</span>
                </button>
              ))
            )}
          </div>
        )}

        <aside className="graph-detail" data-testid="graph-detail">
          {selectedNode ? (
            <>
              <div className="graph-detail-head">
                <span className="graph-section-label">{selectedNode.type}</span>
                <h2>{selectedNode.id}</h2>
                {(selectedNode.type === "guideline" ||
                  selectedNode.type === "check") && (
                  <button
                    type="button"
                    className="btn graph-link-btn"
                    data-testid="open-in-config"
                    onClick={() => onOpenInConfig(selectedNode.id)}
                  >
                    Abrir na configuração
                  </button>
                )}
              </div>
              {trail && (
                <TrailPanel
                  trail={trail}
                  lens={trailLens}
                  setLens={setTrailLens}
                  onAskAgent={onAskAgent}
                />
              )}
              {revisions && (
                <RevisionPanel
                  revisions={revisions}
                  onOpenInConfig={onOpenInConfig}
                />
              )}
              {!trail && !revisions && (
                <p className="graph-detail-hint">
                  Selecione um nó no grafo para ver rastro ou revisões.
                </p>
              )}
            </>
          ) : (
            <p className="graph-detail-hint">
              Escolha um nó no grafo ou use &quot;Ver no grafo&quot; na lista.
            </p>
          )}
        </aside>
      </div>
    </section>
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
  onAskAgent: (prompt: string) => void;
}) {
  return (
    <div className="graph-trail">
      <CardTrailLens lens={lens} setLens={setLens} />
      {lens === "retro" ? (
        <div className="graph-retro">
          {trail.suggestions.map((s, i) => (
            <div key={i} className="graph-suggestion">
              <strong>{s.group || s.kind}</strong>
              <p>{s.text}</p>
              <button
                type="button"
                className="btn"
                data-testid="retro-ask-agent"
                onClick={() => onAskAgent(s.text)}
              >
                Pedir ao agente
              </button>
            </div>
          ))}
          {trail.suggestions.length === 0 && (
            <p className="graph-detail-hint">Nenhuma sugestão do retro.</p>
          )}
        </div>
      ) : (
        <ol className="graph-chrono">
          {trail.chronological.map((row) => (
            <li key={`${row.seq}-${row.id}`}>
              {row.at} · {row.type} · {row.event} · {row.id}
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

function MobileTrailGroups({
  trail,
  lens,
  setLens,
  onAskAgent,
}: {
  trail: TrailData;
  lens: "retro" | "chrono";
  setLens: (l: "retro" | "chrono") => void;
  onAskAgent: (prompt: string) => void;
}) {
  const groups = [
    {
      title: `${trail.retro.divergences.length} divergências`,
      detail: "Resumo do retro",
      type: "divergence" as RecordType,
    },
    {
      title: `${trail.retro.openGaps.length} lacunas abertas`,
      detail: "Gaps ainda sem critério",
      type: "gap" as RecordType,
    },
    {
      title: `${trail.chronological.filter((c) => c.type === "premise").length} premissas`,
      detail: "Na linha do tempo",
      type: "premise" as RecordType,
    },
    {
      title: `${trail.chronological.filter((c) => c.type === "decision").length} decisões`,
      detail: "Na linha do tempo",
      type: "decision" as RecordType,
    },
  ];
  return (
    <>
      <CardTrailLens lens={lens} setLens={setLens} />
      {groups.map((g) => (
        <div key={g.title} className="graph-mobile-card">
          <span className={shapeClass(g.type)} aria-hidden="true" />
          <span className="graph-mobile-card-text">
            <strong>{g.title}</strong>
            <span>{g.detail}</span>
          </span>
        </div>
      ))}
      {trail.suggestions[0] && (
        <div className="graph-suggestion">
          <strong>Sugestão do retro</strong>
          <p>{trail.suggestions[0].text}</p>
          <button
            type="button"
            className="btn"
            data-testid="retro-ask-agent"
            onClick={() => onAskAgent(trail.suggestions[0].text)}
          >
            Pedir ao agente
          </button>
        </div>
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