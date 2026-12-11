import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { chromium, type Browser, type Locator, type Page } from "playwright";
import { copyProfile, cachedProfiles, removeProfile } from "../../fixtures/builder.ts";
import {
  freePort,
  isolatedEnv,
  panelArgs,
  postAction,
  rawRequest,
  startPanel,
  type PanelProcess,
} from "../../tests/helpers/panel.ts";
import { PANEL_DIR, REPORTS_DIR } from "../../tests/helpers/paths.ts";

type Context = { page: Page; port: number; baseUrl: string };
type FlowResult = { ca: string; name: string; status: "PASS" | "FAIL"; error?: string };

const HIGHLIGHT_TEXT = "Destaquei o check bloqueante.";

// Captures every snapshot the page receives, so a restart can be checked by the version it delivers.
const SNAPSHOT_RECORDER = `
  window.__panelSnapshots = [];
  const NativeEventSource = window.EventSource;
  window.EventSource = class extends NativeEventSource {
    constructor(...args) {
      super(...args);
      this.addEventListener("snapshot", (event) => window.__panelSnapshots.push(JSON.parse(event.data)));
    }
  };
`;

const row = (page: Page, id: string): Locator => page.getByTestId(`item-row-${id}`);
const testId = (page: Page, id: string): Locator => page.getByTestId(id);

async function eventually<T>(read: () => Promise<T>, check: (value: T) => boolean, description: string): Promise<T> {
  const deadline = Date.now() + 10000;
  for (;;) {
    const value = await read().catch(() => undefined);
    if (value !== undefined && check(value)) return value;
    if (Date.now() > deadline) {
      assert.fail(`${description} (last value: ${JSON.stringify(value)})`);
    }
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
}

async function expectText(locator: Locator, expected: string): Promise<void> {
  const text = await eventually(
    () => locator.textContent(),
    (value) => typeof value === "string" && value.trim() === expected,
    `expected ${locator} to read "${expected}"`,
  );
  assert.equal(text?.trim(), expected);
}

async function expectContains(locator: Locator, substring: string): Promise<void> {
  const text = await eventually(
    () => locator.textContent(),
    (value) => typeof value === "string" && value.includes(substring),
    `expected ${locator} to contain "${substring}"`,
  );
  assert.ok(text?.includes(substring));
}

async function expectRendered(locator: Locator): Promise<void> {
  await eventually(async () => (await locator.count()) > 0, Boolean, `expected ${locator} to be rendered`);
}

async function expectNotRendered(locator: Locator): Promise<void> {
  const count = await eventually(
    async () => (await locator.count()) === 0,
    Boolean,
    `expected ${locator} not to be rendered`,
  );
  assert.equal(count, true);
}

async function expectGone(locator: Locator): Promise<void> {
  await eventually(
    async () => (await locator.count()) === 0 || !(await locator.isVisible()),
    Boolean,
    `expected ${locator} to be hidden`,
  );
}

async function setReloadMarker(page: Page): Promise<number> {
  return page.evaluate(() => {
    window.__panelReloadMarker = Math.random();
    return window.__panelReloadMarker;
  });
}

async function expectSamePage(page: Page, marker: number): Promise<void> {
  assert.equal(await page.evaluate(() => window.__panelReloadMarker), marker, "the page was reloaded");
}

const flows = [
  {
    ca: "CA-018",
    name: "project view",
    run: async ({ page, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await expectRendered(testId(page, "project-header"));

      await expectText(testId(page, "nav-tab-config"), "Configuração");
      await expectText(testId(page, "nav-tab-misaligned"), "Desalinhados");
      await expectText(testId(page, "nav-tab-timeline"), "Linha do tempo");
      await expectText(testId(page, "nav-tab-agent"), "Agente");
      await expectText(row(page, "workflow.toml").getByTestId("origin-badge"), "só arquivo");
      await expectText(row(page, "checks.ci-green-before-merge").getByTestId("origin-badge"), "só arquivo");
      await expectText(row(page, "checks.aligned-check").getByTestId("origin-badge"), "arquivo");
      await expectText(row(page, "checks.db-only-check").getByTestId("origin-badge"), "só banco");

      const check = row(page, "checks.aligned-check");
      await expectText(check.getByTestId("field-event"), "before-commit");
      await expectText(check.getByTestId("field-blocking"), "false");
      await expectText(check.getByTestId("field-after"), "—");
      const guideline = row(page, "guidelines.arch-rule");
      await expectText(guideline.getByTestId("field-kind"), "architecture");
      await expectText(guideline.getByTestId("field-force"), "in-force");
      await expectText(guideline.getByTestId("field-transposition"), "not-transposed");
      await expectText(guideline.getByTestId("field-confirmation"), "—");
      await expectNotRendered(row(page, "workflow.toml").getByTestId("field-event"));
      await expectNotRendered(guideline.getByTestId("field-event"));
    },
  },
  {
    ca: "CA-019",
    name: "misalignment side by side",
    run: async ({ page }: Context) => {
      await testId(page, "nav-tab-misaligned").click();
      const dirty = row(page, "checks.dirty-timeout");
      await expectText(dirty.getByTestId("alignment-badge"), "não carregado");
      await expectText(dirty.getByTestId("field-event"), "before-commit");
      await expectText(dirty.getByTestId("field-blocking"), "true");
      await expectText(dirty.getByTestId("field-after"), "—");

      await dirty.click();
      const fileValue = testId(page, "file-value-panel");
      const dbValue = testId(page, "db-value-panel");
      await expectContains(fileValue, "Valor no arquivo");
      await expectContains(fileValue, '"timeout_secs": 120');
      await expectContains(dbValue, "Valor no banco");
      await expectContains(dbValue, '"timeout_secs": 60');

      const orphan = row(page, "checks.deleted-orphan");
      await expectText(orphan.getByTestId("alignment-badge"), "apagado no arquivo");
      await orphan.click();
      await expectContains(testId(page, "db-value-panel"), "Valor no banco");
      await expectNotRendered(testId(page, "file-value-panel"));
    },
  },
  {
    ca: "CA-020",
    name: "external MCP filter without reload",
    run: async ({ page, port }: Context) => {
      await testId(page, "filter-alignment").selectOption("all");
      await expectRendered(row(page, "checks.aligned-check"));
      await expectRendered(row(page, "guidelines.arch-rule"));
      await expectRendered(row(page, "guidelines.business-rule"));
      const marker = await setReloadMarker(page);

      const initialize = await rawRequest(port, "/mcp", {
        method: "POST",
        headers: {
          accept: "application/json, text/event-stream",
          "content-type": "application/json",
          "mcp-protocol-version": "2025-11-25",
        },
        body: JSON.stringify({
          jsonrpc: "2.0",
          id: 1,
          method: "initialize",
          params: { protocolVersion: "2025-11-25", capabilities: {}, clientInfo: { name: "panel-browser", version: "0.0.0" } },
        }),
      });
      assert.equal(initialize.status, 200, "POST /mcp initialize failed");
      const filter = await rawRequest(port, "/mcp", {
        method: "POST",
        headers: {
          accept: "application/json, text/event-stream",
          "content-type": "application/json",
          "mcp-protocol-version": "2025-11-25",
        },
        body: JSON.stringify({
          jsonrpc: "2.0",
          id: 2,
          method: "tools/call",
          params: { name: "filter_items", arguments: { guidelineKind: "business" } },
        }),
      });
      assert.equal(filter.status, 200, "POST /mcp tools/call failed");

      await expectRendered(row(page, "guidelines.business-rule"));
      await expectGone(row(page, "checks.aligned-check"));
      await expectGone(row(page, "guidelines.arch-rule"));
      await expectGone(row(page, "workflow.toml"));
      await expectSamePage(page, marker);
    },
  },
  {
    ca: "CA-021",
    name: "embedded agent highlight",
    run: async ({ page, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await expectRendered(row(page, "checks.aligned-check"));
      await testId(page, "agent-input").fill("Qual check é bloqueante?");
      await testId(page, "agent-send").click();

      await expectText(testId(page, "agent-message-user"), "Qual check é bloqueante?");
      await expectText(testId(page, "agent-message-assistant"), HIGHLIGHT_TEXT);
      const banner = testId(page, "highlight-banner");
      await expectContains(banner, "Destacado pelo agente");
      await expectText(banner.getByTestId("highlight-count"), "1");
      await expectText(banner.getByTestId("highlight-reason"), "Check bloqueante");
      await expectText(row(page, "checks.dirty-timeout").getByTestId("highlight-badge"), "Destacado pelo agente");

      // The checkbox is controlled by the server state, so it only flips after the action returns: the rows below are the assertion.
      await testId(page, "filter-blocking-only").click();
      await expectRendered(row(page, "checks.aligned-check"));
      await expectRendered(row(page, "checks.dirty-timeout"));
      await expectText(row(page, "checks.dirty-timeout").getByTestId("highlight-badge"), "Destacado pelo agente");
      await expectNotRendered(row(page, "checks.aligned-check").getByTestId("highlight-badge"));
      assert.equal(await testId(page, "item-list").getByTestId("highlight-badge").count(), 1, "more than one row is highlighted");
    },
  },
  {
    ca: "CA-015",
    name: "snapshot after a restart on the same port",
    run: async ({ page, port }: Context) => {
      const response = await postAction(port, "filter_items", { search: "zzz-no-such-item" });
      assert.equal(response.status, 200);
      await expectRendered(testId(page, "empty-state"));
      const marker = await setReloadMarker(page);
      const snapshotsBefore = await page.evaluate(() => window.__panelSnapshots.length);

      let markAguiFetched!: () => void;
      const aguiFetched = new Promise<void>((resolve) => {
        markAguiFetched = resolve;
      });
      let releaseLateAgui!: () => void;
      const lateAguiReleased = new Promise<void>((resolve) => {
        releaseLateAgui = resolve;
      });

      await page.route("**/api/agui", async (route) => {
        const aguiResponse = await route.fetch();
        markAguiFetched();
        await lateAguiReleased;
        await route.fulfill({ response: aguiResponse }).catch(() => undefined);
      });

      try {
        await testId(page, "agent-input").fill("Qual check é bloqueante?");
        await testId(page, "agent-send").click();
        await aguiFetched;

        await restartOnSamePort();

        await page.waitForFunction((before) => window.__panelSnapshots.length > before, snapshotsBefore);
        const snapshot = await page.evaluate(() => window.__panelSnapshots.at(-1));
        assert.equal(snapshot.state.version, 1, "the page did not receive the new instance's snapshot at version 1");
        await expectNotRendered(testId(page, "highlight-banner"));

        releaseLateAgui();
        await new Promise((resolve) => setTimeout(resolve, 300));

        await expectNotRendered(testId(page, "highlight-banner"));
        await expectSamePage(page, marker);
        await expectGone(testId(page, "empty-state"));
        await expectRendered(row(page, "checks.aligned-check"));
      } finally {
        releaseLateAgui?.();
        await page.unroute("**/api/agui").catch(() => undefined);
      }
    },
  },
];

let currentServer: PanelProcess;
let currentArgs: string[];
let currentEnv: NodeJS.ProcessEnv;

// The open page must reconnect by itself, so the new instance takes exactly the flags of the old one.
async function restartOnSamePort(): Promise<void> {
  await currentServer.kill();
  currentServer = await startPanel({ args: currentArgs, env: currentEnv });
}

async function runFlow(flow: (typeof flows)[number], context: Context): Promise<FlowResult> {
  try {
    await flow.run(context);
    console.log(`PASS  ${flow.ca}  ${flow.name}`);
    return { ca: flow.ca, name: flow.name, status: "PASS" };
  } catch (error) {
    const message = String((error as Error)?.message ?? error).split("\n").slice(0, 6).join("\n");
    console.log(`FAIL  ${flow.ca}  ${flow.name}\n      ${message.replaceAll("\n", "\n      ")}`);
    return { ca: flow.ca, name: flow.name, status: "FAIL", error: String((error as Error)?.message ?? error) };
  }
}

async function main(): Promise<number> {
  const profile = copyProfile(cachedProfiles().primary, "omhl-panel-browser-");
  let browser: Browser | undefined;
  const results: FlowResult[] = [];
  try {
    const build = spawnSync("npm", ["run", "build"], { cwd: PANEL_DIR, stdio: "inherit" });
    if (build.status !== 0) throw new Error("npm run build failed");
    const spa = path.join(PANEL_DIR, "dist", "index.html");
    if (!fs.existsSync(spa)) throw new Error(`npm run build did not produce ${spa}`);

    try {
      browser = await chromium.launch();
    } catch (error) {
      throw new Error(`Chromium is not available to Playwright: run \`npx playwright install chromium\` in ${PANEL_DIR}\n${String(error)}`);
    }
    const page = await browser.newPage();
    page.setDefaultTimeout(15000);
    await page.addInitScript(SNAPSHOT_RECORDER);

    const port = await freePort();
    currentArgs = panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath, port });
    currentEnv = isolatedEnv();
    currentServer = await startPanel({ args: currentArgs, env: currentEnv });
    const baseUrl = `http://127.0.0.1:${port}`;
    const context = { page, port, baseUrl };

    for (const flow of flows.slice(0, 3)) results.push(await runFlow(flow, context));

    const script = path.join(profile.root, "agent-script.json");
    fs.writeFileSync(
      script,
      JSON.stringify({
        toolCalls: [
          { name: "list_items", args: { blockingOnly: true } },
          { name: "highlight_items", args: { ids: ["checks.dirty-timeout"], reason: "Check bloqueante" } },
        ],
        text: HIGHLIGHT_TEXT,
      }),
    );
    await currentServer.kill();
    currentEnv = isolatedEnv({ PANEL_LLM_PROVIDER: "scripted", PANEL_LLM_SCRIPT: script });
    currentServer = await startPanel({ args: currentArgs, env: currentEnv });
    for (const flow of flows.slice(3)) results.push(await runFlow(flow, context));
  } finally {
    await browser?.close();
    await currentServer?.kill();
    removeProfile(profile);
  }

  fs.mkdirSync(REPORTS_DIR, { recursive: true });
  fs.writeFileSync(path.join(REPORTS_DIR, "browser-report.json"), JSON.stringify(results, null, 2));
  const failed = results.filter((result) => result.status !== "PASS");
  console.log(`browser: ${failed.length === 0 && results.length === flows.length ? "PASS" : "FAIL"} (${results.length - failed.length}/${flows.length} flows)`);
  return failed.length === 0 && results.length === flows.length ? 0 : 1;
}

process.exitCode = await main();
