import fs from "node:fs";
import path from "node:path";
import { parse } from "smol-toml";
import { computeJsonDiff } from "./diff-json.ts";
import type { SqliteContext } from "./sqlite.ts";
import { allQuery } from "./sqlite.ts";
import type {
  ChangeRequestFilePreview,
  ImpactEffect,
  PredictedImpact,
} from "../../web/src/state/types-requests.ts";

const RULE_COUNT_KEYS = new Set([
  "blocking",
  "when.event",
  "timeout_secs",
  "force",
  "kind",
  "text",
]);

const DEFINED_EFFECT_KEYS = new Set([
  "run",
  "expect",
  "how",
  "concern",
  "variant",
  "transposition",
  "native.checks",
  "item.created",
  "item.retired",
  "item.deleted",
]);

const REQUIRED_EVENTS = new Set([
  "before-commit",
  "before-push",
  "before-merge",
]);

function parseTomlOrNull(text: string): Record<string, unknown> | null {
  try {
    return parse(text) as Record<string, unknown>;
  } catch {
    return null;
  }
}

function fileKind(relativePath: string): "check" | "guideline" | "workflow" | "other" {
  if (relativePath.endsWith(".omhl/workflow.toml")) return "workflow";
  if (relativePath.includes(".omhl/checks/")) return "check";
  if (relativePath.includes(".omhl/guidelines/")) return "guideline";
  return "other";
}

function configIdFromPath(relativePath: string): string | null {
  const checks = relativePath.match(/\.omhl\/checks\/([^/]+)\.toml$/);
  if (checks) return `checks.${checks[1]}`;
  const guidelines = relativePath.match(/\.omhl\/guidelines\/([^/]+)\.toml$/);
  if (guidelines) return `guidelines.${guidelines[1]}`;
  if (relativePath.endsWith(".omhl/workflow.toml")) return "workflow.toml";
  return null;
}

function readFileIfExists(projectRoot: string, rel: string): string | null {
  const abs = path.join(projectRoot, rel);
  if (!fs.existsSync(abs)) return null;
  return fs.readFileSync(abs, "utf8");
}

function mergedCheckData(
  projectRoot: string,
  relToml: string,
  proposed: string,
): { before: Record<string, unknown>; after: Record<string, unknown> } | null {
  const beforeText = readFileIfExists(projectRoot, relToml);
  const afterDoc = parseTomlOrNull(proposed);
  const beforeDoc = beforeText ? parseTomlOrNull(beforeText) : null;
  if (!afterDoc) return null;
  return { before: beforeDoc ?? {}, after: afterDoc };
}

function attestationCount(ctx: SqliteContext, checkId: string): number {
  type Row = { c: number };
  const row = allQuery<Row>(
    ctx,
    `SELECT COUNT(*) AS c FROM records
     WHERE tenant = ? AND lineage_kind = 'node' AND type = 'attestation'
       AND json_extract(body, '$.data.check') = ?`,
    [ctx.tenant, checkId],
  )[0];
  return row?.c ?? 0;
}

function restsOnDecisions(ctx: SqliteContext, guidelineId: string): string[] {
  type Row = { from_id: string; retired: number; seq: number; lineage_key: string };
  const rows = allQuery<Row>(
    ctx,
    `SELECT from_id, retired, seq, lineage_key FROM records
     WHERE tenant = ? AND lineage_kind = 'relation' AND relation_type = 'rests-on'
       AND to_id = ? ORDER BY seq ASC`,
    [ctx.tenant, guidelineId],
  );
  const latest = new Map<string, Row>();
  for (const r of rows) latest.set(r.lineage_key, r);
  const ids: string[] = [];
  for (const r of latest.values()) {
    if (r.retired === 0) ids.push(r.from_id);
  }
  return ids.sort();
}

function pushRuleCount(
  effects: ImpactEffect[],
  path: string,
  rule: string,
  ids: string[],
  count: number,
): void {
  effects.push({
    scope: "rule-count",
    path,
    rule,
    ids,
    count,
  });
}

function pushDefined(
  effects: ImpactEffect[],
  path: string,
  rule: string,
  detail?: string,
): void {
  effects.push({
    scope: "defined-effect",
    path,
    rule,
    detail,
  });
}

function pushUndetermined(effects: ImpactEffect[], path: string): void {
  effects.push({ scope: "undetermined", path });
}

function diffEffectsForCheckToml(
  effects: ImpactEffect[],
  configId: string,
  before: Record<string, unknown>,
  after: Record<string, unknown>,
  ctx: SqliteContext | null,
): void {
  const diffs = computeJsonDiff(before, after);
  for (const d of diffs) {
    const fullPath = `${configId}.${d.path}`;
    if (d.path === "blocking" || fullPath.endsWith(".blocking")) {
      const count = ctx ? attestationCount(ctx, configId) : 0;
      pushRuleCount(effects, fullPath, "check.blocking", [configId], count);
      continue;
    }
    if (d.path === "when" || d.path.startsWith("when.")) {
      pushRuleCount(effects, `${configId}.when.event`, "check.when.event", [configId], 1);
      continue;
    }
    if (d.path === "timeout_secs") {
      pushRuleCount(effects, fullPath, "check.timeout_secs", [configId], 1);
      continue;
    }
    if (["run", "expect", "how", "concern", "variant"].includes(d.path)) {
      pushDefined(effects, fullPath, `check.${d.path}`);
      continue;
    }
    pushUndetermined(effects, fullPath);
  }
}

function diffEffectsForGuidelineToml(
  effects: ImpactEffect[],
  configId: string,
  before: Record<string, unknown>,
  after: Record<string, unknown>,
  ctx: SqliteContext | null,
): void {
  const diffs = computeJsonDiff(before, after);
  for (const d of diffs) {
    const fullPath = `${configId}.${d.path}`;
    if (d.path === "force") {
      pushRuleCount(effects, fullPath, "guideline.force", [configId], 1);
      continue;
    }
    if (d.path === "kind") {
      const ids = ctx ? restsOnDecisions(ctx, configId) : [];
      pushRuleCount(effects, fullPath, "guideline.kind", ids, ids.length);
      continue;
    }
    if (d.path === "text") {
      const ids = ctx ? restsOnDecisions(ctx, configId) : [];
      pushRuleCount(effects, fullPath, "guideline.text", ids, ids.length);
      continue;
    }
    if (d.path === "transposition") {
      pushDefined(effects, fullPath, "guideline.transposition");
      continue;
    }
    pushUndetermined(effects, fullPath);
  }
}

function workflowNativeList(doc: Record<string, unknown>): string[] {
  const native = doc.native as Record<string, unknown> | undefined;
  const checks = native?.checks;
  return Array.isArray(checks) ? checks.map(String) : [];
}

function diffEffectsForWorkflow(
  effects: ImpactEffect[],
  before: Record<string, unknown>,
  after: Record<string, unknown>,
): void {
  const beforeNatives = new Set(workflowNativeList(before));
  const afterNatives = new Set(workflowNativeList(after));
  for (const id of beforeNatives) {
    if (!afterNatives.has(id)) {
      pushDefined(effects, "workflow.toml.native.checks", "native.checks", `removed ${id}`);
    }
  }
  for (const id of afterNatives) {
    if (!beforeNatives.has(id)) {
      pushDefined(effects, "workflow.toml.native.checks", "native.checks", `added ${id}`);
    }
  }

  const diff = computeJsonDiff(before, after);
  for (const d of diff) {
    const p = d.path;
    if (p === "native" || p.startsWith("native.")) {
      if (p === "native.checks" || p.endsWith(".checks")) continue;
    }
    const full = p.startsWith("workflow.toml.") ? p : `workflow.toml.${p}`;
    if (full.includes("branch") || full.includes("git") || full.includes("creation_gate")) {
      pushUndetermined(effects, full);
      continue;
    }
    if (!DEFINED_EFFECT_KEYS.has(p) && !RULE_COUNT_KEYS.has(p)) {
      pushUndetermined(effects, full);
    }
  }
}

export type PredictedImpactInput = {
  projectRoot: string;
  sqliteCtx: SqliteContext | null;
  files: ChangeRequestFilePreview[];
};

export function computePredictedImpact(input: PredictedImpactInput): PredictedImpact {
  const effects: ImpactEffect[] = [];

  for (const file of input.files) {
    const rel = file.file.replace(/^\.\//, "");
    const kind = fileKind(rel);
    const configId = configIdFromPath(rel);

    if (kind === "check" && rel.endsWith(".toml")) {
      const merged = mergedCheckData(input.projectRoot, rel, file.newContent);
      if (!merged) {
        pushUndetermined(effects, rel);
        continue;
      }
      if (!configId) {
        pushUndetermined(effects, rel);
        continue;
      }
      diffEffectsForCheckToml(effects, configId, merged.before, merged.after, input.sqliteCtx);
      continue;
    }

    if (kind === "guideline" && rel.endsWith(".toml")) {
      const beforeText = readFileIfExists(input.projectRoot, rel);
      const afterDoc = parseTomlOrNull(file.newContent);
      const beforeDoc = beforeText ? parseTomlOrNull(beforeText) : null;
      if (!afterDoc || !configId) {
        pushUndetermined(effects, rel);
        continue;
      }
      diffEffectsForGuidelineToml(
        effects,
        configId,
        beforeDoc ?? {},
        afterDoc,
        input.sqliteCtx,
      );
      continue;
    }

    if (kind === "workflow") {
      const beforeText = readFileIfExists(input.projectRoot, rel);
      const afterDoc = parseTomlOrNull(file.newContent);
      const beforeDoc = beforeText ? parseTomlOrNull(beforeText) : null;
      if (!afterDoc) {
        pushUndetermined(effects, rel);
        continue;
      }
      diffEffectsForWorkflow(effects, beforeDoc ?? {}, afterDoc);
      continue;
    }

    pushUndetermined(effects, rel);
  }

  if (effects.length === 0) {
    pushUndetermined(effects, "(no parsed changes)");
  }

  return {
    effects,
    openWorkItems: "undetermined",
  };
}

export { REQUIRED_EVENTS };