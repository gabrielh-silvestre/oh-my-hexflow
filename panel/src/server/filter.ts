import type { Item, PanelConfig, PanelFilter } from "../../web/src/state/types.ts";

export function normalizeFilter(
  next: PanelFilter,
  patch: Partial<PanelFilter>,
): PanelFilter {
  let result = { ...next };
  if (!("type" in patch)) {
    const checkSignal =
      (patch.event !== undefined && patch.event !== null) ||
      patch.blockingOnly === true;
    const guidelineSignal =
      patch.guidelineKind !== undefined && patch.guidelineKind !== null;
    if (checkSignal) result = { ...result, type: "check" };
    else if (guidelineSignal) result = { ...result, type: "guideline" };
  }
  const type = result.type;
  if (type !== "check") {
    result = { ...result, event: null, blockingOnly: false };
  }
  if (type !== "guideline") {
    result = { ...result, guidelineKind: null };
  }
  return result;
}

const MISALIGNED = new Set([
  "not-loaded",
  "deleted-in-file",
  "invalid-file",
]);

export function applyFilter(items: Item[], filter: PanelFilter): Item[] {
  return items.filter((it) => {
    if (filter.type !== "all" && it.type !== filter.type) return false;
    if (filter.origin !== "all" && it.origin !== filter.origin) return false;
    if (filter.alignment === "misaligned" && !MISALIGNED.has(it.alignment)) {
      return false;
    }
    if (filter.alignment === "aligned" && it.alignment !== "aligned") {
      return false;
    }
    if (filter.blockingOnly) {
      const val = it.fileValue ?? it.dbValue;
      if (!val || val.data.blocking !== true) return false;
    }
    if (filter.event) {
      const val = it.fileValue ?? it.dbValue;
      const when = val?.data.when as Record<string, unknown> | undefined;
      const ev = when?.event;
      if (ev !== filter.event) return false;
    }
    if (filter.guidelineKind !== null) {
      if (it.type !== "guideline") return false;
      const val = it.fileValue ?? it.dbValue;
      if (val?.data.kind !== filter.guidelineKind) return false;
    }
    if (filter.search.trim()) {
      const q = filter.search.trim().toLowerCase();
      if (!it.id.toLowerCase().includes(q)) return false;
    }
    return true;
  });
}

export function configForFilter(
  fullConfig: PanelConfig,
  filter: PanelFilter,
): PanelConfig {
  const items = applyFilter(fullConfig.items, filter);
  return {
    items,
    counts: computeCounts(items),
    globalRefusal: fullConfig.globalRefusal,
  };
}

export function computeCounts(items: Item[]): PanelConfig["counts"] {
  const misaligned = MISALIGNED;
  let aligned = 0;
  let mis = 0;
  let prov = 0;
  for (const it of items) {
    if (
      it.alignment === "aligned" ||
      it.alignment === "file-only" ||
      it.alignment === "db-only" ||
      it.alignment === "skipped-retired"
    ) {
      aligned++;
    }
    if (misaligned.has(it.alignment)) mis++;
    if (it.alignment === "provenance-unavailable") prov++;
  }
  return {
    total: items.length,
    aligned,
    misaligned: mis,
    provenanceUnavailable: prov,
  };
}