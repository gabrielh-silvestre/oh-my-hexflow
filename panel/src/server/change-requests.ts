import fs from "node:fs";
import path from "node:path";
import { openSync, closeSync, writeSync, unlinkSync } from "node:fs";
import { setTimeout as delay } from "node:timers/promises";
import { startupError } from "./log.ts";
import { sha256Hex } from "./config-reading.ts";
import { loadDryRun, runOmhlJson, type OmhlFailure } from "./omhl-cli.ts";
import { classifyLoosening, validateLooseningConfirmation } from "./loosening.ts";
import type {
  ChangeRequestEvent,
  ChangeRequestFilePreview,
  LooseningClassification,
  PredictedImpact,
} from "../../web/src/state/types-requests.ts";

export type PendingChangePreview = {
  requestId: string;
  targetId: string;
  files: ChangeRequestFilePreview[];
  impact: PredictedImpact;
  loosening: LooseningClassification;
  windowId?: string;
};

let installedPath: string | null = null;
const pendingPreviews = new Map<string, PendingChangePreview>();

export function storePendingPreview(preview: PendingChangePreview): void {
  pendingPreviews.set(preview.requestId, preview);
}

export function getPendingPreview(requestId: string): PendingChangePreview | undefined {
  return pendingPreviews.get(requestId);
}

export function listPendingPreviewsForWindow(
  windowId: string,
): Omit<PendingChangePreview, "windowId">[] {
  const out: Omit<PendingChangePreview, "windowId">[] = [];
  for (const p of pendingPreviews.values()) {
    if (p.windowId !== windowId) continue;
    out.push({
      requestId: p.requestId,
      targetId: p.targetId,
      files: p.files,
      impact: p.impact,
      loosening: p.loosening,
    });
  }
  return out;
}

export function deletePendingPreview(requestId: string): void {
  pendingPreviews.delete(requestId);
}

export function assertChangeRequestStateHome(): void {
  const xdg = process.env.XDG_STATE_HOME;
  if (xdg !== undefined && xdg !== "" && !path.isAbsolute(xdg)) {
    startupError(
      "invalid-state-home",
      "XDG_STATE_HOME must be an absolute path when set",
    );
  }
}

export function queueDirForTenant(tenant: string): string {
  const base =
    process.env.XDG_STATE_HOME && path.isAbsolute(process.env.XDG_STATE_HOME)
      ? process.env.XDG_STATE_HOME
      : path.join(process.env.HOME ?? "", ".local", "state");
  return path.join(base, "omhl-panel", tenant);
}

export function resolveChangeRequestQueuePath(tenant: string): string {
  assertChangeRequestStateHome();
  const queuePath = path.join(queueDirForTenant(tenant), "change-requests.jsonl");
  installedPath = queuePath;
  return queuePath;
}

function ensureQueueStorage(queuePath: string): void {
  const dir = path.dirname(queuePath);
  fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
  try {
    fs.chmodSync(dir, 0o700);
  } catch {
    /* ignore */
  }
  if (!fs.existsSync(queuePath)) {
    fs.writeFileSync(queuePath, "", { mode: 0o600 });
  }
  try {
    fs.chmodSync(queuePath, 0o600);
  } catch {
    /* ignore */
  }
}

export function changeRequestsQueuePath(): string {
  if (!installedPath) {
    throw new Error("Change request queue not installed");
  }
  return installedPath;
}

function lockPathForQueue(queuePath: string): string {
  return path.join(path.dirname(queuePath), "change-requests.lock");
}

function isPidAlive(pid: number): boolean {
  if (!Number.isFinite(pid) || pid <= 0) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

function readAllEvents(queuePath: string): ChangeRequestEvent[] {
  if (!fs.existsSync(queuePath)) return [];
  const text = fs.readFileSync(queuePath, "utf8").trim();
  if (!text) return [];
  const events: ChangeRequestEvent[] = [];
  for (const line of text.split("\n")) {
    if (!line.trim()) continue;
    events.push(JSON.parse(line) as ChangeRequestEvent);
  }
  return events;
}

function latestByRequestId(events: ChangeRequestEvent[]): Map<string, ChangeRequestEvent> {
  const map = new Map<string, ChangeRequestEvent>();
  for (const ev of events) {
    const prev = map.get(ev.id);
    if (!prev || ev.seq > prev.seq) {
      map.set(ev.id, ev);
    }
  }
  return map;
}

function nextSeq(events: ChangeRequestEvent[]): number {
  let max = 0;
  for (const ev of events) {
    if (ev.seq > max) max = ev.seq;
  }
  return max + 1;
}

function appendEvent(queuePath: string, event: ChangeRequestEvent): void {
  ensureQueueStorage(queuePath);
  fs.appendFileSync(queuePath, `${JSON.stringify(event)}\n`, { mode: 0o600 });
}

async function acquireGlobalLock(queuePath: string): Promise<number> {
  ensureQueueStorage(queuePath);
  const lockPath = lockPathForQueue(queuePath);
  for (;;) {
    try {
      const fd = openSync(lockPath, "wx");
      writeSync(fd, String(process.pid));
      return fd;
    } catch (e) {
      const err = e as NodeJS.ErrnoException;
      if (err.code !== "EEXIST") throw e;
      try {
        const owner = Number(fs.readFileSync(lockPath, "utf8").trim());
        if (!isPidAlive(owner)) {
          try {
            unlinkSync(lockPath);
          } catch {
            /* ignore */
          }
          continue;
        }
      } catch {
        try {
          unlinkSync(lockPath);
        } catch {
          /* ignore */
        }
        continue;
      }
      await delay(20);
    }
  }
}

function releaseGlobalLock(queuePath: string, fd: number): void {
  closeSync(fd);
  try {
    unlinkSync(lockPathForQueue(queuePath));
  } catch {
    /* ignore */
  }
}

export function appendCreatedPreview(
  queuePath: string,
  actor: string,
  preview: PendingChangePreview,
): void {
  const events = readAllEvents(queuePath);
  appendEvent(queuePath, {
    id: preview.requestId,
    seq: nextSeq(events),
    at: new Date().toISOString(),
    event: "created",
    actor,
    targetId: preview.targetId,
    files: preview.files,
    impact: preview.impact,
    loosening: preview.loosening,
  });
}

export function listQueueSummary(queuePath: string): Array<{
  id: string;
  status: string;
  latestEvent: ChangeRequestEvent;
  stalled: boolean;
}> {
  const latest = latestByRequestId(readAllEvents(queuePath));
  const lockPath = lockPathForQueue(queuePath);
  let lockOwner: number | null = null;
  if (fs.existsSync(lockPath)) {
    const raw = Number(fs.readFileSync(lockPath, "utf8").trim());
    if (isPidAlive(raw)) lockOwner = raw;
  }
  const rows: Array<{
    id: string;
    status: string;
    latestEvent: ChangeRequestEvent;
    stalled: boolean;
  }> = [];
  for (const [id, latestEvent] of latest) {
    const stalled =
      latestEvent.event === "applying" &&
      (lockOwner === null || !isPidAlive(lockOwner));
    rows.push({
      id,
      status: latestEvent.event,
      latestEvent,
      stalled,
    });
  }
  rows.sort((a, b) => a.latestEvent.seq - b.latestEvent.seq);
  return rows;
}

function readFileHash(projectRoot: string, rel: string): string {
  const full = path.join(projectRoot, rel.replace(/^\.\//, ""));
  const body = fs.existsSync(full) ? fs.readFileSync(full, "utf8") : "";
  return sha256Hex(body);
}

function configIdForRelativePath(rel: string): string | null {
  const normalized = rel.replace(/^\.\//, "");
  const check = normalized.match(/^\.omhl\/checks\/([^/]+)\.toml$/);
  if (check) return `checks.${check[1]}`;
  const guideline = normalized.match(/^\.omhl\/guidelines\/([^/]+)\.toml$/);
  if (guideline) return `guidelines.${guideline[1]}`;
  if (normalized === ".omhl/workflow.toml") return "workflow";
  return null;
}

function allowedRecordIdsForRequest(
  files: ChangeRequestFilePreview[],
  targetId?: string,
): Set<string> {
  const ids = new Set<string>();
  if (targetId) ids.add(targetId);
  for (const file of files) {
    const id = configIdForRelativePath(file.file);
    if (id) ids.add(id);
  }
  return ids;
}

function dryRunHasUnrelatedPending(
  data: Record<string, unknown>,
  allowedIds: Set<string>,
): boolean {
  for (const key of ["created", "revised"] as const) {
    const arr = data[key];
    if (!Array.isArray(arr)) continue;
    for (const entry of arr) {
      if (typeof entry === "string" && !allowedIds.has(entry)) return true;
    }
  }
  return false;
}

function backupDirForRequest(queuePath: string, requestId: string): string {
  return path.join(path.dirname(queuePath), "backups", requestId);
}

function restoreBackups(
  projectRoot: string,
  backupDir: string,
  files: ChangeRequestFilePreview[],
): void {
  for (const file of files) {
    const rel = file.file.replace(/^\.\//, "");
    const src = path.join(backupDir, `${rel}.bak`);
    const dest = path.join(projectRoot, rel);
    if (fs.existsSync(src)) {
      fs.mkdirSync(path.dirname(dest), { recursive: true });
      fs.copyFileSync(src, dest);
    }
  }
}

function writeBackups(
  projectRoot: string,
  backupDir: string,
  files: ChangeRequestFilePreview[],
): void {
  fs.mkdirSync(backupDir, { recursive: true });
  for (const file of files) {
    const rel = file.file.replace(/^\.\//, "");
    const src = path.join(projectRoot, rel);
    const dest = path.join(backupDir, `${rel}.bak`);
    fs.mkdirSync(path.dirname(dest), { recursive: true });
    if (fs.existsSync(src)) {
      fs.copyFileSync(src, dest);
    } else {
      fs.writeFileSync(dest, "", "utf8");
    }
  }
}

function atomicWriteFile(fullPath: string, content: string): void {
  const dir = path.dirname(fullPath);
  fs.mkdirSync(dir, { recursive: true });
  const tmp = path.join(dir, `.${path.basename(fullPath)}.${process.pid}.tmp`);
  fs.writeFileSync(tmp, content, "utf8");
  fs.renameSync(tmp, fullPath);
}

function applyFileWrites(
  projectRoot: string,
  backupDir: string,
  files: ChangeRequestFilePreview[],
): void {
  const written: ChangeRequestFilePreview[] = [];
  try {
    for (const file of files) {
      const rel = file.file.replace(/^\.\//, "");
      if (sha256Hex(file.newContent) !== file.newHash) {
        throw new Error("needs-new-preview");
      }
      atomicWriteFile(path.join(projectRoot, rel), file.newContent);
      written.push(file);
    }
  } catch (e) {
    restoreBackups(projectRoot, backupDir, written);
    throw e;
  }
}

export function recoveryHashesForFiles(
  projectRoot: string,
  files: ChangeRequestFilePreview[],
): Array<{ file: string; match: "base" | "new" | "neither" }> {
  return files.map((file) => {
    const rel = file.file.replace(/^\.\//, "");
    const current = readFileHash(projectRoot, rel);
    if (current === file.baseHash) return { file: file.file, match: "base" as const };
    if (current === file.newHash) return { file: file.file, match: "new" as const };
    return { file: file.file, match: "neither" as const };
  });
}

function failureMessage(code: string): string {
  switch (code) {
    case "already-claimed":
      return "Change request is not in created status";
    case "base-changed":
      return "On-disk file no longer matches preview base hash";
    case "unrelated-pending-load":
      return "Project has unrelated pending omhl load changes";
    case "needs-new-preview":
      return "Stored content does not match approved new hash";
    case "load-partial-unrecovered":
      return "omhl load remained partial after retry";
    default:
      return code;
  }
}

function appendFailed(
  queuePath: string,
  base: Omit<ChangeRequestEvent, "seq" | "at" | "event">,
  code: string,
  events: ChangeRequestEvent[],
  extra?: Partial<ChangeRequestEvent>,
): void {
  appendEvent(queuePath, {
    ...base,
    seq: nextSeq(events),
    at: new Date().toISOString(),
    event: "failed",
    errorCode: code,
    ...extra,
  });
}

async function runOmhlLoad(
  projectRoot: string,
  dbPath: string,
  ownerOverride: boolean,
): Promise<{ ok: true; output: string } | { ok: false; failure: OmhlFailure }> {
  const args = [
    "load",
    "--format",
    "json",
    "--project-dir",
    projectRoot,
    "--db",
    dbPath,
  ];
  if (ownerOverride) args.push("--owner-override");
  const result = await runOmhlJson(args);
  if (result.ok) {
    return { ok: true, output: JSON.stringify(result.data) };
  }
  return { ok: false, failure: result };
}

export type RunChangeRequestInput = {
  queuePath: string;
  projectRoot: string;
  effectiveDbPath: string;
  omhlDataRoot: string;
  sqliteCtx: import("./sqlite.ts").SqliteContext | null;
  requestId: string;
  actor: string;
  confirmText?: string;
};

export async function noteChangeRequest(
  queuePath: string,
  actor: string,
  requestId: string,
): Promise<{ ok: true } | { ok: false; code: string; message: string }> {
  const latest = latestByRequestId(readAllEvents(queuePath)).get(requestId);
  if (latest) {
    if (latest.event !== "created") {
      return {
        ok: false,
        code: "invalid-input",
        message: "No created preview to note",
      };
    }
    return { ok: true };
  }
  const pending = pendingPreviews.get(requestId);
  if (!pending) {
    return {
      ok: false,
      code: "not-found",
      message: `Change request preview not found: ${requestId}`,
    };
  }
  appendCreatedPreview(queuePath, actor, pending);
  pendingPreviews.delete(requestId);
  return { ok: true };
}

export async function runChangeRequest(
  input: RunChangeRequestInput,
): Promise<
  | { ok: true; loadOutput: string }
  | { ok: false; code: string; message: string }
> {
  const lockFd = await acquireGlobalLock(input.queuePath);
  let events = readAllEvents(input.queuePath);
  let latest = latestByRequestId(events).get(input.requestId);
  if (!latest) {
    const pending = pendingPreviews.get(input.requestId);
    if (!pending) {
      releaseGlobalLock(input.queuePath, lockFd);
      return {
        ok: false,
        code: "not-found",
        message: `Change request not found: ${input.requestId}`,
      };
    }
    appendCreatedPreview(input.queuePath, input.actor, pending);
    pendingPreviews.delete(input.requestId);
    events = readAllEvents(input.queuePath);
    latest = latestByRequestId(events).get(input.requestId);
  }
  if (!latest || latest.event !== "created") {
    releaseGlobalLock(input.queuePath, lockFd);
    return {
      ok: false,
      code: "already-claimed",
      message: failureMessage("already-claimed"),
    };
  }

  const files = latest.files ?? [];
  const impact = latest.impact;
  const looseningStored = latest.loosening;
  if (!files.length || !impact || !looseningStored) {
    releaseGlobalLock(input.queuePath, lockFd);
    return {
      ok: false,
      code: "invalid-input",
      message: "Created event missing preview payload",
    };
  }

  let loosening = await classifyLoosening({
    projectRoot: input.projectRoot,
    effectiveDbPath: input.effectiveDbPath,
    omhlDataRoot: input.omhlDataRoot,
    files,
    impact,
    sqliteCtx: null,
  });
  if (
    loosening.branch === "unclassifiable" &&
    looseningStored.branch !== "unclassifiable"
  ) {
    loosening = looseningStored;
  }

  if (loosening.branch === "unclassifiable") {
    releaseGlobalLock(input.queuePath, lockFd);
    return {
      ok: false,
      code: "unclassifiable-note-only",
      message: "Unclassifiable loosening cannot run",
    };
  }

  if (
    loosening.expectedConfirmation &&
    (input.actor === "embedded-agent" || input.actor === "mcp")
  ) {
    releaseGlobalLock(input.queuePath, lockFd);
    return {
      ok: false,
      code: "confirmation-forbidden",
      message: "Agent cannot confirm loosening",
    };
  }

  if (!validateLooseningConfirmation(loosening, input.confirmText ?? "")) {
    releaseGlobalLock(input.queuePath, lockFd);
    return {
      ok: false,
      code: "confirmation-mismatch",
      message: "Loosening confirmation mismatch",
    };
  }

  const applying: ChangeRequestEvent = {
    id: input.requestId,
    seq: nextSeq(events),
    at: new Date().toISOString(),
    event: "applying",
    actor: input.actor,
    targetId: latest.targetId,
    files,
    impact,
    loosening,
  };
  appendEvent(input.queuePath, applying);
  events = readAllEvents(input.queuePath);

  const fail = (code: string, extra?: Partial<ChangeRequestEvent>) => {
    appendFailed(
      input.queuePath,
      {
        id: input.requestId,
        actor: input.actor,
        targetId: latest.targetId,
        files,
        impact,
        loosening,
      },
      code,
      events,
      extra,
    );
    releaseGlobalLock(input.queuePath, lockFd);
    return { ok: false as const, code, message: failureMessage(code) };
  };

  for (const file of files) {
    const rel = file.file.replace(/^\.\//, "");
    if (readFileHash(input.projectRoot, rel) !== file.baseHash) {
      return fail("base-changed");
    }
  }

  const allowedIds = allowedRecordIdsForRequest(files, latest.targetId);
  const dry = await loadDryRun(input.projectRoot, input.effectiveDbPath);
  if (dry.ok) {
    if (dryRunHasUnrelatedPending(dry.data as Record<string, unknown>, allowedIds)) {
      return fail("unrelated-pending-load");
    }
  } else if (
    dry.refusalCode === "check-loosening-refused" &&
    loosening.branch !== "check-loosening"
  ) {
    return fail("unrelated-pending-load");
  }

  for (const file of files) {
    if (sha256Hex(file.newContent) !== file.newHash) {
      return fail("needs-new-preview");
    }
  }

  const backupDir = backupDirForRequest(input.queuePath, input.requestId);
  writeBackups(input.projectRoot, backupDir, files);
  try {
    applyFileWrites(input.projectRoot, backupDir, files);
  } catch (e) {
    const msg = String(e);
    restoreBackups(input.projectRoot, backupDir, files);
    if (msg.includes("needs-new-preview")) {
      return fail("needs-new-preview");
    }
    return fail("needs-new-preview");
  }

  const ownerOverride = loosening.branch === "check-loosening";
  let load = await runOmhlLoad(
    input.projectRoot,
    input.effectiveDbPath,
    ownerOverride,
  );
  if (!load.ok) {
    const retry = await runOmhlLoad(
      input.projectRoot,
      input.effectiveDbPath,
      ownerOverride,
    );
    load = retry.ok ? retry : load;
  }

  if (!load.ok) {
    return fail("load-partial-unrecovered", {
      recoveryHashes: recoveryHashesForFiles(input.projectRoot, files),
    });
  }

  appendEvent(input.queuePath, {
    id: input.requestId,
    seq: nextSeq(readAllEvents(input.queuePath)),
    at: new Date().toISOString(),
    event: "applied",
    actor: input.actor,
    targetId: latest.targetId,
    files,
    impact,
    loosening,
    loadOutput: load.output,
  });
  releaseGlobalLock(input.queuePath, lockFd);
  return { ok: true, loadOutput: load.output };
}

export function markStalledFailed(
  queuePath: string,
  projectRoot: string,
  actor: string,
  requestId: string,
): { ok: true; recoveryHashes: Array<{ file: string; match: "base" | "new" | "neither" }> } | {
  ok: false;
  code: string;
  message: string;
} {
  const events = readAllEvents(queuePath);
  const latest = latestByRequestId(events).get(requestId);
  if (!latest || latest.event !== "applying") {
    return {
      ok: false,
      code: "invalid-input",
      message: "Request is not stalled in applying",
    };
  }
  // The applying event may omit files; the created event always carries the approved targets.
  const created = events.find((e) => e.id === requestId && e.event === "created");
  const files = latest.files?.length ? latest.files : (created?.files ?? []);
  const recoveryHashes = recoveryHashesForFiles(projectRoot, files);
  appendEvent(queuePath, {
    id: requestId,
    seq: nextSeq(events),
    at: new Date().toISOString(),
    event: "failed",
    actor,
    targetId: latest.targetId,
    files,
    impact: latest.impact,
    loosening: latest.loosening,
    errorCode: "stalled",
    recoveryHashes,
  });
  try {
    unlinkSync(lockPathForQueue(queuePath));
  } catch {
    /* ignore */
  }
  return { ok: true, recoveryHashes };
}