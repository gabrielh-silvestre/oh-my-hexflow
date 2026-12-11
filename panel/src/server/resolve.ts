import fs from "node:fs";
import path from "node:path";
import { parse } from "smol-toml";
import { startupError } from "./log.ts";
import { canonicalPath, isPathOutsideRoots } from "./path-canonical.ts";

export type ResolvedPaths = {
  projectRoot: string;
  tenant: string;
  effectiveDbPath: string;
  omhlDataRoot: string;
  port: number;
};

function findOmhlToml(startDir: string): { root: string; tenant: string } | null {
  let dir = path.resolve(startDir);
  for (;;) {
    const marker = path.join(dir, ".omhl.toml");
    if (fs.existsSync(marker)) {
      const raw = fs.readFileSync(marker, "utf8");
      const doc = parse(raw) as Record<string, unknown>;
      const tenant = doc.tenant;
      if (typeof tenant !== "string" || tenant.trim() === "") {
        return null;
      }
      return { root: dir, tenant: tenant.trim() };
    }
    const parent = path.dirname(dir);
    if (parent === dir) {
      return null;
    }
    dir = parent;
  }
}

function explicitDbPathFromEnv(): string | null {
  if (process.argv.includes("--db")) {
    const i = process.argv.indexOf("--db");
    const next = process.argv[i + 1];
    if (next) {
      return path.resolve(next);
    }
  }
  if (process.env.OMHL_DB_PATH) {
    return path.resolve(process.env.OMHL_DB_PATH);
  }
  return null;
}

function resolveOmhlDataRoot(effectiveDbPath: string, explicitDb: boolean): string {
  const xdg = process.env.XDG_DATA_HOME;
  if (xdg && path.isAbsolute(xdg)) {
    return path.join(xdg, "omhl");
  }
  const home = process.env.HOME;
  if (home) {
    return path.join(home, ".local", "share", "omhl");
  }
  if (explicitDb) {
    return path.dirname(effectiveDbPath);
  }
  startupError("no-database-path", "No database path configured");
}

function resolveEffectiveDbPath(): string {
  const explicit = explicitDbPathFromEnv();
  if (explicit) {
    return explicit;
  }
  const xdg = process.env.XDG_DATA_HOME;
  if (xdg && path.isAbsolute(xdg)) {
    return path.join(xdg, "omhl", "omhl.db");
  }
  const home = process.env.HOME;
  if (home) {
    return path.join(home, ".local", "share", "omhl", "omhl.db");
  }
  startupError("no-database-path", "No database path configured");
}

function resolveProjectDir(): string {
  const idx = process.argv.indexOf("--project-dir");
  if (idx >= 0 && process.argv[idx + 1]) {
    return path.resolve(process.argv[idx + 1]);
  }
  if (process.env.OMHL_PROJECT_DIR) {
    return path.resolve(process.env.OMHL_PROJECT_DIR);
  }
  return process.cwd();
}

function resolvePort(): number {
  const idx = process.argv.indexOf("--port");
  if (idx >= 0 && process.argv[idx + 1]) {
    return Number.parseInt(process.argv[idx + 1], 10);
  }
  if (process.env.PANEL_PORT) {
    return Number.parseInt(process.env.PANEL_PORT, 10);
  }
  return 0;
}

export function resolvePaths(): ResolvedPaths {
  const projectDir = resolveProjectDir();
  const marked = findOmhlToml(projectDir);
  if (!marked) {
    startupError("project-not-marked", "Project is not marked with .omhl.toml and tenant");
  }
  const explicitDb = explicitDbPathFromEnv() !== null;
  const effectiveDbPath = resolveEffectiveDbPath();
  const omhlDataRoot = resolveOmhlDataRoot(effectiveDbPath, explicitDb);
  return {
    projectRoot: marked.root,
    tenant: marked.tenant,
    effectiveDbPath,
    omhlDataRoot,
    port: resolvePort(),
  };
}

export type LlmProvider = "anthropic" | "openai" | "scripted";

export function resolveLlmProviderModel():
  | { ok: true; provider: LlmProvider; model: string }
  | { ok: false; code: string; message: string } {
  const raw = process.env.PANEL_LLM_PROVIDER ?? "anthropic";
  if (raw !== "anthropic" && raw !== "openai" && raw !== "scripted") {
    return {
      ok: false,
      code: "invalid-llm-provider",
      message: `Invalid PANEL_LLM_PROVIDER: ${raw}`,
    };
  }
  if (raw === "openai") {
    const model = process.env.PANEL_LLM_MODEL?.trim();
    if (!model) {
      return {
        ok: false,
        code: "missing-llm-model",
        message: "PANEL_LLM_MODEL é obrigatório quando PANEL_LLM_PROVIDER=openai.",
      };
    }
    return { ok: true, provider: "openai", model };
  }
  if (raw === "anthropic") {
    return {
      ok: true,
      provider: "anthropic",
      model: process.env.PANEL_LLM_MODEL?.trim() || "claude-sonnet-5-5",
    };
  }
  return { ok: true, provider: "scripted", model: "scripted" };
}

export function validateLlmStartup(): {
  provider: LlmProvider;
  model: string;
} {
  const resolved = resolveLlmProviderModel();
  if (!resolved.ok) {
    startupError(resolved.code, resolved.message);
  }
  return { provider: resolved.provider, model: resolved.model };
}

export function isOutsideRoots(
  tmpPath: string,
  projectRoot: string,
  effectiveDbPath: string,
  omhlDataRoot: string,
): boolean {
  const dbDir = path.dirname(canonicalPath(effectiveDbPath));
  const roots = [projectRoot, dbDir, omhlDataRoot];
  return isPathOutsideRoots(tmpPath, roots);
}