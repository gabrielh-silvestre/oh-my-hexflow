import type { Item } from "../../web/src/state/types.ts";

export type DryRun = {
  created?: string[];
  revised?: string[];
  orphans?: string[];
  unchanged?: string[];
  skipped?: Array<{ id: string; code?: string } | string>;
  relations_created?: Array<{ from: string; to: string }>;
  orphan_relations?: Array<{ from: string; to: string }>;
};

export type ProvenanceBlock = {
  refusalCode: string;
  message: string;
  issues: Array<{ path: string; code: string; message: string }>;
};

export function skippedIds(dry: DryRun): Set<string> {
  const s = new Set<string>();
  for (const x of dry.skipped ?? []) {
    if (typeof x === "string") s.add(x);
    else if (x && typeof x === "object" && "id" in x) s.add(String(x.id));
  }
  return s;
}

function inRelationSet(
  id: string,
  edges: Array<{ from: string; to: string }> | undefined,
): boolean {
  return (edges ?? []).some((e) => e.from === id);
}

export function classifyExtension(
  id: string,
  fileIds: Set<string>,
  dbIds: Set<string>,
  dry: DryRun | null,
  prov: ProvenanceBlock | null,
  invalidPaths: Set<string>,
): Pick<Item, "origin" | "alignment" | "provenanceUnavailable"> {
  if (prov) {
    if (matchesInvalidPath(id, invalidPaths)) {
      return {
        origin: "file",
        alignment: "invalid-file",
        provenanceUnavailable: prov,
      };
    }
    return {
      origin: fileIds.has(id) ? "file" : "db-only",
      alignment: "provenance-unavailable",
      provenanceUnavailable: prov,
    };
  }

  const skipped = skippedIds(dry ?? {});
  if (skipped.has(id)) {
    return { origin: "file", alignment: "skipped-retired" };
  }

  const created = new Set(dry?.created ?? []);
  const revised = new Set(dry?.revised ?? []);
  const orphans = new Set(dry?.orphans ?? []);
  const unchanged = new Set(dry?.unchanged ?? []);
  const relCreated = dry?.relations_created ?? [];
  const orphanRel = dry?.orphan_relations ?? [];

  if (
    created.has(id) ||
    revised.has(id) ||
    ((inRelationSet(id, relCreated) || inRelationSet(id, orphanRel)) &&
      !orphans.has(id) &&
      fileIds.has(id))
  ) {
    return { origin: "file", alignment: "not-loaded" };
  }

  if (orphans.has(id)) {
    return { origin: "db-only", alignment: "deleted-in-file" };
  }

  if (
    unchanged.has(id) &&
    !inRelationSet(id, relCreated) &&
    !inRelationSet(id, orphanRel)
  ) {
    return { origin: "file", alignment: "aligned" };
  }

  if (dbIds.has(id) && !fileIds.has(id) && !orphans.has(id)) {
    const orphanFrom = (dry?.orphan_relations ?? []).some((e) => e.from === id);
    if (!orphanFrom) {
      return { origin: "db-only", alignment: "db-only" };
    }
  }

  if (fileIds.has(id)) {
    return { origin: "file", alignment: "not-loaded" };
  }

  return { origin: "db-only", alignment: "db-only" };
}

function pathForId(id: string): string {
  const dot = id.indexOf(".");
  if (dot < 0) return "";
  const group = id.slice(0, dot);
  const rest = id.slice(dot + 1);
  if (group === "checks") return `.omhl/checks/${rest}.toml`;
  if (group === "guidelines") return `.omhl/guidelines/${rest}.toml`;
  return "";
}

function matchesInvalidPath(id: string, invalidPaths: Set<string>): boolean {
  const rel = pathForId(id);
  if (invalidPaths.has(rel)) return true;
  for (const p of invalidPaths) {
    if (p.endsWith(rel.replace(/^\./, "")) || p.endsWith(`${id.split(".").pop()}.toml`)) {
      return true;
    }
  }
  return false;
}

export function invalidPathsFromIssues(
  issues: Array<{ path: string; code: string; message: string }>,
): Set<string> {
  const s = new Set<string>();
  for (const i of issues) {
    if (i.path) s.add(i.path);
  }
  return s;
}