import type {
  AfterChange,
  OccurredImpactEntry,
  RecordType,
  TimelineEntry,
} from "../../web/src/state/types.ts";
import type { SqliteContext } from "./sqlite.ts";
import { allQuery } from "./sqlite.ts";
import { authorFromBody, parseBody } from "./db-read.ts";
import { sortedJsonDiff } from "./diff-json.ts";
import { guidelineDataWithDefaults } from "./guideline-defaults.ts";
import { boundaryRegexForId } from "./citations.ts";

export function openTimeline(
  ctx: SqliteContext,
  id: string,
): {
  id: string;
  retired: boolean;
  retirementMode: "tombstone" | "force-retired" | null;
  supersededBy: string[];
  supersedes: string[];
  entries: TimelineEntry[];
  afterChanges: AfterChange[];
} {
  type NodeRow = { seq: number; retired: number; body: string; at: string };
  const rows = allQuery<NodeRow>(
    ctx,
    `SELECT seq, retired, body, at FROM records
     WHERE tenant = ? AND lineage_kind = 'node' AND lineage_key = ?
     ORDER BY seq ASC`,
    [ctx.tenant, id],
  );

  const entries: TimelineEntry[] = [];
  let lastData: Record<string, unknown> | null = null;
  let retired = false;
  let retirementMode: "tombstone" | "force-retired" | null = null;
  const isGuideline = id.startsWith("guidelines.");

  const normalizeData = (
    data: Record<string, unknown> | null,
  ): Record<string, unknown> | null => {
    if (!data) return null;
    return isGuideline ? guidelineDataWithDefaults(data) : data;
  };

  for (let i = 0; i < rows.length; i++) {
    const row = rows[i]!;
    const body = parseBody(row.body);
    const author = authorFromBody(body);
    const data = normalizeData(
      (body.data as Record<string, unknown> | null) ?? null,
    );

    if (
      row.retired === 1 &&
      (id.startsWith("checks.") || id.startsWith("guidelines."))
    ) {
      retired = true;
      retirementMode = "tombstone";
      entries.push({
        seq: row.seq,
        kind: "retirement",
        at: row.at,
        author,
        data: null,
        lastData: lastData ?? undefined,
        diff: [],
      });
      continue;
    }

    if (data?.force === "retired" && id.startsWith("guidelines.")) {
      retired = true;
      retirementMode = "force-retired";
      const diff = sortedJsonDiff(lastData, data);
      entries.push({
        seq: row.seq,
        kind: "retirement",
        at: row.at,
        author,
        data,
        diff,
      });
      if (data) lastData = data;
      continue;
    }

    if (i === 0) {
      entries.push({
        seq: row.seq,
        kind: "creation",
        at: row.at,
        author,
        data,
        diff: [],
      });
    } else {
      const diff =
        lastData && data ? sortedJsonDiff(lastData, data) : [];
      entries.push({
        seq: row.seq,
        kind: "revision",
        at: row.at,
        author,
        data,
        diff,
      });
    }
    if (data) lastData = data;
  }

  type SupRow = { from_id: string; to_id: string; retired: number; seq: number };

  function readSupersedes(
    matchColumn: "to_id" | "from_id",
    pickColumn: "from_id" | "to_id",
  ): string[] {
    const rows = allQuery<SupRow>(
      ctx,
      `SELECT from_id, to_id, retired, seq FROM records
       WHERE tenant = ? AND lineage_kind = 'relation' AND relation_type = 'supersedes' AND ${matchColumn} = ?
       ORDER BY seq DESC`,
      [ctx.tenant, id],
    );
    const out: string[] = [];
    const seen = new Set<string>();
    for (const r of rows) {
      const key = r[pickColumn];
      if (seen.has(key)) continue;
      seen.add(key);
      if (r.retired === 0) out.push(key);
    }
    return out;
  }

  const supersededBy = readSupersedes("to_id", "from_id");
  const supersedes = readSupersedes("from_id", "to_id");

  type AfterRow = { seq: number; at: string; body: string; retired: number; to_id: string };
  const afterRows = allQuery<AfterRow>(
    ctx,
    `SELECT seq, at, body, retired, to_id FROM records
     WHERE tenant = ? AND lineage_kind = 'relation' AND relation_type = 'after' AND from_id = ?
     ORDER BY seq ASC`,
    [ctx.tenant, id],
  );
  const afterChanges: AfterChange[] = afterRows.map((r) => ({
    seq: r.seq,
    at: r.at,
    author: authorFromBody(parseBody(r.body)),
    kind: r.retired === 0 ? "added" : "retired",
    to: r.to_id,
  }));

  return {
    id,
    retired,
    retirementMode,
    supersededBy,
    supersedes,
    entries,
    afterChanges,
  };
}

const NATIVE_OR_WORKFLOW = new Set(["native", "workflow"]);
const WORKFLOW_ID = "workflow.toml";

function isAttestationType(type: string, lineageKind: string): boolean {
  return type === "attestation" || lineageKind === "attestation";
}

function collectStringLeaves(value: unknown, out: string[]): void {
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

function fieldLinksOnData(
  data: Record<string, unknown>,
  targetId: string,
): string[] {
  const vias: string[] = [];
  if (data.work_item === targetId) vias.push("work_item");
  if (data.source_ref === targetId) vias.push("source_ref");
  const evidence = data.evidence;
  if (Array.isArray(evidence)) {
    for (const item of evidence) {
      if (
        item &&
        typeof item === "object" &&
        (item as Record<string, unknown>).source === targetId
      ) {
        vias.push("evidence");
        break;
      }
    }
  }
  return vias;
}

type HistoryNodeRow = {
  seq: number;
  lineage_key: string;
  body: string;
  type: string;
  lineage_kind: string;
};

type HistoryRelRow = {
  seq: number;
  lineage_key: string;
  from_id: string;
  to_id: string;
  relation_type: string;
  retired: number;
};

function activeRelationAt(
  relRevs: HistoryRelRow[],
  lineageKey: string,
  seq: number,
): HistoryRelRow | null {
  let latest: HistoryRelRow | null = null;
  for (const r of relRevs) {
    if (r.lineage_key !== lineageKey || r.seq > seq) continue;
    latest = r;
  }
  return latest;
}

function hasActiveRelation(
  relRevs: HistoryRelRow[],
  a: string,
  b: string,
  seq: number,
): boolean {
  for (const r of relRevs) {
    if (r.seq > seq) continue;
    const matches =
      (r.from_id === a && r.to_id === b) || (r.from_id === b && r.to_id === a);
    if (!matches) continue;
    const atSeq = activeRelationAt(relRevs, r.lineage_key, seq);
    if (atSeq && atSeq.retired === 0) return true;
  }
  return false;
}

function computeOccurredImpact(
  ctx: SqliteContext,
  targetId: string,
  entries: TimelineEntry[],
  shownSeq: number | null,
): OccurredImpactEntry[] {
  const cap = shownSeq ?? Number.MAX_SAFE_INTEGER;

  const nodeRows = allQuery<HistoryNodeRow>(
    ctx,
    `SELECT seq, lineage_key, body, type, lineage_kind FROM records
     WHERE tenant = ? AND lineage_kind = 'node' AND seq <= ?
     ORDER BY seq ASC`,
    [ctx.tenant, cap],
  );

  const relRows = allQuery<HistoryRelRow>(
    ctx,
    `SELECT seq, lineage_key, from_id, to_id, relation_type, retired FROM records
     WHERE tenant = ? AND lineage_kind = 'relation' AND seq <= ?
     ORDER BY seq ASC`,
    [ctx.tenant, cap],
  );

  const revsByNode = new Map<string, HistoryNodeRow[]>();
  const typeById = new Map<string, string>();
  for (const row of nodeRows) {
    if (isAttestationType(row.type, row.lineage_kind)) continue;
    typeById.set(row.lineage_key, row.type);
    let list = revsByNode.get(row.lineage_key);
    if (!list) {
      list = [];
      revsByNode.set(row.lineage_key, list);
    }
    list.push(row);
  }

  const citationRe = boundaryRegexForId(targetId);
  const configCitationTargets = new Set<string>();
  if (
    targetId.startsWith("checks.") ||
    targetId.startsWith("guidelines.") ||
    typeById.get(targetId) === "native"
  ) {
    configCitationTargets.add(targetId);
  }

  const out: OccurredImpactEntry[] = [];

  for (const entry of entries) {
    if (entry.seq > cap) continue;
    const s = entry.seq;
    const items: Array<{ id: string; type: RecordType; via: string }> = [];
    const seenYVia = new Set<string>();

    const tryAdd = (yId: string, seq: number, via: string) => {
      if (yId === targetId) return;
      const yType = typeById.get(yId);
      if (!yType || isAttestationType(yType, "node")) return;
      if (NATIVE_OR_WORKFLOW.has(yType) || yId === WORKFLOW_ID) return;
      const key = `${yId}\0${via}`;
      if (seenYVia.has(key)) return;
      seenYVia.add(key);
      items.push({ id: yId, type: yType as RecordType, via });
    };

    for (const r of relRows) {
      if (r.seq <= s || r.seq > cap) continue;
      if (r.retired !== 0) continue;
      if (r.from_id === targetId) {
        tryAdd(r.to_id, r.seq, r.relation_type);
      } else if (r.to_id === targetId) {
        tryAdd(r.from_id, r.seq, r.relation_type);
      }
    }

    for (const [yId, revs] of revsByNode) {
      if (yId === targetId) continue;
      for (const rev of revs) {
        if (rev.seq <= s || rev.seq > cap) continue;
        const body = parseBody(rev.body);
        const data = (body.data as Record<string, unknown> | undefined) ?? {};
        for (const via of fieldLinksOnData(data, targetId)) {
          if (hasActiveRelation(relRows, yId, targetId, rev.seq)) {
            continue;
          }
          tryAdd(yId, rev.seq, via);
        }
        if (configCitationTargets.has(targetId)) {
          const texts: string[] = [];
          collectStringLeaves(data, texts);
          let cited = false;
          for (const text of texts) {
            citationRe.lastIndex = 0;
            if (citationRe.test(text)) {
              cited = true;
              break;
            }
          }
          if (cited) {
            const fieldAlready = fieldLinksOnData(data, targetId).length > 0;
            if (!fieldAlready && !hasActiveRelation(relRows, yId, targetId, rev.seq)) {
              tryAdd(yId, rev.seq, "citation");
            }
          }
        }
      }
    }

    items.sort((a, b) => a.id.localeCompare(b.id));
    out.push({ afterSeq: s, items });
  }

  return out;
}

export function openRevisionHistory(
  ctx: SqliteContext,
  id: string,
  shownSeq: number | null,
): ReturnType<typeof openTimeline> & { occurredImpact: OccurredImpactEntry[] } {
  const emptyHistory = {
    id,
    retired: false,
    retirementMode: null,
    supersededBy: [] as string[],
    supersedes: [] as string[],
    entries: [] as TimelineEntry[],
    afterChanges: [] as AfterChange[],
    occurredImpact: [] as OccurredImpactEntry[],
  };

  if (id === WORKFLOW_ID || !nodeHasDbHistory(ctx, id)) {
    return emptyHistory;
  }

  const base = openTimeline(ctx, id);
  const cappedEntries =
    shownSeq === null
      ? base.entries
      : base.entries.filter((e) => e.seq <= shownSeq);

  const occurredImpact = computeOccurredImpact(
    ctx,
    id,
    cappedEntries,
    shownSeq,
  );

  return {
    ...base,
    entries: cappedEntries,
    afterChanges:
      shownSeq === null
        ? base.afterChanges
        : base.afterChanges.filter((e) => e.seq <= shownSeq),
    occurredImpact,
  };
}

function nodeHasDbHistory(ctx: SqliteContext, id: string): boolean {
  type C = { c: number };
  const row = allQuery<C>(
    ctx,
    `SELECT COUNT(*) AS c FROM records WHERE tenant = ? AND lineage_kind = 'node' AND lineage_key = ?`,
    [ctx.tenant, id],
  )[0];
  return (row?.c ?? 0) > 0;
}
