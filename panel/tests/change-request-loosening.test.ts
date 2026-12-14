import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import type { Profile } from "../fixtures/builder.ts";
import { CHECKS, WORKFLOW } from "../fixtures/seed-files.ts";
import { classifyLoosening, validateLooseningConfirmation } from "../src/server/loosening.ts";
import { computePredictedImpact } from "../src/server/predicted-impact.ts";
import type {
  ChangeRequestFilePreview,
  LooseningClassification,
  PredictedImpact,
} from "../web/src/state/types-requests.ts";
import {
  callTool,
  getState,
  isolatedEnv,
  mcpCall,
  panelArgs,
  postAction,
  postAgui,
  startPanel,
  toolResult,
  type PanelProcess,
  type SseEvent,
} from "./helpers/panel.ts";
import { useProfile } from "./helpers/profile.ts";

function sha256(text: string): string {
  return crypto.createHash("sha256").update(text, "utf8").digest("hex");
}

function makePreview(projectRoot: string, relFile: string, newContent: string): ChangeRequestFilePreview {
  const fullPath = path.join(projectRoot, relFile);
  const current = fs.existsSync(fullPath) ? fs.readFileSync(fullPath, "utf8") : "";
  return {
    file: relFile,
    baseHash: sha256(current),
    diff: [{ path: relFile, op: "replace", before: current, after: newContent }],
    newHash: sha256(newContent),
    newContent,
  };
}

function writeScript(profile: Profile, script: unknown): string {
  const file = path.join(profile.root, "agui-script.json");
  fs.writeFileSync(file, JSON.stringify(script));
  return file;
}

function typedEvents(events: SseEvent[]): Array<Record<string, unknown>> {
  return events.map((event) => JSON.parse(event.data) as Record<string, unknown>);
}

describe("Change request preview, PredictedImpact, loosening classification and agent/MCP blocks", () => {
  const freshPrimary = useProfile("primary");
  let server: PanelProcess | undefined;

  afterEach(async () => {
    await server?.kill();
    server = undefined;
  });

  it("should return preview files with baseHash, diff, newHash, newContent, impact and loosening", async () => {
    const profile = freshPrimary();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv(),
    });
    const nextToml = CHECKS["dirty-timeout"].replace("timeout_secs = 60", "timeout_secs = 180");

    const response = await postAction(server.port(), "preview_change_request", {
      id: "checks.dirty-timeout",
      prompt: "Increase timeout to 120s",
      proposedFiles: { ".omhl/checks/dirty-timeout.toml": nextToml },
    });

    expect(response.status).toBe(200);
    const body = response.json() as {
      stateVersion: number;
      requestId: string;
      files: ChangeRequestFilePreview[];
      impact: PredictedImpact;
      loosening: LooseningClassification;
    };
    expect(typeof body.stateVersion).toBe("number");
    expect(body.requestId).toBeTruthy();
    expect(body.files).toHaveLength(1);
    expect(body.files[0]).toMatchObject({
      file: ".omhl/checks/dirty-timeout.toml",
      baseHash: expect.any(String),
      newHash: expect.any(String),
      newContent: nextToml,
    });
    expect(body.files[0]!.baseHash).not.toBe(body.files[0]!.newHash);
    expect(Array.isArray(body.files[0]!.diff)).toBe(true);
    expect(body.impact).toMatchObject({
      openWorkItems: "undetermined",
      effects: expect.any(Array),
    });
    expect(body.loosening).toMatchObject({
      branch: "non-loosening",
      runEnabled: true,
      requiresOwnerOverride: false,
    });
  });

  it("should reject preview_change_request with 400 invalid-target for non-config files", async () => {
    const profile = freshPrimary();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv(),
    });

    const response = await postAction(server.port(), "preview_change_request", {
      id: "README.md",
      prompt: "Edit readme",
      proposedFiles: { "README.md": "# Edited" },
    });

    expect(response.status).toBe(400);
    expect(response.json()).toMatchObject({ error: { code: "invalid-target" } });
  });

  it("should compute PredictedImpact with undetermined openWorkItems from current files and live database", () => {
    const profile = freshPrimary();
    const nextToml = CHECKS["dirty-timeout"].replace("timeout_secs = 60", "timeout_secs = 180");
    const preview = makePreview(profile.projectDir, ".omhl/checks/dirty-timeout.toml", nextToml);

    const impact = computePredictedImpact({
      projectRoot: profile.projectDir,
      sqliteCtx: null,
      files: [preview],
    });

    expect(impact.openWorkItems).toBe("undetermined");
    expect(Array.isArray(impact.effects)).toBe(true);
    expect(impact.effects).toContainEqual(
      expect.objectContaining({ scope: "rule-count", path: expect.stringContaining("timeout_secs"), ids: expect.arrayContaining(["checks.dirty-timeout"]) }),
    );
    for (const effect of impact.effects) {
      expect(["rule-count", "defined-effect", "undetermined"]).toContain(effect.scope);
      expect(typeof effect.path).toBe("string");
    }
  });

  it("should classify check-loosening when a blocking check becomes non-blocking", async () => {
    const profile = freshPrimary();
    const loosened = CHECKS["dirty-timeout"].replace("blocking = true", "blocking = false");
    const files = [makePreview(profile.projectDir, ".omhl/checks/dirty-timeout.toml", loosened)];
    const impact = computePredictedImpact({ projectRoot: profile.projectDir, sqliteCtx: null, files });

    const classification = await classifyLoosening({
      projectRoot: profile.projectDir,
      effectiveDbPath: profile.dbPath,
      omhlDataRoot: path.dirname(profile.dbPath),
      files,
      impact,
      sqliteCtx: null,
    });

    expect(classification).toMatchObject({
      branch: "check-loosening",
      runEnabled: true,
      requiresOwnerOverride: true,
      confirmationKind: "check-id",
      expectedConfirmation: "checks.dirty-timeout",
    });
  });

  it("should classify gate-loosening when a native check is removed from workflow.toml", async () => {
    const profile = freshPrimary();
    const withoutNative = `version = 1\n[native]\nchecks = []\n`;
    const files = [makePreview(profile.projectDir, ".omhl/workflow.toml", withoutNative)];
    const impact = computePredictedImpact({ projectRoot: profile.projectDir, sqliteCtx: null, files });

    const classification = await classifyLoosening({
      projectRoot: profile.projectDir,
      effectiveDbPath: profile.dbPath,
      omhlDataRoot: path.dirname(profile.dbPath),
      files,
      impact,
      sqliteCtx: null,
    });

    expect(classification).toMatchObject({
      branch: "gate-loosening",
      runEnabled: true,
      requiresOwnerOverride: false,
      confirmationKind: "check-id",
      expectedConfirmation: "checks.ci-green-before-merge",
    });
  });

  it("should classify gate-key-loosening when a workflow gate key is disabled", async () => {
    const profile = freshPrimary();
    const workflowPath = path.join(profile.projectDir, ".omhl", "workflow.toml");
    fs.writeFileSync(
      workflowPath,
      `${WORKFLOW}\n[creation_gate]\nenabled = true\n`,
    );
    const disabledGate = `${WORKFLOW}\n[creation_gate]\nenabled = false\n`;
    const files = [makePreview(profile.projectDir, ".omhl/workflow.toml", disabledGate)];
    const impact = computePredictedImpact({ projectRoot: profile.projectDir, sqliteCtx: null, files });

    const classification = await classifyLoosening({
      projectRoot: profile.projectDir,
      effectiveDbPath: profile.dbPath,
      omhlDataRoot: path.dirname(profile.dbPath),
      files,
      impact,
      sqliteCtx: null,
    });

    expect(classification).toMatchObject({
      branch: "gate-key-loosening",
      runEnabled: true,
      requiresOwnerOverride: false,
      confirmationKind: "gate-key",
      expectedConfirmation: "creation_gate.enabled",
    });
  });

  it("should classify unclassifiable and disable run when proposed TOML cannot be parsed", async () => {
    const profile = freshPrimary();
    const files = [makePreview(profile.projectDir, ".omhl/checks/dirty-timeout.toml", "blocking = [invalid")];
    const impact = computePredictedImpact({ projectRoot: profile.projectDir, sqliteCtx: null, files });

    const classification = await classifyLoosening({
      projectRoot: profile.projectDir,
      effectiveDbPath: profile.dbPath,
      omhlDataRoot: path.dirname(profile.dbPath),
      files,
      impact,
      sqliteCtx: null,
    });

    expect(classification).toMatchObject({
      branch: "unclassifiable",
      runEnabled: false,
    });
  });

  it("should classify reverse transitions (tightening) as non-loosening", async () => {
    const profile = freshPrimary();
    const tightened = CHECKS["aligned-check"].replace("blocking = false", "blocking = true");
    const files = [makePreview(profile.projectDir, ".omhl/checks/aligned-check.toml", tightened)];
    const impact = computePredictedImpact({ projectRoot: profile.projectDir, sqliteCtx: null, files });

    const classification = await classifyLoosening({
      projectRoot: profile.projectDir,
      effectiveDbPath: profile.dbPath,
      omhlDataRoot: path.dirname(profile.dbPath),
      files,
      impact,
      sqliteCtx: null,
    });

    expect(classification).toMatchObject({
      branch: "non-loosening",
      runEnabled: true,
      requiresOwnerOverride: false,
    });
  });

  it("should refuse unconfirmed loosening runs and accept exact confirmation in validateLooseningConfirmation", () => {
    const checkLoosening: LooseningClassification = {
      branch: "check-loosening",
      runEnabled: true,
      requiresOwnerOverride: true,
      confirmationKind: "check-id",
      expectedConfirmation: "checks.dirty-timeout",
    };
    const gateLoosening: LooseningClassification = {
      branch: "gate-loosening",
      runEnabled: true,
      requiresOwnerOverride: false,
      confirmationKind: "check-id",
      expectedConfirmation: "checks.ci-green-before-merge",
    };
    const gateKeyLoosening: LooseningClassification = {
      branch: "gate-key-loosening",
      runEnabled: true,
      requiresOwnerOverride: false,
      confirmationKind: "gate-key",
      expectedConfirmation: "creation_gate.enabled",
    };
    const nonLoosening: LooseningClassification = {
      branch: "non-loosening",
      runEnabled: true,
      requiresOwnerOverride: false,
    };
    const unclassifiable: LooseningClassification = {
      branch: "unclassifiable",
      runEnabled: false,
      requiresOwnerOverride: false,
    };

    expect(validateLooseningConfirmation(nonLoosening, "")).toBe(true);
    expect(validateLooseningConfirmation(unclassifiable, "checks.dirty-timeout")).toBe(false);

    expect(validateLooseningConfirmation(checkLoosening, "")).toBe(false);
    expect(validateLooseningConfirmation(checkLoosening, "checks.wrong")).toBe(false);
    expect(validateLooseningConfirmation(checkLoosening, " checks.dirty-timeout ")).toBe(true);

    expect(validateLooseningConfirmation(gateLoosening, "")).toBe(false);
    expect(validateLooseningConfirmation(gateLoosening, "checks.ci-green-before-merge")).toBe(true);

    expect(validateLooseningConfirmation(gateKeyLoosening, "git.hooks")).toBe(false);
    expect(validateLooseningConfirmation(gateKeyLoosening, "creation_gate.enabled")).toBe(true);
  });

  it("should not expose change-request preview or confirmation tools over MCP", async () => {
    const profile = freshPrimary();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv(),
    });

    const listResponse = await mcpCall(server.port(), { jsonrpc: "2.0", id: 1, method: "tools/list" });
    const callResponse = await callTool(server.port(), "preview_change_request", {
      id: "checks.dirty-timeout",
      prompt: "Loosen",
    });

    expect(listResponse.status).toBe(200);
    const toolNames = ((listResponse.json() as { result: { tools: Array<{ name: string }> } }).result.tools).map(
      (tool) => tool.name,
    );
    expect(toolNames).not.toContain("preview_change_request");
    expect(toolNames).not.toContain("run_change_request");
    expect(toolNames).not.toContain("summarize_item");
    expect(toolResult(callResponse).isError).toBe(true);
  });

  it("should block the embedded AG-UI agent from calling preview or confirmation tools", async () => {
    const profile = freshPrimary();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({
        PANEL_LLM_PROVIDER: "scripted",
        PANEL_LLM_SCRIPT: writeScript(profile, {
          toolCalls: [{ name: "preview_change_request", args: { id: "checks.dirty-timeout", prompt: "Loosen" } }],
          text: "never",
        }),
      }),
    });
    const boot = (await getState(server.port(), { bootstrap: true })).json() as { windowId: string };

    const events = typedEvents(
      await postAgui(server.port(), [{ id: "m1", role: "user", content: "loosen check" }], boot.windowId),
    );

    expect(events[0]).toMatchObject({ type: "RUN_STARTED" });
    expect(events.at(-1)).toEqual({
      type: "RUN_ERROR",
      message: expect.any(String),
      code: "invalid-llm-script",
    });
  });
});
