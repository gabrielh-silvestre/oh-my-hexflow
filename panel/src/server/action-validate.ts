import { CATALOG_TOOLS, FILTER_PATCH_KEYS } from "./mcp-tools.ts";
import { isGraphAction } from "./routes-graph.ts";
import { isRequestAction } from "./routes-requests.ts";

const FILTER_ENUMS: Record<string, Set<string>> = {
  type: new Set(["all", "check", "guideline", "native", "workflow"]),
  origin: new Set(["all", "file", "db-only", "file-only"]),
  alignment: new Set(["all", "aligned", "misaligned"]),
  guidelineKind: new Set(["business", "architecture"]),
};

export function validateFilterPatch(
  patch: Record<string, unknown>,
): { ok: true } | { ok: false; details: unknown } {
  const rejected: string[] = [];
  for (const k of Object.keys(patch)) {
    if (!FILTER_PATCH_KEYS.has(k)) rejected.push(k);
  }
  if (rejected.length) {
    return { ok: false, details: { rejected } };
  }
  for (const [k, v] of Object.entries(patch)) {
    if (k === "search" && typeof v !== "string") {
      return { ok: false, details: { field: k, expected: "string" } };
    }
    if (
      (k === "blockingOnly" || k === "reset") &&
      typeof v !== "boolean"
    ) {
      return { ok: false, details: { field: k, expected: "boolean" } };
    }
    if (k === "event" && v !== null && typeof v !== "string") {
      return { ok: false, details: { field: k, expected: "string|null" } };
    }
    if (k === "guidelineKind") {
      if (v !== null && typeof v === "string" && !FILTER_ENUMS.guidelineKind!.has(v)) {
        return { ok: false, details: { field: k, value: v } };
      }
      if (v !== null && typeof v !== "string") {
        return { ok: false, details: { field: k, expected: "enum|null" } };
      }
      continue;
    }
    const enumSet = FILTER_ENUMS[k];
    if (enumSet && (typeof v !== "string" || !enumSet.has(v))) {
      return { ok: false, details: { field: k, value: v } };
    }
  }
  return { ok: true };
}

const toolSchemas = new Map<string, Record<string, unknown>>(
  CATALOG_TOOLS.map((t) => [t.name, t.inputSchema as Record<string, unknown>]),
);

function typeMatches(schema: Record<string, unknown>, value: unknown): boolean {
  const t = schema.type;
  if (t === "string") return typeof value === "string";
  if (t === "boolean") return typeof value === "boolean";
  if (t === "array") {
    if (!Array.isArray(value)) return false;
    const items = schema.items as Record<string, unknown> | undefined;
    if (items?.type === "string") {
      return value.every((x) => typeof x === "string");
    }
    return true;
  }
  if (t === "object" || t === undefined) {
    if (typeof value !== "object" || value === null || Array.isArray(value)) {
      return false;
    }
    return true;
  }
  if (Array.isArray(t)) {
    return t.some((entry) => typeMatches({ type: entry }, value));
  }
  return true;
}

function validateAgainstSchema(
  schema: Record<string, unknown>,
  value: Record<string, unknown>,
): boolean {
  const props = schema.properties as Record<string, Record<string, unknown>> | undefined;
  const required = schema.required as string[] | undefined;
  if (required) {
    for (const key of required) {
      if (value[key] === undefined) return false;
    }
  }
  if (!props) return true;
  for (const [key, val] of Object.entries(value)) {
    const propSchema = props[key];
    if (!propSchema) {
      if (schema.additionalProperties === false) return false;
      continue;
    }
    if (propSchema.enum) {
      const allowed = propSchema.enum as unknown[];
      if (!allowed.some((x) => x === val)) return false;
      continue;
    }
    if (!typeMatches(propSchema, val)) return false;
  }
  return true;
}

export function actionExists(name: string): boolean {
  return (
    name === "list_misaligned" ||
    isGraphAction(name) ||
    isRequestAction(name) ||
    toolSchemas.has(name)
  );
}

export function isActionParamsObject(
  params: unknown,
): params is Record<string, unknown> {
  return (
    typeof params === "object" && params !== null && !Array.isArray(params)
  );
}

export function validateActionParams(
  name: string,
  params: Record<string, unknown>,
): { ok: true } | { ok: false; details: unknown } {
  if (isGraphAction(name) || isRequestAction(name)) {
    return { ok: true };
  }
  if (name === "list_misaligned") {
    if (Object.keys(params).length > 0) {
      return { ok: false, details: { rejected: Object.keys(params) } };
    }
    return { ok: true };
  }
  if (name === "filter_items" || name === "list_items") {
    return validateFilterPatch(params);
  }
  const schema = toolSchemas.get(name);
  if (!schema) {
    return { ok: false, details: { action: name } };
  }
  if (!validateAgainstSchema(schema, params)) {
    return { ok: false, details: { action: name, params } };
  }
  return { ok: true };
}