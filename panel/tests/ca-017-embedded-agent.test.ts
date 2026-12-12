import fs from "node:fs";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { useProfile } from "./helpers/profile.ts";
import type { Profile } from "../fixtures/builder.ts";
import { getHealth, isolatedEnv, openEvents, panelArgs, postAgui, spawnPanel, startPanel, type PanelProcess, type SseEvent } from "./helpers/panel.ts";

type Script = { toolCalls: Array<{ name: string; args: Record<string, unknown> }>; text: string };

const AGUI_EVENT_TYPES = [
  "RUN_STARTED",
  "TEXT_MESSAGE_START",
  "TEXT_MESSAGE_CONTENT",
  "TEXT_MESSAGE_END",
  "TOOL_CALL_START",
  "TOOL_CALL_ARGS",
  "TOOL_CALL_END",
  "STATE_SNAPSHOT",
  "RUN_FINISHED",
  "RUN_ERROR",
];

const HIGHLIGHT_SCRIPT: Script = {
  toolCalls: [{ name: "highlight_items", args: { ids: ["checks.dirty-timeout"], reason: "Check bloqueante" } }],
  text: "Destaquei o check bloqueante.",
};

function scriptFile(profile: Profile, script: unknown): string {
  const file = path.join(profile.root, "agent-script.json");
  fs.writeFileSync(file, JSON.stringify(script));
  return file;
}

function typed(events: SseEvent[]): Array<Record<string, unknown>> {
  return events.map((event) => JSON.parse(event.data) as Record<string, unknown>);
}

describe("CA-017 embedded AG-UI agent and LLM configuration", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess | undefined;

  afterEach(async () => {
    await server?.kill();
    server = undefined;
  });

  it("should exit with code 1 and missing-llm-model for openai without a model", async () => {
    const profile = fresh();
    server = spawnPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ PANEL_LLM_PROVIDER: "openai" }),
    });

    const exit = await server.exited;

    expect(exit.code).toBe(1);
    expect(exit.stderr.trim().split("\n")).toHaveLength(1);
    expect(JSON.parse(exit.stderr.trim())).toEqual({
      error: { code: "missing-llm-model", message: "PANEL_LLM_MODEL é obrigatório quando PANEL_LLM_PROVIDER=openai." },
    });
  });

  it("should exit with code 1 and invalid-llm-provider for an unknown provider", async () => {
    const profile = fresh();
    server = spawnPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ PANEL_LLM_PROVIDER: "grok" }),
    });

    const exit = await server.exited;

    expect(exit.code).toBe(1);
    expect(JSON.parse(exit.stderr.trim())).toEqual({ error: { code: "invalid-llm-provider", message: expect.any(String) } });
  });

  it("should emit RUN_ERROR missing-llm-credentials for the default provider without an API key", async () => {
    const profile = fresh();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv(),
    });

    const events = typed(await postAgui(server.port(), [{ id: "m1", role: "user", content: "olá" }]));

    expect(events[0]).toMatchObject({ type: "RUN_STARTED" });
    expect(events.at(-1)).toEqual({ type: "RUN_ERROR", message: expect.any(String), code: "missing-llm-credentials" });
  });

  it("should emit RUN_ERROR missing-llm-credentials for openai with a model but without an API key", async () => {
    const profile = fresh();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ PANEL_LLM_PROVIDER: "openai", PANEL_LLM_MODEL: "gpt-test" }),
    });

    const events = typed(await postAgui(server.port(), [{ id: "m1", role: "user", content: "olá" }]));

    expect(events.at(-1)).toEqual({ type: "RUN_ERROR", message: expect.any(String), code: "missing-llm-credentials" });
  });

  it("should run the scripted tool calls through the dispatcher and emit STATE_SNAPSHOT", async () => {
    const profile = fresh();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ PANEL_LLM_PROVIDER: "scripted", PANEL_LLM_SCRIPT: scriptFile(profile, HIGHLIGHT_SCRIPT) }),
    });

    const events = typed(await postAgui(server.port(), [{ id: "m1", role: "user", content: "destaque" }]));

    const types = events.map((event) => event.type);
    expect(types[0]).toBe("RUN_STARTED");
    expect(types.at(-1)).toBe("RUN_FINISHED");
    expect(types.every((type) => AGUI_EVENT_TYPES.includes(String(type)))).toBe(true);
    expect(events.filter((event) => event.type === "TOOL_CALL_START").map((event) => event.toolCallName)).toEqual(["highlight_items"]);
    const snapshots = events.filter((event) => event.type === "STATE_SNAPSHOT").map((event) => event.snapshot);
    expect(snapshots.length).toBeGreaterThan(0);
    expect(snapshots.at(-1)).toMatchObject({
      state: { version: 2, lastActor: "embedded-agent", highlightedIds: ["checks.dirty-timeout"], highlightReason: "Check bloqueante" },
    });
    const text = events
      .filter((event) => event.type === "TEXT_MESSAGE_CONTENT")
      .map((event) => String(event.delta))
      .join("");
    expect(text).toBe(HIGHLIGHT_SCRIPT.text);
    expect(server.logs("agui_run")).toEqual([expect.objectContaining({ provider: "scripted", toolCalls: 1, ok: true })]);
  });

  it("should refuse a script that calls a tool outside the catalog before any tool runs", async () => {
    const profile = fresh();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({
        PANEL_LLM_PROVIDER: "scripted",
        PANEL_LLM_SCRIPT: scriptFile(profile, { toolCalls: [{ name: "shell", args: { command: "ls" } }], text: "never" }),
      }),
    });
    const events = openEvents(server.port());
    try {
      await events.nextNamed("snapshot");

      const run = typed(await postAgui(server.port(), [{ id: "m1", role: "user", content: "rode um comando" }]));

      expect(run[0]).toMatchObject({ type: "RUN_STARTED" });
      expect(run.at(-1)).toEqual({ type: "RUN_ERROR", message: expect.any(String), code: "invalid-llm-script" });
      expect(await events.idle(500)).toBeUndefined();
      expect(events.received.map((event) => event.event)).toEqual(["snapshot"]);
      expect(await getHealth(server.port()).then((health) => health.json())).toMatchObject({ version: 1 });
    } finally {
      events.close();
    }
  });

  it("should emit RUN_ERROR invalid-llm-script when the script file is missing", async () => {
    const profile = fresh();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ PANEL_LLM_PROVIDER: "scripted", PANEL_LLM_SCRIPT: path.join(profile.root, "no-such-script.json") }),
    });

    const events = typed(await postAgui(server.port(), [{ id: "m1", role: "user", content: "olá" }]));

    expect(events.at(-1)).toEqual({ type: "RUN_ERROR", message: expect.any(String), code: "invalid-llm-script" });
  });

  it.each([
    ["is missing text", { toolCalls: [{ name: "highlight_items", args: { ids: ["checks.dirty-timeout"] } }] }],
    ["is missing toolCalls", { text: "hello" }],
    ["has a tool call missing args", { toolCalls: [{ name: "highlight_items" }], text: "hello" }],
    ["has a tool call with non-object args", { toolCalls: [{ name: "highlight_items", args: "bad" }], text: "hello" }],
  ])("should emit RUN_ERROR invalid-llm-script before any tool call when the script %s", async (_label, badScript) => {
    const profile = fresh();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ PANEL_LLM_PROVIDER: "scripted", PANEL_LLM_SCRIPT: scriptFile(profile, badScript) }),
    });
    const events = openEvents(server.port());
    try {
      await events.nextNamed("snapshot");

      const run = typed(await postAgui(server.port(), [{ id: "m1", role: "user", content: "olá" }]));

      expect(run.at(-1)).toEqual({ type: "RUN_ERROR", message: expect.any(String), code: "invalid-llm-script" });
      expect(await events.idle(300)).toBeUndefined();
      expect(events.received.map((event) => event.event)).toEqual(["snapshot"]);
      expect(await getHealth(server.port()).then((health) => health.json())).toMatchObject({ version: 1 });
    } finally {
      events.close();
    }
  });
});
