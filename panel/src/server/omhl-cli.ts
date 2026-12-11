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

function validateListPage(
  data: unknown,
): data is Record<string, unknown> & { items: unknown[] } {
  if (!data || typeof data !== "object") return false;
  const page = data as Record<string, unknown>;
  if (!Array.isArray(page.items)) return false;
  const cursor = page.next_after_seq;
  if (cursor !== undefined && cursor !== null) {
    if (typeof cursor !== "string" && typeof cursor !== "number") {
      return false;
    }
  }
  return true;
}

function validateDryRun(data: unknown): boolean {
  if (!data || typeof data !== "object") return false;
  const dr = data as Record<string, unknown>;
  if (dr.dry_run !== true) return false;
  const arrays = [
    "created",
    "revised",
    "orphans",
    "unchanged",
    "skipped",
    "relations_created",
    "orphan_relations",
    "warnings",
  ];
  for (const key of arrays) {
    if (dr[key] !== undefined && !Array.isArray(dr[key])) return false;
  }
  return true;
}

export async function listAllPages(
  type: "check" | "guideline",
  projectRoot: string,
  copyPath: string,
): Promise<OmhlSuccess | OmhlFailure> {
  const nodes: unknown[] = [];
  let after: string | undefined;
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
    if (data.next_after_seq === undefined || data.next_after_seq === null) {
      break;
    }
    const next = String(data.next_after_seq);
    if (after !== undefined && next === after) {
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