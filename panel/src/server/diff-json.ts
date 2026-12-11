import type { TimelineEntry } from "../../web/src/state/types.ts";

export type JsonDiff = TimelineEntry["diff"][number];

function isPlainObject(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

export function computeJsonDiff(before: unknown, after: unknown, prefix = ""): JsonDiff[] {
  const diffs: JsonDiff[] = [];

  if (Array.isArray(before) || Array.isArray(after)) {
    const bArr = Array.isArray(before) ? before : [];
    const aArr = Array.isArray(after) ? after : [];
    const maxLen = Math.max(bArr.length, aArr.length);
    for (let i = 0; i < maxLen; i++) {
      const path = prefix ? `${prefix}[${i}]` : `[${i}]`;
      const b = i < bArr.length ? bArr[i] : undefined;
      const a = i < aArr.length ? aArr[i] : undefined;
      if (b === undefined && a !== undefined) {
        if (isPlainObject(a) || Array.isArray(a)) {
          const empty =
            Array.isArray(a) ? a.length === 0 : Object.keys(a).length === 0;
          if (empty) {
            diffs.push({ path, op: "add", before: null, after: a });
          } else {
            diffs.push(...computeJsonDiff(null, a, path));
          }
        } else {
          diffs.push({ path, op: "add", before: null, after: a });
        }
      } else if (b !== undefined && a === undefined) {
        if (isPlainObject(b) || Array.isArray(b)) {
          const empty =
            Array.isArray(b) ? b.length === 0 : Object.keys(b).length === 0;
          if (empty) {
            diffs.push({ path, op: "remove", before: b, after: null });
          } else {
            diffs.push(...computeJsonDiff(b, null, path));
          }
        } else {
          diffs.push({ path, op: "remove", before: b, after: null });
        }
      } else if (JSON.stringify(b) !== JSON.stringify(a)) {
        if (isPlainObject(b) && isPlainObject(a)) {
          diffs.push(...computeJsonDiff(b, a, path));
        } else if (Array.isArray(b) && Array.isArray(a)) {
          diffs.push(...computeJsonDiff(b, a, path));
        } else {
          diffs.push({ path, op: "replace", before: b ?? null, after: a ?? null });
        }
      }
    }
    return diffs;
  }

  if (before === undefined && after === undefined) {
    return diffs;
  }

  if (isPlainObject(before) || isPlainObject(after)) {
    const bObj = isPlainObject(before) ? before : {};
    const aObj = isPlainObject(after) ? after : {};
    const keys = new Set([...Object.keys(bObj), ...Object.keys(aObj)]);
    for (const key of keys) {
      const path = prefix ? `${prefix}.${key}` : key;
      const b = bObj[key];
      const a = aObj[key];
      if (b === undefined && a !== undefined) {
        if (isPlainObject(a) || Array.isArray(a)) {
          const empty =
            Array.isArray(a) ? a.length === 0 : Object.keys(a).length === 0;
          if (empty) {
            diffs.push({ path, op: "add", before: null, after: a });
          } else {
            diffs.push(...computeJsonDiff(null, a, path));
          }
        } else {
          diffs.push({ path, op: "add", before: null, after: a });
        }
      } else if (b !== undefined && a === undefined) {
        if (isPlainObject(b) || Array.isArray(b)) {
          const empty =
            Array.isArray(b) ? b.length === 0 : Object.keys(b).length === 0;
          if (empty) {
            diffs.push({ path, op: "remove", before: b, after: null });
          } else {
            diffs.push(...computeJsonDiff(b, null, path));
          }
        } else {
          diffs.push({ path, op: "remove", before: b, after: null });
        }
      } else if (JSON.stringify(b) !== JSON.stringify(a)) {
        if ((isPlainObject(b) && isPlainObject(a)) || (Array.isArray(b) && Array.isArray(a))) {
          diffs.push(...computeJsonDiff(b, a, path));
        } else {
          diffs.push({ path, op: "replace", before: b ?? null, after: a ?? null });
        }
      }
    }
    return diffs;
  }

  if (before === undefined && after !== undefined) {
    diffs.push({ path: prefix || "", op: "add", before: null, after });
  } else if (before !== undefined && after === undefined) {
    diffs.push({ path: prefix || "", op: "remove", before, after: null });
  } else if (before !== after) {
    diffs.push({
      path: prefix || "",
      op: "replace",
      before: before ?? null,
      after: after ?? null,
    });
  }

  return diffs;
}

export function sortedJsonDiff(before: unknown, after: unknown): JsonDiff[] {
  return computeJsonDiff(before, after).sort((x, y) =>
    x.path.localeCompare(y.path),
  );
}