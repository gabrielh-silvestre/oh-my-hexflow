import fs from "node:fs";
import path from "node:path";

export function canonicalPath(target: string): string {
  try {
    return fs.realpathSync.native(target);
  } catch {
    return path.resolve(target);
  }
}

export function isPathOutsideRoots(
  candidate: string,
  roots: string[],
): boolean {
  const resolved = canonicalPath(candidate);
  for (const root of roots) {
    const canonRoot = canonicalPath(root);
    if (resolved === canonRoot || resolved.startsWith(canonRoot + path.sep)) {
      return false;
    }
  }
  return true;
}