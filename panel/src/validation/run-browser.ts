import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { chromium, type Browser, type Locator, type Page } from "playwright";
import { copyProfile, cachedProfiles, removeProfile } from "../../fixtures/builder.ts";
import { runOmhl } from "../../fixtures/omhl.ts";
import {
  freePort,
  getState,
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

const row = (page: Page, id: string): Locator => page.getByTestId(`item-row-${id}`);
const testId = (page: Page, id: string): Locator => page.getByTestId(id);
const suggestionChips = (page: Page): Locator =>
  testId(page, "agent-sidebar")
    .locator(
      'button:not([data-testid="agent-new-chat"]):not([data-testid="agent-send"]):not([data-testid="agent-close"])',
    )
    .filter({ hasNotText: /^[›‹]$/ });

function aguiSse(events: Array<Record<string, unknown>>): string {
  return events.map((event) => `data: ${JSON.stringify(event)}\n\n`).join("");
}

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
    ca: "project overview",
    name: "should show the project navigation, item origins, and type-specific fields",
    run: async ({ page, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await expectRendered(testId(page, "project-header"));
      await expectContains(testId(page, "project-header"), "Painel OMHL");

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
    ca: "misaligned values",
    name: "should compare file and database values for an edited check and show only the database value for a deleted file",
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
    ca: "MCP filter sync",
    name: "should apply an external MCP filter to the open page without reloading",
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
    ca: "MCP retirement timeline",
    name: "should show the replacement guideline after one MCP open_timeline action without dispatching it again",
    run: async ({ page, port }: Context) => {
      const stateBefore = (await getState(port)).json() as { state: { version: number } };
      const actionsBefore = currentServer.logs("action_executed").length;

      const call = await rawRequest(port, "/mcp", {
        method: "POST",
        headers: {
          accept: "application/json, text/event-stream",
          "content-type": "application/json",
          "mcp-protocol-version": "2025-11-25",
        },
        body: JSON.stringify({
          jsonrpc: "2.0",
          id: 3,
          method: "tools/call",
          params: { name: "open_timeline", arguments: { id: "guidelines.retired-rule" } },
        }),
      });
      assert.equal(call.status, 200, "POST /mcp open_timeline failed");

      const timeline = testId(page, "timeline-panel");
      await expectRendered(timeline);
      await expectContains(timeline, "Substituída por");
      await expectContains(timeline, "guidelines.business-rule");
      const timelineText = (await timeline.textContent()) ?? "";
      for (const rawEnum of ["in-force", "not-transposed", "superseded-with-successor", "superseded", "deprecated"]) {
        assert.equal(timelineText.includes(rawEnum), false, `timeline leaked raw enum "${rawEnum}"`);
      }
      await new Promise((resolve) => setTimeout(resolve, 300));

      const stateAfter = (await getState(port)).json() as { state: { version: number } };
      assert.equal(stateAfter.state.version, stateBefore.state.version + 1, "SPA dispatched an extra action after MCP open_timeline");
      assert.equal(currentServer.logs("action_executed").length, actionsBefore + 1, "expected exactly one action_executed log");
    },
  },
  {
    ca: "stale selection response",
    name: "should ignore a late timeline response for a previously selected item",
    run: async ({ page, port }: Context) => {
      const reset = await postAction(port, "filter_items", { reset: true });
      assert.equal(reset.status, 200, "filter_items reset failed");
      await testId(page, "nav-tab-config").click();
      await expectRendered(row(page, "checks.after-timeline"));

      let markFirstFetched!: () => void;
      const firstFetched = new Promise<void>((resolve) => {
        markFirstFetched = resolve;
      });
      let releaseFirst!: () => void;
      const firstReleased = new Promise<void>((resolve) => {
        releaseFirst = resolve;
      });
      let seen = 0;

      await page.route("**/api/actions/open_timeline", async (route) => {
        seen += 1;
        if (seen === 1) {
          const response = await route.fetch();
          markFirstFetched();
          await firstReleased;
          await route.fulfill({ response }).catch(() => undefined);
          return;
        }
        await route.continue();
      });

      try {
        await row(page, "checks.after-timeline").click();
        await testId(page, "nav-tab-timeline").click();
        await firstFetched;

        await testId(page, "nav-tab-config").click();
        await row(page, "guidelines.retired-rule").click();
        await testId(page, "nav-tab-timeline").click();

        const timeline = testId(page, "timeline-panel");
        await expectContains(timeline, "guidelines.business-rule");

        releaseFirst();
        await new Promise((resolve) => setTimeout(resolve, 300));

        await expectContains(timeline, "guidelines.business-rule");
        const text = (await timeline.textContent()) ?? "";
        assert.equal(text.includes("After-timeline check v3"), false, "stale timeline response overwrote the current selection");
      } finally {
        releaseFirst?.();
        await page.unroute("**/api/actions/open_timeline").catch(() => undefined);
      }
    },
  },
  {
    ca: "file-only history",
    name: "should show that history is unavailable for a file-only item without changing shared state",
    run: async ({ page, port }: Context) => {
      await testId(page, "nav-tab-config").click();
      await expectRendered(row(page, "workflow.toml"));
      await row(page, "workflow.toml").click();
      await eventually(
        async () => ((await getState(port)).json() as { state: { selectedId: string | null } }).state.selectedId,
        (selectedId) => selectedId === "workflow.toml",
        "expected workflow.toml to become selected",
      );
      const stateBefore = (await getState(port)).json() as { state: { version: number } };
      await testId(page, "nav-tab-timeline").click();

      const timeline = testId(page, "timeline-panel");
      await expectRendered(timeline);
      await expectContains(timeline, "Histórico indisponível para itens só arquivo.");
      const stateAfter = (await getState(port)).json() as { state: { version: number; activeView: string } };
      assert.equal(stateAfter.state.version, stateBefore.state.version, "file-only timeline must not bump shared version");
      assert.notEqual(stateAfter.state.activeView, "timeline", "file-only timeline must not switch shared activeView");
    },
  },
  {
    ca: "agent highlight",
    name: "should highlight the blocking check through the embedded agent and keep it highlighted when filters change",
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

      // The checkbox is only rendered for Checks and is controlled by the server state: the rows below are the assertion.
      await page.getByRole("button", { name: "Checks", exact: true }).click();
      await expectRendered(testId(page, "filter-blocking-only"));
      await testId(page, "filter-blocking-only").click();
      await expectRendered(row(page, "checks.aligned-check"));
      await expectRendered(row(page, "checks.dirty-timeout"));
      await expectText(row(page, "checks.dirty-timeout").getByTestId("highlight-badge"), "Destacado pelo agente");
      await expectNotRendered(row(page, "checks.aligned-check").getByTestId("highlight-badge"));
      assert.equal(await testId(page, "item-list").getByTestId("highlight-badge").count(), 1, "more than one row is highlighted");
    },
  },
  {
    ca: "snapshot reconnect",
    name: "should apply the new snapshot after a same-port restart and ignore the delayed agent response without reloading",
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
        const eventSources = await page.evaluate(() => window.__panelEventSources);
        assert.equal(eventSources.opened - eventSources.closed, 1, `expected 1 open EventSource, got ${JSON.stringify(eventSources)}`);
        assert.ok(eventSources.opened >= 2 && eventSources.closed >= 1, `expected old EventSource to close on reconnect: ${JSON.stringify(eventSources)}`);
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
  {
    ca: "invalid-file banner",
    name: "should keep the provenance banner visible when a filter hides the invalid check",
    run: async ({ page }: Context) => {
      const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), "omhl-panel-single-invalid-"));
      const projectDir = path.join(tempRoot, "project");
      fs.mkdirSync(path.join(projectDir, ".omhl", "checks"), { recursive: true });
      fs.writeFileSync(path.join(projectDir, ".omhl.toml"), 'version = 1\ntenant = "panel-fixture"\n');
      fs.writeFileSync(path.join(projectDir, ".omhl", "checks", "broken.toml"), "broken = [\n");
      const dbPath = path.join(tempRoot, "fixture.db");
      fs.copyFileSync(cachedProfiles().primary.dbPath, dbPath);

      const tempPort = await freePort();
      const tempServer = await startPanel({
        args: panelArgs({ projectDir, dbPath, port: tempPort }),
        env: isolatedEnv(),
      });
      try {
        const state = (await getState(tempPort)).json() as {
          config: {
            globalRefusal?: { refusalCode: string; message: string };
            items: Array<{ id: string; provenanceUnavailable?: { message: string } }>;
          };
        };
        const expectedMessage =
          state.config.globalRefusal?.message ??
          state.config.items.find((item) => item.id === "checks.broken")?.provenanceUnavailable?.message;
        assert.ok(expectedMessage && expectedMessage.length > 0, "expected refusal message on globalRefusal or checks.broken");

        await page.goto(`http://127.0.0.1:${tempPort}`);
        await expectRendered(testId(page, "provenance-banner"));
        await expectContains(testId(page, "provenance-banner"), expectedMessage);
        await expectText(row(page, "checks.broken").getByTestId("alignment-badge"), "arquivo inválido");

        await testId(page, "filter-origin").selectOption("file-only");
        await expectGone(row(page, "checks.broken"));
        await expectRendered(testId(page, "provenance-banner"));
        await expectContains(testId(page, "provenance-banner"), expectedMessage);
      } finally {
        await tempServer.kill();
        fs.rmSync(tempRoot, { recursive: true, force: true });
      }
    },
  },
  {
    ca: "database SSE status",
    name: "should update the database status banner from a db_status event without reloading",
    run: async ({ page }: Context) => {
      const tempProfile = copyProfile(cachedProfiles().primary, "omhl-panel-dbstatus-");
      const tempPort = await freePort();
      const tempServer = await startPanel({
        args: panelArgs({ projectDir: tempProfile.projectDir, dbPath: tempProfile.dbPath, port: tempPort }),
        env: isolatedEnv(),
      });
      try {
        await page.goto(`http://127.0.0.1:${tempPort}`);
        await expectRendered(testId(page, "project-header"));
        await page.waitForFunction(() => window.__panelSnapshots.length > 0);
        await expectNotRendered(testId(page, "error-banner"));
        const marker = await setReloadMarker(page);

        fs.rmSync(tempProfile.dbPath, { force: true });
        fs.rmSync(`${tempProfile.dbPath}-wal`, { force: true });
        fs.rmSync(`${tempProfile.dbPath}-shm`, { force: true });
        await getState(tempPort);

        await expectRendered(testId(page, "error-banner"));
        await expectContains(testId(page, "error-banner"), "Banco de dados não encontrado.");
        await expectSamePage(page, marker);
      } finally {
        await tempServer.kill();
        removeProfile(tempProfile);
      }
    },
  },
  {
    ca: "MCP timeline refresh",
    name: "should refresh the timeline when MCP opens the same item again after a database revision",
    run: async ({ page }: Context) => {
      const tempProfile = copyProfile(cachedProfiles().primary, "omhl-panel-mcp-timeline-refresh-");
      const tempPort = await freePort();
      const tempServer = await startPanel({
        args: panelArgs({ projectDir: tempProfile.projectDir, dbPath: tempProfile.dbPath, port: tempPort }),
        env: isolatedEnv(),
      });
      try {
        await page.goto(`http://127.0.0.1:${tempPort}`);
        await expectRendered(row(page, "guidelines.arch-rule"));

        const callOpenTimeline = async (id: number) =>
          rawRequest(tempPort, "/mcp", {
            method: "POST",
            headers: {
              accept: "application/json, text/event-stream",
              "content-type": "application/json",
              "mcp-protocol-version": "2025-11-25",
            },
            body: JSON.stringify({
              jsonrpc: "2.0",
              id,
              method: "tools/call",
              params: { name: "open_timeline", arguments: { id: "guidelines.arch-rule" } },
            }),
          });

        const firstCall = await callOpenTimeline(10);
        assert.equal(firstCall.status, 200, "first POST /mcp open_timeline failed");
        const timeline = testId(page, "timeline-panel");
        await expectRendered(timeline);
        await expectContains(timeline, "criação");

        fs.writeFileSync(
          path.join(tempProfile.projectDir, ".omhl", "guidelines", "arch-rule.toml"),
          'kind = "architecture"\ntext = "Keep domain logic independent of transport v2."\n',
        );
        const loaded = runOmhl(["load"], {
          projectDir: tempProfile.projectDir,
          dbPath: tempProfile.dbPath,
        });
        assert.equal(loaded.exitCode, 0, `omhl load failed: ${loaded.stderr}`);

        const stateBefore = (await getState(tempPort)).json() as { state: { version: number } };
        const secondCall = await callOpenTimeline(11);
        assert.equal(secondCall.status, 200, "second POST /mcp open_timeline failed");

        await expectContains(timeline, "Keep domain logic independent of transport v2.");
        await new Promise((resolve) => setTimeout(resolve, 300));
        const stateAfter = (await getState(tempPort)).json() as { state: { version: number } };
        assert.equal(stateAfter.state.version, stateBefore.state.version + 1, "SPA dispatched an extra action after second MCP open_timeline");
      } finally {
        await tempServer.kill();
        removeProfile(tempProfile);
      }
    },
  },
  {
    ca: "database status reconnect",
    name: "should update the status banner after reconnecting to a server with a different database status",
    run: async ({ page }: Context) => {
      const tempProfile = copyProfile(cachedProfiles().primary, "omhl-panel-db-status-reconnect-");
      const tempPort = await freePort();
      let tempServer = await startPanel({
        args: panelArgs({ projectDir: tempProfile.projectDir, dbPath: tempProfile.dbPath, port: tempPort }),
        env: isolatedEnv(),
      });
      try {
        await page.goto(`http://127.0.0.1:${tempPort}`);
        await expectRendered(testId(page, "project-header"));
        await page.waitForFunction(() => window.__panelSnapshots.length > 0);
        await expectNotRendered(testId(page, "error-banner"));
        const marker = await setReloadMarker(page);
        const snapshotsBefore = await page.evaluate(() => window.__panelSnapshots.length);

        await tempServer.kill();
        fs.rmSync(tempProfile.dbPath, { force: true });
        fs.rmSync(`${tempProfile.dbPath}-wal`, { force: true });
        fs.rmSync(`${tempProfile.dbPath}-shm`, { force: true });
        tempServer = await startPanel({
          args: panelArgs({ projectDir: tempProfile.projectDir, dbPath: tempProfile.dbPath, port: tempPort }),
          env: isolatedEnv(),
        });

        await page.waitForFunction((before) => window.__panelSnapshots.length > before, snapshotsBefore);
        await expectRendered(testId(page, "error-banner"));
        await expectContains(testId(page, "error-banner"), "Banco de dados não encontrado.");
        await expectSamePage(page, marker);
      } finally {
        await tempServer.kill();
        removeProfile(tempProfile);
      }
    },
  },
  {
    ca: "stale same-item response",
    name: "should drop older open_timeline result for the same id delivered after a newer one",
    run: async ({ page }: Context) => {
      const tempProfile = copyProfile(cachedProfiles().primary, "omhl-panel-stale-timeline-");
      const tempPort = await freePort();
      const tempServer = await startPanel({
        args: panelArgs({ projectDir: tempProfile.projectDir, dbPath: tempProfile.dbPath, port: tempPort }),
        env: isolatedEnv(),
      });
      let markFirstFetched!: () => void;
      const firstFetched = new Promise<void>((resolve) => {
        markFirstFetched = resolve;
      });
      let releaseFirst!: () => void;
      const firstReleased = new Promise<void>((resolve) => {
        releaseFirst = resolve;
      });
      let seen = 0;

      try {
        await page.goto(`http://127.0.0.1:${tempPort}`);
        await expectRendered(row(page, "guidelines.arch-rule"));

        await page.route("**/api/actions/open_timeline", async (route) => {
          seen += 1;
          if (seen === 1) {
            const response = await route.fetch();
            markFirstFetched();
            await firstReleased;
            await route.fulfill({ response }).catch(() => undefined);
            return;
          }
          await route.continue();
        });

        await row(page, "guidelines.arch-rule").click();
        await testId(page, "nav-tab-timeline").click();
        await firstFetched;

        fs.writeFileSync(
          path.join(tempProfile.projectDir, ".omhl", "guidelines", "arch-rule.toml"),
          'kind = "architecture"\ntext = "Keep adapters isolated v2."\n',
        );
        const loaded = runOmhl(["load"], {
          projectDir: tempProfile.projectDir,
          dbPath: tempProfile.dbPath,
        });
        assert.equal(loaded.exitCode, 0, `omhl load failed: ${loaded.stderr}`);

        const newerCall = await rawRequest(tempPort, "/mcp", {
          method: "POST",
          headers: {
            accept: "application/json, text/event-stream",
            "content-type": "application/json",
            "mcp-protocol-version": "2025-11-25",
          },
          body: JSON.stringify({
            jsonrpc: "2.0",
            id: 61,
            method: "tools/call",
            params: { name: "open_timeline", arguments: { id: "guidelines.arch-rule" } },
          }),
        });
        assert.equal(newerCall.status, 200, "MCP open_timeline failed");

        const timeline = testId(page, "timeline-panel");
        await expectRendered(timeline);
        await expectContains(timeline, "Keep adapters isolated v2.");

        releaseFirst();
        await new Promise((resolve) => setTimeout(resolve, 300));

        await expectContains(timeline, "Keep adapters isolated v2.");
      } finally {
        releaseFirst?.();
        await page.unroute("**/api/actions/open_timeline").catch(() => undefined);
        await tempServer.kill();
        removeProfile(tempProfile);
      }
    },
  },
  {
    ca: "localized timeline diff",
    name: "should show timeline diff operations in pt-BR without raw add, remove or replace",
    run: async ({ page }: Context) => {
      const tempProfile = copyProfile(cachedProfiles().primary, "omhl-panel-localized-timeline-diff-");
      const alignedCheckPath = path.join(tempProfile.projectDir, ".omhl", "checks", "aligned-check.toml");
      const checkTail = 'timeout_secs = 30\nrun = ["sh", "-c", "exit 0"]\n[when]\nevent = "before-commit"\n[[expect]]\nexit = 0\noutcome = "passed"\n';

      fs.writeFileSync(alignedCheckPath, `blocking = false\nconcern = "smoke"\nvariant = "check"\nhow = "Always passes v2"\n${checkTail}`);
      const firstLoad = runOmhl(["load"], { projectDir: tempProfile.projectDir, dbPath: tempProfile.dbPath });
      assert.equal(firstLoad.exitCode, 0, `first omhl load failed: ${firstLoad.stderr}`);

      fs.writeFileSync(alignedCheckPath, `blocking = false\nhow = "Always passes v2"\n${checkTail}`);
      const secondLoad = runOmhl(["load"], { projectDir: tempProfile.projectDir, dbPath: tempProfile.dbPath });
      assert.equal(secondLoad.exitCode, 0, `second omhl load failed: ${secondLoad.stderr}`);

      const tempPort = await freePort();
      const tempServer = await startPanel({
        args: panelArgs({ projectDir: tempProfile.projectDir, dbPath: tempProfile.dbPath, port: tempPort }),
        env: isolatedEnv(),
      });
      try {
        await page.goto(`http://127.0.0.1:${tempPort}`);
        await expectRendered(row(page, "checks.aligned-check"));
        await row(page, "checks.aligned-check").click();
        await testId(page, "nav-tab-timeline").click();

        const timeline = testId(page, "timeline-panel");
        await expectRendered(timeline);
        await expectContains(timeline, "adicionado");
        await expectContains(timeline, "removido");
        await expectContains(timeline, "alterado");
        await expectContains(timeline, "concern");
        await expectContains(timeline, "how");

        const text = (await timeline.textContent()) ?? "";
        for (const rawOp of ["add", "remove", "replace"]) {
          assert.equal(new RegExp(`\\b${rawOp}\\b`).test(text), false, `timeline leaked raw diff op "${rawOp}"`);
        }
      } finally {
        await tempServer.kill();
        removeProfile(tempProfile);
      }
    },
  },
  {
    ca: "event lanes",
    name: "should render Por evento lanes, dependency columns, node selection, and return to list",
    run: async ({ page, port, baseUrl }: Context) => {
      const reset = await postAction(port, "filter_items", { reset: true });
      assert.equal(reset.status, 200, "filter_items reset failed");
      await page.goto(baseUrl);
      await expectRendered(row(page, "checks.aligned-check"));

      await testId(page, "nav-tab-events").click();

      await expectRendered(testId(page, "events-view"));
      await expectNotRendered(testId(page, "item-list"));
      const lane = testId(page, "event-lane-before-commit");
      await expectText(lane.getByTestId("event-lane-title"), "Antes do commit");
      await expectText(lane.getByTestId("event-lane-summary"), "7 checks · 1 bloqueante");
      const columns = lane.getByTestId("event-column");
      await expectRendered(columns.nth(0).getByTestId("event-node-checks.aligned-check"));
      await expectRendered(columns.nth(1).getByTestId("event-node-checks.after-only"));

      await lane.getByTestId("event-node-checks.after-only").click();

      await expectRendered(testId(page, "item-detail"));
      await expectContains(testId(page, "item-detail"), "checks.after-only");

      await testId(page, "nav-tab-config").click();

      await expectNotRendered(testId(page, "events-view"));
      await expectRendered(testId(page, "item-list"));
    },
  },
  {
    ca: "item summary",
    name: "should show exact Resumo tab values for checks.dirty-timeout and guidelines.arch-rule",
    run: async ({ page, port, baseUrl }: Context) => {
      const reset = await postAction(port, "filter_items", { reset: true });
      assert.equal(reset.status, 200, "filter_items reset failed");
      await page.goto(baseUrl);
      await expectRendered(row(page, "checks.dirty-timeout"));

      await row(page, "checks.dirty-timeout").click();
      await testId(page, "detail-tab-summary").click();

      const summary = testId(page, "item-summary");
      await expectRendered(summary);
      await expectText(summary.getByTestId("summary-event"), "Antes do commit");
      await expectText(summary.getByTestId("summary-blocking"), "sim");
      await expectText(summary.getByTestId("summary-run"), "sh -c exit 0");
      await expectText(summary.getByTestId("summary-timeout"), "120 s");
      await expectText(summary.getByTestId("summary-after"), "—");
      await expectText(summary.getByTestId("summary-before"), "—");
      await expectText(summary.getByTestId("summary-text"), "Dirty timeout check");

      await row(page, "guidelines.arch-rule").click();
      await testId(page, "detail-tab-summary").click();

      await expectText(summary.getByTestId("summary-kind"), "arquitetura");
      await expectText(summary.getByTestId("summary-force"), "em vigor");
      await expectText(summary.getByTestId("summary-transposition"), "não transposta");
      await expectText(summary.getByTestId("summary-confirmation"), "—");
      await expectText(summary.getByTestId("summary-text"), "Keep adapters isolated.");
    },
  },
  {
    ca: "filtered KPI counts",
    name: "should update KPI strip counts and aligned split for default and misaligned filters",
    run: async ({ page, port, baseUrl }: Context) => {
      const reset = await postAction(port, "filter_items", { reset: true });
      assert.equal(reset.status, 200, "filter_items reset failed");
      await page.goto(baseUrl);
      await expectRendered(testId(page, "kpi-strip"));

      const assertKpisMatchState = async () => {
        const { config } = (await getState(port)).json() as {
          config: {
            items: Array<{ alignment: string }>;
            counts: { total: number; aligned: number; misaligned: number; provenanceUnavailable: number };
          };
        };
        const expectedAligned = config.items.filter(
          (item) => item.alignment === "file-only" || item.alignment === "db-only" || item.alignment === "skipped-retired",
        ).length;
        const exactAligned = config.counts.aligned - expectedAligned;
        assert.equal(exactAligned + expectedAligned, config.counts.aligned, "aligned split must sum to kpi-aligned");

        await expectText(testId(page, "kpi-total").getByTestId("kpi-value"), String(config.counts.total));
        await expectText(testId(page, "kpi-aligned").getByTestId("kpi-value"), String(config.counts.aligned));
        await expectText(testId(page, "kpi-aligned-exact"), String(exactAligned));
        await expectText(testId(page, "kpi-aligned-expected"), String(expectedAligned));
        await expectText(testId(page, "kpi-misaligned").getByTestId("kpi-value"), String(config.counts.misaligned));
        await expectText(testId(page, "kpi-provenance").getByTestId("kpi-value"), String(config.counts.provenanceUnavailable));
      };

      await assertKpisMatchState();

      await testId(page, "filter-alignment").selectOption("misaligned");
      await expectText(testId(page, "kpi-aligned").getByTestId("kpi-value"), "0");

      await assertKpisMatchState();
    },
  },
  {
    ca: "alignment value diff",
    name: "should render alignment callout and value diff in Values tab",
    run: async ({ page, port, baseUrl }: Context) => {
      const reset = await postAction(port, "filter_items", { reset: true });
      assert.equal(reset.status, 200, "filter_items reset failed");
      await page.goto(baseUrl);
      await expectRendered(row(page, "checks.dirty-timeout"));

      await row(page, "checks.dirty-timeout").click();
      await testId(page, "detail-tab-values").click();

      const callout = testId(page, "alignment-callout");
      await expectContains(callout, "Não carregado");
      await expectContains(callout, "O arquivo mudou e o banco ainda tem a versão anterior. Rode omhl load para levar o arquivo ao banco.");
      const diff = testId(page, "value-diff");
      await expectRendered(diff);
      const timeoutRow = diff.getByTestId("value-diff-row").filter({ hasText: "timeout_secs" });
      await expectRendered(timeoutRow);
      await expectContains(timeoutRow, "120");
      await expectContains(timeoutRow, "60");

      await row(page, "checks.deleted-orphan").click();

      await expectContains(testId(page, "alignment-callout"), "Apagado no arquivo");
      await expectNotRendered(testId(page, "value-diff"));
    },
  },
  {
    ca: "sync actor",
    name: "should update sync-status actor label across MCP and UI actions",
    run: async ({ page, port, baseUrl }: Context) => {
      const reset = await postAction(port, "filter_items", { reset: true });
      assert.equal(reset.status, 200, "filter_items reset failed");
      await page.goto(baseUrl);
      await expectContains(testId(page, "sync-status"), "banco ok · v");

      const initialize = await rawRequest(port, "/mcp", {
        method: "POST",
        headers: {
          accept: "application/json, text/event-stream",
          "content-type": "application/json",
          "mcp-protocol-version": "2025-11-25",
        },
        body: JSON.stringify({
          jsonrpc: "2.0",
          id: 70,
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
          id: 71,
          method: "tools/call",
          params: { name: "filter_items", arguments: { alignment: "misaligned" } },
        }),
      });
      assert.equal(filter.status, 200, "POST /mcp filter_items failed");

      await eventually(
        async () => ((await testId(page, "sync-status").textContent()) ?? "").trim(),
        (text) => text.endsWith("mudou por Claude Code (MCP)"),
        "expected sync-status to end with 'mudou por Claude Code (MCP)'",
      );

      await testId(page, "nav-tab-config").click();

      await eventually(
        async () => ((await testId(page, "sync-status").textContent()) ?? "").trim(),
        (text) => text.endsWith("mudou por você"),
        "expected sync-status to end with 'mudou por você'",
      );
    },
  },
  {
    ca: "narrow-screen overlays",
    name: "should open and close detail and agent overlays on narrow 390x844 viewport",
    run: async ({ page, port, baseUrl }: Context) => {
      const reset = await postAction(port, "filter_items", { reset: true });
      assert.equal(reset.status, 200, "filter_items reset failed");
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance for narrow-screen context");
      const narrowContext = await browser.newContext({ viewport: { width: 390, height: 844 } });
      const narrowPage = await narrowContext.newPage();
      narrowPage.setDefaultTimeout(15000);

      try {
        await narrowPage.goto(baseUrl);
        await expectRendered(row(narrowPage, "checks.aligned-check"));

        await row(narrowPage, "checks.aligned-check").click();

        await expectRendered(testId(narrowPage, "detail-close"));
        await expectRendered(testId(narrowPage, "item-detail"));

        await testId(narrowPage, "detail-close").click();

        await expectGone(testId(narrowPage, "detail-close"));
        await expectRendered(testId(narrowPage, "item-list"));
        await expectGone(testId(narrowPage, "agent-input"));

        await testId(narrowPage, "agent-fab").click();

        await expectRendered(testId(narrowPage, "agent-input"));
        await eventually(
          () => testId(narrowPage, "agent-input").isVisible(),
          Boolean,
          "expected agent-input to become visible",
        );

        await testId(narrowPage, "agent-close").click();

        await expectGone(testId(narrowPage, "agent-input"));
      } finally {
        await narrowContext.close();
      }
    },
  },
  {
    ca: "configuration filter reset",
    name: "should leave misaligned view and reset alignment filter to all when clicking config tab",
    run: async ({ page, port, baseUrl }: Context) => {
      const reset = await postAction(port, "filter_items", { reset: true });
      assert.equal(reset.status, 200, "filter_items reset failed");
      await page.goto(baseUrl);
      await expectRendered(testId(page, "nav-tab-misaligned"));
      await testId(page, "nav-tab-misaligned").click();
      await eventually(
        () => testId(page, "nav-tab-misaligned").getAttribute("aria-selected"),
        (value) => value === "true",
        'expected nav-tab-misaligned to have aria-selected="true"',
      );

      await testId(page, "nav-tab-config").click();

      await eventually(
        () => testId(page, "nav-tab-config").getAttribute("aria-selected"),
        (value) => value === "true",
        'expected nav-tab-config to have aria-selected="true"',
      );
      await eventually(
        () => testId(page, "nav-tab-misaligned").getAttribute("aria-selected"),
        (value) => value === "false",
        'expected nav-tab-misaligned to have aria-selected="false"',
      );
      await eventually(
        async () => {
          const { state } = (await getState(port)).json() as { state: { filter: { alignment: string } } };
          return state.filter.alignment;
        },
        (alignment) => alignment === "all",
        'expected GET /api/state state.filter.alignment to be "all"',
      );
    },
  },
  {
    ca: "chat input clearing",
    name: "should clear input immediately on send and ignore empty sends",
    run: async ({ page, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await expectRendered(testId(page, "agent-input"));

      const requests: unknown[] = [];
      await page.route("**/api/agui", async (route) => {
        requests.push(route.request().postDataJSON());
        await route.fulfill({
          status: 200,
          headers: { "content-type": "text/event-stream" },
          body: aguiSse([
            { type: "RUN_STARTED", threadId: "t1", runId: "r1" },
            { type: "RUN_FINISHED", threadId: "t1", runId: "r1" },
          ]),
        }).catch(() => undefined);
      });

      try {
        await testId(page, "agent-input").fill("   \n  ");
        await testId(page, "agent-send").click();
        await new Promise((resolve) => setTimeout(resolve, 950));
        assert.equal(requests.length, 0, "empty send must not post to /api/agui");
        assert.equal(await testId(page, "agent-message-user").count(), 0, "empty send must not add a user bubble");

        await testId(page, "agent-input").fill("Primeira mensagem");
        await testId(page, "agent-send").click();

        assert.equal(await testId(page, "agent-input").inputValue(), "", "agent-input must clear immediately on send");
        await expectText(testId(page, "agent-message-user"), "Primeira mensagem");
        await eventually(() => Promise.resolve(requests.length), (count) => count === 1, "expected one debounced /api/agui request");
      } finally {
        await page.unroute("**/api/agui").catch(() => undefined);
      }
    },
  },
  {
    ca: "chat send queue",
    name: "should debounce sends into one request and queue a send while a run is in flight without aborting",
    run: async ({ page, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await expectRendered(testId(page, "agent-input"));

      type AguiBody = { messages: Array<{ role: string; content: string }> };
      const requests: AguiBody[] = [];
      let abortedCount = 0;
      const onRequestFailed = (request: { url: () => string; failure: () => { errorText?: string } | null }) => {
        if (request.url().includes("/api/agui") && request.failure()?.errorText === "net::ERR_ABORTED") {
          abortedCount += 1;
        }
      };
      page.on("requestfailed", onRequestFailed);

      let markFirstStarted!: () => void;
      const firstStarted = new Promise<void>((resolve) => {
        markFirstStarted = resolve;
      });
      let releaseFirst!: () => void;
      const firstReleased = new Promise<void>((resolve) => {
        releaseFirst = resolve;
      });

      await page.route("**/api/agui", async (route) => {
        const body = route.request().postDataJSON() as AguiBody;
        requests.push(body);
        const index = requests.length;
        if (index === 1) {
          markFirstStarted();
          await firstReleased;
        }
        await route.fulfill({
          status: 200,
          headers: { "content-type": "text/event-stream" },
          body: aguiSse([
            { type: "RUN_STARTED", threadId: "t1", runId: `r${index}` },
            { type: "TEXT_MESSAGE_START", messageId: `m${index}`, role: "assistant" },
            { type: "TEXT_MESSAGE_CONTENT", messageId: `m${index}`, delta: `Resposta ${index}` },
            { type: "TEXT_MESSAGE_END", messageId: `m${index}` },
            { type: "RUN_FINISHED", threadId: "t1", runId: `r${index}` },
          ]),
        }).catch(() => undefined);
      });

      try {
        await testId(page, "agent-input").fill("Msg A");
        await testId(page, "agent-send").click();
        await new Promise((resolve) => setTimeout(resolve, 200));
        await testId(page, "agent-input").fill("Msg B");
        await testId(page, "agent-send").click();

        await firstStarted;
        assert.equal(requests.length, 1, "expected two rapid sends to coalesce into one request");
        assert.deepEqual(
          requests[0].messages.slice(-2),
          [
            { role: "user", content: "Msg A" },
            { role: "user", content: "Msg B" },
          ],
          "expected both debounced user messages at the end of the request",
        );

        await testId(page, "agent-input").fill("Msg C");
        await testId(page, "agent-send").click();
        await new Promise((resolve) => setTimeout(resolve, 950));
        assert.equal(requests.length, 1, "second request must wait until the in-flight run finishes");
        assert.equal(abortedCount, 0, "sending while a run is in flight must not abort the active run");

        releaseFirst();
        await eventually(() => Promise.resolve(requests.length), (count) => count === 2, "expected queued request after first run ended");
        assert.equal(abortedCount, 0, "active run must not be aborted");
        assert.deepEqual(requests[1].messages.at(-1), { role: "user", content: "Msg C" });
      } finally {
        releaseFirst?.();
        page.off("requestfailed", onRequestFailed);
        await page.unroute("**/api/agui").catch(() => undefined);
      }
    },
  },
  {
    ca: "chat response streaming",
    name: "should show agent-thinking while request is held, hide it on answer, and merge deltas into one bubble",
    run: async ({ page, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await expectRendered(testId(page, "agent-input"));

      let markStarted!: () => void;
      const started = new Promise<void>((resolve) => {
        markStarted = resolve;
      });
      let releaseRun!: () => void;
      const runReleased = new Promise<void>((resolve) => {
        releaseRun = resolve;
      });

      await page.route("**/api/agui", async (route) => {
        markStarted();
        await runReleased;
        await route.fulfill({
          status: 200,
          headers: { "content-type": "text/event-stream" },
          body: aguiSse([
            { type: "RUN_STARTED", threadId: "t1", runId: "r1" },
            { type: "TEXT_MESSAGE_START", messageId: "m1", role: "assistant" },
            { type: "TEXT_MESSAGE_CONTENT", messageId: "m1", delta: "Parte 1 " },
            { type: "TEXT_MESSAGE_CONTENT", messageId: "m1", delta: "Parte 2" },
            { type: "TEXT_MESSAGE_END", messageId: "m1" },
            { type: "RUN_FINISHED", threadId: "t1", runId: "r1" },
          ]),
        }).catch(() => undefined);
      });

      try {
        await testId(page, "agent-input").fill("Pergunta");
        await testId(page, "agent-send").click();
        await started;

        await expectRendered(testId(page, "agent-thinking"));
        await expectText(testId(page, "agent-thinking"), "Pensando");

        releaseRun();

        await expectNotRendered(testId(page, "agent-thinking"));
        await expectText(testId(page, "agent-message-assistant"), "Parte 1 Parte 2");
        assert.equal(await testId(page, "agent-message-assistant").count(), 1, "consecutive deltas must merge into one assistant bubble");
      } finally {
        releaseRun?.();
        await page.unroute("**/api/agui").catch(() => undefined);
      }
    },
  },
  {
    ca: "conversation history",
    name: "should send conversation history in the second request body",
    run: async ({ page, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await expectRendered(testId(page, "agent-input"));

      type AguiBody = { messages: Array<{ role: string; content: string }> };
      const requests: AguiBody[] = [];

      await page.route("**/api/agui", async (route) => {
        requests.push(route.request().postDataJSON() as AguiBody);
        const index = requests.length;
        await route.fulfill({
          status: 200,
          headers: { "content-type": "text/event-stream" },
          body: aguiSse([
            { type: "RUN_STARTED", threadId: "t1", runId: `r${index}` },
            { type: "TEXT_MESSAGE_START", messageId: `m${index}`, role: "assistant" },
            { type: "TEXT_MESSAGE_CONTENT", messageId: `m${index}`, delta: `Resposta ${index}` },
            { type: "TEXT_MESSAGE_END", messageId: `m${index}` },
            { type: "RUN_FINISHED", threadId: "t1", runId: `r${index}` },
          ]),
        }).catch(() => undefined);
      });

      try {
        await testId(page, "agent-input").fill("Primeira pergunta");
        await testId(page, "agent-send").click();
        await expectText(testId(page, "agent-message-assistant"), "Resposta 1");

        await testId(page, "agent-input").fill("Segunda pergunta");
        await testId(page, "agent-send").click();
        await eventually(() => Promise.resolve(requests.length), (count) => count === 2, "expected second /api/agui request");

        assert.deepEqual(requests[1].messages, [
          { role: "user", content: "Primeira pergunta" },
          { role: "assistant", content: "Resposta 1" },
          { role: "user", content: "Segunda pergunta" },
        ]);
      } finally {
        await page.unroute("**/api/agui").catch(() => undefined);
      }
    },
  },
  {
    ca: "new chat reset",
    name: "should clear messages and restore suggestions when clicking agent-new-chat",
    run: async ({ page, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await expectRendered(testId(page, "agent-input"));
      assert.equal(await testId(page, "agent-new-chat").isDisabled(), true, "agent-new-chat should be disabled on empty conversation");

      await page.route("**/api/agui", async (route) => {
        await route.fulfill({
          status: 200,
          headers: { "content-type": "text/event-stream" },
          body: aguiSse([
            { type: "RUN_STARTED", threadId: "t1", runId: "r1" },
            { type: "TEXT_MESSAGE_START", messageId: "m1", role: "assistant" },
            { type: "TEXT_MESSAGE_CONTENT", messageId: "m1", delta: "Resposta" },
            { type: "TEXT_MESSAGE_END", messageId: "m1" },
            { type: "RUN_FINISHED", threadId: "t1", runId: "r1" },
          ]),
        }).catch(() => undefined);
      });

      try {
        await testId(page, "agent-input").fill("Olá");
        await testId(page, "agent-send").click();
        await expectText(testId(page, "agent-message-assistant"), "Resposta");

        await testId(page, "agent-new-chat").click();

        await expectNotRendered(testId(page, "agent-message-user"));
        await expectNotRendered(testId(page, "agent-message-assistant"));
        await expectRendered(suggestionChips(page).first());
      } finally {
        await page.unroute("**/api/agui").catch(() => undefined);
      }
    },
  },
  {
    ca: "suggestion chips",
    name: "should hide suggestion chips after first message and send chip text on click",
    run: async ({ page, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await expectRendered(suggestionChips(page).first());

      type AguiBody = { messages: Array<{ role: string; content: string }> };
      const requests: AguiBody[] = [];

      await page.route("**/api/agui", async (route) => {
        requests.push(route.request().postDataJSON() as AguiBody);
        await route.fulfill({
          status: 200,
          headers: { "content-type": "text/event-stream" },
          body: aguiSse([
            { type: "RUN_STARTED", threadId: "t1", runId: "r1" },
            { type: "RUN_FINISHED", threadId: "t1", runId: "r1" },
          ]),
        }).catch(() => undefined);
      });

      try {
        const chip = suggestionChips(page).first();
        const chipText = ((await chip.textContent()) ?? "").trim();
        assert.ok(chipText.length > 0, "expected suggestion chip to have non-empty text");

        await chip.click();

        await expectText(testId(page, "agent-message-user"), chipText);
        await expectNotRendered(suggestionChips(page));
        await eventually(() => Promise.resolve(requests.length), (count) => count === 1, "expected /api/agui request after chip click");
        assert.deepEqual(requests[0].messages.at(-1), { role: "user", content: chipText });
      } finally {
        await page.unroute("**/api/agui").catch(() => undefined);
      }
    },
  },
  {
    ca: "tool call note",
    name: "should render agent-tool-note with item id for open_item tool call",
    run: async ({ page, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await expectRendered(testId(page, "agent-input"));

      await page.route("**/api/agui", async (route) => {
        await route.fulfill({
          status: 200,
          headers: { "content-type": "text/event-stream" },
          body: aguiSse([
            { type: "RUN_STARTED", threadId: "t1", runId: "r1" },
            { type: "TOOL_CALL_START", toolCallId: "tc-1", toolCallName: "open_item", parentMessageId: "m1" },
            { type: "TOOL_CALL_ARGS", toolCallId: "tc-1", delta: '{"id":"x"}' },
            { type: "TOOL_CALL_END", toolCallId: "tc-1" },
            { type: "TEXT_MESSAGE_START", messageId: "m1", role: "assistant" },
            { type: "TEXT_MESSAGE_CONTENT", messageId: "m1", delta: "Item aberto." },
            { type: "TEXT_MESSAGE_END", messageId: "m1" },
            { type: "RUN_FINISHED", threadId: "t1", runId: "r1" },
          ]),
        }).catch(() => undefined);
      });

      try {
        await testId(page, "agent-input").fill("Abra o item x");
        await testId(page, "agent-send").click();

        await expectText(testId(page, "agent-tool-note"), "Abriu x");
      } finally {
        await page.unroute("**/api/agui").catch(() => undefined);
      }
    },
  },
  {
    ca: "chat newline",
    name: "should insert a newline on Shift+Enter without sending",
    run: async ({ page, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await expectRendered(testId(page, "agent-input"));

      const requests: unknown[] = [];
      await page.route("**/api/agui", async (route) => {
        requests.push(route.request().postDataJSON());
        await route.fulfill({
          status: 200,
          headers: { "content-type": "text/event-stream" },
          body: aguiSse([
            { type: "RUN_STARTED", threadId: "t1", runId: "r1" },
            { type: "RUN_FINISHED", threadId: "t1", runId: "r1" },
          ]),
        }).catch(() => undefined);
      });

      try {
        const input = testId(page, "agent-input");
        await input.click();
        await page.keyboard.type("linha 1");
        await page.keyboard.press("Shift+Enter");
        await page.keyboard.type("linha 2");
        await new Promise((resolve) => setTimeout(resolve, 950));

        assert.equal(await input.inputValue(), "linha 1\nlinha 2");
        assert.equal(await testId(page, "agent-message-user").count(), 0, "Shift+Enter must not send");
        assert.equal(requests.length, 0, "Shift+Enter must not post to /api/agui");
      } finally {
        await page.unroute("**/api/agui").catch(() => undefined);
      }
    },
  },
  {
    ca: "applicable filter controls",
    name: "should show only applicable filter controls per category",
    run: async ({ page, port, baseUrl }: Context) => {
      const reset = await postAction(port, "filter_items", { reset: true });
      assert.equal(reset.status, 200, "filter_items reset failed");
      await page.goto(baseUrl);

      const eventSelect = page.locator("select").filter({ has: page.locator("option", { hasText: "Qualquer evento" }) });
      const blockingOnly = testId(page, "filter-blocking-only");
      const guidelineKind = testId(page, "filter-guideline-kind");

      await expectRendered(testId(page, "filter-origin"));
      await expectRendered(testId(page, "filter-alignment"));
      await expectRendered(testId(page, "filter-search"));
      await expectNotRendered(eventSelect);
      await expectNotRendered(blockingOnly);
      await expectNotRendered(guidelineKind);

      await page.getByRole("button", { name: "Checks", exact: true }).click();
      await expectRendered(eventSelect);
      await expectRendered(blockingOnly);
      await expectNotRendered(guidelineKind);
      await expectRendered(testId(page, "filter-origin"));
      await expectRendered(testId(page, "filter-alignment"));
      await expectRendered(testId(page, "filter-search"));

      await page.getByRole("button", { name: "Diretrizes", exact: true }).click();
      await expectRendered(guidelineKind);
      await expectNotRendered(eventSelect);
      await expectNotRendered(blockingOnly);
      await expectRendered(testId(page, "filter-origin"));
      await expectRendered(testId(page, "filter-alignment"));
      await expectRendered(testId(page, "filter-search"));

      await page.getByRole("button", { name: "Todos", exact: true }).click();
      await expectNotRendered(eventSelect);
      await expectNotRendered(blockingOnly);
      await expectNotRendered(guidelineKind);
    },
  },
  {
    ca: "event filter reset",
    name: "should reset event select to default option when switching away from Checks and back",
    run: async ({ page, port, baseUrl }: Context) => {
      const reset = await postAction(port, "filter_items", { reset: true });
      assert.equal(reset.status, 200, "filter_items reset failed");
      await page.goto(baseUrl);

      const eventSelect = page.locator("select").filter({ has: page.locator("option", { hasText: "Qualquer evento" }) });

      await page.getByRole("button", { name: "Checks", exact: true }).click();
      await expectRendered(eventSelect);
      await eventSelect.selectOption("before-push");
      await expectText(eventSelect.locator("option:checked"), "Antes do push");

      await page.getByRole("button", { name: "Diretrizes", exact: true }).click();
      await expectRendered(testId(page, "filter-guideline-kind"));
      await expectNotRendered(eventSelect);

      await page.getByRole("button", { name: "Checks", exact: true }).click();
      await expectRendered(eventSelect);
      await expectText(eventSelect.locator("option:checked"), "Qualquer evento");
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

    for (const flow of flows.slice(0, 6)) results.push(await runFlow(flow, context));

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
    for (const flow of flows.slice(6)) results.push(await runFlow(flow, context));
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
