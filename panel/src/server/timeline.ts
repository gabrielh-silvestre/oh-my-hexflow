import type {
  AfterChange,
  TimelineEntry,
} from "../../web/src/state/types.ts";
import type { SqliteContext } from "./sqlite.ts";
import { allQuery } from "./sqlite.ts";
import { authorFromBody, parseBody } from "./db-read.ts";
import { sortedJsonDiff } from "./diff-json.ts";
import { guidelineDataWithDefaults } from "./guideline-defaults.ts";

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

    if (row.retired === 1 && id.startsWith("checks.")) {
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