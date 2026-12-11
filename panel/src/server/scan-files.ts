import fs from "node:fs";
import path from "node:path";
import { parse } from "smol-toml";
import { normalizeLineBreaks, normalizeSiblingMarkdown } from "./text.ts";
import type { ValueShape } from "../../web/src/state/types.ts";
import { guidelineDataWithDefaults } from "./guideline-defaults.ts";

export type FileCheck = { id: string; fileValue: ValueShape; fileError?: { code: string; message: string } };
export type FileGuideline = FileCheck;

function readOptionalMd(tomlPath: string, field: string): string | null {
  const mdPath = tomlPath.replace(/\.toml$/, ".md");
  if (fs.existsSync(mdPath)) {
    return normalizeSiblingMarkdown(fs.readFileSync(mdPath, "utf8"));
  }
  return null;
}

function checkFileValue(tomlPath: string, doc: Record<string, unknown>): ValueShape {
  const data: Record<string, unknown> = {};
  if (typeof doc.blocking === "boolean") data.blocking = doc.blocking;
  const howInline = doc.how;
  const howMd = readOptionalMd(tomlPath, "how");
  if (howInline !== undefined && howMd !== null) {
    throw new Error("text-conflict");
  }
  if (typeof howInline === "string") data.how = normalizeLineBreaks(howInline);
  else if (howMd !== null) data.how = howMd;

  if (doc.when && typeof doc.when === "object") {
    data.when = doc.when;
  }
  for (const k of ["concern", "variant", "run", "timeout_secs", "expect"] as const) {
    if (doc[k] !== undefined) data[k] = doc[k];
  }
  const after = Array.isArray(doc.after)
    ? doc.after.map(String)
    : [];
  return { data, after };
}

function guidelineFileValue(tomlPath: string, doc: Record<string, unknown>): ValueShape {
  const data: Record<string, unknown> = {};
  if (typeof doc.kind === "string") data.kind = doc.kind;
  const textInline = doc.text;
  const textMd = readOptionalMd(tomlPath, "text");
  if (textInline !== undefined && textMd !== null) {
    throw new Error("text-conflict");
  }
  if (typeof textInline === "string") data.text = normalizeLineBreaks(textInline);
  else if (textMd !== null) data.text = textMd;
  return { data: guidelineDataWithDefaults(data), after: [] };
}

export function scanChecks(projectRoot: string): Map<string, FileCheck> {
  const dir = path.join(projectRoot, ".omhl", "checks");
  const out = new Map<string, FileCheck>();
  if (!fs.existsSync(dir)) return out;
  for (const name of fs.readdirSync(dir)) {
    if (!name.endsWith(".toml")) continue;
    const id = `checks.${name.replace(/\.toml$/, "")}`;
    const tomlPath = path.join(dir, name);
    try {
      const doc = parse(fs.readFileSync(tomlPath, "utf8")) as Record<string, unknown>;
      out.set(id, { id, fileValue: checkFileValue(tomlPath, doc) });
    } catch (e) {
      out.set(id, {
        id,
        fileValue: null,
        fileError: { code: "parse-error", message: String(e) },
      });
    }
  }
  return out;
}

export function scanGuidelines(projectRoot: string): Map<string, FileGuideline> {
  const dir = path.join(projectRoot, ".omhl", "guidelines");
  const out = new Map<string, FileGuideline>();
  if (!fs.existsSync(dir)) return out;
  for (const name of fs.readdirSync(dir)) {
    if (!name.endsWith(".toml")) continue;
    const id = `guidelines.${name.replace(/\.toml$/, "")}`;
    const tomlPath = path.join(dir, name);
    try {
      const doc = parse(fs.readFileSync(tomlPath, "utf8")) as Record<string, unknown>;
      out.set(id, { id, fileValue: guidelineFileValue(tomlPath, doc) });
    } catch (e) {
      out.set(id, {
        id,
        fileValue: null,
        fileError: { code: "parse-error", message: String(e) },
      });
    }
  }
  return out;
}

export function loadWorkflow(projectRoot: string): {
  workflowStatus: { status: "ok" | "missing" | "invalid"; error?: string };
  nativeIds: string[];
  workflowFileValue: import("../../web/src/state/types.ts").ValueShape;
} {
  const wfPath = path.join(projectRoot, ".omhl", "workflow.toml");
  if (!fs.existsSync(wfPath)) {
    return {
      workflowStatus: { status: "missing" },
      nativeIds: [],
      workflowFileValue: null,
    };
  }
  try {
    const doc = parse(fs.readFileSync(wfPath, "utf8")) as Record<string, unknown>;
    const native = doc.native as Record<string, unknown> | undefined;
    const checks = native?.checks;
    const nativeIds = Array.isArray(checks) ? checks.map(String) : [];
    const workflowFileValue = { data: { ...doc }, after: [] as string[] };
    return {
      workflowStatus: { status: "ok" },
      nativeIds,
      workflowFileValue,
    };
  } catch (e) {
    return {
      workflowStatus: { status: "invalid", error: String(e) },
      nativeIds: [],
      workflowFileValue: null,
    };
  }
}