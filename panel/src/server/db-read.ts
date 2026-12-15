import type { SqliteContext } from "./sqlite.ts";
import { allQuery } from "./sqlite.ts";
import type { ValueShape } from "../../web/src/state/types.ts";

type Row = {
  seq: number;
  lineage_key: string;
  retired: number;
  body: string;
  type: string;
};

function parseBody(body: string): Record<string, unknown> {
  return JSON.parse(body) as Record<string, unknown>;
}

function authorFromBody(body: Record<string, unknown>) {
  const a = body.author as Record<string, unknown> | undefined;
  return {
    agent: String(a?.agent ?? ""),
    model: a?.model === null || a?.model === undefined ? null : String(a.model),
    client: String(a?.client ?? ""),
  };
}

export function readActiveDbNodes(
  ctx: SqliteContext,
): Map<string, { type: "check" | "guideline"; dbValue: ValueShape; retired: boolean }> {
  const rows = allQuery<Row>(
    ctx,
    `SELECT seq, lineage_key, retired, body, type FROM records
     WHERE tenant = ? AND lineage_kind = 'node' AND type IN ('check', 'guideline')
     ORDER BY seq ASC`,
    [ctx.tenant],
  );

  const latest = new Map<string, Row>();
  for (const row of rows) {
    latest.set(row.lineage_key, row);
  }

  const out = new Map<
    string,
    { type: "check" | "guideline"; dbValue: ValueShape; retired: boolean }
  >();

  for (const [id, row] of latest) {
    const body = parseBody(row.body);
    const data = (body.data as Record<string, unknown>) ?? {};
    if (row.type === "guideline") {
      const force = data.force;
      if (force === "retired") {
        out.set(id, {
          type: "guideline",
          dbValue: { data, after: [] },
          retired: true,
        });
        continue;
      }
    }
    if (row.retired === 1) {
      out.set(id, { type: row.type as "check" | "guideline", dbValue: null, retired: true });
      continue;
    }
    out.set(id, {
      type: row.type as "check" | "guideline",
      dbValue: { data, after: [] },
      retired: false,
    });
  }
  return out;
}

export function readAfterTargets(ctx: SqliteContext, fromId: string): string[] {
  type RelRow = {
    seq: number;
    to_id: string;
    retired: number;
    lineage_key: string;
  };
  const rows = allQuery<RelRow>(
    ctx,
    `SELECT seq, to_id, retired, lineage_key FROM records
     WHERE tenant = ? AND lineage_kind = 'relation' AND relation_type = 'after' AND from_id = ?
     ORDER BY seq ASC`,
    [ctx.tenant, fromId],
  );
  const latestEdge = new Map<string, RelRow>();
  for (const r of rows) {
    latestEdge.set(r.lineage_key, r);
  }
  const active: string[] = [];
  for (const r of latestEdge.values()) {
    if (r.retired === 0) active.push(r.to_id);
  }
  return active.sort();
}

export function attachAfterToDbValues(
  ctx: SqliteContext,
  nodes: Map<string, { type: "check" | "guideline"; dbValue: ValueShape; retired: boolean }>,
): void {
  for (const [id, node] of nodes) {
    if (node.type !== "check" || !node.dbValue) continue;
    node.dbValue.after = readAfterTargets(ctx, id);
  }
}

export function readTenantMaxSeq(ctx: SqliteContext): number {
  type Row = { m: number };
  const row = allQuery<Row>(
    ctx,
    "SELECT COALESCE(max(seq), 0) AS m FROM records WHERE tenant = ?",
    [ctx.tenant],
  )[0];
  return row?.m ?? 0;
}

export function nodeExistsInDb(ctx: SqliteContext, id: string): boolean {
  type C = { c: number };
  const row = allQuery<C>(
    ctx,
    `SELECT COUNT(*) AS c FROM records WHERE tenant = ? AND lineage_kind = 'node' AND lineage_key = ?`,
    [ctx.tenant, id],
  )[0];
  return (row?.c ?? 0) > 0;
}

export { authorFromBody, parseBody };