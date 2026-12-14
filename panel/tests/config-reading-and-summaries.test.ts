import fs from "node:fs";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import type { Profile } from "../fixtures/builder.ts";
import {
  buildConfigReading,
  extractNativeBlock,
  getCachedAgentSummary,
  MECHANICAL_LABELS,
  putCachedAgentSummary,
} from "../src/server/config-reading.ts";
import { renderJson } from "../src/server/omhl-cli.ts";
import type { ConfigItem, ConfigReading } from "../web/src/state/types-requests.ts";
import type { Item } from "./helpers/actions.ts";
import { getState, isolatedEnv, panelArgs, postAction, startPanel, type PanelProcess } from "./helpers/panel.ts";
import { useProfile } from "./helpers/profile.ts";

function makeItem(overrides: Partial<Item> & { id: string; type: string }): Item {
  return {
    origin: "file",
    alignment: "aligned",
    historyAvailable: true,
    fileValue: null,
    dbValue: null,
    ...overrides,
  };
}

function writeAgentScript(profile: Profile, text: string): string {
  const file = path.join(profile.root, "summary-script.json");
  fs.writeFileSync(file, JSON.stringify({ toolCalls: [], text }));
  return file;
}

describe("Config reading, native extraction and agent summaries", () => {
  const freshPrimary = useProfile("primary");
  let server: PanelProcess | undefined;

  afterEach(async () => {
    await server?.kill();
    server = undefined;
  });

  it("should expose the closed pt-BR labels for all five mechanical concern/variant pairs", () => {
    expect(MECHANICAL_LABELS).toEqual({
      "test/suite": "Executa os testes",
      "style/lint": "Verifica regras de escrita",
      "style/format": "Confere a formatação",
      "compile/validate": "Confere se compila",
      "compile/build": "Gera o build",
    });
  });

  it.each([
    ["test", "suite", "Executa os testes"],
    ["style", "lint", "Verifica regras de escrita"],
    ["style", "format", "Confere a formatação"],
    ["compile", "validate", "Confere se compila"],
    ["compile", "build", "Gera o build"],
  ])("should build pt-BR reading and facts for mechanical check %s/%s", (concern, variant, expectedDescription) => {
    const item = makeItem({
      id: `checks.${concern}-${variant}`,
      type: "check",
      fileValue: {
        data: {
          concern,
          variant,
          blocking: true,
          timeout_secs: 45,
          when: { event: "before-commit" },
        },
        after: ["checks.aligned-check"],
      },
    });

    const reading = buildConfigReading(item);

    expect(reading.description).toBe(expectedDescription);
    expect(reading.facts).toEqual({
      blocking: true,
      event: "before-commit",
      timeoutSecs: 45,
      after: ["checks.aligned-check"],
    });
  });

  it("should use data.text for guidelines and how for text checks", () => {
    const guideline = makeItem({
      id: "guidelines.business-rule",
      type: "guideline",
      fileValue: { data: { kind: "business", text: "Keep domain terms consistent." }, after: [] },
    });
    const textCheck = makeItem({
      id: "checks.dirty-timeout",
      type: "check",
      fileValue: {
        data: { how: "Dirty timeout check", blocking: true, timeout_secs: 60, when: { event: "before-commit" } },
        after: [],
      },
    });

    const guidelineReading = buildConfigReading(guideline);
    const checkReading = buildConfigReading(textCheck);

    expect(guidelineReading.description).toBe("Keep domain terms consistent.");
    expect(checkReading.description).toBe("Dirty timeout check");
  });

  it("should extract a native check block from rendered markdown and return null when absent", () => {
    const renderText = [
      "# Context",
      "",
      "## Guidelines",
      "- Keep adapters isolated.",
      "",
      "## Checks",
      "### checks.ci-green-before-merge",
      "Requires CI checks to pass before merge.",
      "- blocking: true",
      "",
      "### checks.dirty-timeout",
      "Dirty timeout check",
      "",
      "## Work Items",
      "None.",
    ].join("\n");

    const found = extractNativeBlock(renderText, "checks.ci-green-before-merge");
    const missing = extractNativeBlock(renderText, "checks.not-present");

    expect(found).toContain("Requires CI checks to pass before merge.");
    expect(found).toContain("- blocking: true");
    expect(found).not.toContain("### checks.dirty-timeout");
    expect(missing).toBeNull();
  });

  it.each(["undeclared", "run-overridden", "refused"] as const)(
    "should record nativeReason %s when a native check has no rendered text",
    (reason) => {
      const nativeItem = makeItem({
        id: "checks.ci-green-before-merge",
        type: "native",
        origin: "file-only",
        alignment: "file-only",
      });

      const reading = buildConfigReading(nativeItem, { nativeBlockText: null, nativeReason: reason });

      expect(reading.nativeReason).toBe(reason);
    },
  );

  it("should run omhl render --format json and return rendered text on a valid profile", async () => {
    const profile = freshPrimary();

    const result = await renderJson(profile.projectDir, profile.dbPath);

    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(typeof (result.data as { text?: unknown }).text).toBe("string");
    }
  });

  it("should include reading and links on config items returned by /api/state", async () => {
    const profile = freshPrimary();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv(),
    });

    const state = await getState(server.port());

    expect(state.status).toBe(200);
    const items = (state.json() as { config: { items: ConfigItem[] } }).config.items;
    const business = items.find((item) => item.id === "guidelines.business-rule");
    const dirty = items.find((item) => item.id === "checks.dirty-timeout");
    const nativeCheck = items.find((item) => item.id === "checks.ci-green-before-merge");

    expect(business?.reading).toMatchObject<Partial<ConfigReading>>({
      kindLabel: expect.any(String),
      description: "Keep domain terms consistent across every module.",
    });
    expect(dirty?.reading).toMatchObject<Partial<ConfigReading>>({
      kindLabel: expect.any(String),
      description: "Dirty timeout check",
    });
    expect(Array.isArray(dirty?.links)).toBe(true);
    expect(nativeCheck?.reading).toMatchObject({ kindLabel: expect.any(String) });
    expect(
      Boolean(nativeCheck?.reading.description) || Boolean(nativeCheck?.reading.nativeReason),
    ).toBe(true);
  });

  it("should cache agent summaries by (id, sourceVersion) and invalidate when seq or block hash changes", () => {
    const first = {
      id: "checks.dirty-timeout",
      sourceVersion: "seq:1",
      text: "Blocks commit when timeout is exceeded.",
      generatedAt: "2026-12-13T18:00:00.000Z",
    };
    const nativeFirst = {
      id: "checks.ci-green-before-merge",
      sourceVersion: "sha256:aaaa",
      text: "Requires green CI before merge.",
      generatedAt: "2026-12-13T18:00:00.000Z",
    };

    putCachedAgentSummary(first);
    putCachedAgentSummary(nativeFirst);

    expect(getCachedAgentSummary("checks.dirty-timeout", "seq:1")).toEqual(first);
    expect(getCachedAgentSummary("checks.dirty-timeout", "seq:2")).toBeNull();
    expect(getCachedAgentSummary("checks.ci-green-before-merge", "sha256:aaaa")).toEqual(nativeFirst);
    expect(getCachedAgentSummary("checks.ci-green-before-merge", "sha256:bbbb")).toBeNull();
  });

  it("should return 404 not-in-snapshot when summarize_item targets an absent item", async () => {
    const profile = freshPrimary();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({
        PANEL_LLM_PROVIDER: "scripted",
        PANEL_LLM_SCRIPT: writeAgentScript(profile, "Summary text."),
      }),
    });

    const response = await postAction(server.port(), "summarize_item", { id: "checks.does-not-exist" });

    expect(response.status).toBe(404);
    expect(response.json()).toMatchObject({ error: { code: "not-in-snapshot" } });
  });

  it("should summarize an existing item via /api/actions/summarize_item", async () => {
    const profile = freshPrimary();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({
        PANEL_LLM_PROVIDER: "scripted",
        PANEL_LLM_SCRIPT: writeAgentScript(profile, "Blocking check with 60s timeout."),
      }),
    });

    const response = await postAction(server.port(), "summarize_item", { id: "checks.dirty-timeout" });

    expect(response.status).toBe(200);
    expect(response.json()).toMatchObject({
      stateVersion: expect.any(Number),
      summary: {
        id: "checks.dirty-timeout",
        sourceVersion: expect.any(String),
        text: expect.any(String),
        generatedAt: expect.any(String),
      },
    });
  });
});
