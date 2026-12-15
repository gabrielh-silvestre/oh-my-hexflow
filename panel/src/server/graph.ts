import type {
  ColorState,
  GraphEdge,
  GraphFilter,
  GraphNode,
  GraphProjection,
  Item,
  Liveness,
  RecordType,
  VerificationMark,
} from "../../web/src/state/types.ts";
import type { SqliteContext } from "./sqlite.ts";
import { allQuery } from "./sqlite.ts";
import { parseBody } from "./db-read.ts";
import { buildCitationIndex } from "./citations.ts";

export const DEFAULT_GRAPH_FILTER: GraphFilter = {
  liveness: ["live"],
  types: [],
  edgeKinds: ["field", "relation", "citation"],
  period: null,
  includeRetiredRelations: false,
};

function nodeColorState(
  type: RecordType,
  id: string,
  data: Record<string, unknown>,
  verificationMarks: VerificationMark[],
): ColorState {
  if (type === "divergence" && data.resolution === "open") return "warn";
  if (
    type === "check" &&
    verificationMarks.some((m) => m.check === id && m.outcome === "failed")
  ) {
    return "bad";
  }
  return "info";
}

const WORKFLOW_ID = "workflow.toml";
const RELATION_TYPES = [
  "rests-on",
  "answers",
  "supports",
  "contradicts",
  "transposes",
  "supersedes",
  "after",
] as const;

const GRAPH_RECORD_TYPES = new Set([
  "work-item",
  "premise",
  "decision",
  "gap",
  "divergence",
  "pull-request",
  "harness-adjustment",
  "guideline",
  "check",
]);

type NodeRow = {
  seq: number;
  lineage_key: string;
  retired: number;
  body: string;
  type: string;
  lineage_kind: string;
  at: string;
};

type RelRow = {
  seq: number;
  lineage_key: string;
  from_id: string;
  to_id: string;
  relation_type: string;
  retired: number;
};

function isAttestation(type: string, lineageKind: string): boolean {
  return type === "attestation" || lineageKind === "attestation";
}

function configLiveness(
  id: string,
  row: NodeRow | undefined,
  data: Record<string, unknown>,
): Liveness {
  if (row?.retired === 1) return "retired";
  if (data.force === "retired") return "retired";
  return "live";
}

function workItemLiveness(data: Record<string, unknown>): Liveness {
  const status = data.status;
  if (status === "open") return "live";
  if (data.abandonment !== undefined || data.abandoned !== undefined) {
    return "abandoned";
  }
  return "closed";
}

function recordWorkItemId(
  type: string,
  data: Record<string, unknown>,
): string | null {
  if (type === "work-item") return null;
  const wi = data.work_item;
  return typeof wi === "string" ? wi : null;
}

function extractFieldTargets(data: Record<string, unknown>): Array<{ to: string; label: string }> {
  const out: Array<{ to: string; label: string }> = [];
  const wi = data.work_item;
  if (typeof wi === "string" && wi) {
    out.push({ to: wi, label: "work_item" });
  }
  const sourceRef = data.source_ref;
  if (typeof sourceRef === "string" && sourceRef) {
    out.push({ to: sourceRef, label: "source_ref" });
  }
  const evidence = data.evidence;
  if (Array.isArray(evidence)) {
    for (const item of evidence) {
      if (item && typeof item === "object" && !Array.isArray(item)) {
        const source = (item as Record<string, unknown>).source;
        if (typeof source === "string" && source) {
          out.push({ to: source, label: "evidence" });
        }
      }
    }
  }
  return out;
}

function countRevisions(rows: NodeRow[]): number {
  return rows.filter((r) => !isAttestation(r.type, r.lineage_kind)).length;
}

export function emptyGraphProjection(): GraphProjection {
  return {
    nodes: [],
    edges: [],
    verificationMarks: [],
    defaultFilter: { ...DEFAULT_GRAPH_FILTER },
  };
}

export function buildGraphProjection(
  ctx: SqliteContext,
  items: Item[],
  shownSeq: number | null,
): GraphProjection {
  const cap = shownSeq ?? Number.MAX_SAFE_INTEGER;

  const nodeRows = allQuery<NodeRow>(
    ctx,
    `SELECT seq, lineage_key, retired, body, type, lineage_kind, at
     FROM records WHERE tenant = ? AND lineage_kind = 'node' AND seq <= ?
     ORDER BY seq ASC`,
    [ctx.tenant, cap],
  );

  const revisionsByKey = new Map<string, NodeRow[]>();
  const maxActivitySeqByWorkItem = new Map<string, number>();
  for (const row of nodeRows) {
    if (isAttestation(row.type, row.lineage_kind)) continue;
    let list = revisionsByKey.get(row.lineage_key);
    if (!list) {
      list = [];
      revisionsByKey.set(row.lineage_key, list);
    }
    list.push(row);
    if (row.type === "work-item") {
      const prev = maxActivitySeqByWorkItem.get(row.lineage_key) ?? 0;
      if (row.seq > prev) maxActivitySeqByWorkItem.set(row.lineage_key, row.seq);
    } else {
      const data = (parseBody(row.body).data as Record<string, unknown> | undefined) ?? {};
      const wi = data.work_item;
      if (typeof wi === "string" && wi) {
        const prev = maxActivitySeqByWorkItem.get(wi) ?? 0;
        if (row.seq > prev) maxActivitySeqByWorkItem.set(wi, row.seq);
      }
    }
  }

  const latestRow = new Map<string, NodeRow>();
  for (const [key, revs] of revisionsByKey) {
    latestRow.set(key, revs[revs.length - 1]!);
  }

  const livenessById = new Map<string, Liveness>();
  const latestData = new Map<string, Record<string, unknown>>();
  const nodes: GraphNode[] = [];
  const nodeIds = new Set<string>();

  for (const [id, row] of latestRow) {
    const body = parseBody(row.body);
    const data = (body.data as Record<string, unknown> | undefined) ?? {};
    const type = row.type;
    if (!GRAPH_RECORD_TYPES.has(type) && type !== "native" && type !== "workflow") {
      continue;
    }
    let liveness: Liveness;
    if (type === "work-item") {
      liveness = workItemLiveness(data);
    } else if (type === "guideline" || type === "check") {
      liveness = configLiveness(id, row, data);
    } else {
      const wi = recordWorkItemId(type, data);
      if (wi && livenessById.has(wi)) {
        liveness = livenessById.get(wi)!;
      } else if (wi && latestRow.has(wi)) {
        const wiRow = latestRow.get(wi)!;
        const wiData = (parseBody(wiRow.body).data as Record<string, unknown>) ?? {};
        liveness = workItemLiveness(wiData);
      } else {
        liveness = "live" as Liveness;
      }
    }
    livenessById.set(id, liveness);
    latestData.set(id, data);

    const revs = revisionsByKey.get(id) ?? [];
    const createdAt = revs[0]?.at ?? row.at;
    const recordType = type as RecordType;
    const title =
      typeof data.title === "string" && data.title.trim()
        ? data.title.trim()
        : undefined;
    nodes.push({
      id,
      type: recordType,
      workItem: recordWorkItemId(type, data),
      liveness,
      revisionCount: revs.length,
      createdAt,
      updatedAt: row.at,
      colorState: "info",
      ...(title ? { title } : {}),
      ...(recordType === "work-item"
        ? { lastActivitySeq: maxActivitySeqByWorkItem.get(id) ?? row.seq }
        : {}),
    });
    nodeIds.add(id);
  }

  for (const node of nodes) {
    livenessById.set(node.id, node.liveness);
  }
  for (const node of nodes) {
    const n = node as GraphNode & { type: string; dimmed?: boolean };
    if (n.type === "guideline" || n.type === "check" || n.type === "native" || n.type === "workflow") {
      continue;
    }
    if (n.type === "work-item") continue;
    const wi = n.workItem;
    if (wi && livenessById.has(wi)) {
      n.liveness = livenessById.get(wi)!;
    }
    const wiLive = wi ? livenessById.get(wi) : undefined;
    if (wi && (wiLive === "closed" || wiLive === "abandoned")) {
      n.dimmed = true;
    }
  }

  for (const item of items) {
    if (item.type === "native" || item.id === WORKFLOW_ID) {
      nodes.push({
        id: item.id,
        type: item.type === "workflow" ? "workflow" : "native",
        workItem: null,
        liveness: "live",
        revisionCount: null,
        createdAt: null,
        updatedAt: null,
        colorState: "info",
      });
      nodeIds.add(item.id);
    }
  }

  const relRows = allQuery<RelRow>(
    ctx,
    `SELECT seq, lineage_key, from_id, to_id, relation_type, retired
     FROM records WHERE tenant = ? AND lineage_kind = 'relation' AND seq <= ?
     ORDER BY seq ASC`,
    [ctx.tenant, cap],
  );

  const latestRel = new Map<string, RelRow>();
  for (const row of relRows) {
    latestRel.set(row.lineage_key, row);
  }

  const edges: GraphEdge[] = [];
  const structural = new Set<string>();

  for (const row of latestRel.values()) {
    if (!RELATION_TYPES.includes(row.relation_type as (typeof RELATION_TYPES)[number])) {
      continue;
    }
    if (!nodeIds.has(row.from_id) || !nodeIds.has(row.to_id)) continue;
    edges.push({
      from: row.from_id,
      to: row.to_id,
      kind: "relation",
      label: row.relation_type,
      retired: row.retired !== 0,
    });
    if (row.retired === 0) {
      structural.add(`${row.from_id}\0${row.to_id}`);
      structural.add(`${row.to_id}\0${row.from_id}`);
    }
  }

  for (const [id, row] of latestRow) {
    if (!nodeIds.has(id)) continue;
    const body = parseBody(row.body);
    const data = (body.data as Record<string, unknown> | undefined) ?? {};
    for (const { to, label } of extractFieldTargets(data)) {
      if (!nodeIds.has(to)) continue;
      edges.push({
        from: id,
        to,
        kind: "field",
        label,
        retired: false,
      });
      structural.add(`${id}\0${to}`);
      structural.add(`${to}\0${id}`);
    }
  }

  const configIds = nodes
    .filter((n) => {
      const t = (n as GraphNode).type;
      return t === "guideline" || t === "check" || t === "native";
    })
    .map((n) => n.id);

  const citationIndex = buildCitationIndex(ctx, configIds, structural);
  const citationEdges = citationIndex.edges;
  edges.push(...citationEdges);

  const attRows = allQuery<NodeRow>(
    ctx,
    `SELECT seq, lineage_key, body, type, lineage_kind, at FROM records
     WHERE tenant = ? AND type = 'attestation' AND seq <= ?
     ORDER BY seq ASC`,
    [ctx.tenant, cap],
  );

  const latestAtt = new Map<string, NodeRow>();
  for (const row of attRows) {
    latestAtt.set(row.lineage_key, row);
  }

  const verificationMarks: VerificationMark[] = [];
  for (const row of latestAtt.values()) {
    const body = parseBody(row.body);
    const data = (body.data as Record<string, unknown> | undefined) ?? {};
    const check = data.check;
    const workItem = data.work_item;
    const outcome = data.outcome;
    if (typeof check !== "string" || typeof workItem !== "string") continue;
    verificationMarks.push({
      check,
      workItem,
      outcome: outcome === "failed" ? "failed" : "passed",
      at: row.at,
    });
  }

  for (const node of nodes) {
    if (node.type === "work-item" || node.type === "check") {
      const marks = verificationMarks.filter(
        (m) =>
          (node.type === "work-item" && m.workItem === node.id) ||
          (node.type === "check" && m.check === node.id),
      );
      if (marks.length) node.lastVerification = marks;
    }
    const data = latestData.get(node.id) ?? {};
    node.colorState = nodeColorState(
      node.type,
      node.id,
      data,
      verificationMarks,
    );
  }

  return {
    nodes,
    edges,
    verificationMarks,
    defaultFilter: { ...DEFAULT_GRAPH_FILTER },
  };
}

export function projectGraphForView(
  full: GraphProjection,
  filter: GraphFilter,
  selectedId: string | null,
): GraphProjection {
  const nodeById = new Map(full.nodes.map((n) => [n.id, n]));
  const baseIds = new Set<string>();

  for (const node of full.nodes) {
    if (filter.types.length > 0 && !filter.types.includes(node.type)) continue;
    if (!filter.liveness.includes(node.liveness)) continue;
    baseIds.add(node.id);
  }

  const expandConfig =
    selectedId !== null &&
    (selectedId.startsWith("guidelines.") ||
      selectedId.startsWith("checks.") ||
      nodeById.get(selectedId)?.type === "native");

  if (expandConfig && nodeById.has(selectedId)) {
    baseIds.add(selectedId);
    for (const edge of full.edges) {
      if (edge.from === selectedId) baseIds.add(edge.to);
      if (edge.to === selectedId) baseIds.add(edge.from);
    }
  }

  const edges = full.edges.filter((edge) => {
    if (!filter.edgeKinds.includes(edge.kind)) return false;
    if (
      edge.kind === "relation" &&
      edge.retired &&
      !filter.includeRetiredRelations
    ) {
      return false;
    }
    if (!baseIds.has(edge.from) || !baseIds.has(edge.to)) return false;
    return true;
  });

  for (const edge of edges) {
    baseIds.add(edge.from);
    baseIds.add(edge.to);
  }

  const nodes = [...baseIds]
    .map((id) => nodeById.get(id))
    .filter((n): n is GraphNode => n !== undefined);

  return {
    nodes,
    edges,
    verificationMarks: full.verificationMarks,
    defaultFilter: full.defaultFilter,
  };
}

export function graphNodeById(
  projection: GraphProjection,
  id: string,
): GraphNode | undefined {
  return projection.nodes.find((n) => n.id === id);
}