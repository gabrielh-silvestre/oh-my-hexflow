import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import type { Profile } from "../fixtures/builder.ts";
import { CHECKS, TENANT } from "../fixtures/seed-files.ts";
import { isolatedEnv, panelArgs, postAction, startPanel, type PanelProcess } from "./helpers/panel.ts";
import { useProfile } from "./helpers/profile.ts";

type FilePreview = { file: string; diff: unknown[]; newContent: string };

const TOML = ".omhl/checks/dirty-timeout.toml";
const MD = ".omhl/checks/dirty-timeout.md";
const MD_CONTENT = "# Dirty timeout\n\nExplains why the timeout exists.\n";

function writeScript(profile: Profile, text: string): string {
  const file = path.join(profile.root, "draft-script.json");
  fs.writeFileSync(file, JSON.stringify({ toolCalls: [], text }));
  return file;
}

// The fixture ships no .md for the check; the rule under test needs one that already exists.
function addCommittedCheckDoc(profile: Profile): void {
  fs.writeFileSync(path.join(profile.projectDir, MD), MD_CONTENT);
  const git = (args: string[]) => execFileSync("git", args, { cwd: profile.projectDir, stdio: "pipe" });
  git(["add", MD]);
  git(["-c", "user.name=Panel Test", "-c", "user.email=panel-test@example.invalid", "commit", "-q", "-m", "docs: check doc"]);
}

function fileByPath(files: FilePreview[], file: string): FilePreview {
  const found = files.find((entry) => entry.file === file);
  expect(found, `preview lists ${file}`).toBeDefined();
  return found!;
}

describe("Drafted change request content goes only to the files the draft names", () => {
  const freshPrimary = useProfile("primary");
  let server: PanelProcess | undefined;

  afterEach(async () => {
    await server?.kill();
    server = undefined;
  });

  async function startWithDraft(profile: Profile, draft: string, xdgStateHome?: string): Promise<PanelProcess> {
    return startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({
        PANEL_LLM_PROVIDER: "scripted",
        PANEL_LLM_SCRIPT: writeScript(profile, draft),
        ...(xdgStateHome ? { XDG_STATE_HOME: xdgStateHome } : {}),
      }),
    });
  }

  it("should put a plain-text draft in the check toml and leave the check md unchanged", async () => {
    const profile = freshPrimary();
    addCommittedCheckDoc(profile);
    const draft = CHECKS["dirty-timeout"].replace("timeout_secs = 60", "timeout_secs = 180");
    server = await startWithDraft(profile, draft);

    const response = await postAction(server.port(), "preview_change_request", {
      id: "checks.dirty-timeout",
      prompt: "Raise the timeout",
    });

    expect(response.status).toBe(200);
    const files = (response.json() as { files: FilePreview[] }).files;
    expect(files.map((entry) => entry.file).sort()).toEqual([MD, TOML].sort());
    const toml = fileByPath(files, TOML);
    expect(toml.newContent).toBe(draft);
    expect(toml.diff.length).toBeGreaterThan(0);
    const md = fileByPath(files, MD);
    expect(md.newContent).toBe(MD_CONTENT);
    expect(md.diff).toEqual([]);
  });

  it("should keep the check md content when a JSON draft names only the toml", async () => {
    const profile = freshPrimary();
    addCommittedCheckDoc(profile);
    const newToml = CHECKS["dirty-timeout"].replace("timeout_secs = 60", "timeout_secs = 240");
    const draft = JSON.stringify({ [TOML]: newToml });
    server = await startWithDraft(profile, draft);

    const response = await postAction(server.port(), "preview_change_request", {
      id: "checks.dirty-timeout",
      prompt: "Raise the timeout",
    });

    expect(response.status).toBe(200);
    const files = (response.json() as { files: FilePreview[] }).files;
    expect(fileByPath(files, TOML).newContent).toBe(newToml);
    const md = fileByPath(files, MD);
    expect(md.newContent).toBe(MD_CONTENT);
    expect(md.diff).toEqual([]);
    expect(files.every((entry) => entry.newContent !== draft)).toBe(true);
  });

  it("should refuse a new check with 422 draft-incomplete when the JSON draft names only the toml", async () => {
    const profile = freshPrimary();
    const xdgStateHome = path.join(profile.root, "xdg-state");
    const draft = JSON.stringify({ ".omhl/checks/brand-new-check.toml": 'blocking = true\nhow = "New check"\n' });
    server = await startWithDraft(profile, draft, xdgStateHome);
    const queuePath = path.join(xdgStateHome, "omhl-panel", TENANT, "change-requests.jsonl");

    const response = await postAction(server.port(), "preview_change_request", {
      id: "checks.brand-new-check",
      prompt: "Create a check",
    });

    expect(response.status).toBe(422);
    expect(response.json()).toMatchObject({ error: { code: "draft-incomplete" } });
    const lines = fs.existsSync(queuePath) ? fs.readFileSync(queuePath, "utf8").split("\n").filter(Boolean) : [];
    expect(lines).toEqual([]);
  });
});
