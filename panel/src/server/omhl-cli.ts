import { spawn } from "node:child_process";
import { omhlChildEnv } from "./omhl-env.ts";

const CLI_TIMEOUT_MS = 10_000;

export type OmhlSuccess = { ok: true; data: unknown };

export type OmhlFailure =
  | { ok: false; refusalCode: "cli-timeout"; message: string }
  | { ok: false; refusalCode: "cli-invalid-output"; message: string }
  | {
      ok: false;
      refusalCode: string;
      message: string;
      issues: Array<{ path: string; code: string; message: string }>;
      global: boolean;
    };

export async function runOmhlJson(
  args: string[],
): Promise<OmhlSuccess | OmhlFailure> {
  const bin = process.env.OMHL_BIN ?? "omhl";
  return new Promise((resolve) => {
    const child = spawn(bin, args, {
      stdio: ["ignore", "pipe", "pipe"],
      env: omhlChildEnv(),
    });
    let stdout = "";
    let stderr = "";
    child.stdout.on("data", (c) => {
      stdout += String(c);
    });
    child.stderr.on("data", (c) => {
      stderr += String(c);
    });
    const timer = setTimeout(() => {
      child.kill("SIGKILL");
      resolve({
        ok: false,
        refusalCode: "cli-timeout",
        message: `omhl timed out after ${CLI_TIMEOUT_MS}ms`,
      });
    }, CLI_TIMEOUT_MS);

    child.on("close", () => {
      clearTimeout(timer);
      let text = stdout.trim();
      const errJson = stderr
        .trim()
        .split("\n")
        .find((l) => l.startsWith("{"));
      if (errJson) {
        text = errJson;
      } else if (!text) {
        text = stderr.trim();
      }
      if (!text) {
        resolve({
          ok: false,
          refusalCode: "cli-invalid-output",
          message: "Empty omhl output",
        });
        return;
      }
      try {
        const parsed = JSON.parse(text) as Record<string, unknown>;
        if (parsed.error && typeof parsed.error === "object") {
          const err = parsed.error as Record<string, unknown>;
          const code = String(err.code ?? "unknown");
          const message = String(err.message ?? code);
          const details = Array.isArray(err.details) ? err.details : [];
          const issues = details
            .filter((d): d is Record<string, unknown> => !!d && typeof d === "object")
            .map((d) => ({
              path: String(d.path ?? ""),
              code: String(d.code ?? ""),
              message: String(d.message ?? ""),
            }));
          resolve({
            ok: false,
            refusalCode: code,
            message,
            issues,
            global: true,
          });
          return;
        }
        resolve({ ok: true, data: parsed });
      } catch {
        resolve({
          ok: false,
          refusalCode: "cli-invalid-output",
          message: "Invalid JSON from omhl",
        });
      }
    });

    child.on("error", (e) => {
      clearTimeout(timer);
      resolve({
        ok: false,
        refusalCode: "cli-invalid-output",
        message: String(e),
      });
    });
  });
}

function isListItemElement(value: unknown): boolean {
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  const row = value as Record<string, unknown>;
  if (typeof row.id !== "string") return false;
  const data = row.data;
  if (typeof data !== "object" || data === null || Array.isArray(data)) {
    return false;
  }
  return true;
}

function parseListCursor(cursor: unknown): number | null {
  if (typeof cursor === "number") {
    if (!Number.isInteger(cursor) || cursor < 0) return null;
    return cursor;
  }
  if (typeof cursor === "string" && /^\d+$/.test(cursor)) {
    const n = Number(cursor);
    if (!Number.isSafeInteger(n)) return null;
    return n;
  }
  return null;
}

function validateListPage(
  data: unknown,
): data is Record<string, unknown> & { items: unknown[] } {
  if (!data || typeof data !== "object") return false;
  const page = data as Record<string, unknown>;
  if (!Array.isArray(page.items)) return false;
  for (const item of page.items) {
    if (!isListItemElement(item)) return false;
  }
  const cursor = page.next_after_seq;
  if (cursor === null) return false;
  if (cursor !== undefined && parseListCursor(cursor) === null) return false;
  return true;
}

function validateDryRun(data: unknown): boolean {
  if (!data || typeof data !== "object") return false;
  const dr = data as Record<string, unknown>;
  if (dr.dry_run !== true) return false;
  const stringIdArrays = ["created", "revised", "orphans", "unchanged"];
  for (const key of stringIdArrays) {
    if (dr[key] !== undefined) {
      if (!Array.isArray(dr[key])) return false;
      for (const entry of dr[key] as unknown[]) {
        if (typeof entry !== "string") return false;
      }
    }
  }
  const edgeArrays = ["relations_created", "orphan_relations"];
  for (const key of edgeArrays) {
    if (dr[key] !== undefined) {
      if (!Array.isArray(dr[key])) return false;
      for (const entry of dr[key] as unknown[]) {
        if (!entry || typeof entry !== "object") return false;
        const edge = entry as Record<string, unknown>;
        if (typeof edge.from !== "string" || typeof edge.to !== "string") {
          return false;
        }
      }
    }
  }
  if (dr.skipped !== undefined) {
    if (!Array.isArray(dr.skipped)) return false;
    for (const entry of dr.skipped as unknown[]) {
      if (typeof entry === "string") continue;
      if (!entry || typeof entry !== "object") return false;
      if (typeof (entry as Record<string, unknown>).id !== "string") {
        return false;
      }
    }
  }
  if (dr.warnings !== undefined && !Array.isArray(dr.warnings)) return false;
  return true;
}

function cursorStrictlyAfter(prev: number, next: number): boolean {
  return next > prev;
}

export async function listAllPages(
  type: "check" | "guideline",
  projectRoot: string,
  copyPath: string,
): Promise<OmhlSuccess | OmhlFailure> {
  const nodes: unknown[] = [];
  let after: number | undefined;
  let pages = 0;
  const maxPages = 500;
  for (;;) {
    if (pages >= maxPages) {
      return {
        ok: false,
        refusalCode: "cli-invalid-output",
        message: "List pagination exceeded limit",
      };
    }
    const args = [
      "list",
      "--type",
      type,
      "--format",
      "json",
      "--limit",
      "200",
      "--project-dir",
      projectRoot,
      "--db",
      copyPath,
    ];
    if (after !== undefined) {
      args.push("--after-seq", String(after));
    }
    const page = await runOmhlJson(args);
    if (!page.ok) {
      return page;
    }
    if (!validateListPage(page.data)) {
      return {
        ok: false,
        refusalCode: "cli-invalid-output",
        message: "Malformed omhl list page",
      };
    }
    const data = page.data;
    const items = data.items;
    nodes.push(...items);
    pages++;
    if (data.next_after_seq === undefined) {
      break;
    }
    const next = parseListCursor(data.next_after_seq);
    if (next === null) {
      return {
        ok: false,
        refusalCode: "cli-invalid-output",
        message: "Malformed omhl list page",
      };
    }
    if (after !== undefined && !cursorStrictlyAfter(after, next)) {
      return {
        ok: false,
        refusalCode: "cli-invalid-output",
        message: "List cursor did not advance",
      };
    }
    after = next;
  }
  return { ok: true, data: nodes };
}

export async function renderJson(
  projectRoot: string,
  copyPath: string,
): Promise<OmhlSuccess | OmhlFailure> {
  const rendered = await runOmhlJson([
    "render",
    "--format",
    "json",
    "--project-dir",
    projectRoot,
    "--db",
    copyPath,
  ]);
  if (!rendered.ok) return rendered;
  if (!validateRenderJson(rendered.data)) {
    return {
      ok: false,
      refusalCode: "cli-invalid-output",
      message: "Malformed omhl render report",
    };
  }
  return rendered;
}

function validateRenderJson(data: unknown): data is { text: string; omitted?: number } {
  if (!data || typeof data !== "object") return false;
  const row = data as Record<string, unknown>;
  return typeof row.text === "string";
}

export async function loadDryRun(
  projectRoot: string,
  copyPath: string,
): Promise<OmhlSuccess | OmhlFailure> {
  const dr = await runOmhlJson([
    "load",
    "--dry-run",
    "--format",
    "json",
    "--project-dir",
    projectRoot,
    "--db",
    copyPath,
  ]);
  if (!dr.ok) return dr;
  if (!validateDryRun(dr.data)) {
    return {
      ok: false,
      refusalCode: "cli-invalid-output",
      message: "Malformed omhl dry-run report",
    };
  }
  return dr;
}