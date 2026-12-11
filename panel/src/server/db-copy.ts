import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import type { SqliteContext } from "./sqlite.ts";
import { isOutsideRoots } from "./resolve.ts";
import { canonicalPath } from "./path-canonical.ts";

export type CopyResult =
  | { ok: true; copyPath: string; tmpDir: string }
  | { ok: false; code: "db-copy-failed"; message: string };

function tmpParentFailsContainment(
  projectRoot: string,
  effectiveDbPath: string,
  omhlDataRoot: string,
): boolean {
  const tempRoot = canonicalPath(os.tmpdir());
  return !isOutsideRoots(tempRoot, projectRoot, effectiveDbPath, omhlDataRoot);
}

export function createDisposableCopy(
  ctx: SqliteContext,
  projectRoot: string,
  effectiveDbPath: string,
  omhlDataRoot: string,
): CopyResult {
  if (tmpParentFailsContainment(projectRoot, effectiveDbPath, omhlDataRoot)) {
    return {
      ok: false,
      code: "db-copy-failed",
      message: "Temporary directory is inside forbidden roots",
    };
  }

  let tmpDir: string;
  try {
    tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "omhl-panel-"));
  } catch (e) {
    return {
      ok: false,
      code: "db-copy-failed",
      message: String(e),
    };
  }

  if (!isOutsideRoots(tmpDir, projectRoot, effectiveDbPath, omhlDataRoot)) {
    try {
      fs.rmdirSync(tmpDir);
    } catch {
      /* ignore */
    }
    return {
      ok: false,
      code: "db-copy-failed",
      message: "Temporary directory is inside forbidden roots",
    };
  }

  const copyPath = path.join(tmpDir, "copy.db");
  try {
    const escaped = copyPath.replaceAll("'", "''");
    ctx.db.exec(`VACUUM INTO '${escaped}'`);
  } catch (e) {
    cleanupCopy(tmpDir, copyPath);
    return {
      ok: false,
      code: "db-copy-failed",
      message: String(e),
    };
  }

  return { ok: true, copyPath, tmpDir };
}

export function cleanupCopy(tmpDir: string, copyPath: string): void {
  for (const suffix of ["", "-wal", "-shm"]) {
    try {
      fs.unlinkSync(copyPath + suffix);
    } catch {
      /* ignore */
    }
  }
  try {
    fs.rmdirSync(tmpDir);
  } catch {
    try {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    } catch {
      /* ignore */
    }
  }
}