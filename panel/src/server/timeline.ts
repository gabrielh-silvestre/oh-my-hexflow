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
      const diff = sortedJsonDiff(lastData, data).filter(
        (d) => d.path === "force",
      );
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
  const supIn = allQuery<SupRow>(
    ctx,
    `SELECT from_id, to_id, retired, seq FROM records
     WHERE tenant = ? AND lineage_kind = 'relation' AND relation_type = 'supersedes' AND to_id = ?
     ORDER BY seq DESC`,
    [ctx.tenant, id],
  );
  const supersededBy: string[] = [];
  const seenIn = new Set<string>();
  for (const r of supIn) {
    const key = r.from_id;
    if (seenIn.has(key)) continue;
    seenIn.add(key);
    if (r.retired === 0) supersededBy.push(r.from_id);
  }

  const supOut = allQuery<SupRow>(
    ctx,
    `SELECT from_id, to_id, retired, seq FROM records
     WHERE tenant = ? AND lineage_kind = 'relation' AND relation_type = 'supersedes' AND from_id = ?
     ORDER BY seq DESC`,
    [ctx.tenant, id],
  );
  const supersedes: string[] = [];
  const seenOut = new Set<string>();
  for (const r of supOut) {
    const key = r.to_id;
    if (seenOut.has(key)) continue;
    seenOut.add(key);
    if (r.retired === 0) supersedes.push(r.to_id);
  }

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