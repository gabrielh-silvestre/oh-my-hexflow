import { randomUUID } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import type http from "node:http";
import type { AppContext } from "./app-context.ts";
import { configRelPathForId } from "./classify.ts";
import {
  buildConfigReading,
  enrichItemReading,
  getCachedAgentSummary,
  loadNativeRenderContext,
  putCachedAgentSummary,
  readLatestNodeSeq,
  sha256Hex,
  sourceVersionForItem,
} from "./config-reading.ts";
import type { Actor, DispatchResult, PanelRuntime } from "./dispatcher.ts";
import {
  findItemInAdoptedSnapshot,
  refuseNotInSnapshot,
} from "./dispatcher.ts";
import { configForFilter } from "./filter.ts";
import { generateItemSummaryText, draftChangeRequestFiles } from "./llm-providers.ts";
import { classifyLoosening } from "./loosening.ts";
import { computePredictedImpact } from "./predicted-impact.ts";
import type { ResolvedPaths } from "./resolve.ts";
import { loadWorkflow } from "./scan-files.ts";
import { readPanelWindowHeader } from "./window-request.ts";
import { allQuery } from "./sqlite.ts";
import type {
  ChangeRequestFilePreview,
  LooseningClassification,
  PredictedImpact,
} from "../../web/src/state/types-requests.ts";
import {
  changeRequestsQueuePath,
  resolveChangeRequestQueuePath,
  listQueueSummary,
  markStalledFailed,
  noteChangeRequest,
  runChangeRequest,
  storePendingPreview,
  listPendingPreviewsForWindow,
} from "./change-requests.ts";

const REQUEST_ACTIONS = new Set([
  "summarize_item",
  "preview_change_request",
  "note_change_request",
  "run_change_request",
  "mark_stalled_failed",
]);

export function isRequestAction(name: string): boolean {
  return REQUEST_ACTIONS.has(name);
}

function pathsFromRuntime(runtime: PanelRuntime): ResolvedPaths | null {
  if ("paths" in runtime && runtime.paths) {
    return runtime.paths as ResolvedPaths;
  }
  return null;
}

function invalidInput(message: string, details?: unknown) {
  return {
    error: { code: "invalid-input", message, details },
  };
}

function invalidTarget(message: string) {
  return {
    error: { code: "invalid-target", message },
  };
}

function bumpPanelState(runtime: PanelRuntime, actor: Actor): void {
  runtime.state = {
    ...runtime.state,
    version: runtime.state.version + 1,
    lastActor: actor,
    updatedAt: new Date().toISOString(),
  };
  if (typeof runtime.broadcast === "function") {
    runtime.broadcast(
      runtime.state,
      configForFilter(runtime.fullConfig, runtime.state.filter),
    );
  }
}

async function refuseMissingConfigItem(
  runtime: PanelRuntime,
  id: string,
): Promise<{ error: { code: string; message: string; details?: unknown } } | null> {
  if (findItemInAdoptedSnapshot(runtime, id)) return null;
  const scoped = await refuseNotInSnapshot(runtime, id);
  if (scoped && "error" in scoped) {
    return scoped as { error: { code: string; message: string; details?: unknown } };
  }
  return {
    error: {
      code: "not-in-snapshot",
      message: `Item not in snapshot: ${id}`,
      details: { id, pendingRecords: null },
    },
  };
}

function isConfigRelativePath(file: string): boolean {
  return (
    file.startsWith(".omhl/") &&
    !file.includes("..") &&
    !path.isAbsolute(file)
  );
}

function isConfigRecordId(id: string): boolean {
  return (
    id === "workflow.toml" ||
    id.startsWith("checks.") ||
    id.startsWith("guidelines.")
  );
}

const NEW_ITEM_ID_RE = /^(guidelines|checks)\.([a-z0-9]+(-[a-z0-9]+)*)$/;

function newItemTargetFiles(id: string): string[] | null {
  const match = id.match(NEW_ITEM_ID_RE);
  if (!match) return null;
  const group = match[1]!;
  const name = match[2]!;
  if (name.length > 60) return null;
  if (group === "guidelines") {
    return [`.omhl/guidelines/${name}.toml`];
  }
  return [`.omhl/checks/${name}.toml`, `.omhl/checks/${name}.md`];
}

function existingItemTargetFiles(id: string): string[] {
  const main = configRelPathForId(id);
  if (!main) return [];
  // A check is defined by its .toml and described by its .md; both are previewed.
  if (id.startsWith("checks.") && main.endsWith(".toml")) {
    return [main, main.replace(/\.toml$/, ".md")];
  }
  return [main];
}

function itemExistsInLiveDb(runtime: PanelRuntime, id: string): boolean {
  const ctx = runtime.sqliteCtx;
  if (!ctx) return false;
  const rows = allQuery<{ c: number }>(
    ctx,
    `SELECT COUNT(*) AS c FROM records WHERE tenant = ? AND lineage_kind = 'node' AND lineage_key = ?`,
    [ctx.tenant, id],
  );
  return (rows[0]?.c ?? 0) > 0;
}

function anyTargetFileExists(projectRoot: string, relFiles: string[]): boolean {
  return relFiles.some((rel) => fs.existsSync(path.join(projectRoot, rel)));
}

function buildPreviewsFromProposed(
  projectRoot: string,
  proposed: Record<string, string>,
): ChangeRequestFilePreview[] {
  const previews: ChangeRequestFilePreview[] = [];
  for (const [file, newContent] of Object.entries(proposed)) {
    const fullPath = path.join(projectRoot, file);
    const before = fs.existsSync(fullPath)
      ? fs.readFileSync(fullPath, "utf8")
      : "";
    previews.push({
      file,
      baseHash: sha256Hex(before),
      diff:
        before === newContent
          ? []
          : [{ path: file, op: "replace", before, after: newContent }],
      newHash: sha256Hex(newContent),
      newContent,
    });
  }
  return previews;
}

function queuePathForRuntime(runtime: PanelRuntime): string {
  const paths = pathsFromRuntime(runtime);
  if (!paths) {
    throw new Error("Panel paths unavailable");
  }
  try {
    return changeRequestsQueuePath();
  } catch {
    return resolveChangeRequestQueuePath(paths.tenant);
  }
}

async function handleSummarizeItem(
  runtime: PanelRuntime,
  params: Record<string, unknown>,
): Promise<Record<string, unknown> | { error: { code: string; message: string; details?: unknown } }> {
  const id = params.id;
  if (typeof id !== "string" || id.trim() === "") {
    return invalidInput("summarize_item requires id");
  }
  const refusal = await refuseMissingConfigItem(runtime, id);
  if (refusal) return refusal;
  const item = findItemInAdoptedSnapshot(runtime, id)!;

  const paths = pathsFromRuntime(runtime);
  if (!paths) {
    return invalidInput("Panel paths unavailable for summarize_item");
  }

  const configItem = item as { reading?: ReturnType<typeof buildConfigReading> };
  let reading = configItem.reading;
  if (!reading) {
    const { nativeIds } = loadWorkflow(paths.projectRoot);
    const copyPath = runtime.snapshot?.retainedCopy?.copyPath ?? null;
    const render = copyPath
      ? await loadNativeRenderContext(paths.projectRoot, copyPath)
      : { renderText: null, refusalCode: null, refusalMessage: null };
    reading = enrichItemReading(item, paths.projectRoot, render, nativeIds);
  }

  const live = runtime.sqliteCtx;
  let nativeBlockSha: string | null = null;
  if (item.type === "native" && reading.description) {
    nativeBlockSha = sha256Hex(reading.description);
  }
  const dbSeq =
    live && item.type !== "native" && item.type !== "workflow"
      ? readLatestNodeSeq(live, id)
      : null;
  const sourceVersion = sourceVersionForItem(item, {
    dbSeq,
    nativeBlockSha256: nativeBlockSha,
  });
  if (!sourceVersion) {
    return invalidInput("Could not compute source version for item");
  }

  const cached = getCachedAgentSummary(id, sourceVersion);
  if (cached) {
    return {
      stateVersion: runtime.state.version,
      summary: cached,
    };
  }

  const sourceText = reading.description || reading.nativeReason || id;
  const text = await generateItemSummaryText(sourceText, id);
  const summary = {
    id,
    sourceVersion,
    text,
    generatedAt: new Date().toISOString(),
  };
  putCachedAgentSummary(summary);
  return {
    stateVersion: runtime.state.version,
    summary,
  };
}

async function handlePreviewChangeRequest(
  runtime: PanelRuntime,
  actor: Actor,
  params: Record<string, unknown>,
): Promise<Record<string, unknown> | { error: { code: string; message: string; details?: unknown } }> {
  const id = params.id;
  const prompt = params.prompt;
  if (typeof id !== "string" || id.trim() === "") {
    return invalidInput("preview_change_request requires id");
  }
  if (typeof prompt !== "string") {
    return invalidInput("preview_change_request requires prompt");
  }

  const paths = pathsFromRuntime(runtime);
  if (!paths) {
    return invalidInput("Panel paths unavailable for preview_change_request");
  }

  const inSnapshot = Boolean(findItemInAdoptedSnapshot(runtime, id));
  let isNewItem = false;
  let newFiles: string[] | null = null;

  if (inSnapshot) {
    if (!isConfigRecordId(id)) {
      return invalidTarget(`Target is not a configuration record: ${id}`);
    }
  } else if (id !== "workflow.toml") {
    newFiles = newItemTargetFiles(id);
    if (!newFiles) {
      return invalidTarget(`Target is not a configuration record: ${id}`);
    }
    if (
      itemExistsInLiveDb(runtime, id) ||
      anyTargetFileExists(paths.projectRoot, newFiles)
    ) {
      return invalidTarget(`Target already exists outside adopted snapshot: ${id}`);
    }
    isNewItem = true;
  }

  const proposedRaw = params.proposedFiles;
  let proposed: Record<string, string> = {};
  if (proposedRaw !== undefined) {
    if (
      typeof proposedRaw !== "object" ||
      proposedRaw === null ||
      Array.isArray(proposedRaw)
    ) {
      return invalidInput("proposedFiles must be an object");
    }
    for (const [key, val] of Object.entries(proposedRaw)) {
      if (typeof val !== "string") {
        return invalidInput("proposedFiles values must be strings");
      }
      if (!isConfigRelativePath(key)) {
        return invalidTarget(`Non-config file: ${key}`);
      }
      proposed[key] = val;
    }
  } else {
    const targetFiles = isNewItem
      ? newFiles!
      : existingItemTargetFiles(id);
    if (targetFiles.length === 0) {
      return invalidTarget(`No config file mapping for id: ${id}`);
    }
    const targets = targetFiles.map((file) => {
      const fullPath = path.join(paths.projectRoot, file);
      const exists = fs.existsSync(fullPath);
      const currentContent = exists ? fs.readFileSync(fullPath, "utf8") : "";
      return { file, currentContent, exists };
    });
    const drafted = await draftChangeRequestFiles({
      targetId: id,
      prompt,
      targets: targets.map(({ file, currentContent }) => ({ file, currentContent })),
    });
    for (const t of targets) {
      if (t.file in drafted) {
        proposed[t.file] = drafted[t.file]!;
      } else if (t.exists) {
        proposed[t.file] = t.currentContent;
      } else if (!isNewItem) {
        // An existing check without a description file keeps a one-file preview.
        continue;
      } else {
        return {
          error: {
            code: "draft-incomplete",
            message: `Draft does not cover new file: ${t.file}`,
          },
        };
      }
    }
  }

  if (Object.keys(proposed).length === 0) {
    return invalidTarget("No config files in preview");
  }

  const expected = configRelPathForId(id);
  if (expected && !(expected in proposed)) {
    const onlyKeys = Object.keys(proposed);
    if (onlyKeys.length === 1 && !onlyKeys[0]!.startsWith(".omhl/")) {
      return invalidTarget(`Target file not under .omhl/: ${onlyKeys[0]}`);
    }
  }

  for (const file of Object.keys(proposed)) {
    if (!isConfigRelativePath(file)) {
      return invalidTarget(`Non-config file: ${file}`);
    }
  }

  const files = buildPreviewsFromProposed(paths.projectRoot, proposed);
  const impact: PredictedImpact = isNewItem
    ? {
        effects: files.map((file) => ({
          path: file.file,
          scope: "defined-effect",
          rule: "item.created",
          detail: `Criar ${file.file}`,
        })),
        openWorkItems: "undetermined",
      }
    : computePredictedImpact({
        projectRoot: paths.projectRoot,
        sqliteCtx: runtime.sqliteCtx,
        files,
      });
  const loosening: LooseningClassification = isNewItem
    ? {
        branch: "non-loosening",
        requiresOwnerOverride: false,
        runEnabled: true,
      }
    : await classifyLoosening({
        projectRoot: paths.projectRoot,
        effectiveDbPath: paths.effectiveDbPath,
        omhlDataRoot: paths.omhlDataRoot,
        files,
        impact,
        sqliteCtx: null,
      });

  const requestId = randomUUID();
  storePendingPreview({
    requestId,
    targetId: id,
    files,
    impact,
    loosening,
    windowId: (runtime as { windowId?: string }).windowId,
  });
  bumpPanelState(runtime, actor);

  return {
    stateVersion: runtime.state.version,
    requestId,
    files,
    impact,
    loosening,
  };
}

async function handleNoteChangeRequest(
  runtime: PanelRuntime,
  actor: Actor,
  params: Record<string, unknown>,
): Promise<Record<string, unknown> | { error: { code: string; message: string } }> {
  const requestId = params.requestId;
  if (typeof requestId !== "string" || requestId.trim() === "") {
    return invalidInput("note_change_request requires requestId");
  }
  const queuePath = queuePathForRuntime(runtime);
  const noted = await noteChangeRequest(queuePath, actor, requestId);
  if (!noted.ok) {
    return { error: { code: noted.code, message: noted.message } };
  }
  bumpPanelState(runtime, actor);
  return {
    stateVersion: runtime.state.version,
    requestId,
    status: "created",
  };
}

async function handleRunChangeRequest(
  runtime: PanelRuntime,
  actor: Actor,
  params: Record<string, unknown>,
): Promise<Record<string, unknown> | { error: { code: string; message: string } }> {
  const requestId = params.requestId;
  if (typeof requestId !== "string" || requestId.trim() === "") {
    return invalidInput("run_change_request requires requestId");
  }
  const confirmText =
    params.confirmText === undefined
      ? undefined
      : String(params.confirmText);
  const paths = pathsFromRuntime(runtime);
  if (!paths) {
    return invalidInput("Panel paths unavailable for run_change_request");
  }
  const queuePath = queuePathForRuntime(runtime);
  const ran = await runChangeRequest({
    queuePath,
    projectRoot: paths.projectRoot,
    effectiveDbPath: paths.effectiveDbPath,
    omhlDataRoot: paths.omhlDataRoot,
    sqliteCtx: runtime.sqliteCtx,
    requestId,
    actor,
    confirmText,
  });
  if (!ran.ok) {
    return { error: { code: ran.code, message: ran.message } };
  }
  bumpPanelState(runtime, actor);
  return {
    stateVersion: runtime.state.version,
    requestId,
    status: "applied",
    loadOutput: ran.loadOutput,
  };
}

async function handleMarkStalledFailed(
  runtime: PanelRuntime,
  actor: Actor,
  params: Record<string, unknown>,
): Promise<Record<string, unknown> | { error: { code: string; message: string } }> {
  const requestId = params.requestId;
  if (typeof requestId !== "string" || requestId.trim() === "") {
    return invalidInput("mark_stalled_failed requires requestId");
  }
  const paths = pathsFromRuntime(runtime);
  if (!paths) {
    return invalidInput("Panel paths unavailable for mark_stalled_failed");
  }
  const queuePath = queuePathForRuntime(runtime);
  const marked = markStalledFailed(
    queuePath,
    paths.projectRoot,
    actor,
    requestId,
  );
  if (!marked.ok) {
    return { error: { code: marked.code, message: marked.message } };
  }
  bumpPanelState(runtime, actor);
  return {
    stateVersion: runtime.state.version,
    requestId,
    status: "failed",
    recoveryHashes: marked.recoveryHashes,
  };
}

export async function dispatchRequestAction(
  runtime: PanelRuntime,
  name: string,
  actor: Actor,
  params: Record<string, unknown>,
): Promise<DispatchResult> {
  if (!isRequestAction(name)) {
    return {
      result: {
        error: { code: "unknown-action", message: `Unknown action: ${name}` },
      },
    };
  }

  switch (name) {
    case "summarize_item":
      return { result: await handleSummarizeItem(runtime, params) };
    case "preview_change_request":
      return { result: await handlePreviewChangeRequest(runtime, actor, params) };
    case "note_change_request":
      return { result: await handleNoteChangeRequest(runtime, actor, params) };
    case "run_change_request":
      return { result: await handleRunChangeRequest(runtime, actor, params) };
    case "mark_stalled_failed":
      return { result: await handleMarkStalledFailed(runtime, actor, params) };
    default:
      return {
        result: {
          error: { code: "unknown-action", message: `Unknown action: ${name}` },
        },
      };
  }
}

function sendJson(res: http.ServerResponse, status: number, body: unknown): void {
  res.writeHead(status, { "Content-Type": "application/json" });
  res.end(JSON.stringify(body));
}

export function handleRequestHttp(
  req: http.IncomingMessage,
  res: http.ServerResponse,
  ctx: AppContext,
  pathname: string,
  method: string,
): boolean {
  if (method === "GET" && pathname === "/api/change-requests") {
    const queuePath = resolveChangeRequestQueuePath(ctx.paths.tenant);
    const header = readPanelWindowHeader(req);
    const windowId = header.ok ? header.value : null;
    sendJson(res, 200, {
      queuePath,
      requests: listQueueSummary(queuePath),
      previews: windowId ? listPendingPreviewsForWindow(windowId) : [],
    });
    return true;
  }
  return false;
}

export function installRequestInfrastructure(tenant: string): string {
  return resolveChangeRequestQueuePath(tenant);
}