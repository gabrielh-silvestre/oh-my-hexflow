import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import { parse } from "smol-toml";
import { createDisposableCopy, cleanupCopy } from "./db-copy.ts";
import { loadDryRun } from "./omhl-cli.ts";
import type { SqliteContext } from "./sqlite.ts";
import type {
  ChangeRequestFilePreview,
  LooseningClassification,
  LooseningBranch,
  PredictedImpact,
} from "../../web/src/state/types-requests.ts";
import { REQUIRED_EVENTS } from "./predicted-impact.ts";
import { computeJsonDiff } from "./diff-json.ts";

const BRANCH_MODE_ORDER = [
  "none",
  "dry-run-with-mark",
  "dry-run",
  "skip",
] as const;

type BranchException = { pattern?: string; mode?: string };

function modeRank(mode: string | undefined): number {
  if (!mode) return -1;
  const idx = BRANCH_MODE_ORDER.indexOf(mode as (typeof BRANCH_MODE_ORDER)[number]);
  return idx >= 0 ? idx : -1;
}

function checkLoosens(previous: Record<string, unknown>, revised: Record<string, unknown>): boolean {
  const blocking = (data: Record<string, unknown>) => data.blocking === true;
  const requiredEvent = (data: Record<string, unknown>) => {
    const when = data.when;
    if (!when || typeof when !== "object" || Array.isArray(when)) return false;
    const event = (when as Record<string, unknown>).event;
    return typeof event === "string" && REQUIRED_EVENTS.has(event);
  };

  return (
    (blocking(previous) && !blocking(revised)) ||
    (previous.run !== undefined &&
      previous.run !== null &&
      (revised.run === undefined || revised.run === null)) ||
    (blocking(previous) &&
      blocking(revised) &&
      requiredEvent(previous) &&
      !requiredEvent(revised))
  );
}

function parseToml(text: string): Record<string, unknown> | null {
  try {
    return parse(text) as Record<string, unknown>;
  } catch {
    return null;
  }
}

function readCurrentFile(projectRoot: string, rel: string): string | null {
  const abs = path.join(projectRoot, rel);
  if (!fs.existsSync(abs)) return null;
  return fs.readFileSync(abs, "utf8");
}

function workflowDocs(
  projectRoot: string,
  files: ChangeRequestFilePreview[],
): { before: Record<string, unknown>; after: Record<string, unknown> } | null {
  const wf = files.find((f) => f.file.replace(/^\.\//, "").endsWith(".omhl/workflow.toml"));
  const rel = ".omhl/workflow.toml";
  const beforeText = readCurrentFile(projectRoot, rel);
  const afterText = wf?.newContent ?? beforeText;
  if (!afterText) return null;
  const after = parseToml(afterText);
  const before = beforeText ? parseToml(beforeText) : null;
  if (!after) return null;
  return { before: before ?? {}, after };
}

function classifyWorkflowKeys(
  before: Record<string, unknown>,
  after: Record<string, unknown>,
): LooseningClassification | null {
  const gitBefore = (before.git as Record<string, unknown> | undefined)?.hooks === true;
  const gitAfter = (after.git as Record<string, unknown> | undefined)?.hooks === true;
  if (gitBefore && !gitAfter) {
    return gateKeyClassification("git.hooks");
  }
  if (!gitBefore && gitAfter) {
    return nonLooseningClassification();
  }

  const cgBefore =
    (before.creation_gate as Record<string, unknown> | undefined)?.enabled === true;
  const cgAfter =
    (after.creation_gate as Record<string, unknown> | undefined)?.enabled === true;
  if (cgBefore && !cgAfter) {
    return gateKeyClassification("creation_gate.enabled");
  }
  if (!cgBefore && cgAfter) {
    return nonLooseningClassification();
  }

  const provBefore =
    (before.provider as Record<string, unknown> | undefined)?.require_ci === true;
  const provAfter =
    (after.provider as Record<string, unknown> | undefined)?.require_ci === true;
  if (provBefore && !provAfter) {
    return gateKeyClassification("provider.require_ci");
  }
  if (!provBefore && provAfter) {
    return nonLooseningClassification();
  }

  const beforeExc = Array.isArray(before["branch.exception"])
    ? (before["branch.exception"] as BranchException[])
    : [];
  const afterExc = Array.isArray(after["branch.exception"])
    ? (after["branch.exception"] as BranchException[])
    : [];

  if (afterExc.length > beforeExc.length) {
    return gateKeyClassification("branch.exception");
  }
  if (afterExc.length < beforeExc.length) {
    return nonLooseningClassification();
  }

  const maxLen = Math.max(beforeExc.length, afterExc.length);
  let loosening = false;
  let tightening = false;
  for (let i = 0; i < maxLen; i++) {
    const b = beforeExc[i];
    const a = afterExc[i];
    if (!b || !a) continue;
    if (String(b.pattern ?? "") !== String(a.pattern ?? "")) {
      return gateKeyClassification("branch.exception");
    }
    const br = modeRank(typeof b.mode === "string" ? b.mode : undefined);
    const ar = modeRank(typeof a.mode === "string" ? a.mode : undefined);
    if (ar > br) loosening = true;
    if (ar < br) tightening = true;
  }
  if (loosening && !tightening) {
    return gateKeyClassification("branch.exception");
  }
  if (tightening && !loosening) {
    return nonLooseningClassification();
  }

  return null;
}

function gateKeyClassification(key: string): LooseningClassification {
  return {
    branch: "gate-key-loosening",
    runEnabled: true,
    requiresOwnerOverride: false,
    confirmationKind: "gate-key",
    expectedConfirmation: key,
  };
}

function nonLooseningClassification(): LooseningClassification {
  return {
    branch: "non-loosening",
    runEnabled: true,
    requiresOwnerOverride: false,
  };
}

function unclassifiable(note: string): LooseningClassification {
  return {
    branch: "unclassifiable",
    runEnabled: false,
    requiresOwnerOverride: false,
    note,
  };
}

function checkLooseningClassification(checkIds: string[]): LooseningClassification {
  const id = checkIds[0] ?? "";
  return {
    branch: "check-loosening",
    runEnabled: true,
    requiresOwnerOverride: true,
    confirmationKind: "check-id",
    expectedConfirmation: id,
    affectedIds: checkIds,
  };
}

function gateLooseningClassification(ids: string[]): LooseningClassification {
  const id = ids[0] ?? "";
  return {
    branch: "gate-loosening",
    runEnabled: true,
    requiresOwnerOverride: false,
    confirmationKind: "check-id",
    expectedConfirmation: id,
    affectedIds: ids,
  };
}

function isBlockingCheckData(data: Record<string, unknown>): boolean {
  return data.blocking === true;
}

function detectGateLooseningFromFiles(
  projectRoot: string,
  files: ChangeRequestFilePreview[],
): string[] | null {
  const nativesRemoved: string[] = [];
  const wf = workflowDocs(projectRoot, files);
  if (wf) {
    const beforeList = (
      (wf.before.native as Record<string, unknown> | undefined)?.checks ?? []
    ) as unknown[];
    const afterList = (
      (wf.after.native as Record<string, unknown> | undefined)?.checks ?? []
    ) as unknown[];
    const afterSet = new Set(afterList.map(String));
    for (const id of beforeList.map(String)) {
      if (!afterSet.has(id)) nativesRemoved.push(id);
    }
  }
  if (nativesRemoved.length > 0) {
    return nativesRemoved;
  }

  for (const file of files) {
    const rel = file.file.replace(/^\.\//, "");
    if (!rel.match(/\.omhl\/checks\/[^/]+\.toml$/)) continue;
    const beforeText = readCurrentFile(projectRoot, rel);
    const afterDoc = parseToml(file.newContent);
    const beforeDoc = beforeText ? parseToml(beforeText) : null;
    if (!afterDoc) return null;
    const idMatch = rel.match(/checks\/([^/]+)\.toml$/);
    const checkId = idMatch ? `checks.${idMatch[1]}` : null;
    if (!checkId) continue;
    const wasBlocking = beforeDoc ? isBlockingCheckData(beforeDoc) : false;
    const deleted = Object.keys(afterDoc).length === 0;
    const forceRetired =
      afterDoc.force === "retired" || afterDoc.blocking === false && wasBlocking;
    if (wasBlocking && (deleted || forceRetired)) {
      return [checkId];
    }
  }
  return null;
}

function detectRuleBasedCheckLoosening(
  projectRoot: string,
  files: ChangeRequestFilePreview[],
): string[] {
  const loosened: string[] = [];
  for (const file of files) {
    const rel = file.file.replace(/^\.\//, "");
    if (!rel.match(/\.omhl\/checks\/[^/]+\.toml$/)) continue;
    const beforeText = readCurrentFile(projectRoot, rel);
    const afterDoc = parseToml(file.newContent);
    const beforeDoc = beforeText ? parseToml(beforeText) : null;
    if (!afterDoc || !beforeDoc) continue;
    const idMatch = rel.match(/checks\/([^/]+)\.toml$/);
    const checkId = idMatch ? `checks.${idMatch[1]}` : null;
    if (!checkId) continue;
    if (checkLoosens(beforeDoc, afterDoc)) {
      loosened.push(checkId);
    }
  }
  return loosened;
}

async function dryRunRefusesLoosening(
  projectRoot: string,
  effectiveDbPath: string,
  omhlDataRoot: string,
  files: ChangeRequestFilePreview[],
  sqliteCtx: SqliteContext,
): Promise<boolean> {
  const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), "omhl-panel-loosening-"));
  const tempProject = path.join(tmpRoot, "project");
  fs.mkdirSync(tempProject, { recursive: true });
  const omhlDir = path.join(tempProject, ".omhl");
  fs.cpSync(path.join(projectRoot, ".omhl"), omhlDir, { recursive: true });
  for (const file of files) {
    const rel = file.file.replace(/^\.\//, "");
    const dest = path.join(tempProject, rel);
    fs.mkdirSync(path.dirname(dest), { recursive: true });
    fs.writeFileSync(dest, file.newContent, "utf8");
  }

  const copy = createDisposableCopy(sqliteCtx, tempProject, effectiveDbPath, omhlDataRoot);
  if (!copy.ok) {
    cleanupTempProject(tmpRoot);
    return false;
  }

  const dry = await loadDryRun(tempProject, copy.copyPath);
  cleanupCopy(copy.tmpDir, copy.copyPath);
  cleanupTempProject(tmpRoot);

  if (!dry.ok) {
    return dry.refusalCode === "check-loosening-refused";
  }
  return false;
}

function cleanupTempProject(tmpRoot: string): void {
  try {
    fs.rmSync(tmpRoot, { recursive: true, force: true });
  } catch {
    /* ignore */
  }
}

function hasUnparseableFile(files: ChangeRequestFilePreview[]): boolean {
  for (const file of files) {
    if (file.file.includes("workflow.toml")) {
      if (!parseToml(file.newContent)) return true;
      continue;
    }
    if (file.file.endsWith(".toml") && !parseToml(file.newContent)) return true;
  }
  return false;
}

function workflowOnlyUnknownKeyChange(
  before: Record<string, unknown>,
  after: Record<string, unknown>,
): boolean {
  const diff = computeJsonDiff(before, after);
  const knownPrefixes = [
    "git.hooks",
    "creation_gate.enabled",
    "provider.require_ci",
    "branch.exception",
    "native",
    "native.checks",
  ];
  for (const d of diff) {
    const p = d.path;
    if (knownPrefixes.some((k) => p === k || p.startsWith(`${k}.`) || p.startsWith(k))) {
      continue;
    }
    if (p === "branch.integration" || p.startsWith("provider.")) {
      return true;
    }
    if (p.startsWith("branch.") && !p.startsWith("branch.exception")) {
      return true;
    }
  }
  return false;
}

export type LooseningInput = {
  projectRoot: string;
  effectiveDbPath: string;
  omhlDataRoot: string;
  files: ChangeRequestFilePreview[];
  impact: PredictedImpact;
  sqliteCtx: SqliteContext | null;
};

export async function classifyLoosening(
  input: LooseningInput,
): Promise<LooseningClassification> {
  if (input.files.length === 0) {
    return unclassifiable("Nenhum arquivo na prévia do pedido.");
  }
  if (hasUnparseableFile(input.files)) {
    return unclassifiable("Conteúdo proposto ilegível para o painel.");
  }

  const wf = workflowDocs(input.projectRoot, input.files);
  if (wf) {
    const wfClass = classifyWorkflowKeys(wf.before, wf.after);
    if (wfClass) return wfClass;
    if (workflowOnlyUnknownKeyChange(wf.before, wf.after)) {
      return unclassifiable("Alteração em chave de workflow não classificada.");
    }
  }

  const gateIds = detectGateLooseningFromFiles(input.projectRoot, input.files);
  const ruleLoosened = detectRuleBasedCheckLoosening(input.projectRoot, input.files);

  let dryRefused = false;
  if (input.sqliteCtx) {
    dryRefused = await dryRunRefusesLoosening(
      input.projectRoot,
      input.effectiveDbPath,
      input.omhlDataRoot,
      input.files,
      input.sqliteCtx,
    );
  }

  if (ruleLoosened.length > 0 && !dryRefused && input.sqliteCtx) {
    return unclassifiable(
      "Regras de afrouxamento e omhl load --dry-run discordam.",
    );
  }

  if (dryRefused || ruleLoosened.length > 0) {
    const ids = ruleLoosened.length > 0 ? ruleLoosened : ["checks.unknown"];
    return checkLooseningClassification(ids);
  }

  if (gateIds && gateIds.length > 0) {
    return gateLooseningClassification(gateIds);
  }

  return nonLooseningClassification();
}

export function validateLooseningConfirmation(
  classification: LooseningClassification,
  typed: string,
): boolean {
  if (classification.branch === "non-loosening") return true;
  if (classification.branch === "unclassifiable") return false;
  if (!classification.expectedConfirmation) return false;
  return typed.trim() === classification.expectedConfirmation;
}

export type { LooseningBranch };