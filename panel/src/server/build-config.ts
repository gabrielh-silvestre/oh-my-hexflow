import type { Item, PanelConfig, DbStatus } from "../../web/src/state/types.ts";
import {
  scanChecks,
  scanGuidelines,
  loadWorkflow,
} from "./scan-files.ts";
import {
  readActiveDbNodes,
  attachAfterToDbValues,
  readTenantMaxSeq,
} from "./db-read.ts";
import type { SqliteContext } from "./sqlite.ts";
import { closeSqlite, openReadOnlyCopy } from "./sqlite.ts";
import { loadDryRun, listAllPages } from "./omhl-cli.ts";
import { createDisposableCopy, cleanupCopy } from "./db-copy.ts";
import type { ServerSnapshot } from "./snapshot.ts";
import { buildGraphProjection, emptyGraphProjection } from "./graph.ts";
import { buildCitationIndex } from "./citations.ts";
import {
  classifyExtension,
  invalidPathsFromIssues,
  type ProvenanceBlock,
  type DryRun,
} from "./classify.ts";
import type { OmhlFailure } from "./omhl-cli.ts";
import { guidelineDataWithDefaults } from "./guideline-defaults.ts";
import { computeCounts } from "./filter.ts";

function diagnosticExtensionItems(
  fileChecks: ReturnType<typeof scanChecks>,
  fileGuidelines: ReturnType<typeof scanGuidelines>,
  refusalCode: string,
  message: string,
): Item[] {
  const items: Item[] = [];
  for (const [id, f] of fileChecks) {
    items.push({
      id,
      type: "check",
      origin: "file",
      alignment: "provenance-unavailable",
      historyAvailable: true,
      fileValue: f.fileValue,
      dbValue: null,
      fileError: f.fileError,
      provenanceUnavailable: { refusalCode, message, issues: [] },
    });
  }
  for (const [id, f] of fileGuidelines) {
    items.push({
      id,
      type: "guideline",
      origin: "file",
      alignment: "provenance-unavailable",
      historyAvailable: true,
      fileValue: guidelineFileValueWithDefaults(f.fileValue),
      dbValue: null,
      fileError: f.fileError,
      provenanceUnavailable: { refusalCode, message, issues: [] },
    });
  }
  return items;
}

function provenanceFromFailure(f: OmhlFailure): ProvenanceBlock {
  if (f.ok === false && "global" in f && f.global) {
    return {
      refusalCode: f.refusalCode,
      message: f.message,
      issues: f.issues,
    };
  }
  return {
    refusalCode: f.ok === false ? f.refusalCode : "cli-invalid-output",
    message: f.ok === false ? f.message : "unknown",
    issues: [],
  };
}

function nodeToDbValue(
  raw: unknown,
  after: string[],
): Item["dbValue"] {
  const n = raw as Record<string, unknown>;
  const data = (n.data as Record<string, unknown>) ?? {};
  return { data, after };
}

function guidelineFileValueWithDefaults(
  fileValue: Item["fileValue"],
): Item["fileValue"] {
  if (!fileValue) return fileValue;
  return {
    ...fileValue,
    data: guidelineDataWithDefaults(fileValue.data as Record<string, unknown>),
  };
}

const DB_OWNED_GUIDELINE_KEYS = [
  "force",
  "transposition",
  "transposition_confirmed_by",
] as const;

function mergeGuidelineDbAxes(
  fileValue: Item["fileValue"],
  dbValue: Item["dbValue"],
): Item["fileValue"] {
  if (!fileValue || !dbValue) return fileValue;
  const data = { ...fileValue.data };
  for (const key of DB_OWNED_GUIDELINE_KEYS) {
    if (dbValue.data[key] !== undefined) {
      data[key] = dbValue.data[key];
    }
  }
  return { ...fileValue, data };
}

export async function buildStartupSnapshot(
  projectRoot: string,
  effectiveDbPath: string,
  omhlDataRoot: string,
  tenant: string,
  sqliteCtx: SqliteContext | null,
  precheckStatus: DbStatus,
): Promise<ServerSnapshot> {
  const fileChecks = scanChecks(projectRoot);
  const fileGuidelines = scanGuidelines(projectRoot);
  const { workflowStatus, nativeIds, workflowFileValue } = loadWorkflow(projectRoot);

  const items: Item[] = [];

  items.push({
    id: "workflow.toml",
    type: "workflow",
    origin: "file-only",
    alignment: "file-only",
    historyAvailable: false,
    fileValue: workflowFileValue,
    dbValue: null,
    workflowStatus,
  });

  for (const nid of nativeIds) {
    items.push({
      id: nid,
      type: "native",
      origin: "file-only",
      alignment: "file-only",
      historyAvailable: false,
      fileValue: { data: { id: nid }, after: [] },
      dbValue: null,
    });
  }

  if (precheckStatus !== "ok" || !sqliteCtx) {
    items.push(
      ...diagnosticExtensionItems(
        fileChecks,
        fileGuidelines,
        precheckStatus,
        precheckStatus,
      ),
    );
    const refusalMessage =
      precheckStatus === "ok" ? "" : String(precheckStatus);
    return {
      config: {
        items,
        counts: computeCounts(items),
        globalRefusal:
          refusalMessage === ""
            ? undefined
            : {
                refusalCode: precheckStatus,
                message: refusalMessage,
                issues: [],
              },
      },
      shownSeq: null,
      retainedCopy: null,
      graphProjection: emptyGraphProjection(),
      citationIndex: { edges: [], cacheKey: null },
    };
  }

  const copy = createDisposableCopy(
    sqliteCtx,
    projectRoot,
    effectiveDbPath,
    omhlDataRoot,
  );

  let dry: DryRun | null = null;
  let prov: ProvenanceBlock | null = null;
  let invalidPaths = new Set<string>();
  let listChecks: unknown[] = [];
  let listGuidelines: unknown[] = [];
  let copyCtx: SqliteContext | null = null;
  let shownSeq: number | null = null;
  let retainedCopy: ServerSnapshot["retainedCopy"] = null;

  if (!copy.ok) {
    prov = {
      refusalCode: "db-copy-failed",
      message: copy.message,
      issues: [],
    };
    items.push(
      ...diagnosticExtensionItems(
        fileChecks,
        fileGuidelines,
        "db-copy-failed",
        copy.message,
      ),
    );
    return {
      config: {
        items,
        counts: computeCounts(items),
        globalRefusal: {
          refusalCode: "db-copy-failed",
          message: copy.message,
          issues: [],
        },
      },
      shownSeq: null,
      retainedCopy: null,
      graphProjection: emptyGraphProjection(),
      citationIndex: { edges: [], cacheKey: null },
    };
  }

  retainedCopy = { tmpDir: copy.tmpDir, copyPath: copy.copyPath };
  try {
    copyCtx = openReadOnlyCopy(copy.copyPath, tenant);
  } catch (error) {
    cleanupCopy(copy.tmpDir, copy.copyPath);
    retainedCopy = null;
    return {
      config: {
        items,
        counts: computeCounts(items),
        globalRefusal: {
          refusalCode: "db-copy-failed",
          message: String(error),
          issues: [],
        },
      },
      shownSeq: null,
      retainedCopy: null,
      graphProjection: emptyGraphProjection(),
      citationIndex: { edges: [], cacheKey: null },
    };
  }
  shownSeq = readTenantMaxSeq(copyCtx);

  const dbNodes = readActiveDbNodes(copyCtx);
  attachAfterToDbValues(copyCtx, dbNodes);

  const lc = await listAllPages("check", projectRoot, copy.copyPath);
  const lg = await listAllPages("guideline", projectRoot, copy.copyPath);
  const dr = await loadDryRun(projectRoot, copy.copyPath);

  if (!lc.ok) {
    prov = provenanceFromFailure(lc);
  } else if (!lg.ok) {
    prov = provenanceFromFailure(lg);
  } else if (!dr.ok) {
    prov = provenanceFromFailure(dr);
    invalidPaths = invalidPathsFromIssues(prov.issues);
  } else {
    listChecks = lc.data as unknown[];
    listGuidelines = lg.data as unknown[];
    dry = dr.data as DryRun;
  }

  const listCheckMap = new Map<string, unknown>();
  for (const n of listChecks) {
    const id = (n as Record<string, unknown>).id;
    if (typeof id === "string" && id) listCheckMap.set(id, n);
  }
  const listGuideMap = new Map<string, unknown>();
  for (const n of listGuidelines) {
    const id = (n as Record<string, unknown>).id;
    if (typeof id === "string" && id) listGuideMap.set(id, n);
  }

  const fileIds = new Set([...fileChecks.keys(), ...fileGuidelines.keys()]);
  const dbIds = new Set([...dbNodes.keys()]);

  const allExtensionIds = new Set([...fileIds, ...dbIds, ...listCheckMap.keys(), ...listGuideMap.keys()]);
  for (const id of allExtensionIds) {
    if (!id.startsWith("checks.") && !id.startsWith("guidelines.")) continue;
    const isCheck = id.startsWith("checks.");
    const fc = isCheck ? fileChecks.get(id) : fileGuidelines.get(id);
    const cls = classifyExtension(
      id,
      fileIds,
      dbIds,
      dry,
      prov,
      invalidPaths,
    );

    let dbValue: Item["dbValue"] = null;
    const dbNode = dbNodes.get(id);
    if (!isCheck && listGuideMap.has(id)) {
      dbValue = nodeToDbValue(listGuideMap.get(id)!, []);
    } else if (dbNode?.dbValue) {
      const raw = dbNode.dbValue.data as Record<string, unknown>;
      dbValue = {
        data: isCheck ? raw : guidelineDataWithDefaults(raw),
        after: dbNode.dbValue.after,
      };
    } else if (listCheckMap.has(id)) {
      const n = listCheckMap.get(id)!;
      dbValue = nodeToDbValue(n, dbNode?.dbValue?.after ?? []);
    }

    let fileValue = isCheck
      ? (fc?.fileValue ?? null)
      : guidelineFileValueWithDefaults(fc?.fileValue ?? null);
    if (!isCheck) {
      fileValue = mergeGuidelineDbAxes(fileValue, dbValue);
    }
    const pushedFileValue =
      cls.alignment === "deleted-in-file" ? null : fileValue;
    items.push({
      id,
      type: isCheck ? "check" : "guideline",
      origin: cls.origin,
      alignment: cls.alignment,
      historyAvailable: true,
      fileValue: pushedFileValue,
      dbValue,
      provenanceUnavailable: cls.provenanceUnavailable,
      fileError: fc?.fileError,
    });
  }

  items.sort((a, b) => a.id.localeCompare(b.id));

  const graphProjection = buildGraphProjection(copyCtx, items, shownSeq);
  const structural = new Set<string>();
  for (const e of graphProjection.edges) {
    if (e.kind === "field" || (e.kind === "relation" && !e.retired)) {
      structural.add(`${e.from}\0${e.to}`);
      structural.add(`${e.to}\0${e.from}`);
    }
  }
  const configIds = items
    .filter(
      (i) =>
        i.type === "guideline" ||
        i.type === "check" ||
        i.type === "native",
    )
    .map((i) => i.id);
  const citationIndex = buildCitationIndex(copyCtx, configIds, structural);

  closeSqlite(copyCtx);
  copyCtx = null;

  return {
    config: {
      items,
      counts: computeCounts(items),
      globalRefusal: prov
        ? {
            refusalCode: prov.refusalCode,
            message: prov.message,
            issues: prov.issues,
          }
        : undefined,
    },
    shownSeq,
    retainedCopy,
    graphProjection,
    citationIndex,
  };
}
