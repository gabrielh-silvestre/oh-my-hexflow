import type { ValueShape } from "./state/types.ts";

export function flattenValue(
  obj: unknown,
  prefix = "",
): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  if (obj === null || typeof obj !== "object" || Array.isArray(obj)) {
    if (prefix) out[prefix] = obj;
    return out;
  }
  for (const [k, v] of Object.entries(obj as Record<string, unknown>)) {
    const p = prefix ? `${prefix}.${k}` : k;
    Object.assign(out, flattenValue(v, p));
  }
  return out;
}

export function valueDiffRows(
  fileValue: ValueShape,
  dbValue: ValueShape,
): Array<{ path: string; file: string; db: string }> {
  const fFlat = flattenValue(fileValue?.data ?? {});
  const dFlat = flattenValue(dbValue?.data ?? {});
  const paths = new Set([...Object.keys(fFlat), ...Object.keys(dFlat)]);
  paths.add("after");
  const rows: Array<{ path: string; file: string; db: string }> = [];
  for (const path of paths) {
    let f: unknown;
    let d: unknown;
    if (path === "after") {
      f = fileValue?.after;
      d = dbValue?.after;
    } else {
      f = fFlat[path];
      d = dFlat[path];
    }
    const fs = f === undefined ? undefined : JSON.stringify(f);
    const ds = d === undefined ? undefined : JSON.stringify(d);
    if (fs !== ds) {
      rows.push({
        path,
        file: f === undefined ? "—" : JSON.stringify(f),
        db: d === undefined ? "—" : JSON.stringify(d),
      });
    }
  }
  rows.sort((a, b) => {
    if (a.path === "after") return 1;
    if (b.path === "after") return -1;
    return a.path.localeCompare(b.path);
  });
  return rows;
}