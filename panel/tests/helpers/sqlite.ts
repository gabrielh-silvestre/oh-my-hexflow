import { createHash, type Hash } from "node:crypto";
import { DatabaseSync } from "node:sqlite";
import fs from "node:fs";

export { DatabaseSync };

export type Row = Record<string, unknown>;

export function openDb(dbPath: string, options: { readOnly?: boolean } = {}): DatabaseSync {
  return new DatabaseSync(dbPath, { readOnly: options.readOnly ?? false });
}

export function all(db: DatabaseSync, sql: string, ...params: unknown[]): Row[] {
  return db.prepare(sql).all(...(params as never[])) as Row[];
}

export function journalMode(dbPath: string): string {
  const db = openDb(dbPath, { readOnly: true });
  try {
    return String(all(db, "PRAGMA journal_mode")[0]!.journal_mode);
  } finally {
    db.close();
  }
}

export function setJournalMode(dbPath: string, mode: string): void {
  const db = openDb(dbPath);
  try {
    db.exec(`PRAGMA journal_mode = ${mode}`);
  } finally {
    db.close();
  }
}

// Exclusive mode takes the EXCLUSIVE lock only at commit: an uncommitted write still lets a rollback-mode reader through.
export function holdExclusiveWrite(dbPath: string): DatabaseSync {
  const db = openDb(dbPath);
  db.exec("PRAGMA locking_mode = EXCLUSIVE");
  db.exec("BEGIN IMMEDIATE");
  db.exec("CREATE TABLE IF NOT EXISTS lock_probe (value INTEGER)");
  db.exec("INSERT INTO lock_probe (value) VALUES (1)");
  db.exec("COMMIT");
  return db;
}

export function sha256(file: string): Hash {
  return createHash("sha256").update(fs.readFileSync(file));
}

export function listDir(dir: string): string[] {
  return fs.readdirSync(dir).sort();
}
