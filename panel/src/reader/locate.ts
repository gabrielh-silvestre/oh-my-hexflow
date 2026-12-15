import fs from 'node:fs';
import path from 'node:path';
import { parse as parseToml } from 'smol-toml';

import { ReaderError } from './error.ts';

const MARKER_FILE = '.omhl.toml';
const MAX_MARKER_BYTES = 4096;
const SUPPORTED_MARKER_VERSION = 1;
const NAME_PATTERN = /^[a-z0-9][a-z0-9-]{0,62}$/;

export interface LaunchEnv {
  readonly XDG_DATA_HOME?: string | undefined;
  readonly HOME?: string | undefined;
}

export interface LaunchConfig {
  readonly tenant: string;
  readonly dbPath: string;
}

interface ParsedArgs {
  readonly projectDir?: string | undefined;
  readonly db?: string | undefined;
}

function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function readArgValue(
  argv: readonly string[],
  index: number,
  flag: string,
): { readonly value: string; readonly nextIndex: number } {
  const arg = argv[index];
  if (arg === flag) {
    const next = argv[index + 1];
    if (next === undefined || next.length === 0) {
      throw new ReaderError('invalid-args', `missing value for ${flag}`);
    }
    return { value: next, nextIndex: index + 1 };
  }
  const prefix = `${flag}=`;
  if (arg?.startsWith(prefix)) {
    const value = arg.slice(prefix.length);
    if (value.length === 0) {
      throw new ReaderError('invalid-args', `missing value for ${flag}`);
    }
    return { value, nextIndex: index };
  }
  throw new ReaderError('invalid-args', `unexpected argument: ${arg ?? ''}`);
}

function parseArgs(argv: readonly string[]): ParsedArgs {
  let projectDir: string | undefined;
  let db: string | undefined;

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--project-dir' || arg?.startsWith('--project-dir=')) {
      const parsed = readArgValue(argv, i, '--project-dir');
      projectDir = parsed.value;
      i = parsed.nextIndex;
    } else if (arg === '--db' || arg?.startsWith('--db=')) {
      const parsed = readArgValue(argv, i, '--db');
      db = parsed.value;
      i = parsed.nextIndex;
    } else {
      throw new ReaderError('invalid-args', `unknown argument: ${arg ?? ''}`);
    }
  }

  return { projectDir, db };
}

function readCappedBytes(markerPath: string): Uint8Array {
  const fd = fs.openSync(markerPath, 'r');
  try {
    const buffer = Buffer.allocUnsafe(MAX_MARKER_BYTES + 1);
    let offset = 0;
    while (offset < buffer.length) {
      const bytesRead = fs.readSync(fd, buffer, offset, buffer.length - offset, null);
      if (bytesRead === 0) {
        break;
      }
      offset += bytesRead;
    }
    return buffer.subarray(0, offset);
  } finally {
    fs.closeSync(fd);
  }
}

function parseMarkerFile(markerPath: string, bytes: Uint8Array): string {
  if (bytes.byteLength > MAX_MARKER_BYTES) {
    throw new ReaderError(
      'invalid-marker',
      `${markerPath}: marker is larger than ${String(MAX_MARKER_BYTES)} bytes`,
    );
  }

  let text: string;
  try {
    text = new TextDecoder('utf-8', { fatal: true }).decode(bytes);
  } catch {
    throw new ReaderError('invalid-marker', `${markerPath}: marker is not valid UTF-8`);
  }

  let parsed: unknown;
  try {
    parsed = parseToml(text, { integersAsBigInt: true });
  } catch (error) {
    const detail = error instanceof Error ? error.message : 'invalid TOML';
    throw new ReaderError('invalid-marker', `${markerPath}: ${detail}`);
  }

  if (!isPlainRecord(parsed)) {
    throw new ReaderError('invalid-marker', `${markerPath}: marker root must be a TOML table`);
  }

  for (const key of Object.keys(parsed)) {
    if (key !== 'version' && key !== 'tenant') {
      throw new ReaderError('invalid-marker', `${markerPath}: unknown key \`${key}\``);
    }
  }

  const version = parsed['version'];
  if (typeof version !== 'bigint') {
    throw new ReaderError(
      'invalid-marker',
      `${markerPath}: needs an integer version and a string tenant`,
    );
  }
  if (version !== BigInt(SUPPORTED_MARKER_VERSION)) {
    throw new ReaderError(
      'invalid-marker',
      `${markerPath}: does not understand version = ${String(version)}`,
    );
  }

  const tenant = parsed['tenant'];
  if (typeof tenant !== 'string') {
    throw new ReaderError(
      'invalid-marker',
      `${markerPath}: needs an integer version and a string tenant`,
    );
  }
  if (!NAME_PATTERN.test(tenant)) {
    throw new ReaderError('invalid-marker', `${markerPath}: invalid tenant name`);
  }

  return tenant;
}

function getErrorCode(error: unknown): string | undefined {
  if (isPlainRecord(error) && typeof error['code'] === 'string') {
    return error['code'];
  }
  return undefined;
}

function readMarkerAt(dir: string): string | null {
  const markerPath = path.join(dir, MARKER_FILE);
  let stats: fs.Stats;
  try {
    // lstatSync rejects symlinks, directories, FIFOs, and devices before opening.
    stats = fs.lstatSync(markerPath);
  } catch (error) {
    if (getErrorCode(error) === 'ENOENT') {
      return null;
    }
    const detail = error instanceof Error ? error.message : 'cannot stat marker';
    throw new ReaderError('invalid-marker', `${markerPath}: ${detail}`);
  }

  if (!stats.isFile()) {
    throw new ReaderError('invalid-marker', `${markerPath}: marker is not a regular file`);
  }

  let bytes: Uint8Array;
  try {
    bytes = readCappedBytes(markerPath);
  } catch (error) {
    const detail = error instanceof Error ? error.message : 'cannot read marker';
    throw new ReaderError('invalid-marker', `${markerPath}: ${detail}`);
  }

  return parseMarkerFile(markerPath, bytes);
}

function findTenantFromMarker(startDir: string): string {
  let current = startDir;
  for (;;) {
    const tenant = readMarkerAt(current);
    if (tenant !== null) {
      return tenant;
    }
    const parent = path.dirname(current);
    if (parent === current) {
      throw new ReaderError('missing-marker', `${startDir}: no ${MARKER_FILE} marker found`);
    }
    current = parent;
  }
}

function resolveDatabasePath(dbArg: string | undefined, cwd: string, env: LaunchEnv): string {
  if (dbArg !== undefined) {
    return path.resolve(cwd, dbArg);
  }

  const xdgDataHome = env.XDG_DATA_HOME;
  if (xdgDataHome !== undefined && path.isAbsolute(xdgDataHome)) {
    return path.join(xdgDataHome, 'omhl', 'omhl.db');
  }

  const home = env.HOME;
  if (home !== undefined && home.length > 0 && path.isAbsolute(home)) {
    return path.join(home, '.local', 'share', 'omhl', 'omhl.db');
  }

  throw new ReaderError(
    'missing-db-path',
    'cannot determine database path without --db, absolute XDG_DATA_HOME, or absolute HOME',
  );
}

function assertExistingFile(dbPath: string): void {
  let stats: fs.Stats;
  try {
    stats = fs.statSync(dbPath);
  } catch (error) {
    const detail = error instanceof Error ? error.message : 'database file not found';
    throw new ReaderError('missing-db', `${dbPath}: ${detail}`);
  }
  if (!stats.isFile()) {
    throw new ReaderError('missing-db', `${dbPath}: database path is not a regular file`);
  }
}

export function resolveLaunchInputs(
  argv: readonly string[],
  cwd: string,
  env: LaunchEnv,
): LaunchConfig {
  const args = parseArgs(argv);
  const startDir =
    args.projectDir !== undefined ? path.resolve(cwd, args.projectDir) : path.resolve(cwd);
  const tenant = findTenantFromMarker(startDir);
  const dbPath = resolveDatabasePath(args.db, cwd, env);
  assertExistingFile(dbPath);
  return { tenant, dbPath };
}
