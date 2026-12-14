import { panelHeaders, postAction } from "./api.ts";
import type {
  AgentSummary,
  ChangeRequestEvent,
  ChangeRequestFilePreview,
  LooseningClassification,
  PredictedImpact,
} from "./state/types-requests.ts";

export type ChangeRequestQueueRow = {
  id: string;
  status: string;
  latestEvent: ChangeRequestEvent;
  stalled: boolean;
};

export type PreviewChangeRequestResult = {
  stateVersion: number;
  requestId: string;
  files: ChangeRequestFilePreview[];
  impact: PredictedImpact;
  loosening: LooseningClassification;
};

function isErrorBody(
  body: unknown,
): body is { error: { code: string; message: string } } {
  return Boolean(
    body &&
      typeof body === "object" &&
      "error" in body &&
      (body as { error?: unknown }).error,
  );
}

export function configRelPathForId(id: string): string | null {
  if (id === "workflow.toml") return ".omhl/workflow.toml";
  const dot = id.indexOf(".");
  if (dot < 0) return null;
  const group = id.slice(0, dot);
  const rest = id.slice(dot + 1);
  if (group === "checks") return `.omhl/checks/${rest}.toml`;
  if (group === "guidelines") return `.omhl/guidelines/${rest}.toml`;
  return null;
}

function applyPromptHeuristic(
  baseContent: string,
  prompt: string,
  targetId: string,
): string {
  const lower = prompt.toLowerCase();
  let next = baseContent;
  if (
    targetId.startsWith("checks.") &&
    (lower.includes("bloqueio") ||
      lower.includes("blocking") ||
      lower.includes("afroux"))
  ) {
    next = next.replace(/blocking\s*=\s*true/g, "blocking = false");
  }
  if (
    targetId === "workflow.toml" &&
    (lower.includes("hook") || lower.includes("git"))
  ) {
    next = next.replace(/hooks\s*=\s*true/g, "hooks = false");
  }
  if (lower.includes("creation_gate") || lower.includes("creation gate")) {
    next = next.replace(/enabled\s*=\s*true/g, "enabled = false");
  }
  return next;
}

export async function fetchChangeRequestQueue(): Promise<{
  queuePath: string;
  requests: ChangeRequestQueueRow[];
} | null> {
  const res = await fetch("/api/change-requests", {
    headers: panelHeaders(),
  });
  if (!res.ok) return null;
  return (await res.json()) as {
    queuePath: string;
    requests: ChangeRequestQueueRow[];
  };
}

export async function summarizeItem(
  id: string,
): Promise<{ summary: AgentSummary } | { error: { code: string; message: string } }> {
  const body = await postAction("summarize_item", { id });
  if (isErrorBody(body)) return body;
  return body as { summary: AgentSummary };
}

export async function previewChangeRequest(input: {
  id: string;
  prompt: string;
  proposedFiles?: Record<string, string>;
}): Promise<PreviewChangeRequestResult | { error: { code: string; message: string } }> {
  const body = await postAction("preview_change_request", input);
  if (isErrorBody(body)) return body;
  return body as PreviewChangeRequestResult;
}

/** Until the server drafts files from the prompt, read baseline via preview then apply a narrow heuristic. */
export async function preparePreviewFromPrompt(
  id: string,
  prompt: string,
): Promise<PreviewChangeRequestResult | { error: { code: string; message: string } }> {
  const rel = configRelPathForId(id);
  if (!rel) {
    return previewChangeRequest({ id, prompt });
  }
  const baseline = await previewChangeRequest({ id, prompt });
  if ("error" in baseline) return baseline;
  const file = baseline.files[0];
  if (!file) return baseline;
  const drafted = applyPromptHeuristic(file.newContent, prompt, id);
  if (drafted === file.newContent) return baseline;
  return previewChangeRequest({
    id,
    prompt,
    proposedFiles: { [file.file]: drafted },
  });
}

export async function noteChangeRequest(
  requestId: string,
): Promise<
  | { requestId: string; status: string }
  | { error: { code: string; message: string } }
> {
  const body = await postAction("note_change_request", { requestId });
  if (isErrorBody(body)) return body;
  return body as { requestId: string; status: string };
}

export async function runChangeRequest(input: {
  requestId: string;
  confirmText?: string;
}): Promise<
  | { requestId: string; status: string; loadOutput?: string }
  | { error: { code: string; message: string } }
> {
  const body = await postAction("run_change_request", input);
  if (isErrorBody(body)) return body;
  return body as { requestId: string; status: string; loadOutput?: string };
}

export async function markStalledFailed(
  requestId: string,
): Promise<
  | { requestId: string; status: string }
  | { error: { code: string; message: string } }
> {
  const body = await postAction("mark_stalled_failed", { requestId });
  if (isErrorBody(body)) return body;
  return body as { requestId: string; status: string };
}

const QUEUE_POLL_MS = 2000;
const queueListeners = new Set<() => void>();
let queueCache: ChangeRequestQueueRow[] = [];
let queueJson = "";
let queuePollTimer: ReturnType<typeof setInterval> | undefined;

async function pollQueue(): Promise<void> {
  const data = await fetchChangeRequestQueue();
  if (!data) return;
  const nextJson = JSON.stringify(data.requests);
  if (nextJson === queueJson) return;
  queueJson = nextJson;
  queueCache = data.requests;
  queueListeners.forEach((listener) => listener());
}

function ensureQueuePolling(): void {
  if (queuePollTimer !== undefined) return;
  void pollQueue();
  queuePollTimer = setInterval(() => void pollQueue(), QUEUE_POLL_MS);
}

export function subscribeChangeRequestQueue(listener: () => void): () => void {
  ensureQueuePolling();
  queueListeners.add(listener);
  return () => {
    queueListeners.delete(listener);
    if (queueListeners.size === 0 && queuePollTimer !== undefined) {
      clearInterval(queuePollTimer);
      queuePollTimer = undefined;
    }
  };
}

export function getChangeRequestQueueSnapshot(): ChangeRequestQueueRow[] {
  return queueCache;
}

export async function refreshChangeRequestQueue(): Promise<ChangeRequestQueueRow[]> {
  await pollQueue();
  return queueCache;
}