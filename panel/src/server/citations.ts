import { createHash } from "node:crypto";
import type { CitationIndex, GraphEdge } from "../../web/src/state/types.ts";
import type { SqliteContext } from "./sqlite.ts";
import { allQuery } from "./sqlite.ts";
import { parseBody } from "./db-read.ts";

const WORKFLOW_ID = "workflow.toml";

type CacheEntry = { key: string; index: CitationIndex };

let citationCache: CacheEntry | null = null;

export function escapeIdForBoundaryRegex(id: string): string {
  return id.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

export function boundaryRegexForId(id: string): RegExp {
  const escaped = escapeIdForBoundaryRegex(id);
  return new RegExp(
    `(?<![A-Za-z0-9_.-])(${escaped})(?![A-Za-z0-9_-])(?!\\.[A-Za-z0-9])`,
    "g",
  );
}

function hashConfigIds(ids: string[]): string {
  const sorted = [...ids].sort();
  return createHash("sha256").update(sorted.join("\n")).digest("hex");
}

function isAttestationRow(type: string, lineageKind: string): boolean {
  return type === "attestation" || lineageKind === "attestation";
}

function collectStringLeaves(
  value: unknown,
  out: string[],
): void {
  if (typeof value === "string") {
    out.push(value);
    return;
  }
  if (Array.isArray(value)) {
    for (const entry of value) collectStringLeaves(entry, out);
    return;
  }
  if (value && typeof value === "object") {
    for (const v of Object.values(value as Record<string, unknown>)) {
      collectStringLeaves(v, out);
    }
  }
}

type EdgePair = { from: string; to: string };

function pairKey(from: string, to: string): string {
  return `${from}\0${to}`;
}

export function structuralEdgeKeys(edges: GraphEdge[]): Set<string> {
  const set = new Set<string>();
  for (const e of edges) {
    if (e.kind === "field" || e.kind === "relation") {
      set.add(pairKey(e.from, e.to));
      set.add(pairKey(e.to, e.from));
    }
  }
  return set;
}

export function buildCitationIndex(
  ctx: SqliteContext,
  configTargetIds: string[],
  structuralEdges: Set<string>,
): CitationIndex {
  const maxSeq = readMaxSeq(ctx);
  const configIdSetHash = hashConfigIds(configTargetIds);
  const cacheKey = `${ctx.tenant}\0${maxSeq}\0${configIdSetHash}`;
  if (citationCache?.key === cacheKey) {
    return citationCache.index;
  }

  const targets = new Set(
    configTargetIds.filter((id) => id !== WORKFLOW_ID),
  );
  const targetList = [...targets];
  const regexByTarget = new Map<string, RegExp>();
  for (const id of targetList) {
    regexByTarget.set(id, boundaryRegexForId(id));
  }

  type NodeRow = {
    seq: number;
    lineage_key: string;
    body: string;
    type: string;
    lineage_kind: string;
  };

  const rows = allQuery<NodeRow>(
    ctx,
    `SELECT seq, lineage_key, body, type, lineage_kind FROM records
     WHERE tenant = ? AND lineage_kind = 'node'
     ORDER BY seq ASC`,
    [ctx.tenant],
  );

  const latest = new Map<string, NodeRow>();
  for (const row of rows) {
    if (isAttestationRow(row.type, row.lineage_kind)) continue;
    latest.set(row.lineage_key, row);
  }

  const edges: GraphEdge[] = [];
  const seen = new Set<string>();

  for (const [fromId, row] of latest) {
    const body = parseBody(row.body);
    const data = (body.data as Record<string, unknown> | undefined) ?? {};
    const texts: string[] = [];
    collectStringLeaves(data, texts);
    for (const targetId of targetList) {
      if (fromId === targetId) continue;
      const re = regexByTarget.get(targetId)!;
      let cited = false;
      for (const text of texts) {
        re.lastIndex = 0;
        if (re.test(text)) {
          cited = true;
          break;
        }
      }
      if (!cited) continue;
      const key = pairKey(fromId, targetId);
      if (structuralEdges.has(key)) continue;
      const dedupe = `${key}\0citation`;
      if (seen.has(dedupe)) continue;
      seen.add(dedupe);
      edges.push({
        from: fromId,
        to: targetId,
        kind: "citation",
        label: "citation",
        retired: false,
      });
    }
  }

  const index: CitationIndex = {
    edges,
    cacheKey: { tenant: ctx.tenant, maxSeq, configIdSetHash },
  };

  citationCache = { key: cacheKey, index };
  return index;
}

export function clearCitationCache(): void {
  citationCache = null;
}

function readMaxSeq(ctx: SqliteContext): number {
  type Row = { m: number };
  const row = allQuery<Row>(
    ctx,
    "SELECT COALESCE(MAX(seq), 0) AS m FROM records WHERE tenant = ?",
    [ctx.tenant],
  )[0];
  return row?.m ?? 0;
}