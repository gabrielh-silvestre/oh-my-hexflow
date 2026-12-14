import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, type Browser, type Locator, type Page } from "playwright";
import { copyProfile, cachedProfiles, removeProfile, type Profile } from "../../fixtures/builder.ts";
import {
  freePort,
  isolatedEnv,
  panelArgs,
  postAction,
  startPanel,
  type PanelProcess,
} from "../../tests/helpers/panel.ts";
import { PANEL_DIR, REPORTS_DIR } from "../../tests/helpers/paths.ts";
import { flowsTheme } from "./flows-theme.ts";
import { flowsPart1 } from "./flows-part1.ts";
import { flowsPart2 } from "./flows-part2.ts";
import { flowsPart3 } from "./flows-part3.ts";

export type Context = { page: Page; port: number; baseUrl: string };
export type FlowPhase = "default" | "scripted";
export type FlowDef = { name: string; run: (context: Context) => Promise<void>; phase?: FlowPhase; ca?: string };
export type FlowResult = { name: string; status: "PASS" | "FAIL"; ca?: string; error?: string };

export const HIGHLIGHT_TEXT = "Destaquei o check bloqueante.";

// Captures every snapshot and tracks open EventSources so reconnects can be verified.
const SNAPSHOT_RECORDER = `
  window.__panelSnapshots = [];
  window.__panelEventSources = { opened: 0, closed: 0 };
  const NativeEventSource = window.EventSource;
  window.EventSource = class extends NativeEventSource {
    constructor(...args) {
      super(...args);
      window.__panelEventSources.opened += 1;
      this.addEventListener("snapshot", (event) => window.__panelSnapshots.push(JSON.parse(event.data)));
    }
    close() {
      window.__panelEventSources.closed += 1;
      return super.close();
    }
  };
`;

export const row = (page: Page, id: string): Locator => page.getByTestId(`item-row-${id}`);
export const testId = (page: Page, id: string): Locator => page.getByTestId(id);
export const suggestionChips = (page: Page): Locator =>
  testId(page, "agent-sidebar")
    .locator(
      'button:not([data-testid="agent-new-chat"]):not([data-testid="agent-send"]):not([data-testid="agent-close"]):not([data-testid="agent-collapse"])',
    )
    .filter({ hasNotText: /^[›‹]$/ });

export function aguiSse(events: Array<Record<string, unknown>>): string {
  return events.map((event) => `data: ${JSON.stringify(event)}\n\n`).join("");
}

export async function eventually<T>(read: () => Promise<T>, check: (value: T) => boolean, description: string): Promise<T> {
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

export async function expectText(locator: Locator, expected: string): Promise<void> {
  const text = await eventually(
    () => locator.textContent(),
    (value) => typeof value === "string" && value.trim() === expected,
    `expected ${locator} to read "${expected}"`,
  );
  assert.equal(text?.trim(), expected);
}

export async function expectContains(locator: Locator, substring: string): Promise<void> {
  const text = await eventually(
    () => locator.textContent(),
    (value) => typeof value === "string" && value.includes(substring),
    `expected ${locator} to contain "${substring}"`,
  );
  assert.ok(text?.includes(substring));
}

export async function expectRendered(locator: Locator): Promise<void> {
  await eventually(async () => (await locator.count()) > 0, Boolean, `expected ${locator} to be rendered`);
}

export async function expectNotRendered(locator: Locator): Promise<void> {
  const count = await eventually(
    async () => (await locator.count()) === 0,
    Boolean,
    `expected ${locator} not to be rendered`,
  );
  assert.equal(count, true);
}

export async function expectGone(locator: Locator): Promise<void> {
  await eventually(
    async () => (await locator.count()) === 0 || !(await locator.isVisible()),
    Boolean,
    `expected ${locator} to be hidden`,
  );
}

export async function setReloadMarker(page: Page): Promise<number> {
  return page.evaluate(() => {
    window.__panelReloadMarker = Math.random();
    return window.__panelReloadMarker;
  });
}

export async function expectSamePage(page: Page, marker: number): Promise<void> {
  assert.equal(await page.evaluate(() => window.__panelReloadMarker), marker, "the page was reloaded");
}

export async function pageWindowId(page: Page): Promise<string> {
  return eventually(
    () => page.evaluate(() => window.sessionStorage.getItem("omhl.panel.windowId")),
    (value): value is string => typeof value === "string" && value.length > 0,
    "expected sessionStorage['omhl.panel.windowId'] to be set",
  );
}

export async function resetFilters(page: Page, port: number): Promise<void> {
  const origin = `http://127.0.0.1:${port}`;
  if (!page.url().startsWith(origin)) return;
  const windowId = await pageWindowId(page);
  const reset = await postAction(port, "filter_items", { reset: true }, "ui", windowId);
  assert.equal(reset.status, 200, "filter_items reset failed");
}

const DEFAULT_PHASE_FLOW_NAMES = new Set<string>([
  "should show the project navigation, item origins, and type-specific fields",
  "should compare file and database values for an edited check and show only the database value for a deleted file",
  "should apply an external MCP filter to the open page without reloading",
  "should show the replacement guideline after one MCP open_timeline action without dispatching it again",
  "should ignore a late timeline response for a previously selected item",
  "should show that history is unavailable for a file-only item without changing shared state",
]);

export function resolveBrowserPhase(flow: FlowDef): FlowPhase {
  if (flow.phase !== undefined) return flow.phase;
  return DEFAULT_PHASE_FLOW_NAMES.has(flow.name) ? "default" : "scripted";
}

export function partitionBrowserFlows(registeredFlows: FlowDef[]): {
  defaultFlows: FlowDef[];
  scriptedFlows: FlowDef[];
} {
  const defaultFlows: FlowDef[] = [];
  const scriptedFlows: FlowDef[] = [];
  for (const flow of registeredFlows) {
    if (resolveBrowserPhase(flow) === "default") {
      defaultFlows.push(flow);
    } else {
      scriptedFlows.push(flow);
    }
  }
  return { defaultFlows, scriptedFlows };
}

export function getRegisteredFlows(): FlowDef[] {
  return [...flowsTheme, ...flowsPart1, ...flowsPart2, ...flowsPart3];
}

export let currentServer: PanelProcess;
let currentArgs: string[];
let currentEnv: NodeJS.ProcessEnv;

// The open page must reconnect by itself, so the new instance takes exactly the flags of the old one.
export async function stopServer(): Promise<void> {
  await currentServer.kill();
}

export async function startServerOnSamePort(): Promise<void> {
  currentServer = await startPanel({ args: currentArgs, env: currentEnv });
}

export async function restartOnSamePort(): Promise<void> {
  await stopServer();
  await startServerOnSamePort();
}

export async function runFlow(flow: FlowDef, context: Context): Promise<FlowResult> {
  const label = flow.ca ? `${flow.ca}  ${flow.name}` : flow.name;
  try {
    await flow.run(context);
    console.log(`PASS  ${label}`);
    return {
      name: flow.name,
      status: "PASS",
      ...(flow.ca !== undefined ? { ca: flow.ca } : {}),
    };
  } catch (error) {
    const fullError = String((error as Error)?.message ?? error);
    const message = fullError.split("\n").slice(0, 6).join("\n");
    console.log(`FAIL  ${label}\n      ${message.replaceAll("\n", "\n      ")}`);
    return {
      name: flow.name,
      status: "FAIL",
      ...(flow.ca !== undefined ? { ca: flow.ca } : {}),
      error: fullError,
    };
  }
}

export async function executeBrowserRun(deps: {
  registeredFlows: FlowDef[];
  reportsDir: string;
  setupDefault: () => Promise<Context>;
  switchToScripted: (context: Context) => Promise<void>;
  cleanup: () => Promise<void>;
}): Promise<number> {
  const { defaultFlows, scriptedFlows } = partitionBrowserFlows(deps.registeredFlows);
  const reportPath = path.join(deps.reportsDir, "browser-report.json");
  fs.rmSync(reportPath, { force: true });

  const results: FlowResult[] = [];
  let completed = false;
  try {
    const context = await deps.setupDefault();
    for (const flow of defaultFlows) {
      results.push(await runFlow(flow, context));
    }
    await deps.switchToScripted(context);
    for (const flow of scriptedFlows) {
      results.push(await runFlow(flow, context));
    }
    completed = true;
  } catch (error) {
    console.error(String((error as Error)?.message ?? error));
  } finally {
    await deps.cleanup();
  }

  if (!completed) {
    return 1;
  }

  fs.mkdirSync(deps.reportsDir, { recursive: true });
  fs.writeFileSync(reportPath, JSON.stringify(results, null, 2));
  const failed = results.filter((result) => result.status !== "PASS");
  const allPassed = failed.length === 0 && results.length === deps.registeredFlows.length;
  console.log(`browser: ${allPassed ? "PASS" : "FAIL"} (${results.length - failed.length}/${deps.registeredFlows.length} flows)`);
  return allPassed ? 0 : 1;
}

export async function main(
  deps: {
    reportsDir?: string;
    initProfile?: () => Profile;
  } = {},
): Promise<number> {
  let profile: Profile | undefined;
  let browser: Browser | undefined;
  const initProfile = deps.initProfile ?? (() => copyProfile(cachedProfiles().primary, "omhl-panel-browser-"));

  return executeBrowserRun({
    registeredFlows: getRegisteredFlows(),
    reportsDir: deps.reportsDir ?? REPORTS_DIR,
    setupDefault: async () => {
      profile = initProfile();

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
      return { page, port, baseUrl };
    },
    switchToScripted: async () => {
      if (!profile) throw new Error("profile was not initialized");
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
    },
    cleanup: async () => {
      await browser?.close();
      await currentServer?.kill();
      if (profile) removeProfile(profile);
    },
  });
}

const isMain =
  process.argv[1] !== undefined &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);

if (isMain) {
  process.exitCode = await main();
}
