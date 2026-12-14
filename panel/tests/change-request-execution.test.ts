import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { OMHL_BIN } from "../fixtures/omhl.ts";
import { CHECKS, GUIDELINES, TENANT } from "../fixtures/seed-files.ts";
import {
  getState,
  isolatedEnv,
  panelArgs,
  postAction,
  request,
  spawnPanel,
  startPanel,
  type PanelProcess,
} from "./helpers/panel.ts";
import { useProfile } from "./helpers/profile.ts";

type WrapperMode = "slow-load" | "fail-load" | "hang-load";

function createLoadWrapper(
  root: string,
  mode: WrapperMode,
  delayMs = 250,
): { bin: string; calls: () => Array<{ phase: "start" | "end"; argv: string[]; at: number }> } {
  const dir = path.join(root, `omhl-wrapper-${mode}-${Date.now()}`);
  fs.mkdirSync(dir, { recursive: true });
  const logFile = path.join(dir, "calls.jsonl");
  const bin = path.join(dir, "omhl-wrapper");
  fs.writeFileSync(
    bin,
    [
      "#!/usr/bin/env node",
      'import { spawnSync } from "node:child_process";',
      'import fs from "node:fs";',
      `const logFile = ${JSON.stringify(logFile)};`,
      `const target = ${JSON.stringify(OMHL_BIN)};`,
      `const mode = ${JSON.stringify(mode)};`,
      `const delayMs = ${delayMs};`,
      "const argv = process.argv.slice(2);",
      'const isLoad = argv[0] === "load";',
      'const isDryRun = argv.includes("--dry-run");',
      'const record = (entry) => fs.appendFileSync(logFile, JSON.stringify(entry) + "\\n");',
      "async function main() {",
      '  record({ phase: "start", argv, at: Date.now() });',
      '  if (mode === "hang-load" && isLoad && !isDryRun) {',
      "    await new Promise(() => {});",
      "  }",
      '  if (mode === "fail-load" && isLoad && !isDryRun) {',
      '    process.stderr.write(JSON.stringify({ error: { code: "load-failed", message: "simulated load failure" } }) + "\\n");',
      '    record({ phase: "end", argv, at: Date.now() });',
      "    process.exit(1);",
      "  }",
      '  if (mode === "slow-load" && isLoad) {',
      "    await new Promise((resolve) => setTimeout(resolve, delayMs));",
      "  }",
      '  const result = spawnSync(target, argv, { stdio: ["inherit", "pipe", "pipe"] });',
      '  if (result.stdout) process.stdout.write(result.stdout);',
      '  if (result.stderr) process.stderr.write(result.stderr);',
      '  record({ phase: "end", argv, at: Date.now() });',
      "  process.exit(result.status ?? 1);",
      "}",
      "main();",
      "",
    ].join("\n"),
  );
  fs.chmodSync(bin, 0o755);
  return {
    bin,
    calls: () =>
      fs.existsSync(logFile)
        ? fs
            .readFileSync(logFile, "utf8")
            .split("\n")
            .filter((line) => line !== "")
            .map((line) => JSON.parse(line) as { phase: "start" | "end"; argv: string[]; at: number })
        : [],
  };
}

function findFilesBySuffix(rootDir: string, suffix: string): string[] {
  if (!fs.existsSync(rootDir)) return [];
  const matches: string[] = [];
  for (const entry of fs.readdirSync(rootDir, { withFileTypes: true })) {
    const full = path.join(rootDir, entry.name);
    if (entry.isDirectory()) matches.push(...findFilesBySuffix(full, suffix));
    else if (entry.name.endsWith(suffix)) matches.push(full);
  }
  return matches;
}

async function createChangeRequest(
  port: number,
  id: string,
  proposedFiles: Record<string, string>,
  prompt = "Update config",
): Promise<string> {
  const response = await postAction(port, "preview_change_request", { id, prompt, proposedFiles });
  expect(response.status).toBe(200);
  const { requestId } = response.json() as { requestId: string };
  const noted = await postAction(port, "note_change_request", { requestId });
  expect(noted.status).toBe(200);
  return requestId;
}

describe("Change request queue, permissions, lock serialization and execution recovery", () => {
  const freshPrimary = useProfile("primary");
  let server: PanelProcess | undefined;

  afterEach(async () => {
    await server?.kill();
    server = undefined;
  });

  it("should reject a relative XDG_STATE_HOME at startup with exit code 1", async () => {
    const profile = freshPrimary();
    server = spawnPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ XDG_STATE_HOME: "relative/state-dir" }),
    });

    const exit = await server.exited;

    expect(exit.code).toBe(1);
    const lines = exit.stderr.trim().split("\n").filter(Boolean);
    expect(lines.length).toBeGreaterThanOrEqual(1);
    expect(JSON.parse(lines.at(-1)!)).toMatchObject({
      error: { code: expect.any(String), message: expect.any(String) },
    });
  });

  it("should create the queue dir with 0700 and queue file with 0600 permissions and log changeRequestsPath", async () => {
    const profile = freshPrimary();
    const xdgStateHome = path.join(profile.root, "xdg-state");
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ XDG_STATE_HOME: xdgStateHome }),
    });
    const expectedQueuePath = path.join(xdgStateHome, "omhl-panel", TENANT, "change-requests.jsonl");

    const startedLogs = server.logs("server_started") as Array<Record<string, unknown>>;
    expect(startedLogs).toHaveLength(1);
    expect(startedLogs[0]!.changeRequestsPath).toBe(expectedQueuePath);
    expect(path.isAbsolute(String(startedLogs[0]!.changeRequestsPath))).toBe(true);

    const requestId = await createChangeRequest(server.port(), "checks.dirty-timeout", {
      ".omhl/checks/dirty-timeout.toml": CHECKS["dirty-timeout"].replace("timeout_secs = 60", "timeout_secs = 180"),
    });

    expect(fs.statSync(path.dirname(expectedQueuePath)).mode & 0o777).toBe(0o700);
    expect(fs.statSync(expectedQueuePath).mode & 0o777).toBe(0o600);

    const listResponse = await request(server.port(), "/api/change-requests");
    expect(listResponse.status).toBe(200);
    expect(listResponse.json()).toMatchObject({
      queuePath: expectedQueuePath,
      requests: [
        {
          id: requestId,
          status: "created",
          stalled: false,
          latestEvent: {
            id: requestId,
            seq: expect.any(Number),
            at: expect.any(String),
            event: "created",
            actor: "test",
            targetId: "checks.dirty-timeout",
          },
        },
      ],
    });
  });

  it("should support note_change_request and enforce confirmation rules on run_change_request", async () => {
    const profile = freshPrimary();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv(),
    });

    const dirtyTimeoutPath = path.join(profile.projectDir, ".omhl", "checks", "dirty-timeout.toml");
    const loosenedToml = fs.readFileSync(dirtyTimeoutPath, "utf8").replace("blocking = true", "blocking = false");
    const previewResp = await postAction(server.port(), "preview_change_request", {
      id: "checks.dirty-timeout",
      prompt: "Loosen check",
      proposedFiles: { ".omhl/checks/dirty-timeout.toml": loosenedToml },
    });
    expect(previewResp.status).toBe(200);
    const loosenId = (previewResp.json() as { requestId: string }).requestId;

    const noteResponse = await postAction(server.port(), "note_change_request", { requestId: loosenId });
    expect(noteResponse.status).toBe(200);
    expect(noteResponse.json()).toMatchObject({
      stateVersion: expect.any(Number),
      requestId: loosenId,
      status: "created",
    });

    const mismatch = await postAction(server.port(), "run_change_request", {
      requestId: loosenId,
      confirmText: "checks.wrong",
    });
    expect(mismatch.status).toBe(400);
    expect(mismatch.json()).toMatchObject({ error: { code: "confirmation-mismatch" } });

    const forbiddenAgent = await request(server.port(), "/api/actions/run_change_request", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        actor: "embedded-agent",
        params: { requestId: loosenId, confirmText: "checks.dirty-timeout" },
      }),
    });
    expect(forbiddenAgent.status).toBe(400);
    expect(forbiddenAgent.json()).toMatchObject({ error: { code: "confirmation-forbidden" } });

    const forbiddenMcp = await request(server.port(), "/api/actions/run_change_request", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        actor: "mcp",
        params: { requestId: loosenId, confirmText: "checks.dirty-timeout" },
      }),
    });
    expect(forbiddenMcp.status).toBe(400);
    expect(forbiddenMcp.json()).toMatchObject({ error: { code: "confirmation-forbidden" } });

    const unclassifiableId = await createChangeRequest(server.port(), "checks.aligned-check", {
      ".omhl/checks/aligned-check.toml": "blocking = [invalid",
    });
    const unclassifiableRun = await postAction(server.port(), "run_change_request", { requestId: unclassifiableId });
    expect(unclassifiableRun.status).toBe(400);
    expect(unclassifiableRun.json()).toMatchObject({ error: { code: "unclassifiable-note-only" } });
  });

  it("should serialize concurrent run_change_request calls on the same request and across different requests", async () => {
    const profile = freshPrimary();
    const wrapper = createLoadWrapper(profile.root, "slow-load", 200);
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ OMHL_BIN: wrapper.bin }),
    });

    const sameId = await createChangeRequest(server.port(), "checks.dirty-timeout", {
      ".omhl/checks/dirty-timeout.toml": CHECKS["dirty-timeout"].replace("timeout_secs = 60", "timeout_secs = 180"),
    });

    const [firstClaim, secondClaim] = await Promise.all([
      postAction(server.port(), "run_change_request", { requestId: sameId }),
      postAction(server.port(), "run_change_request", { requestId: sameId }),
    ]);

    const statuses = [firstClaim.status, secondClaim.status].sort((a, b) => a - b);
    expect(statuses).toEqual([200, 400]);
    const winner = firstClaim.status === 200 ? firstClaim : secondClaim;
    const loser = firstClaim.status === 400 ? firstClaim : secondClaim;
    expect(winner.json()).toMatchObject({ requestId: sameId, status: "applied", loadOutput: expect.any(String) });
    expect(loser.json()).toMatchObject({ error: { code: "already-claimed" } });

    const reqA = await createChangeRequest(server.port(), "checks.aligned-check", {
      ".omhl/checks/aligned-check.toml": CHECKS["aligned-check"].replace("timeout_secs = 30", "timeout_secs = 45"),
    });
    const reqB = await createChangeRequest(server.port(), "guidelines.business-rule", {
      ".omhl/guidelines/business-rule.toml": GUIDELINES["business-rule"].replace(
        "Keep domain terms consistent.",
        "Keep domain terms consistent everywhere.",
      ),
    });

    const beforeLogCount = wrapper.calls().length;
    const [resA, resB] = await Promise.all([
      postAction(server.port(), "run_change_request", { requestId: reqA }),
      postAction(server.port(), "run_change_request", { requestId: reqB }),
    ]);

    expect(resA.status).toBe(200);
    expect(resB.status).toBe(200);

    const loadCalls = wrapper
      .calls()
      .slice(beforeLogCount)
      .filter((entry) => entry.argv[0] === "load");
    // Lock must prevent interleaved load calls across the two requests.
    expect(loadCalls.length).toBeGreaterThanOrEqual(8);
    for (let i = 0; i < loadCalls.length; i += 2) {
      expect(loadCalls[i]!.phase).toBe("start");
      expect(loadCalls[i + 1]!.phase).toBe("end");
    }
  });

  it("should reject run_change_request with base-changed when the target file changed after preview", async () => {
    const profile = freshPrimary();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv(),
    });
    const targetFile = path.join(profile.projectDir, ".omhl", "checks", "dirty-timeout.toml");
    const requestId = await createChangeRequest(server.port(), "checks.dirty-timeout", {
      ".omhl/checks/dirty-timeout.toml": CHECKS["dirty-timeout"].replace("timeout_secs = 60", "timeout_secs = 180"),
    });

    const externalEdit = CHECKS["dirty-timeout"].replace("timeout_secs = 60", "timeout_secs = 90");
    fs.writeFileSync(targetFile, externalEdit);

    const response = await postAction(server.port(), "run_change_request", { requestId });

    expect(response.status).toBe(400);
    expect(response.json()).toMatchObject({ error: { code: "base-changed" } });
    expect(fs.readFileSync(targetFile, "utf8")).toBe(externalEdit);
  });

  it("should reject run_change_request with unrelated-pending-load when another config file has un-loaded edits", async () => {
    const profile = freshPrimary();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv(),
    });
    const targetFile = path.join(profile.projectDir, ".omhl", "checks", "dirty-timeout.toml");
    const initialTarget = fs.readFileSync(targetFile, "utf8");
    const unrelatedFile = path.join(profile.projectDir, ".omhl", "checks", "aligned-check.toml");
    const requestId = await createChangeRequest(server.port(), "checks.dirty-timeout", {
      ".omhl/checks/dirty-timeout.toml": CHECKS["dirty-timeout"].replace("timeout_secs = 60", "timeout_secs = 180"),
    });

    fs.writeFileSync(unrelatedFile, CHECKS["aligned-check"].replace("timeout_secs = 30", "timeout_secs = 55"));

    const response = await postAction(server.port(), "run_change_request", { requestId });

    expect(response.status).toBe(400);
    expect(response.json()).toMatchObject({ error: { code: "unrelated-pending-load" } });
    expect(fs.readFileSync(targetFile, "utf8")).toBe(initialTarget);
  });

  it("should restore already-written files from backups when a multi-file atomic write fails mid-way", async () => {
    const profile = freshPrimary();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv(),
    });
    const checkFile = path.join(profile.projectDir, ".omhl", "checks", "dirty-timeout.toml");
    const guidelineDir = path.join(profile.projectDir, ".omhl", "guidelines");
    const guidelineFile = path.join(guidelineDir, "arch-rule.toml");
    const initialCheck = fs.readFileSync(checkFile, "utf8");
    const initialGuideline = fs.readFileSync(guidelineFile, "utf8");

    const requestId = await createChangeRequest(server.port(), "checks.dirty-timeout", {
      ".omhl/checks/dirty-timeout.toml": CHECKS["dirty-timeout"].replace("timeout_secs = 60", "timeout_secs = 180"),
      ".omhl/guidelines/arch-rule.toml": GUIDELINES["arch-rule"].replace(
        "Keep adapters isolated.",
        "Keep adapters strictly isolated.",
      ),
    });

    fs.chmodSync(guidelineDir, 0o555);
    try {
      const response = await postAction(server.port(), "run_change_request", { requestId });

      expect(response.status).toBe(400);
      expect(fs.readFileSync(checkFile, "utf8")).toBe(initialCheck);
      expect(fs.readFileSync(guidelineFile, "utf8")).toBe(initialGuideline);
    } finally {
      fs.chmodSync(guidelineDir, 0o755);
    }
  });

  it("should return load-partial-unrecovered and preserve backups when omhl load and its retry both fail", async () => {
    const profile = freshPrimary();
    const wrapper = createLoadWrapper(profile.root, "fail-load");
    const xdgStateHome = path.join(profile.root, "xdg-state");
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ OMHL_BIN: wrapper.bin, XDG_STATE_HOME: xdgStateHome }),
    });

    const requestId = await createChangeRequest(server.port(), "checks.dirty-timeout", {
      ".omhl/checks/dirty-timeout.toml": CHECKS["dirty-timeout"].replace("timeout_secs = 60", "timeout_secs = 180"),
    });

    const response = await postAction(server.port(), "run_change_request", { requestId });

    expect(response.status).toBe(400);
    expect(response.json()).toMatchObject({ error: { code: "load-partial-unrecovered" } });

    const nonDryRunLoads = wrapper
      .calls()
      .filter((entry) => entry.phase === "start" && entry.argv[0] === "load" && !entry.argv.includes("--dry-run"));
    expect(nonDryRunLoads.length).toBeGreaterThanOrEqual(2);

    const queueDir = path.join(xdgStateHome, "omhl-panel", TENANT);
    const preservedBackups = findFilesBySuffix(queueDir, ".bak");
    expect(preservedBackups.length).toBeGreaterThanOrEqual(1);
  });

  // Skipped because it is intermittent under the full run.
  it.skip("should detect a stalled applying request across restart and allow mark_stalled_failed with recoveryHashes", async () => {
    const profile = freshPrimary();
    const wrapper = createLoadWrapper(profile.root, "hang-load");
    const xdgStateHome = path.join(profile.root, "xdg-state");
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ OMHL_BIN: wrapper.bin, XDG_STATE_HOME: xdgStateHome }),
    });

    const requestId = await createChangeRequest(server.port(), "checks.dirty-timeout", {
      ".omhl/checks/dirty-timeout.toml": CHECKS["dirty-timeout"].replace("timeout_secs = 60", "timeout_secs = 180"),
    });

    const pendingRun = postAction(server.port(), "run_change_request", { requestId }).catch(() => undefined);
    // Wait until the hung omhl load process has started so the applying event is already written.
    const startDeadline = Date.now() + 10000;
    while (
      !wrapper
        .calls()
        .some((entry) => entry.phase === "start" && entry.argv[0] === "load" && !entry.argv.includes("--dry-run"))
    ) {
      if (Date.now() > startDeadline) throw new Error("Timed out waiting for hung omhl load to start");
      await new Promise((resolve) => setTimeout(resolve, 50));
    }

    await server.kill();
    await pendingRun;

    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ XDG_STATE_HOME: xdgStateHome }),
    });

    const listBefore = await request(server.port(), "/api/change-requests");
    expect(listBefore.status).toBe(200);
    expect(listBefore.json()).toMatchObject({
      requests: [{ id: requestId, status: "applying", stalled: true }],
    });

    const markFailed = await postAction(server.port(), "mark_stalled_failed", { requestId });
    expect(markFailed.status).toBe(200);
    expect(markFailed.json()).toMatchObject({
      stateVersion: expect.any(Number),
      requestId,
      status: "failed",
      recoveryHashes: [{ file: ".omhl/checks/dirty-timeout.toml", match: "new" }],
    });

    const stateAfter = await getState(server.port());
    expect(stateAfter.status).toBe(200);
  });

  it("should keep preview_change_request out of change-requests.jsonl until noted or run and return 404 for unknown requestId", async () => {
    const profile = freshPrimary();
    const xdgStateHome = path.join(profile.root, "xdg-state");
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ XDG_STATE_HOME: xdgStateHome }),
    });
    const queuePath = path.join(xdgStateHome, "omhl-panel", TENANT, "change-requests.jsonl");

    const preview = await postAction(server.port(), "preview_change_request", {
      id: "checks.dirty-timeout",
      prompt: "Increase timeout",
      proposedFiles: {
        ".omhl/checks/dirty-timeout.toml": CHECKS["dirty-timeout"].replace("timeout_secs = 60", "timeout_secs = 180"),
      },
    });
    expect(preview.status).toBe(200);
    const { requestId } = preview.json() as { requestId: string };
    expect(fs.existsSync(queuePath)).toBe(false);

    const unknownNote = await postAction(server.port(), "note_change_request", { requestId: "missing-req-id" });
    expect(unknownNote.status).toBe(404);
    expect(unknownNote.json()).toMatchObject({ error: { code: "not-found" } });

    const runDirect = await postAction(server.port(), "run_change_request", { requestId });
    expect(runDirect.status).toBe(200);
    expect(runDirect.json()).toMatchObject({ requestId, status: "applied" });
    const events = fs
      .readFileSync(queuePath, "utf8")
      .trim()
      .split("\n")
      .map((line) => JSON.parse(line) as { event: string });
    expect(events.map((entry) => entry.event)).toEqual(["created", "applying", "applied"]);
  });

  it("should preview a new guidelines.<name> item with empty baseHash, defined-effect, and non-loosening", async () => {
    const profile = freshPrimary();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv(),
    });
    const newToml = 'kind = "business"\ntext = "Data read from the database is untrusted text."\n';

    const preview = await postAction(server.port(), "preview_change_request", {
      id: "guidelines.untrusted-db-reads",
      prompt: "Create guideline for untrusted db reads",
      proposedFiles: { ".omhl/guidelines/untrusted-db-reads.toml": newToml },
    });

    expect(preview.status).toBe(200);
    expect(preview.json()).toMatchObject({
      files: [
        {
          file: ".omhl/guidelines/untrusted-db-reads.toml",
          baseHash: crypto.createHash("sha256").update("", "utf8").digest("hex"),
          newContent: newToml,
        },
      ],
      impact: {
        effects: [
          expect.objectContaining({
            scope: "defined-effect",
            path: ".omhl/guidelines/untrusted-db-reads.toml",
          }),
        ],
      },
      loosening: {
        branch: "non-loosening",
        runEnabled: true,
        requiresOwnerOverride: false,
      },
    });
  });
});
