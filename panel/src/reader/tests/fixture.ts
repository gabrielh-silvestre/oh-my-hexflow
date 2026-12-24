import { randomBytes } from 'node:crypto';
import {
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmdirSync,
  unlinkSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { fileURLToPath } from 'node:url';
import { isMainThread, Worker, workerData } from 'node:worker_threads';
import type { Snapshot } from '../../contract/snapshot.ts';
import { ReaderError } from '../error.ts';

const SCHEMA = fileURLToPath(
  new URL('../../../../crates/hexcore/src/store/sqlite/schema.sql', import.meta.url),
);
const ANCHOR = randomBytes(32).toString('hex');
const AT = '2026-12-15T10:00:00.123456789Z';
const PAIR_WRITER = 'pair-writer';

export type Json = string | number | boolean | null | Json[] | JsonObject;
export interface JsonObject {
  readonly [key: string]: Json;
}

export type ExpectedSnapshot = Omit<Snapshot, 'readAt'>;

export interface RecordSpec {
  readonly tenant: string;
  readonly type: string;
  readonly name: string;
  readonly data?: Json | undefined;
  readonly retired?: boolean;
  readonly from?: string;
  readonly to?: string;
  readonly fromOrigin?: 'tenant' | 'native';
  readonly toOrigin?: 'tenant' | 'native';
  readonly at?: string;
}

export interface FixtureDatabase {
  readonly path: string;
  add(records: readonly RecordSpec[]): void;
  commit(records: readonly RecordSpec[]): void;
  close(): void;
}

export interface TempProject {
  readonly root: string;
  readonly dbPath: string;
  readonly home: string;
  openDatabase(path?: string, options?: { userVersion?: number }): FixtureDatabase;
  remove(): void;
}

export interface PairWriterInput {
  readonly dbPath: string;
  readonly pairs: number;
  readonly done: SharedArrayBuffer;
}

const INSERT_RECORD = `INSERT INTO records (
  tenant, seq, id, prev_hash, hash, body, at, type, lineage_kind, lineage_key,
  retired, revises, relation_type, from_id, to_id, from_origin, to_origin, def_hash
) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`;

function hex(bytes: number): string {
  return randomBytes(bytes).toString('hex');
}

function lineageOf(spec: RecordSpec): Json {
  if (spec.from === undefined) {
    return { kind: 'node', id: spec.name };
  }
  return {
    kind: 'relation',
    relation_type: spec.name,
    from: spec.from,
    to: spec.to ?? null,
    from_origin: spec.fromOrigin ?? 'tenant',
    to_origin: spec.toOrigin ?? 'tenant',
  };
}

function lineageKeyOf(spec: RecordSpec): string {
  return spec.from === undefined ? spec.name : `${spec.name}|${spec.from}|${spec.to ?? ''}`;
}

function lineageKindOf(spec: RecordSpec): 'node' | 'relation' {
  return spec.from === undefined ? 'node' : 'relation';
}

function lastRow(
  db: DatabaseSync,
  sql: string,
  ...params: string[]
): Record<string, unknown> | undefined {
  return db.prepare(sql).get(...params);
}

function insertRecord(db: DatabaseSync, spec: RecordSpec): void {
  const lineage = lineageOf(spec);
  const lineageKey = lineageKeyOf(spec);
  const latest = lastRow(
    db,
    'SELECT seq, hash FROM records WHERE tenant = ? ORDER BY seq DESC LIMIT 1',
    spec.tenant,
  ) as { seq: number; hash: string } | undefined;
  const previous = lastRow(
    db,
    'SELECT id FROM records WHERE tenant = ? AND lineage_kind = ? AND lineage_key = ? ORDER BY seq DESC LIMIT 1',
    spec.tenant,
    lineageKindOf(spec),
    lineageKey,
  ) as { id: string } | undefined;
  const retired = spec.retired === true;
  const relation = spec.from !== undefined;
  const id = `${spec.tenant}:${hex(4)}-${hex(2)}-7${hex(2).slice(0, 3)}-8${hex(2).slice(0, 3)}-${hex(6)}`;
  const defHash = hex(32);
  const at = spec.at ?? AT;
  const body: Record<string, Json> = {
    at,
    author: { agent: 'omhl:tests', client: 'test' },
    def_hash: defHash,
    id,
    lineage,
    retirement: retired,
    ...(previous ? { revises: previous.id } : {}),
    ...(spec.data !== undefined && !retired ? { data: spec.data } : {}),
    seq: (latest?.seq ?? 0) + 1,
    tenant: spec.tenant,
    type: spec.type,
    v: 1,
  };

  db.prepare(
    'INSERT OR IGNORE INTO tenants (tenant, anchor, anchor_doc, created_at) VALUES (?, ?, ?, ?)',
  ).run(spec.tenant, ANCHOR, '{}', AT);
  db.prepare(INSERT_RECORD).run(
    spec.tenant,
    (latest?.seq ?? 0) + 1,
    id,
    latest?.hash ?? ANCHOR,
    hex(32),
    JSON.stringify(body),
    at,
    spec.type,
    lineageKindOf(spec),
    lineageKey,
    retired ? 1 : 0,
    previous?.id ?? null,
    relation ? spec.name : null,
    relation ? (spec.from ?? null) : null,
    relation ? (spec.to ?? null) : null,
    relation ? (spec.fromOrigin ?? 'tenant') : null,
    relation ? (spec.toOrigin ?? 'tenant') : null,
    defHash,
  );
}

export function guideline(tenant: string, name: string, data?: Json, retired = false): RecordSpec {
  return { tenant, type: 'guideline', name, data, retired };
}

export function check(tenant: string, name: string, data?: Json, retired = false): RecordSpec {
  return { tenant, type: 'check', name, data, retired };
}

export function dependsOn(
  tenant: string,
  from: string,
  to: string,
  toOrigin: 'tenant' | 'native' = 'tenant',
): RecordSpec {
  return { tenant, type: 'after', name: 'after', from, to, toOrigin };
}

export function supersedes(
  tenant: string,
  from: string,
  to: string,
  fromOrigin: 'tenant' | 'native' = 'tenant',
): RecordSpec {
  return { tenant, type: 'supersedes', name: 'supersedes', from, to, fromOrigin };
}

export function openDatabase(
  path: string,
  options: { userVersion?: number } = {},
): FixtureDatabase {
  return connect(path, [
    'PRAGMA journal_mode = WAL',
    readFileSync(SCHEMA, 'utf8'),
    `PRAGMA user_version = ${String(options.userVersion ?? 1)}`,
  ]);
}

function connect(path: string, setup: readonly string[]): FixtureDatabase {
  mkdirSync(dirname(path), { recursive: true });
  const db = new DatabaseSync(path);
  // A temporary database needs no durability, and waiting for a slow disk would time the tests out.
  db.exec('PRAGMA synchronous = OFF');
  for (const statement of setup) {
    db.exec(statement);
  }
  let open = true;
  const insertAll = (records: readonly RecordSpec[]): void => {
    for (const record of records) {
      insertRecord(db, record);
    }
  };

  return {
    path,
    add: insertAll,
    commit(records: readonly RecordSpec[]): void {
      db.exec('BEGIN IMMEDIATE');
      try {
        insertAll(records);
        db.exec('COMMIT');
      } catch (error) {
        db.exec('ROLLBACK');
        throw error;
      }
    },
    close(): void {
      if (open) {
        open = false;
        db.close();
      }
    },
  };
}

function removeFolder(dir: string): void {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      removeFolder(path);
    } else {
      unlinkSync(path);
    }
  }
  rmdirSync(dir);
}

export function createTempProject(): TempProject {
  const root = mkdtempSync(join(tmpdir(), 'omhl-panel-reader-'));
  const handles: FixtureDatabase[] = [];

  return {
    root,
    dbPath: join(root, 'omhl.db'),
    home: join(root, 'home'),
    openDatabase(path = join(root, 'omhl.db'), options = {}): FixtureDatabase {
      const handle = openDatabase(path, options);
      handles.push(handle);
      return handle;
    },
    remove(): void {
      for (const handle of handles) {
        handle.close();
      }
      removeFolder(root);
    },
  };
}

export function writeMarker(dir: string, text = 'version = 1\ntenant = "alpha"\n'): string {
  mkdirSync(dir, { recursive: true });
  const path = join(dir, '.omhl.toml');
  writeFileSync(path, text);
  return path;
}

export function fileText(path: string): string {
  return readFileSync(path, 'latin1');
}

export function userVersionOf(path: string): number {
  const db = new DatabaseSync(path, { readOnly: true });
  const row = db.prepare('PRAGMA user_version').get() as { user_version: number };
  db.close();
  return row.user_version;
}

export function retiredRelationsOf(path: string): string[] {
  const db = new DatabaseSync(path, { readOnly: true });
  const rows = db
    .prepare(
      `SELECT r.lineage_key FROM records r
       WHERE r.lineage_kind = 'relation' AND r.retired = 1
         AND NOT EXISTS (SELECT 1 FROM records s WHERE s.tenant = r.tenant AND s.revises = r.id)`,
    )
    .all() as { lineage_key: string }[];
  db.close();
  return rows.map((row) => row.lineage_key);
}

export function instantBeforeCall(): string {
  // A reader may round readAt down to the second, so the lower bound is floored too.
  return new Date(Math.floor(Date.now() / 1000) * 1000).toISOString();
}

export function expectSnapshotEqual(
  actual: Snapshot,
  expected: ExpectedSnapshot,
  notBefore: string,
  notAfter: string,
): void {
  const { readAt, ...rest } = actual;
  expect(readAt).toMatch(/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?Z$/);
  expect(Date.parse(readAt)).toBeGreaterThanOrEqual(Date.parse(notBefore));
  expect(Date.parse(readAt)).toBeLessThanOrEqual(Date.parse(notAfter));
  expect(rest).toStrictEqual(expected);
}

export function readerErrorOf(action: () => unknown): ReaderError {
  try {
    action();
  } catch (error) {
    if (!(error instanceof ReaderError)) {
      throw new Error('another error was thrown where a ReaderError was expected', {
        cause: error,
      });
    }
    expect(error.code).toEqual(expect.any(String));
    return error;
  }
  throw new Error('expected a ReaderError, but nothing was thrown');
}

export const PAIR_HUB = 'checks.hub';

function writePairsInWorker(input: PairWriterInput): void {
  const done = new Int32Array(input.done);
  const pairs = connect(input.dbPath, []);
  try {
    for (let n = 1; n <= input.pairs; n += 1) {
      const name = `pair-${String(n)}`;
      // The check and the dependency on it share a commit: a split read shows one without the other.
      pairs.commit([
        check('alpha', `checks.${name}`, {
          blocking: true,
          how: `npm run ${name}`,
          when: { event: 'before-push', vocabulary: 'closed' },
        }),
        dependsOn('alpha', PAIR_HUB, `checks.${name}`),
      ]);
    }
  } finally {
    // The reader spins until this flag, so it must be raised even when a commit fails.
    pairs.close();
    Atomics.store(done, 0, 1);
  }
}

export function startPairWriter(input: PairWriterInput): Worker {
  return new Worker(new URL('./fixture.ts', import.meta.url), {
    workerData: { kind: PAIR_WRITER, ...input },
  });
}

// A worker that loads this file is the pair writer: it is the only worker the tests start.
if (!isMainThread && (workerData as { kind?: string } | undefined)?.kind === PAIR_WRITER) {
  writePairsInWorker(workerData as PairWriterInput);
}
