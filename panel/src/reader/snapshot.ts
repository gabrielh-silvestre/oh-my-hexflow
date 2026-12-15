import type { DatabaseSync } from 'node:sqlite';

import type {
  CheckDependency,
  CheckEvent,
  CheckItem,
  Confirmation,
  GuidelineItem,
  GuidelineKind,
  Snapshot,
  Transposition,
} from '../contract/snapshot.ts';
import { ReaderError } from './error.ts';
import type { LaunchConfig } from './locate.ts';

const EXPECTED_SCHEMA_VERSION = 1;
const BUSY_TIMEOUT_MS = 5000;
const SEMANTIC_ID_MAX_LENGTH = 200;
const NAME_SEGMENT_PATTERN = /^[a-z0-9][a-z0-9-]{0,62}$/;

const EVENT_ORDER: readonly CheckEvent[] = [
  'before-commit',
  'before-push',
  'before-merge',
  'before-publishing-review-comments',
];

const GUIDELINE_KINDS = new Set<string>(['business', 'architecture']);
const TRANSPOSITIONS = new Set<string>(['not-transposed', 'partially-transposed', 'transposed']);
const CHECK_EVENTS = new Set<string>(EVENT_ORDER);

function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function isSemanticId(value: string): boolean {
  if (value.length === 0 || value.length > SEMANTIC_ID_MAX_LENGTH) {
    return false;
  }
  return value.split('.').every((segment) => NAME_SEGMENT_PATTERN.test(segment));
}

function compareStrings(a: string, b: string): number {
  if (a < b) {
    return -1;
  }
  if (a > b) {
    return 1;
  }
  return 0;
}

function parseGuidelineKind(name: string, value: unknown): GuidelineKind {
  if (typeof value !== 'string' || !GUIDELINE_KINDS.has(value)) {
    throw new ReaderError('invalid-record', `${name}: missing or invalid guideline kind`);
  }
  if (value === 'business') {
    return 'business';
  }
  return 'architecture';
}

function parseTransposition(name: string, value: unknown): Transposition {
  if (value === undefined) {
    return 'not-transposed';
  }
  if (typeof value !== 'string' || !TRANSPOSITIONS.has(value)) {
    throw new ReaderError('invalid-record', `${name}: invalid transposition`);
  }
  if (value === 'partially-transposed') {
    return 'partially-transposed';
  }
  if (value === 'transposed') {
    return 'transposed';
  }
  return 'not-transposed';
}

function parseCheckEvent(name: string, value: unknown): CheckEvent {
  if (typeof value !== 'string' || !CHECK_EVENTS.has(value)) {
    throw new ReaderError('invalid-record', `${name}: missing or invalid check event`);
  }
  if (value === 'before-commit') {
    return 'before-commit';
  }
  if (value === 'before-push') {
    return 'before-push';
  }
  if (value === 'before-merge') {
    return 'before-merge';
  }
  return 'before-publishing-review-comments';
}

function parseConfirmation(name: string, value: unknown): Confirmation | null {
  if (value === undefined) {
    return null;
  }
  if (!isPlainRecord(value)) {
    throw new ReaderError('invalid-record', `${name}: invalid confirmed_by`);
  }
  const question = value['question'];
  const answer = value['answer'];
  if (
    typeof question !== 'string' ||
    question.length === 0 ||
    typeof answer !== 'string' ||
    answer.length === 0
  ) {
    throw new ReaderError('invalid-record', `${name}: invalid confirmed_by fields`);
  }
  return { question, answer };
}

function parseRun(name: string, value: unknown): string[] | null {
  if (value === undefined) {
    return null;
  }
  if (!Array.isArray(value) || value.length === 0) {
    throw new ReaderError('invalid-record', `${name}: invalid check run`);
  }
  const result: string[] = [];
  for (const item of value) {
    if (typeof item !== 'string' || item.length === 0) {
      throw new ReaderError('invalid-record', `${name}: invalid check run entry`);
    }
    result.push(item);
  }
  return result;
}

function parseTimeoutSecs(name: string, value: unknown): number | null {
  if (value === undefined) {
    return null;
  }
  if (typeof value !== 'number' || !Number.isInteger(value) || value <= 0) {
    throw new ReaderError('invalid-record', `${name}: invalid check timeout_secs`);
  }
  return value;
}

function parseRecordData(name: string, rawBody: unknown): Record<string, unknown> {
  if (typeof rawBody !== 'string') {
    throw new ReaderError('invalid-record', `${name}: record body is not text`);
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(rawBody);
  } catch {
    throw new ReaderError('invalid-record', `${name}: record body is not valid JSON`);
  }
  if (!isPlainRecord(parsed) || !isPlainRecord(parsed['data'])) {
    throw new ReaderError('invalid-record', `${name}: missing or invalid record data`);
  }
  return parsed['data'];
}

function projectGuideline(name: string, data: Record<string, unknown>): GuidelineItem | null {
  if (data['force'] === 'retired') {
    return null;
  }
  const text = data['text'];
  if (typeof text !== 'string' || text.length === 0) {
    throw new ReaderError('invalid-record', `${name}: missing or invalid guideline text`);
  }
  const kind = parseGuidelineKind(name, data['kind']);
  const transposition = parseTransposition(name, data['transposition']);
  const confirmation = parseConfirmation(name, data['confirmed_by']);

  return { name, text, kind, transposition, confirmation };
}

function projectCheck(name: string, data: Record<string, unknown>): CheckItem {
  const when = data['when'];
  if (!isPlainRecord(when)) {
    throw new ReaderError('invalid-record', `${name}: missing or invalid check when`);
  }
  const event = parseCheckEvent(name, when['event']);
  const how = data['how'];
  if (typeof how !== 'string' || how.length === 0) {
    throw new ReaderError('invalid-record', `${name}: missing or invalid check how`);
  }
  const blocking = data['blocking'];
  if (typeof blocking !== 'boolean') {
    throw new ReaderError('invalid-record', `${name}: missing or invalid check blocking`);
  }
  const run = parseRun(name, data['run']);
  const timeoutSecs = parseTimeoutSecs(name, data['timeout_secs']);

  return {
    name,
    how,
    event,
    blocking,
    run,
    timeoutSecs,
    after: [],
  };
}

function orderChecksInEvent(group: readonly CheckItem[]): CheckItem[] {
  const groupNames = new Set(group.map((check) => check.name));
  const depsByCheck = new Map<string, Set<string>>();
  const hasDependents = new Set<string>();

  for (const check of group) {
    const sameEventDeps = new Set<string>();
    for (const dep of check.after) {
      if (dep.inPanel && groupNames.has(dep.name)) {
        sameEventDeps.add(dep.name);
        hasDependents.add(dep.name);
      }
    }
    depsByCheck.set(check.name, sameEventDeps);
  }

  const placed = new Set<string>();
  const remaining = [...group];
  const ordered: CheckItem[] = [];
  let lastPlaced: string | null = null;

  while (remaining.length > 0) {
    const ready = remaining.filter((check) => {
      const deps = depsByCheck.get(check.name);
      if (deps === undefined) {
        return true;
      }
      for (const dep of deps) {
        if (!placed.has(dep)) {
          return false;
        }
      }
      return true;
    });

    if (ready.length === 0) {
      const cycleNames = remaining.map((check) => check.name).join(', ');
      throw new ReaderError('invalid-record', `dependency cycle among checks: ${cycleNames}`);
    }

    ready.sort((a, b) => {
      if (lastPlaced !== null) {
        const aDependsOnLast = depsByCheck.get(a.name)?.has(lastPlaced) ?? false;
        const bDependsOnLast = depsByCheck.get(b.name)?.has(lastPlaced) ?? false;
        if (aDependsOnLast !== bDependsOnLast) {
          return aDependsOnLast ? -1 : 1;
        }
        if (aDependsOnLast && bDependsOnLast) {
          return compareStrings(a.name, b.name);
        }
      }
      const aHasDependents = hasDependents.has(a.name);
      const bHasDependents = hasDependents.has(b.name);
      if (aHasDependents !== bHasDependents) {
        return aHasDependents ? -1 : 1;
      }
      return compareStrings(a.name, b.name);
    });

    const chosen = ready[0];
    if (chosen === undefined) {
      break;
    }
    ordered.push(chosen);
    placed.add(chosen.name);
    lastPlaced = chosen.name;
    const removeIndex = remaining.indexOf(chosen);
    if (removeIndex !== -1) {
      remaining.splice(removeIndex, 1);
    }
  }

  return ordered;
}

function orderChecks(checks: readonly CheckItem[]): CheckItem[] {
  const ordered: CheckItem[] = [];
  for (const event of EVENT_ORDER) {
    const group = checks.filter((check) => check.event === event);
    if (group.length > 0) {
      ordered.push(...orderChecksInEvent(group));
    }
  }
  return ordered;
}

function readUserVersion(db: DatabaseSync, dbPath: string): void {
  const row = db.prepare('PRAGMA user_version').get();
  const version = isPlainRecord(row) ? row['user_version'] : undefined;
  if (version !== EXPECTED_SCHEMA_VERSION) {
    throw new ReaderError(
      'unsupported-schema',
      `${dbPath}: expected schema user_version ${String(EXPECTED_SCHEMA_VERSION)}, got ${String(version)}`,
    );
  }
}

export function readSnapshot(config: LaunchConfig): Snapshot {
  const sqlite = process.getBuiltinModule('node:sqlite');

  let db: DatabaseSync;
  try {
    db = new sqlite.DatabaseSync(config.dbPath, {
      readOnly: true,
      timeout: BUSY_TIMEOUT_MS,
    });
  } catch (error) {
    const detail = error instanceof Error ? error.message : 'cannot open database';
    throw new ReaderError('db-open-failed', `${config.dbPath}: ${detail}`);
  }

  try {
    db.exec('BEGIN DEFERRED');
    readUserVersion(db, config.dbPath);

    const tenantRow = db.prepare('SELECT 1 FROM tenants WHERE tenant = ?').get(config.tenant);
    if (tenantRow === undefined) {
      db.exec('COMMIT');
      return {
        tenant: config.tenant,
        readAt: new Date().toISOString(),
        guidelines: [],
        checks: [],
      };
    }

    const nodeRows = db
      .prepare(
        `SELECT r.lineage_key, r.type, r.body
         FROM records r
         WHERE r.tenant = ?
           AND r.lineage_kind = 'node'
           AND r.type IN ('guideline', 'check')
           AND r.retired = 0
           AND NOT EXISTS (
             SELECT 1 FROM records s
             WHERE s.tenant = r.tenant AND s.revises = r.id
           )`,
      )
      .all(config.tenant);

    const guidelines: GuidelineItem[] = [];
    const checksByName = new Map<string, CheckItem>();

    for (const row of nodeRows) {
      if (!isPlainRecord(row)) {
        throw new ReaderError('invalid-record', `${config.dbPath}: unexpected record row`);
      }
      const name = row['lineage_key'];
      if (typeof name !== 'string' || !isSemanticId(name)) {
        throw new ReaderError('invalid-record', `${String(name)}: invalid semantic id`);
      }
      const data = parseRecordData(name, row['body']);
      const nodeType = row['type'];

      if (nodeType === 'guideline') {
        const projected = projectGuideline(name, data);
        if (projected !== null) {
          guidelines.push(projected);
        }
      } else if (nodeType === 'check') {
        checksByName.set(name, projectCheck(name, data));
      }
    }

    const relationRows = db
      .prepare(
        `SELECT r.from_id, r.to_id
         FROM records r
         WHERE r.tenant = ?
           AND r.lineage_kind = 'relation'
           AND r.relation_type = 'after'
           AND r.retired = 0
           AND NOT EXISTS (
             SELECT 1 FROM records s
             WHERE s.tenant = r.tenant AND s.revises = r.id
           )`,
      )
      .all(config.tenant);

    for (const row of relationRows) {
      if (!isPlainRecord(row)) {
        throw new ReaderError('invalid-record', `${config.dbPath}: unexpected relation row`);
      }
      const fromId = row['from_id'];
      if (typeof fromId !== 'string' || !checksByName.has(fromId)) {
        continue;
      }
      const toId = row['to_id'];
      if (typeof toId !== 'string' || !isSemanticId(toId)) {
        throw new ReaderError('invalid-record', `${fromId}: invalid after target`);
      }
      const check = checksByName.get(fromId);
      if (check !== undefined) {
        const dependency: CheckDependency = {
          name: toId,
          inPanel: checksByName.has(toId),
        };
        check.after.push(dependency);
      }
    }

    db.exec('COMMIT');

    guidelines.sort((a, b) => compareStrings(a.name, b.name));
    for (const check of checksByName.values()) {
      check.after.sort((a, b) => compareStrings(a.name, b.name));
    }
    const checks = orderChecks([...checksByName.values()]);

    return {
      tenant: config.tenant,
      readAt: new Date().toISOString(),
      guidelines,
      checks,
    };
  } catch (error) {
    try {
      db.exec('ROLLBACK');
    } catch {
      // Connection may not have an active transaction if BEGIN or read failed.
    }
    if (error instanceof ReaderError) {
      throw error;
    }
    const detail = error instanceof Error ? error.message : 'database read failed';
    throw new ReaderError('db-read-failed', `${config.dbPath}: ${detail}`);
  } finally {
    db.close();
  }
}
