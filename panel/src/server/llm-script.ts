import { CATALOG_TOOLS } from "./mcp-tools.ts";
import { validateActionParams } from "./action-validate.ts";

const catalogNames = new Set<string>(CATALOG_TOOLS.map((t) => t.name));

export type ValidScript = {
  toolCalls: Array<{ name: string; args: Record<string, unknown> }>;
  text?: string;
};

export function validateLlmScript(
  raw: unknown,
): { ok: true; script: ValidScript } | { ok: false; message: string } {
  if (!raw || typeof raw !== "object") {
    return { ok: false, message: "Script must be a JSON object" };
  }
  const doc = raw as Record<string, unknown>;
  if (doc.toolCalls !== undefined && !Array.isArray(doc.toolCalls)) {
    return { ok: false, message: "toolCalls must be an array" };
  }
  if (doc.text !== undefined && typeof doc.text !== "string") {
    return { ok: false, message: "text must be a string" };
  }
  const toolCalls: ValidScript["toolCalls"] = [];
  for (const entry of doc.toolCalls ?? []) {
    if (!entry || typeof entry !== "object") {
      return { ok: false, message: "Each toolCalls entry must be an object" };
    }
    const row = entry as Record<string, unknown>;
    if (typeof row.name !== "string" || !catalogNames.has(row.name)) {
      return { ok: false, message: `Unknown or missing tool name: ${String(row.name)}` };
    }
    const args =
      row.args === undefined
        ? {}
        : row.args && typeof row.args === "object" && !Array.isArray(row.args)
          ? (row.args as Record<string, unknown>)
          : null;
    if (args === null) {
      return { ok: false, message: `Invalid args for ${row.name}` };
    }
    const check = validateActionParams(row.name, args);
    if (!check.ok) {
      return { ok: false, message: `Invalid args for ${row.name}` };
    }
    toolCalls.push({ name: row.name, args });
  }
  return {
    ok: true,
    script: {
      toolCalls,
      ...(typeof doc.text === "string" ? { text: doc.text } : {}),
    },
  };
}