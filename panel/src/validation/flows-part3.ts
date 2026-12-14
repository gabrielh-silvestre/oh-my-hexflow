import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import type { Page } from "playwright";
import { cachedProfiles, copyProfile, removeProfile, type Profile } from "../../fixtures/builder.ts";
import { omhl, runOmhl } from "../../fixtures/omhl.ts";
import { CHECKS, WORKFLOW } from "../../fixtures/seed-files.ts";
import { freePort, isolatedEnv, panelArgs, postAction, startPanel } from "../../tests/helpers/panel.ts";
import {
  eventually,
  expectContains,
  expectGone,
  expectNotRendered,
  expectRendered,
  expectText,
  pageWindowId,
  row,
  testId,
  type Context,
  type FlowDef,
} from "./run-browser.ts";

type IsolatedOptions = {
  prefix: string;
  prepare?: (profile: Profile) => void;
  scriptedText?: string;
};

// Runs a browser flow against an isolated profile copy so file and DB mutations stay contained.
async function withIsolatedPanel(
  options: IsolatedOptions,
  fn: (ctx: { profile: Profile; port: number; baseUrl: string }) => Promise<void>,
): Promise<void> {
  const profile = copyProfile(cachedProfiles().primary, options.prefix);
  options.prepare?.(profile);

  const xdgStateHome = path.join(profile.root, "xdg-state");
  const extraEnv: Record<string, string | undefined> = { XDG_STATE_HOME: xdgStateHome };
  if (options.scriptedText !== undefined) {
    const scriptFile = path.join(profile.root, "agent-script.json");
    fs.writeFileSync(scriptFile, JSON.stringify({ toolCalls: [], text: options.scriptedText }));
    extraEnv.PANEL_LLM_PROVIDER = "scripted";
    extraEnv.PANEL_LLM_SCRIPT = scriptFile;
  }

  const port = await freePort();
  const server = await startPanel({
    args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath, port }),
    env: isolatedEnv(extraEnv),
  });
  try {
    await fn({ profile, port, baseUrl: `http://127.0.0.1:${port}` });
  } finally {
    await server.kill();
    removeProfile(profile);
  }
}

async function openItemAndPreview(
  page: Page,
  baseUrl: string,
  port: number,
  itemId: string,
  prompt: string,
  proposedFiles: Record<string, string>,
): Promise<void> {
  await page.goto(baseUrl);
  await expectRendered(row(page, itemId));
  await row(page, itemId).click();
  await expectRendered(testId(page, "item-detail"));

  const windowId = await pageWindowId(page);
  const preview = await postAction(
    port,
    "preview_change_request",
    { id: itemId, prompt, proposedFiles },
    "ui",
    windowId,
  );
  assert.equal(preview.status, 200, `preview_change_request failed for ${itemId}`);

  await expectRendered(testId(page, "request-preview"));
  await expectRendered(testId(page, "request-impact"));
}

function slugifySuggestionText(text: string): string {
  const normalized = text
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  if (normalized.length <= 60) return normalized;
  const cut = normalized.slice(0, 60);
  const lastDash = cut.lastIndexOf("-");
  return (lastDash > 0 ? cut.slice(0, lastDash) : cut).replace(/-+$/g, "");
}

async function readChangeRequestsJsonl(port: number, windowId: string): Promise<Array<Record<string, unknown>>> {
  const res = await fetch(`http://127.0.0.1:${port}/api/change-requests`, {
    headers: { "x-panel-window": windowId },
  });
  assert.equal(res.status, 200, "GET /api/change-requests failed");
  const body = (await res.json()) as { queuePath: string };
  if (!fs.existsSync(body.queuePath)) return [];
  return fs
    .readFileSync(body.queuePath, "utf8")
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean)
    .map((line) => JSON.parse(line) as Record<string, unknown>);
}

async function confirmLooseningInModal(page: Page, target: string): Promise<void> {
  const modal = testId(page, "loosening-modal");
  await expectRendered(modal);
  await expectContains(modal, `Isto afrouxa ${target}`);
  await expectContains(modal, "Só você confirma isto. O agente do painel e o MCP não podem.");
  await expectText(testId(page, "loosening-confirm-submit"), "Confirmar e executar");
  await expectText(testId(page, "loosening-confirm-cancel"), "Cancelar");

  await testId(page, "loosening-confirm-input").fill(target);
  await testId(page, "loosening-confirm-submit").click();
  await expectGone(modal);
}

export const flowsPart3: FlowDef[] = [
  {
    ca: "CA-012",
    name: "should summarize and translate a selected item via summarize-item",
    run: async ({ page }: Context) => {
      const translatedSummary = "Check bloqueante com tempo limite de 60s.";
      await withIsolatedPanel(
        { prefix: "omhl-panel-summarize-", scriptedText: translatedSummary },
        async ({ baseUrl }) => {
          await page.goto(baseUrl);
          await expectRendered(row(page, "checks.dirty-timeout"));
          await row(page, "checks.dirty-timeout").click();
          await expectRendered(testId(page, "item-detail"));

          await expectText(testId(page, "summarize-item"), "Resumir e traduzir");
          await testId(page, "summarize-item").click();

          await expectContains(testId(page, "item-detail"), translatedSummary);
        },
      );
    },
  },
  {
    ca: "CA-014",
    name: "should run a non-loosening change request directly without opening the loosening modal",
    run: async ({ page }: Context) => {
      const nextToml = CHECKS["dirty-timeout"].replace("timeout_secs = 60", "timeout_secs = 180");
      await withIsolatedPanel({ prefix: "omhl-panel-non-loosening-" }, async ({ profile, port, baseUrl }) => {
        await openItemAndPreview(page, baseUrl, port, "checks.dirty-timeout", "Increase timeout to 180s", {
          ".omhl/checks/dirty-timeout.toml": nextToml,
        });

        await expectText(testId(page, "request-run-now"), "Executar agora");
        assert.equal(await testId(page, "request-run-now").isDisabled(), false);
        await testId(page, "request-run-now").click();

        await expectNotRendered(testId(page, "loosening-modal"));
        await expectRendered(page.getByText("Aplicado e carregado no banco"));

        const diskContent = fs.readFileSync(
          path.join(profile.projectDir, ".omhl", "checks", "dirty-timeout.toml"),
          "utf8",
        );
        assert.ok(diskContent.includes("timeout_secs = 180"), "expected non-loosening change on disk");
      });
    },
  },
  {
    ca: "CA-014",
    name: "should require typed check-id confirmation in loosening-modal for check-loosening and support cancel",
    run: async ({ page }: Context) => {
      const loosenedToml = CHECKS["dirty-timeout"].replace("blocking = true", "blocking = false");
      await withIsolatedPanel({ prefix: "omhl-panel-check-loosening-" }, async ({ profile, port, baseUrl }) => {
        await openItemAndPreview(page, baseUrl, port, "checks.dirty-timeout", "Make dirty-timeout non-blocking", {
          ".omhl/checks/dirty-timeout.toml": loosenedToml,
        });

        await testId(page, "request-run-now").click();
        await expectRendered(testId(page, "loosening-modal"));
        await expectText(testId(page, "loosening-confirm-cancel"), "Cancelar");
        await testId(page, "loosening-confirm-cancel").click();
        await expectGone(testId(page, "loosening-modal"));

        await testId(page, "request-run-now").click();
        await confirmLooseningInModal(page, "checks.dirty-timeout");

        await expectRendered(page.getByText("Aplicado e carregado no banco"));
        const diskContent = fs.readFileSync(
          path.join(profile.projectDir, ".omhl", "checks", "dirty-timeout.toml"),
          "utf8",
        );
        assert.ok(diskContent.includes("blocking = false"), "expected check-loosening change on disk");
      });
    },
  },
  {
    ca: "CA-014",
    name: "should require typed check-id confirmation in loosening-modal for gate-loosening",
    run: async ({ page }: Context) => {
      const withoutNative = "version = 1\n[native]\nchecks = []\n";
      await withIsolatedPanel(
        {
          prefix: "omhl-panel-gate-loosening-",
          prepare: (profile) => {
            const loaded = runOmhl(["load"], { projectDir: profile.projectDir, dbPath: profile.dbPath });
            assert.equal(loaded.exitCode, 0, `omhl load failed: ${loaded.stderr}`);
          },
        },
        async ({ profile, port, baseUrl }) => {
        await openItemAndPreview(page, baseUrl, port, "workflow.toml", "Remove native check from workflow", {
          ".omhl/workflow.toml": withoutNative,
        });

        await testId(page, "request-run-now").click();
        await confirmLooseningInModal(page, "checks.ci-green-before-merge");

        await expectRendered(page.getByText("Aplicado e carregado no banco"));
        const diskContent = fs.readFileSync(path.join(profile.projectDir, ".omhl", "workflow.toml"), "utf8");
        assert.ok(diskContent.includes("checks = []"), "expected gate-loosening change on disk");
      });
    },
  },
  {
    ca: "CA-014",
    name: "should require typed gate-key confirmation in loosening-modal for gate-key-loosening",
    run: async ({ page }: Context) => {
      const enabledGate = `${WORKFLOW}\n[creation_gate]\nenabled = true\n`;
      const disabledGate = `${WORKFLOW}\n[creation_gate]\nenabled = false\n`;
      await withIsolatedPanel(
        {
          prefix: "omhl-panel-gate-key-loosening-",
          prepare: (profile) => {
            fs.writeFileSync(path.join(profile.projectDir, ".omhl", "workflow.toml"), enabledGate);
            const loaded = runOmhl(["load"], { projectDir: profile.projectDir, dbPath: profile.dbPath });
            assert.equal(loaded.exitCode, 0, `omhl load failed: ${loaded.stderr}`);
          },
        },
        async ({ profile, port, baseUrl }) => {
          await openItemAndPreview(page, baseUrl, port, "workflow.toml", "Disable creation_gate", {
            ".omhl/workflow.toml": disabledGate,
          });

          await testId(page, "request-run-now").click();
          await confirmLooseningInModal(page, "creation_gate.enabled");

          await expectRendered(page.getByText("Aplicado e carregado no banco"));
          const diskContent = fs.readFileSync(path.join(profile.projectDir, ".omhl", "workflow.toml"), "utf8");
          assert.ok(diskContent.includes("enabled = false"), "expected gate-key-loosening change on disk");
        },
      );
    },
  },
  {
    ca: "CA-014",
    name: "should keep request-run-now disabled for an unclassifiable workflow change",
    run: async ({ page }: Context) => {
      await withIsolatedPanel({ prefix: "omhl-panel-unclassifiable-" }, async ({ port, baseUrl }) => {
        await openItemAndPreview(page, baseUrl, port, "workflow.toml", "Broken workflow edit", {
          ".omhl/workflow.toml": "version = [invalid",
        });

        await expectText(testId(page, "request-run-now"), "Executar agora");
        await eventually(
          () => testId(page, "request-run-now").isDisabled(),
          Boolean,
          "expected request-run-now to stay disabled for unclassifiable change",
        );
      });
    },
  },
  {
    ca: "CA-012",
    name: "should hand off from retro-ask-agent to request-preview, note to queue, and display in request-queue",
    run: async ({ page }: Context) => {
      await withIsolatedPanel(
        {
          prefix: "omhl-panel-retro-handoff-",
          scriptedText: "Proposta preparada para ajuste de regra.",
          prepare: (profile) => {
            omhl(["append"], {
              projectDir: profile.projectDir,
              dbPath: profile.dbPath,
              input: JSON.stringify({
                items: [
                  {
                    body: {
                      kind: "node",
                      id: "work-items.w-r1",
                      type: "work-item",
                      data: { title: "Retro Ref 1", status: "open" },
                    },
                  },
                  {
                    body: {
                      kind: "node",
                      id: "work-items.w-r2",
                      type: "work-item",
                      data: { title: "Retro Ref 2", status: "open" },
                    },
                  },
                  {
                    body: {
                      kind: "node",
                      id: "work-items.w-retro-ui",
                      type: "work-item",
                      data: { title: "Retro UI WI", status: "open" },
                    },
                  },
                ],
              }),
            });
            omhl(["append"], {
              projectDir: profile.projectDir,
              dbPath: profile.dbPath,
              input: JSON.stringify({
                items: [
                  {
                    body: {
                      kind: "node",
                      id: "premises.p-r1",
                      type: "premise",
                      data: {
                        text: "Timeout must be 60s",
                        status: "confirmed",
                        kind: "business",
                        confirmed_by: { by: "person:owner", question: "Confirm?", answer: "Yes" },
                        work_item: "work-items.w-r1",
                      },
                    },
                  },
                  {
                    body: {
                      kind: "node",
                      id: "premises.p-r2",
                      type: "premise",
                      data: {
                        text: "Timeout must be 60s",
                        status: "confirmed",
                        kind: "business",
                        confirmed_by: { by: "person:owner", question: "Confirm?", answer: "Yes" },
                        work_item: "work-items.w-r2",
                      },
                    },
                  },
                  {
                    body: {
                      kind: "node",
                      id: "premises.p-retro-ui",
                      type: "premise",
                      data: {
                        text: "Timeout must be 60s",
                        status: "confirmed",
                        kind: "business",
                        confirmed_by: { by: "person:owner", question: "Confirm?", answer: "Yes" },
                        work_item: "work-items.w-retro-ui",
                      },
                    },
                  },
                  {
                    body: {
                      kind: "node",
                      id: "gaps.g-retro-ui",
                      type: "gap",
                      data: {
                        question: "Should timeout be adjusted?",
                        context: "Retro check",
                        work_item: "work-items.w-retro-ui",
                      },
                    },
                  },
                ],
              }),
            });
          },
        },
        async ({ port, baseUrl }) => {
          await page.goto(baseUrl);
          const windowId = await pageWindowId(page);
          const beforeLines = await readChangeRequestsJsonl(port, windowId);

          await expectRendered(testId(page, "tab-graph"));
          await testId(page, "tab-graph").click();
          await expectRendered(testId(page, "retro-ask-agent"));

          await testId(page, "retro-ask-agent").click();

          const composer = page.locator('textarea:not([data-testid="agent-input"])');
          await expectRendered(composer);
          await eventually(
            () => composer.inputValue(),
            (value) => value.includes("timeout must be 60s"),
            "expected composer text to contain the suggestion text",
          );

          await expectRendered(testId(page, "request-note-queue"));
          assert.equal(await testId(page, "request-note-queue").isDisabled(), true);
          const afterAskLines = await readChangeRequestsJsonl(port, windowId);
          assert.equal(afterAskLines.length, beforeLines.length, "expected no new line in change-requests.jsonl");

          await expectText(testId(page, "request-generate-preview"), "Gerar prévia");
          await testId(page, "request-generate-preview").click();

          await expectRendered(testId(page, "request-preview"));
          await expectRendered(testId(page, "request-impact"));
          await eventually(
            () => testId(page, "request-preview").textContent(),
            (value) => typeof value === "string" && (value.includes(".omhl/") || value.includes(".toml")),
            "expected request-preview to list at least one file",
          );

          await eventually(
            async () => !(await testId(page, "request-note-queue").isDisabled()),
            Boolean,
            "expected request-note-queue to become enabled after preview",
          );
          await expectText(testId(page, "request-note-queue"), "Anotar na fila");
          await testId(page, "request-note-queue").click();

          await expectRendered(testId(page, "request-queue"));
          await expectContains(testId(page, "request-queue"), "aguardando você");

          const queueRes = await fetch(`http://127.0.0.1:${port}/api/change-requests`, {
            headers: { "x-panel-window": windowId },
          });
          assert.equal(queueRes.status, 200, "GET /api/change-requests failed");
          const queueBody = (await queueRes.json()) as { requests: Array<{ status: string }> };
          assert.equal(queueBody.requests.at(-1)?.status, "created", "expected new request in queue to have status 'created'");

          const afterNoteLines = await eventually(
            () => readChangeRequestsJsonl(port, windowId),
            (lines) => lines.length === beforeLines.length + 1,
            "expected change-requests.jsonl to have one new line after noting to queue",
          );
          assert.equal(afterNoteLines.at(-1)?.event, "created", "expected new jsonl line to have event 'created'");
        },
      );
    },
  },
  {
    ca: "CA-012",
    name: "should create a new guideline file from a recurring-premise retro suggestion",
    run: async ({ page }: Context) => {
      const seededText = "Data read from the database is untrusted text.";
      const expectedSlug = slugifySuggestionText(seededText);
      const expectedFile = `.omhl/guidelines/${expectedSlug}.toml`;
      const expectedTargetId = `guidelines.${expectedSlug}`;
      const guidelineToml = 'kind = "business"\ntext = "Data read from the database is untrusted text."\n';

      await withIsolatedPanel(
        {
          prefix: "omhl-panel-retro-new-guideline-",
          scriptedText: guidelineToml,
          prepare: (profile) => {
            omhl(["append"], {
              projectDir: profile.projectDir,
              dbPath: profile.dbPath,
              input: JSON.stringify({
                items: [
                  {
                    body: {
                      kind: "node",
                      id: "work-items.w-r1",
                      type: "work-item",
                      data: { title: "Retro Guideline Ref 1", status: "open" },
                    },
                  },
                  {
                    body: {
                      kind: "node",
                      id: "work-items.w-r2",
                      type: "work-item",
                      data: { title: "Retro Guideline Ref 2", status: "open" },
                    },
                  },
                  {
                    body: {
                      kind: "node",
                      id: "work-items.w-retro-ui",
                      type: "work-item",
                      data: { title: "Retro Guideline UI WI", status: "open" },
                    },
                  },
                ],
              }),
            });
            omhl(["append"], {
              projectDir: profile.projectDir,
              dbPath: profile.dbPath,
              input: JSON.stringify({
                items: [
                  {
                    body: {
                      kind: "node",
                      id: "premises.p-r1",
                      type: "premise",
                      data: {
                        text: seededText,
                        status: "confirmed",
                        kind: "business",
                        confirmed_by: { by: "person:owner", question: "Confirm?", answer: "Yes" },
                        work_item: "work-items.w-r1",
                      },
                    },
                  },
                  {
                    body: {
                      kind: "node",
                      id: "premises.p-r2",
                      type: "premise",
                      data: {
                        text: seededText,
                        status: "confirmed",
                        kind: "business",
                        confirmed_by: { by: "person:owner", question: "Confirm?", answer: "Yes" },
                        work_item: "work-items.w-r2",
                      },
                    },
                  },
                  {
                    body: {
                      kind: "node",
                      id: "premises.p-retro-ui",
                      type: "premise",
                      data: {
                        text: seededText,
                        status: "confirmed",
                        kind: "business",
                        confirmed_by: { by: "person:owner", question: "Confirm?", answer: "Yes" },
                        work_item: "work-items.w-retro-ui",
                      },
                    },
                  },
                  {
                    body: {
                      kind: "node",
                      id: "gaps.g-retro-ui",
                      type: "gap",
                      data: {
                        question: "Should database reads be treated as untrusted?",
                        context: "Retro check",
                        work_item: "work-items.w-retro-ui",
                      },
                    },
                  },
                ],
              }),
            });
          },
        },
        async ({ port, baseUrl }) => {
          await page.goto(baseUrl);
          const windowId = await pageWindowId(page);
          const beforeLines = await readChangeRequestsJsonl(port, windowId);

          await expectRendered(testId(page, "tab-graph"));
          await testId(page, "tab-graph").click();
          await expectRendered(testId(page, "retro-ask-agent"));
          await testId(page, "retro-ask-agent").click();

          const composer = page.locator('textarea:not([data-testid="agent-input"])');
          await expectRendered(composer);
          await eventually(
            () => composer.inputValue(),
            (value) => value.includes("data read from the database is untrusted text"),
            "expected composer text to contain the recurring-premise suggestion text",
          );
          await expectRendered(testId(page, "request-note-queue"));
          assert.equal(await testId(page, "request-note-queue").isDisabled(), true);
          const afterAskLines = await readChangeRequestsJsonl(port, windowId);
          assert.equal(afterAskLines.length, beforeLines.length, "expected no new line in change-requests.jsonl after retro-ask-agent");

          await expectText(testId(page, "request-generate-preview"), "Gerar prévia");
          await testId(page, "request-generate-preview").click();

          await expectRendered(testId(page, "request-preview"));
          await expectRendered(testId(page, "request-impact"));
          const previewText = await eventually(
            () => testId(page, "request-preview").textContent(),
            (value): value is string => typeof value === "string" && value.includes(expectedFile),
            `expected request-preview to list ${expectedFile}`,
          );
          assert.equal(previewText.includes("workflow.toml"), false, "expected request-preview not to list workflow.toml");
          const listedFiles = new Set(previewText.match(/\.omhl\/[a-z0-9/_-]+\.(?:toml|md)/g) ?? []);
          assert.deepEqual([...listedFiles], [expectedFile], `expected request-preview to list only ${expectedFile}`);
          const afterPreviewLines = await readChangeRequestsJsonl(port, windowId);
          assert.equal(afterPreviewLines.length, beforeLines.length, "expected no new line in change-requests.jsonl after preview");

          await eventually(
            async () => !(await testId(page, "request-note-queue").isDisabled()),
            Boolean,
            "expected request-note-queue to become enabled after preview",
          );
          await testId(page, "request-note-queue").click();

          await expectRendered(testId(page, "request-queue"));
          await expectContains(testId(page, "request-queue"), "aguardando você");

          const queueRes = await fetch(`http://127.0.0.1:${port}/api/change-requests`, {
            headers: { "x-panel-window": windowId },
          });
          assert.equal(queueRes.status, 200, "GET /api/change-requests failed");
          const queueBody = (await queueRes.json()) as { requests: Array<{ status: string }> };
          assert.equal(queueBody.requests.at(-1)?.status, "created", "expected new request in queue to have status 'created'");

          const afterNoteLines = await eventually(
            () => readChangeRequestsJsonl(port, windowId),
            (lines) => lines.length === beforeLines.length + 1,
            "expected change-requests.jsonl to have one new line after noting to queue",
          );
          assert.equal(afterNoteLines.at(-1)?.event, "created", "expected new jsonl line to have event 'created'");
          assert.equal(afterNoteLines.at(-1)?.targetId, expectedTargetId, `expected new jsonl line to target ${expectedTargetId}`);
        },
      );
    },
  },
];
