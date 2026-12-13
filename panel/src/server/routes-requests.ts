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
import { generateItemSummaryText } from "./llm-providers.ts";
import { classifyLoosening } from "./loosening.ts";
import { computePredictedImpact } from "./predicted-impact.ts";
import type { ResolvedPaths } from "./resolve.ts";
import { loadWorkflow } from "./scan-files.ts";
import type { ChangeRequestFilePreview } from "../../web/src/state/types-requests.ts";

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

function requestsNotReady(
  detail: string,
): { error: { code: string; message: string } } {
  return {
    error: {
      code: "not-implemented",
      message: `Change-request routes are not implemented yet (${detail})`,
    },
  };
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
      diff: [{ path: file, op: "replace", before, after: newContent }],
      newHash: sha256Hex(newContent),
      newContent,
    });
  }
  return previews;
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

  if (!isConfigRecordId(id) && !findItemInAdoptedSnapshot(runtime, id)) {
    return invalidTarget(`Target is not a configuration record: ${id}`);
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
    const rel = configRelPathForId(id);
    if (!rel) {
      return invalidTarget(`No config file mapping for id: ${id}`);
    }
    const fullPath = path.join(paths.projectRoot, rel);
    proposed = { [rel]: fs.readFileSync(fullPath, "utf8") };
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

  const refusal = await refuseNotInSnapshot(runtime, id);
  if (refusal && !isConfigRecordId(id)) return refusal;

  const files = buildPreviewsFromProposed(paths.projectRoot, proposed);
  const impact = computePredictedImpact({
    projectRoot: paths.projectRoot,
    sqliteCtx: runtime.sqliteCtx,
    files,
  });
  const loosening = await classifyLoosening({
    projectRoot: paths.projectRoot,
    effectiveDbPath: paths.effectiveDbPath,
    omhlDataRoot: paths.omhlDataRoot,
    files,
    impact,
    sqliteCtx: runtime.sqliteCtx,
  });

  return {
    stateVersion: runtime.state.version,
    requestId: randomUUID(),
    files,
    impact,
    loosening,
  };
}

export async function dispatchRequestAction(
  runtime: PanelRuntime,
  name: string,
  _actor: Actor,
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
      return { result: await handlePreviewChangeRequest(runtime, params) };
    default:
      return { result: requestsNotReady(name) };
  }
}

function sendJson(res: http.ServerResponse, status: number, body: unknown): void {
  res.writeHead(status, { "Content-Type": "application/json" });
  res.end(JSON.stringify(body));
}

export function handleRequestHttp(
  _req: http.IncomingMessage,
  res: http.ServerResponse,
  _ctx: AppContext,
  pathname: string,
  method: string,
): boolean {
  if (method === "GET" && pathname.startsWith("/api/change-requests")) {
    sendJson(res, 501, requestsNotReady(pathname));
    return true;
  }
  return false;
}