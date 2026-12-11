import fs from "node:fs";
import { DatabaseSync } from "node:sqlite";
import type { DbStatus } from "../../web/src/state/types.ts";
import { logEvent } from "./log.ts";

export type SqliteContext = {
  db: DatabaseSync;
  tenant: string;
};

export type PrecheckResult =
  | { ok: true; ctx: SqliteContext }
  | { ok: false; status: DbStatus; message?: string; version?: number };

function isUnreadableWalError(e: unknown): boolean {
  const msg = String(e);
  return (
    msg.includes("SQLITE_CANTOPEN") ||
    msg.includes("CANTOPEN") ||
    msg.includes("readonly database") ||
    msg.includes("READONLY")
  );
}

function isSqliteBusy(msg: string): boolean {
  return msg.includes("SQLITE_BUSY") || msg.includes("database is locked");
}

function sleepMs(ms: number): void {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    /* busy wait for short POC backoff */
  }
}

function queryWithRetry<T>(
  db: DatabaseSync,
  sql: string,
  params: unknown[],
): T {
  db.exec("PRAGMA busy_timeout = 250");
  let lastErr: unknown;
  for (let attempt = 0; attempt < 4; attempt++) {
    try {
      const stmt = db.prepare(sql);
      return stmt.get(...(params as Parameters<typeof stmt.get>)) as T;
    } catch (e) {
      lastErr = e;
      const msg = String(e);
      if (isSqliteBusy(msg) && attempt < 3) {
        sleepMs(50);
        continue;
      }
      if (isSqliteBusy(msg)) {
        logEvent({ event: "sqlite_read_error", code: "db-busy" });
      }
      throw e;
    }
  }
  throw lastErr;
}

export function sqlitePrecheck(
  effectiveDbPath: string,
  tenant: string,
): PrecheckResult {
  try {
    fs.statSync(effectiveDbPath);
  } catch (e) {
    const err = e as NodeJS.ErrnoException;
    if (err.code === "ENOENT") {
      logEvent({ event: "sqlite_read_error", code: "db-missing" });
      return { ok: false, status: "db-missing", message: err.message };
    }
    throw e;
  }

  let db: DatabaseSync;
  try {
    db = new DatabaseSync(effectiveDbPath, { readOnly: true });
  } catch (e) {
    const msg = String(e);
    if (isUnreadableWalError(e)) {
      logEvent({ event: "sqlite_read_error", code: "db-unreadable-wal" });
      return {
        ok: false,
        status: "db-unreadable-wal",
        message: msg,
      };
    }
    throw e;
  }

  try {
    const verRow = queryWithRetry<{ user_version: number }>(
      db,
      "PRAGMA user_version",
      [],
    );
    const userVersion = verRow.user_version;
    if (userVersion !== 1) {
      db.close();
      logEvent({ event: "sqlite_read_error", code: "db-unsupported-version" });
      return {
        ok: false,
        status: "db-unsupported-version",
        version: userVersion,
      };
    }

    let row: { one: number } | undefined;
    try {
      row = queryWithRetry<{ one: number } | undefined>(
        db,
        "SELECT 1 AS one FROM tenants WHERE tenant = ? LIMIT 1",
        [tenant],
      );
    } catch (e) {
      db.close();
      const msg = String(e);
      if (isSqliteBusy(msg)) {
        return { ok: false, status: "db-busy", message: msg };
      }
      throw e;
    }

    if (!row) {
      db.close();
      logEvent({ event: "sqlite_read_error", code: "tenant-missing" });
      return { ok: false, status: "tenant-missing", message: tenant };
    }

    return { ok: true, ctx: { db, tenant } };
  } catch (e) {
    try {
      db.close();
    } catch {
      /* ignore */
    }
    if (isUnreadableWalError(e)) {
      logEvent({ event: "sqlite_read_error", code: "db-unreadable-wal" });
      return {
        ok: false,
        status: "db-unreadable-wal",
        message: String(e),
      };
    }
    if (isSqliteBusy(String(e))) {
      return { ok: false, status: "db-busy", message: String(e) };
    }
    throw e;
  }
}

export function allQuery<T>(
  ctx: SqliteContext,
  sql: string,
  params: unknown[],
): T[] {
  ctx.db.exec("PRAGMA busy_timeout = 250");
  let lastErr: unknown;
  for (let attempt = 0; attempt < 4; attempt++) {
    try {
      const stmt = ctx.db.prepare(sql);
      return stmt.all(...(params as Parameters<typeof stmt.all>)) as T[];
    } catch (e) {
      lastErr = e;
      const msg = String(e);
      if (isSqliteBusy(msg) && attempt < 3) {
        sleepMs(50);
        continue;
      }
      if (isSqliteBusy(msg)) {
        logEvent({ event: "sqlite_read_error", code: "db-busy" });
      }
      throw e;
    }
  }
  throw lastErr;
}

export function closeSqlite(ctx: SqliteContext | null): void {
  if (ctx) {
    try {
      ctx.db.close();
    } catch {
      /* ignore */
    }
  }
}