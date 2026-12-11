import { all, openDb } from "./sqlite.ts";

export const TENANT = "panel-fixture";

export type StoredAuthor = { agent: string; model?: string | null; client: string };

export type StoredRecord = {
  seq: number;
  retired: number;
  at: string;
  author: StoredAuthor;
  data: Record<string, unknown> | null;
  to: string | null;
};

// The timeline tests compare the API with what the fixture stored, so the oracle is the seed and not a copy of the server's logic.
function readRows(dbPath: string, sql: string, ...params: unknown[]): StoredRecord[] {
  const db = openDb(dbPath, { readOnly: true });
  try {
    return all(db, sql, ...params).map((row) => {
      const body = JSON.parse(String(row.body)) as { at?: string; author?: StoredAuthor; data?: Record<string, unknown> };
      return {
        seq: Number(row.seq),
        retired: Number(row.retired),
        at: body.at ?? "",
        author: body.author ?? { agent: "", client: "" },
        data: body.data ?? null,
        to: row.to_id == null ? null : String(row.to_id),
      };
    });
  } finally {
    db.close();
  }
}

export function storedNodes(dbPath: string, id: string): StoredRecord[] {
  return readRows(
    dbPath,
    "SELECT seq, retired, body FROM records WHERE tenant = ? AND lineage_kind = 'node' AND lineage_key = ? ORDER BY seq ASC",
    TENANT,
    id,
  );
}

export function storedAfterRelations(dbPath: string, fromId: string): StoredRecord[] {
  return readRows(
    dbPath,
    "SELECT seq, retired, body, to_id FROM records WHERE tenant = ? AND lineage_kind = 'relation' AND relation_type = 'after' AND from_id = ? ORDER BY seq ASC",
    TENANT,
    fromId,
  );
}

// The stored author has no model member; the timeline shape always carries it, as null when unknown.
export function timelineAuthor(author: StoredAuthor): StoredAuthor {
  return { agent: author.agent, model: author.model ?? null, client: author.client };
}
