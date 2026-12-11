import type { Item, PanelConfig, DbStatus } from "../../web/src/state/types.ts";
import {
  scanChecks,
  scanGuidelines,
  loadWorkflow,
} from "./scan-files.ts";
import {
  readActiveDbNodes,
  attachAfterToDbValues,
} from "./db-read.ts";
import type { SqliteContext } from "./sqlite.ts";
import { loadDryRun, listAllPages } from "./omhl-cli.ts";
import { createDisposableCopy, cleanupCopy } from "./db-copy.ts";
import {
  classifyExtension,
  invalidPathsFromIssues,
  type ProvenanceBlock,
  type DryRun,
} from "./classify.ts";
import type { OmhlFailure } from "./omhl-cli.ts";
import { guidelineDataWithDefaults } from "./guideline-defaults.ts";

export type RefreshResult = {
  config: PanelConfig;
  dbStatus: DbStatus;
};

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

export async function refreshConfig(
  projectRoot: string,
  effectiveDbPath: string,
  omhlDataRoot: string,
  tenant: string,
  sqliteCtx: SqliteContext | null,
  precheckStatus: DbStatus,
): Promise<RefreshResult> {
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
        provenanceUnavailable: {
          refusalCode: precheckStatus,
          message: precheckStatus,
          issues: [],
        },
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
        provenanceUnavailable: {
          refusalCode: precheckStatus,
          message: precheckStatus,
          issues: [],
        },
      });
    }
    return { config: withCounts(items), dbStatus: precheckStatus };
  }

  const dbNodes = readActiveDbNodes(sqliteCtx);
  attachAfterToDbValues(sqliteCtx, dbNodes);

  let dry: DryRun | null = null;
  let prov: ProvenanceBlock | null = null;
  let invalidPaths = new Set<string>();
  let listChecks: unknown[] = [];
  let listGuidelines: unknown[] = [];

  const copy = createDisposableCopy(
    sqliteCtx,
    projectRoot,
    effectiveDbPath,
    omhlDataRoot,
  );

  try {
    if (!copy.ok) {
      prov = {
        refusalCode: "db-copy-failed",
        message: copy.message,
        issues: [],
      };
    } else {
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
    }
  } finally {
    if (copy.ok) {
      cleanupCopy(copy.tmpDir, copy.copyPath);
    }
  }

  if (!prov && dry) {
    /* ok path */
  }

  const listCheckMap = new Map<string, unknown>();
  for (const n of listChecks) {
    const id = String((n as Record<string, unknown>).id ?? "");
    if (id) listCheckMap.set(id, n);
  }
  const listGuideMap = new Map<string, unknown>();
  for (const n of listGuidelines) {
    const id = String((n as Record<string, unknown>).id ?? "");
    if (id) listGuideMap.set(id, n);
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
    } else if (listGuideMap.has(id)) {
      dbValue = nodeToDbValue(listGuideMap.get(id)!, []);
    }

    let fileValue = isCheck
      ? (fc?.fileValue ?? null)
      : guidelineFileValueWithDefaults(fc?.fileValue ?? null);
    if (!isCheck) {
      fileValue = mergeGuidelineDbAxes(fileValue, dbValue);
    }
    if (cls.alignment === "deleted-in-file") {
      items.push({
        id,
        type: isCheck ? "check" : "guideline",
        origin: cls.origin,
        alignment: cls.alignment,
        historyAvailable: true,
        fileValue: null,
        dbValue,
        provenanceUnavailable: cls.provenanceUnavailable,
        fileError: fc?.fileError,
      });
      continue;
    }

    items.push({
      id,
      type: isCheck ? "check" : "guideline",
      origin: cls.origin,
      alignment: cls.alignment,
      historyAvailable: true,
      fileValue,
      dbValue,
      provenanceUnavailable: cls.provenanceUnavailable,
      fileError: fc?.fileError,
    });
  }

  items.sort((a, b) => a.id.localeCompare(b.id));
  return { config: withCounts(items), dbStatus: "ok" };
}

function withCounts(items: Item[]): PanelConfig {
  const misaligned = new Set([
    "not-loaded",
    "deleted-in-file",
    "invalid-file",
  ]);
  let aligned = 0;
  let mis = 0;
  let prov = 0;
  for (const it of items) {
    if (it.alignment === "aligned" || it.alignment === "file-only" || it.alignment === "db-only" || it.alignment === "skipped-retired") {
      aligned++;
    }
    if (misaligned.has(it.alignment)) mis++;
    if (it.alignment === "provenance-unavailable") prov++;
  }
  return {
    items,
    counts: {
      total: items.length,
      aligned,
      misaligned: mis,
      provenanceUnavailable: prov,
    },
  };
}