import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { copyProfile, cachedProfiles, removeProfile } from "../../fixtures/builder.ts";
import { runOmhl } from "../../fixtures/omhl.ts";
import { fixtureRecords, seedPanelFixture } from "../../fixtures/panel-ui-refinement.ts";
import { CHECKS } from "../../fixtures/seed-files.ts";
import { freePort, getState, isolatedEnv, panelArgs, postAction, rawRequest, startPanel } from "../../tests/helpers/panel.ts";
import type { Page } from "playwright";
import {
  aguiSse,
  currentServer,
  eventually,
  expectContains,
  expectGone,
  expectNotRendered,
  expectRendered,
  expectSamePage,
  expectText,
  HIGHLIGHT_TEXT,
  pageWindowId,
  resetFilters,
  restartOnSamePort,
  row,
  setReloadMarker,
  startServerOnSamePort,
  stopServer,
  suggestionChips,
  testId,
  type Context,
  type FlowDef,
} from "./run-browser.ts";

// Helpers keep existing journeys aligned with Shell cold-start Graph and closed side panels.
async function ensureListView(page: Page): Promise<void> {
  const listVisible = await testId(page, "item-list").isVisible().catch(() => false);
  if (!listVisible) {
    await testId(page, "tab-list").click();
    await expectRendered(testId(page, "item-list"));
  }
}

async function ensureDesktopDetailOpen(page: Page): Promise<void> {
  const detailVisible = await testId(page, "detail-panel").isVisible().catch(() => false);
  if (!detailVisible) {
    await testId(page, "detail-toggle").click();
    await eventually(() => testId(page, "detail-panel").isVisible(), Boolean, "expected detail-panel to be visible");
  }
}

async function ensureDesktopAgentOpen(page: Page): Promise<void> {
  const leftVisible = await testId(page, "left-panel").isVisible().catch(() => false);
  if (!leftVisible) {
    await testId(page, "agent-toggle").click();
    await eventually(() => testId(page, "left-panel").isVisible(), Boolean, "expected left-panel to be visible");
  }
  const agentVisible = await testId(page, "agent-input").isVisible().catch(() => false);
  if (!agentVisible) {
    await testId(page, "agent-tab").click();
    await eventually(() => testId(page, "agent-input").isVisible(), Boolean, "expected agent-input to be visible");
  }
}

async function ensureDesktopRequestOpen(page: Page): Promise<void> {
  const leftVisible = await testId(page, "left-panel").isVisible().catch(() => false);
  if (!leftVisible) {
    await testId(page, "request-toggle").click();
    await eventually(() => testId(page, "left-panel").isVisible(), Boolean, "expected left-panel to be visible");
  }
  const requestVisible = await testId(page, "change-request-panel-slot").isVisible().catch(() => false);
  if (!requestVisible) {
    await testId(page, "request-tab").click();
    await eventually(
      () => testId(page, "change-request-panel-slot").isVisible(),
      Boolean,
      "expected change-request-panel-slot to be visible",
    );
  }
}

export const flowsPart1: FlowDef[] = [
  {
    ca: "project overview",
    name: "should show the project navigation, item origins, and type-specific fields",
    run: async ({ page, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await expectRendered(testId(page, "project-header"));
      await expectContains(testId(page, "project-header"), "Painel OMHL");

      await expectText(testId(page, "tab-list"), "Lista");
      await expectText(testId(page, "tab-events"), "Por evento");
      await expectNotRendered(testId(page, "nav-tab-misaligned"));
      await expectNotRendered(testId(page, "nav-tab-timeline"));
      await expectNotRendered(testId(page, "nav-tab-agent"));
      await ensureListView(page);
      await expectRendered(row(page, "workflow.toml").getByTestId("row-status-badge"));
      await expectRendered(row(page, "checks.ci-green-before-merge").getByTestId("row-status-badge"));
      await expectRendered(row(page, "checks.aligned-check").getByTestId("row-status-badge"));
      await expectRendered(row(page, "checks.db-only-check").getByTestId("row-status-badge"));
      await expectNotRendered(row(page, "checks.aligned-check").getByTestId("origin-badge"));

      const check = row(page, "checks.aligned-check");
      await expectText(check.getByTestId("field-event"), "Antes do commit");
      await expectText(check.getByTestId("field-blocking"), "não");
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
      await ensureListView(page);
      await testId(page, "filter-alignment").selectOption("misaligned");
      const dirty = row(page, "checks.dirty-timeout");
      await expectText(dirty.getByTestId("row-status-badge"), "não carregado");
      await expectText(dirty.getByTestId("field-event"), "Antes do commit");
      await expectText(dirty.getByTestId("field-blocking"), "sim");
      await expectText(dirty.getByTestId("field-after"), "—");

      await dirty.click();
      await ensureDesktopDetailOpen(page);
      await testId(page, "detail-tab-values").click();
      const diffTable = testId(page, "value-diff-table");
      await expectRendered(diffTable);
      await expectContains(diffTable, "Arquivo × banco");
      await expectContains(diffTable, "120");
      await expectContains(diffTable, "60");

      const orphan = row(page, "checks.deleted-orphan");
      await expectText(orphan.getByTestId("row-status-badge"), "apagado no arquivo");
      await orphan.click();
      await testId(page, "detail-tab-values").click();
      await expectContains(testId(page, "alignment-callout"), "Apagado no arquivo");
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
      const windowId = await pageWindowId(page);
      const stateBefore = (await getState(port, { windowId })).json() as { state: { version: number } };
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

      const stateAfter = (await getState(port, { windowId })).json() as { state: { version: number } };
      assert.equal(stateAfter.state.version, stateBefore.state.version + 1, "SPA dispatched an extra action after MCP open_timeline");
      assert.equal(currentServer.logs("action_executed").length, actionsBefore + 1, "expected exactly one action_executed log");
    },
  },
  {
    ca: "stale selection response",
    name: "should ignore a late timeline response for a previously selected item",
    run: async ({ page, port }: Context) => {
      const windowId = await pageWindowId(page);
      const reset = await postAction(port, "filter_items", { reset: true }, "ui", windowId);
      assert.equal(reset.status, 200, "filter_items reset failed");
      await testId(page, "tab-list").click();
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
        await ensureDesktopDetailOpen(page);
        await testId(page, "detail-tab-timeline").click();
        await firstFetched;

        await testId(page, "tab-list").click();
        await row(page, "guidelines.retired-rule").click();
        await testId(page, "detail-tab-timeline").click();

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
      const windowId = await pageWindowId(page);
      await testId(page, "tab-list").click();
      await expectRendered(row(page, "workflow.toml"));
      await row(page, "workflow.toml").click();
      await eventually(
        async () => ((await getState(port, { windowId })).json() as { state: { selectedId: string | null } }).state.selectedId,
        (selectedId) => selectedId === "workflow.toml",
        "expected workflow.toml to become selected",
      );
      const stateBefore = (await getState(port, { windowId })).json() as { state: { version: number } };
      await ensureDesktopDetailOpen(page);
      await testId(page, "detail-tab-timeline").click();

      const timeline = testId(page, "timeline-panel");
      await expectRendered(timeline);
      await expectContains(timeline, "Histórico indisponível para itens só arquivo.");
      const stateAfter = (await getState(port, { windowId })).json() as { state: { version: number; activeView: string } };
      assert.equal(stateAfter.state.version, stateBefore.state.version, "file-only timeline must not bump shared version");
      assert.notEqual(stateAfter.state.activeView, "timeline", "file-only timeline must not switch shared activeView");
    },
  },
  {
    ca: "agent highlight",
    name: "should highlight the blocking check through the embedded agent and keep it highlighted when filters change",
    run: async ({ page, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await ensureListView(page);
      await ensureDesktopAgentOpen(page);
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
      const windowId = await pageWindowId(page);
      const response = await postAction(port, "filter_items", { search: "zzz-no-such-item" }, "ui", windowId);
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
        await ensureListView(page);
        await expectText(row(page, "checks.broken").getByTestId("row-status-badge"), "arquivo inválido");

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
    ca: "passive snapshot reads",
    name: "should keep the open page on the published state on passive GET after live source removal",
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
        await ensureListView(page);
        await expectRendered(row(page, "checks.aligned-check"));
        const snapshotsBefore = await page.evaluate(() => window.__panelSnapshots.length);
        const marker = await setReloadMarker(page);

        fs.rmSync(tempProfile.dbPath, { force: true });
        fs.rmSync(`${tempProfile.dbPath}-wal`, { force: true });
        fs.rmSync(`${tempProfile.dbPath}-shm`, { force: true });
        const state = await getState(tempPort, { windowId: await pageWindowId(page) });
        assert.equal(state.status, 200);

        await page.waitForTimeout(300);
        await expectNotRendered(testId(page, "error-banner"));
        await ensureListView(page);
        await expectRendered(row(page, "checks.aligned-check"));
        await expectSamePage(page, marker);
        assert.equal(await page.evaluate(() => window.__panelSnapshots.length), snapshotsBefore);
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
        await ensureListView(page);
        await expectRendered(row(page, "checks.aligned-check"));
        await row(page, "checks.aligned-check").click();
        await ensureDesktopDetailOpen(page);
        await testId(page, "detail-tab-timeline").click();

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
      await page.goto(baseUrl);
      await resetFilters(page, port);
      await ensureListView(page);
      await expectRendered(row(page, "checks.aligned-check"));

      await testId(page, "tab-events").click();

      await expectRendered(testId(page, "events-view"));
      await expectNotRendered(testId(page, "item-list"));
      const lane = testId(page, "event-lane-before-commit");
      await expectText(lane.getByTestId("event-lane-title"), "Antes do commit");
      await expectText(lane.getByTestId("event-lane-summary"), "7 checks · 1 bloqueante");
      const columns = lane.getByTestId("event-column");
      await expectRendered(columns.nth(0).getByTestId("event-node-checks.aligned-check"));
      await expectRendered(columns.nth(1).getByTestId("event-node-checks.after-only"));

      await lane.getByTestId("event-node-checks.after-only").click();
      await ensureDesktopDetailOpen(page);

      await expectRendered(testId(page, "item-detail"));
      await expectContains(testId(page, "item-detail"), "checks.after-only");

      await testId(page, "tab-list").click();

      await expectNotRendered(testId(page, "events-view"));
      await expectRendered(testId(page, "item-list"));
    },
  },
  {
    ca: "item summary",
    name: "should show exact Resumo tab values for checks.dirty-timeout and guidelines.arch-rule",
    run: async ({ page, port, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await resetFilters(page, port);
      await ensureListView(page);
      await expectRendered(row(page, "checks.dirty-timeout"));

      await row(page, "checks.dirty-timeout").click();
      await ensureDesktopDetailOpen(page);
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
    ca: "top answer and counts",
    name: "should show top-answer and top-counts instead of KPI strip across default and aligned filters",
    run: async ({ page, port, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await resetFilters(page, port);
      await ensureListView(page);
      await expectRendered(testId(page, "top-answer"));
      await expectRendered(testId(page, "top-counts"));
      await expectNotRendered(testId(page, "kpi-strip"));
      const windowId = await pageWindowId(page);

      const { config } = (await getState(port, { windowId })).json() as {
        config: {
          items: Array<{ type: string; origin?: string; alignment?: string }>;
        };
      };
      const guidelinesCount = config.items.filter((item) => item.type === "guideline").length;
      const checksCount = config.items.filter((item) => item.type === "check").length;
      const nativeCount = config.items.filter((item) => item.type === "native").length;
      const workflowCount = config.items.filter((item) => item.type === "workflow").length;

      await expectContains(testId(page, "top-answer"), "⚠ ");
      await expectText(
        testId(page, "top-counts"),
        `${guidelinesCount} ${guidelinesCount === 1 ? "diretriz" : "diretrizes"} · ${checksCount} ${checksCount === 1 ? "check" : "checks"} · ${nativeCount} nativos · ${workflowCount} ${workflowCount === 1 ? "arquivo de fluxo" : "arquivos de fluxo"}`,
      );

      await testId(page, "filter-alignment").selectOption("aligned");
      await expectText(testId(page, "top-answer"), "✔ Nada pede ação");
    },
  },
  {
    ca: "alignment value diff",
    name: "should render alignment callout and value diff in Values tab",
    run: async ({ page, port, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await resetFilters(page, port);
      await ensureListView(page);
      await expectRendered(row(page, "checks.dirty-timeout"));

      await row(page, "checks.dirty-timeout").click();
      await ensureDesktopDetailOpen(page);
      await testId(page, "detail-tab-values").click();

      const callout = testId(page, "alignment-callout");
      await expectContains(callout, "Não carregado");
      await expectContains(callout, "O arquivo mudou e o banco ainda tem a versão anterior. Rode omhl load para levar o arquivo ao banco.");
      const diff = testId(page, "value-diff-table");
      await expectRendered(diff);
      const timeoutRow = diff.locator("tbody tr").filter({ hasText: "timeout_secs" });
      await expectRendered(timeoutRow);
      await expectContains(timeoutRow, "120");
      await expectContains(timeoutRow, "60");

      await row(page, "checks.deleted-orphan").click();
      await testId(page, "detail-tab-values").click();

      await expectContains(testId(page, "alignment-callout"), "Apagado no arquivo");
      await expectRendered(testId(page, "value-diff-table"));
      assert.equal(
        await testId(page, "value-diff-table").locator("tbody tr").filter({ hasText: "timeout_secs" }).count(),
        0,
        "expected no timeout_secs diff row for deleted-orphan",
      );
    },
  },
  {
    ca: "sync actor",
    name: "should update sync-status actor label across MCP and UI actions",
    run: async ({ page, port, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await resetFilters(page, port);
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

      await testId(page, "tab-list").click();

      await eventually(
        async () => ((await testId(page, "sync-status").textContent()) ?? "").trim(),
        (text) => text.endsWith("mudou por você"),
        "expected sync-status to end with 'mudou por você'",
      );
    },
  },
  {
    ca: "narrow-screen overlays",
    name: "should open and close detail overlay and show non-overlapping footer agent bar on 390x844 viewport",
    run: async ({ page, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance for narrow-screen context");
      const narrowContext = await browser.newContext({ viewport: { width: 390, height: 844 } });
      const narrowPage = await narrowContext.newPage();
      narrowPage.setDefaultTimeout(15000);

      try {
        await narrowPage.goto(baseUrl);
        await expectRendered(row(narrowPage, "checks.aligned-check"));

        await row(narrowPage, "checks.aligned-check").click();
        if (!(await testId(narrowPage, "phone-sheet").isVisible().catch(() => false))) {
          await testId(narrowPage, "detail-toggle").click();
        }

        await expectRendered(testId(narrowPage, "detail-close"));
        await expectRendered(testId(narrowPage, "item-detail"));

        await testId(narrowPage, "detail-close").click();

        await expectGone(testId(narrowPage, "detail-close"));
        await expectRendered(testId(narrowPage, "item-list"));
        await expectNotRendered(testId(narrowPage, "agent-fab"));
        await expectRendered(testId(narrowPage, "phone-bottom-bar"));

        const rows = testId(narrowPage, "item-list").locator('[data-testid^="item-row-"]');
        const lastRow = rows.last();
        await lastRow.scrollIntoViewIfNeeded();
        const lastRowBox = await lastRow.boundingBox();
        const bottomBarBox = await testId(narrowPage, "phone-bottom-bar").boundingBox();
        assert.ok(lastRowBox, "expected last item row bounding box");
        assert.ok(bottomBarBox, "expected phone-bottom-bar bounding box");
        assert.ok(
          lastRowBox.y + lastRowBox.height <= bottomBarBox.y + 1,
          `expected last item row (bottom ${lastRowBox.y + lastRowBox.height}) not to overlap phone-bottom-bar (top ${bottomBarBox.y})`,
        );

        await testId(narrowPage, "agent-toggle").click();
        await expectRendered(testId(narrowPage, "phone-sheet"));
        await expectRendered(testId(narrowPage, "agent-sidebar"));
        await expectRendered(testId(narrowPage, "agent-input"));
        await expectRendered(testId(narrowPage, "agent-send"));
      } finally {
        await narrowContext.close();
      }
    },
  },
  {
    ca: "configuration filter reset",
    name: "should reset alignment filter to all when clicking filter-reset after filtering misaligned",
    run: async ({ page, port, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await resetFilters(page, port);
      await ensureListView(page);
      await expectRendered(testId(page, "tab-list"));
      await expectRendered(row(page, "checks.aligned-check"));
      const windowId = await pageWindowId(page);
      await testId(page, "filter-alignment").selectOption("misaligned");
      await expectGone(row(page, "checks.aligned-check"));
      await eventually(
        async () => {
          const { state } = (await getState(port, { windowId })).json() as { state: { filter: { alignment: string } } };
          return state.filter.alignment;
        },
        (alignment) => alignment === "misaligned",
        'expected state.filter.alignment to be "misaligned"',
      );

      await testId(page, "filter-reset").click();

      await eventually(
        () => testId(page, "tab-list").getAttribute("aria-selected"),
        (value) => value === "true",
        'expected tab-list to have aria-selected="true"',
      );
      await eventually(
        async () => {
          const { state } = (await getState(port, { windowId })).json() as { state: { filter: { alignment: string } } };
          return state.filter.alignment;
        },
        (alignment) => alignment === "all",
        'expected addressed GET /api/state state.filter.alignment to be "all"',
      );
    },
  },
  {
    ca: "chat input clearing",
    name: "should clear input immediately on send and ignore empty sends",
    run: async ({ page, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await ensureDesktopAgentOpen(page);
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
      await ensureDesktopAgentOpen(page);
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
      await ensureDesktopAgentOpen(page);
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
      await ensureDesktopAgentOpen(page);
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
      await ensureDesktopAgentOpen(page);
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
      await ensureDesktopAgentOpen(page);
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
      await ensureDesktopAgentOpen(page);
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
      await ensureDesktopAgentOpen(page);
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
      await page.goto(baseUrl);
      await resetFilters(page, port);
      await ensureListView(page);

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
      await page.goto(baseUrl);
      await resetFilters(page, port);
      await ensureListView(page);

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
  {
    ca: "filter reset",
    name: "should reset all filters and restore full list when clicking Limpar filtros",
    run: async ({ page, port, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await resetFilters(page, port);
      await ensureListView(page);
      const windowId = await pageWindowId(page);
      const initial = (await getState(port, { windowId })).json() as { config: { items: unknown[] } };
      const fullCount = initial.config.items.length;
      const rows = testId(page, "item-list").locator('[data-testid^="item-row-"]');
      await eventually(async () => await rows.count(), (count) => count === fullCount, "full item list rendered");

      await page.getByRole("button", { name: "Diretrizes", exact: true }).click();
      const guidelineKind = testId(page, "filter-guideline-kind");
      await expectRendered(guidelineKind);
      await guidelineKind.selectOption("business");

      const resetButton = testId(page, "filter-reset");
      await expectRendered(resetButton);
      await eventually(
        async () => await rows.count(),
        (count) => count > 0 && count < fullCount,
        "filtered guideline business items",
      );

      await resetButton.click();

      await expectNotRendered(resetButton);
      await eventually(
        async () => await rows.count(),
        (count) => count === fullCount,
        "full item list restored after clicking Limpar filtros",
      );
    },
  },
  {
    ca: "empty list explanation and reset",
    name: "should explain why no items match and restore item-list via empty-filter-reset",
    run: async ({ page, port, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await resetFilters(page, port);
      await ensureListView(page);
      const windowId = await pageWindowId(page);
      const initial = (await getState(port, { windowId })).json() as { config: { items: unknown[] } };
      const fullCount = initial.config.items.length;
      const rows = testId(page, "item-list").locator('[data-testid^="item-row-"]');
      await eventually(async () => await rows.count(), (count) => count === fullCount, "full item list rendered");

      await testId(page, "filter-search").fill("xyz-no-match");

      const emptyState = testId(page, "empty-state");
      await expectRendered(emptyState);
      await eventually(
        () => emptyState.isVisible(),
        Boolean,
        "expected empty-state to be visible",
      );
      await expectContains(emptyState, "xyz-no-match");

      const emptyReset = testId(page, "empty-filter-reset");
      await expectRendered(emptyReset);
      await expectText(emptyReset, "Limpar filtros");

      await emptyReset.click();

      await expectNotRendered(emptyState);
      await expectRendered(testId(page, "item-list"));
      await eventually(
        async () => await rows.count(),
        (count) => count === fullCount,
        "full item list restored after clicking empty-filter-reset",
      );
    },
  },
  {
    ca: "single row badge and summary default",
    name: "should render one row-status-badge per row, default detail to Summary with collapsed agent, show value-diff-table and collapsed raw JSON",
    run: async ({ page, port, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await page.evaluate(() => window.localStorage.removeItem("omhl.panel.rightTab"));
      await page.reload();
      await resetFilters(page, port);
      await ensureListView(page);
      await expectRendered(testId(page, "item-list"));

      const rows = testId(page, "item-list").locator('[data-testid^="item-row-"]');
      const rowCount = await rows.count();
      assert.ok(rowCount > 0, "expected at least one row in item-list");
      for (let i = 0; i < rowCount; i += 1) {
        const currentRow = rows.nth(i);
        assert.equal(await currentRow.getByTestId("row-status-badge").count(), 1, `expected 1 row-status-badge on row ${i}`);
        assert.equal(await currentRow.getByTestId("origin-badge").count(), 0, `expected no origin-badge on row ${i}`);
        assert.equal(await currentRow.getByTestId("alignment-badge").count(), 0, `expected no alignment-badge on row ${i}`);
      }

      await expectGone(testId(page, "left-panel"));
      await expectGone(testId(page, "agent-messages"));
      await ensureDesktopAgentOpen(page);
      await expectRendered(testId(page, "agent-input"));
      await expectRendered(testId(page, "agent-send"));

      await row(page, "checks.dirty-timeout").click();
      await ensureDesktopDetailOpen(page);

      await expectRendered(testId(page, "item-detail"));
      await eventually(
        () => testId(page, "detail-tab-summary").getAttribute("aria-selected"),
        (value) => value === "true",
        'expected detail-tab-summary to be active by default',
      );
      await expectRendered(testId(page, "item-summary"));

      await testId(page, "detail-tab-values").click();
      const diffTable = testId(page, "value-diff-table");
      await expectRendered(diffTable);
      await expectContains(diffTable, "Arquivo × banco");
      await expectContains(diffTable, "timeout_secs");
      await expectContains(diffTable, "120");
      await expectContains(diffTable, "60");

      const rawJson = testId(page, "detail-raw-json");
      await expectRendered(rawJson);
      assert.equal(await rawJson.getAttribute("open"), null, "expected detail-raw-json to start collapsed");
      await rawJson.locator("summary").click();
      await eventually(
        () => rawJson.getAttribute("open"),
        (value) => value !== null,
        "expected detail-raw-json to expand on summary click",
      );
    },
  },
  {
    ca: "db-only guideline gray and nothing pending",
    name: "should render db-only guideline in gray and show Nada pede ação when no item needs action",
    run: async ({ page }: Context) => {
      const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), "omhl-panel-nothing-pending-"));
      const projectDir = path.join(tempRoot, "project");
      fs.mkdirSync(path.join(projectDir, ".omhl", "checks"), { recursive: true });
      fs.writeFileSync(path.join(projectDir, ".omhl.toml"), 'version = 1\ntenant = "panel-nothing-pending"\n');
      fs.writeFileSync(
        path.join(projectDir, ".omhl", "checks", "aligned-check.toml"),
        'blocking = false\nhow = "Always passes"\ntimeout_secs = 30\nrun = ["sh", "-c", "exit 0"]\n[when]\nevent = "before-commit"\n[[expect]]\nexit = 0\noutcome = "passed"\n',
      );
      const dbPath = path.join(tempRoot, "fixture.db");
      const loadResult = runOmhl(["load"], { projectDir, dbPath });
      assert.equal(loadResult.exitCode, 0, `omhl load failed: ${loadResult.stderr}`);

      const appendPayload = JSON.stringify({
        key: "fixture-db-only-guideline",
        items: [
          {
            body: {
              kind: "node",
              id: "guidelines.db-only-rule",
              type: "guideline",
              data: {
                kind: "architecture",
                force: "in-force",
                transposition: "not-transposed",
                text: "DB-only guideline.",
                confirmed_by: { by: "person:ana", question: "Confirm guideline?", answer: "Yes" },
              },
            },
          },
        ],
      });
      const appendResult = runOmhl(["append"], { projectDir, dbPath, input: appendPayload });
      assert.equal(appendResult.exitCode, 0, `omhl append failed: ${appendResult.stderr}`);

      const tempPort = await freePort();
      const tempServer = await startPanel({
        args: panelArgs({ projectDir, dbPath, port: tempPort }),
        env: isolatedEnv(),
      });
      try {
        await page.goto(`http://127.0.0.1:${tempPort}`);
        await ensureListView(page);
        await expectText(testId(page, "top-answer"), "✔ Nada pede ação");
        await expectRendered(testId(page, "top-counts"));

        const badge = row(page, "guidelines.db-only-rule").getByTestId("row-status-badge");
        await expectRendered(badge);
        const rgb = await badge.evaluate((el) => getComputedStyle(el).color);
        const match = rgb.match(/\d+/g)?.map(Number) ?? [];
        assert.equal(match.length >= 3, true, `expected RGB color for db-only badge, got "${rgb}"`);
        const [r, g, b] = match;
        assert.ok(
          Math.abs(r - g) < 30 && Math.abs(g - b) < 30,
          `expected gray neutral color for db-only guideline badge, got "${rgb}"`,
        );
      } finally {
        await tempServer.kill();
        fs.rmSync(tempRoot, { recursive: true, force: true });
      }
    },
  },
  {
    ca: "mobile filters collapse and phone order",
    name: "should collapse filters behind mobile-filters-toggle and keep phone layout order on 390x844",
    run: async ({ page, port, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance for mobile filters context");
      const narrowContext = await browser.newContext({ viewport: { width: 390, height: 844 } });
      const narrowPage = await narrowContext.newPage();
      narrowPage.setDefaultTimeout(15000);

      try {
        await narrowPage.goto(baseUrl);
        await resetFilters(narrowPage, port);
        const toggle = testId(narrowPage, "mobile-filters-toggle");
        await expectRendered(toggle);
        assert.equal(await toggle.getAttribute("aria-expanded"), "false", "expected mobile-filters-toggle to start collapsed");
        await expectGone(testId(narrowPage, "filter-search"));

        await toggle.click();

        assert.equal(await toggle.getAttribute("aria-expanded"), "true", "expected mobile-filters-toggle to expand");
        await expectRendered(testId(narrowPage, "filters-bar"));
        await expectRendered(testId(narrowPage, "filter-search"));

        const topAnswerBox = await testId(narrowPage, "top-answer").boundingBox();
        const filtersBox = await testId(narrowPage, "filters-bar").boundingBox();
        const listBox = await testId(narrowPage, "item-list").boundingBox();
        const bottomBarBox = await testId(narrowPage, "phone-bottom-bar").boundingBox();
        assert.ok(topAnswerBox && filtersBox && listBox && bottomBarBox, "expected bounding boxes on 390x844");
        assert.ok(topAnswerBox.y < filtersBox.y, "expected top-answer above filters-bar");
        assert.ok(filtersBox.y < listBox.y, "expected filters-bar above item-list");
        assert.ok(listBox.y < bottomBarBox.y, "expected item-list above phone-bottom-bar");
      } finally {
        await narrowContext.close();
      }
    },
  },
  {
    ca: "hidden selection notice",
    name: "should explain hidden selection and restore list via hidden-selection-reset",
    run: async ({ page, port, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await resetFilters(page, port);
      await ensureListView(page);
      await expectRendered(row(page, "checks.aligned-check"));

      await row(page, "checks.aligned-check").click();
      await ensureDesktopDetailOpen(page);
      await expectRendered(testId(page, "item-detail"));

      await testId(page, "filter-search").fill("dirty-timeout");

      await expectGone(row(page, "checks.aligned-check"));
      const notice = testId(page, "hidden-selection-notice");
      await expectRendered(notice);
      const resetBtn = testId(page, "hidden-selection-reset");
      await expectRendered(resetBtn);

      await resetBtn.click();

      await expectNotRendered(notice);
      await expectRendered(row(page, "checks.aligned-check"));
    },
  },
  {
    ca: "keyboard navigation",
    name: "should navigate header tabs and list rows with Tab and Enter",
    run: async ({ page, port, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await resetFilters(page, port);
      await ensureListView(page);
      await expectRendered(testId(page, "tab-list"));

      await testId(page, "tab-list").focus();
      await page.keyboard.press("Tab");
      await page.keyboard.press("Enter");

      await expectRendered(testId(page, "events-view"));
      await expectNotRendered(testId(page, "item-list"));

      await testId(page, "tab-list").focus();
      await page.keyboard.press("Enter");
      await expectRendered(testId(page, "item-list"));

      await row(page, "checks.aligned-check").focus();
      await page.keyboard.press("Enter");
      await ensureDesktopDetailOpen(page);
      await expectRendered(testId(page, "item-detail"));
      await expectContains(testId(page, "item-detail"), "checks.aligned-check");
    },
  },
  {
    ca: "graph tab availability",
    name: "should have zero disabled graph tabs at desktop and phone viewports",
    run: async ({ page, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");

      for (const viewport of [
        { width: 1440, height: 980 },
        { width: 390, height: 844 },
      ]) {
        const ctx = await browser.newContext({ viewport });
        const vpPage = await ctx.newPage();
        vpPage.setDefaultTimeout(15000);
        try {
          await vpPage.goto(baseUrl);
          await expectRendered(testId(vpPage, "project-header"));
          const disabledCount = await vpPage
            .locator('[data-testid="tab-graph"][disabled], [data-testid="tab-graph"][aria-disabled="true"]')
            .count();
          assert.equal(disabledCount, 0, `expected zero disabled tab-graph elements at ${viewport.width}x${viewport.height}`);
        } finally {
          await ctx.close();
        }
      }
    },
  },
  {
    ca: "summary tab diff table and collapsed raw json",
    name: "should open detail on summary tab with visible value-diff-table and closed raw json details",
    run: async ({ page, port, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await page.evaluate(() => window.localStorage.removeItem("omhl.panel.rightTab"));
      await page.reload();
      await resetFilters(page, port);
      await ensureListView(page);
      await expectRendered(testId(page, "item-list"));

      await testId(page, "item-list").locator('[data-testid^="item-row-"]').first().click();
      await ensureDesktopDetailOpen(page);

      await expectRendered(testId(page, "item-detail"));
      await eventually(
        () => testId(page, "detail-tab-summary").getAttribute("aria-selected"),
        (value) => value === "true",
        "expected detail-tab-summary to be selected on open",
      );

      const diffTable = testId(page, "value-diff-table");
      await eventually(() => diffTable.isVisible(), Boolean, "expected value-diff-table to be visible on summary tab");
      await expectText(diffTable.locator("caption"), "Arquivo × banco");

      const rawJson = testId(page, "detail-raw-json");
      await expectRendered(rawJson);
      const tagName = await rawJson.evaluate((el) => el.tagName.toLowerCase());
      assert.equal(tagName, "details", "expected detail-raw-json to be a <details> element");
      assert.equal(await rawJson.getAttribute("open"), null, "expected detail-raw-json to start closed");
    },
  },
  {
    ca: "server down recovery",
    name: "should show server-down-screen within 10s on stop and recover without reload on restart",
    run: async ({ page, port, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await resetFilters(page, port);
      await ensureListView(page);
      await expectRendered(testId(page, "item-list"));
      const marker = await setReloadMarker(page);

      await stopServer();
      try {
        await eventually(
          () => testId(page, "server-down-screen").isVisible(),
          Boolean,
          "expected server-down-screen to become visible within 10s after server stop",
        );
        await eventually(
          () => testId(page, "server-retry").isEnabled(),
          Boolean,
          "expected server-retry to be enabled while server is down",
        );
      } finally {
        await startServerOnSamePort();
      }

      await expectGone(testId(page, "server-down-screen"));
      await eventually(
        () => testId(page, "item-list").isVisible(),
        Boolean,
        "expected item-list to become visible within 10s after server restart",
      );
      await expectSamePage(page, marker);
    },
  },
  {
    ca: "hidden selection notice on phone",
    name: "should show hidden-selection-notice inside phone viewport when detail is closed and search hides selection",
    run: async ({ page, port, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");
      const narrowContext = await browser.newContext({ viewport: { width: 390, height: 844 } });
      const narrowPage = await narrowContext.newPage();
      narrowPage.setDefaultTimeout(15000);

      try {
        await narrowPage.goto(baseUrl);
        await resetFilters(narrowPage, port);
        await expectRendered(testId(narrowPage, "item-list"));

        await testId(narrowPage, "item-list").locator('[data-testid^="item-row-"]').first().click();
        if (!(await testId(narrowPage, "phone-sheet").isVisible().catch(() => false))) {
          await testId(narrowPage, "detail-toggle").click();
        }
        await expectRendered(testId(narrowPage, "item-detail"));
        await testId(narrowPage, "detail-close").click();
        await expectGone(testId(narrowPage, "item-detail"));

        const toggle = testId(narrowPage, "mobile-filters-toggle");
        await expectRendered(toggle);
        if ((await toggle.getAttribute("aria-expanded")) === "false") {
          await toggle.click();
        }
        await expectRendered(testId(narrowPage, "filter-search"));
        await testId(narrowPage, "filter-search").fill("xyz-no-match");

        const notice = testId(narrowPage, "hidden-selection-notice");
        await eventually(() => notice.isVisible(), Boolean, "expected hidden-selection-notice to be visible");
        const box = await notice.boundingBox();
        assert.ok(box && box.width > 0 && box.height > 0, `expected non-zero size for hidden-selection-notice, got ${JSON.stringify(box)}`);
        assert.ok(
          box.x >= 0 && box.y >= 0 && box.x + box.width <= 390 && box.y + box.height <= 844,
          `expected hidden-selection-notice inside 390x844 viewport, got ${JSON.stringify(box)}`,
        );

        const resetBtn = testId(narrowPage, "hidden-selection-reset");
        await eventually(() => resetBtn.isVisible(), Boolean, "expected hidden-selection-reset to be visible");
      } finally {
        await resetFilters(narrowPage, port).catch(() => undefined);
        await narrowContext.close();
      }
    },
  },
  {
    name: "should switch desktop side panels, persist active left and right tabs, and keep Graph detail independent of right tab",
    run: async ({ page, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");
      const ctx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
      const desktopPage = await ctx.newPage();
      desktopPage.setDefaultTimeout(15000);

      try {
        await desktopPage.goto(baseUrl);
        await desktopPage.evaluate(() => window.localStorage.clear());
        await desktopPage.reload();

        await expectRendered(testId(desktopPage, "graph-view-active"));
        assert.equal(await desktopPage.locator("[data-layout]").first().getAttribute("data-layout"), "desktop");
        await expectGone(testId(desktopPage, "left-panel"));
        await expectGone(testId(desktopPage, "detail-panel"));

        const centerInitial = await testId(desktopPage, "graph-view-active").boundingBox();
        assert.ok(centerInitial && centerInitial.width >= 1800, `expected center to use full width, got ${JSON.stringify(centerInitial)}`);

        await testId(desktopPage, "request-toggle").click();
        await eventually(() => testId(desktopPage, "left-panel").isVisible(), Boolean, "expected left-panel to open");
        const centerWithLeft = await testId(desktopPage, "graph-view-active").boundingBox();
        assert.ok(centerWithLeft && centerWithLeft.width < centerInitial.width, "expected center width to shrink when left-panel opens");
        await testId(desktopPage, "left-panel-close").click();
        await expectGone(testId(desktopPage, "left-panel"));

        await testId(desktopPage, "agent-toggle").click();
        await eventually(() => testId(desktopPage, "agent-sidebar").isVisible(), Boolean, "expected agent-sidebar to open");
        await testId(desktopPage, "left-panel-close").click();
        await expectGone(testId(desktopPage, "left-panel"));

        await testId(desktopPage, "detail-toggle").click();
        await eventually(() => testId(desktopPage, "detail-panel").isVisible(), Boolean, "expected detail-panel to open");
        const centerWithDetail = await testId(desktopPage, "graph-view-active").boundingBox();
        assert.ok(centerWithDetail && centerWithDetail.width < centerInitial.width, "expected center width to shrink when detail-panel opens");
        await testId(desktopPage, "detail-close").click();
        await expectGone(testId(desktopPage, "detail-panel"));

        await testId(desktopPage, "tab-list").click();
        await expectRendered(row(desktopPage, "checks.dirty-timeout"));
        await row(desktopPage, "checks.dirty-timeout").click();

        await ensureDesktopRequestOpen(desktopPage);
        assert.equal(await desktopPage.evaluate(() => window.localStorage.getItem("omhl.panel.leftTab")), "request");
        await testId(desktopPage, "agent-tab").click();
        await eventually(() => testId(desktopPage, "agent-sidebar").isVisible(), Boolean, "expected Agent tab");
        assert.equal(await desktopPage.evaluate(() => window.localStorage.getItem("omhl.panel.leftTab")), "agent");

        await ensureDesktopDetailOpen(desktopPage);
        await eventually(() => testId(desktopPage, "item-detail").isVisible(), Boolean, "expected item-detail");
        await testId(desktopPage, "detail-tab-summary").click();
        assert.equal(await desktopPage.evaluate(() => window.localStorage.getItem("omhl.panel.rightTab")), "summary");
        await testId(desktopPage, "detail-tab-values").click();
        assert.equal(await desktopPage.evaluate(() => window.localStorage.getItem("omhl.panel.rightTab")), "values");
        await testId(desktopPage, "detail-tab-timeline").click();
        assert.equal(await desktopPage.evaluate(() => window.localStorage.getItem("omhl.panel.rightTab")), "timeline");

        await testId(desktopPage, "left-panel-close").click();
        await testId(desktopPage, "detail-close").click();
        await testId(desktopPage, "agent-toggle").click();
        await testId(desktopPage, "detail-toggle").click();
        await eventually(() => testId(desktopPage, "agent-sidebar").isVisible(), Boolean, "expected reopened Agent tab");
        await eventually(
          () => testId(desktopPage, "detail-tab-timeline").getAttribute("aria-selected"),
          (val) => val === "true",
          "expected detail-tab-timeline restored on same-page reopen",
        );

        await desktopPage.reload();
        await expectRendered(testId(desktopPage, "graph-view-active"));
        await testId(desktopPage, "detail-toggle").click();
        assert.equal(await desktopPage.evaluate(() => window.localStorage.getItem("omhl.panel.rightTab")), "timeline");

        await testId(desktopPage, "tab-list").click();
        await eventually(() => testId(desktopPage, "item-detail").isVisible(), Boolean, "expected configuration detail");
        await eventually(
          () => testId(desktopPage, "detail-tab-timeline").getAttribute("aria-selected"),
          (val) => val === "true",
          "expected detail-tab-timeline restored after reload",
        );
      } finally {
        await ctx.close();
      }
    },
  },
  {
    name: "should fall back to default tabs and keep switching usable when tab storage is missing, invalid, or throwing",
    run: async ({ page, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");
      const ctx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
      const desktopPage = await ctx.newPage();
      desktopPage.setDefaultTimeout(15000);

      try {
        await desktopPage.goto(baseUrl);
        await desktopPage.evaluate(() => {
          window.localStorage.removeItem("omhl.panel.leftTab");
          window.localStorage.removeItem("omhl.panel.rightTab");
        });
        await desktopPage.reload();
        await ensureListView(desktopPage);
        await row(desktopPage, "checks.dirty-timeout").click();
        await ensureDesktopRequestOpen(desktopPage);
        await ensureDesktopDetailOpen(desktopPage);
        await eventually(() => testId(desktopPage, "change-request-panel-slot").isVisible(), Boolean, "expected default request tab");
        assert.equal(await testId(desktopPage, "detail-tab-summary").getAttribute("aria-selected"), "true");

        await desktopPage.evaluate(() => {
          window.localStorage.setItem("omhl.panel.leftTab", "agent");
          window.localStorage.setItem("omhl.panel.rightTab", "invalid-tab");
        });
        await desktopPage.reload();
        await ensureListView(desktopPage);
        await row(desktopPage, "checks.dirty-timeout").click();
        await ensureDesktopAgentOpen(desktopPage);
        await ensureDesktopDetailOpen(desktopPage);
        await eventually(() => testId(desktopPage, "agent-sidebar").isVisible(), Boolean, "expected saved agent tab");
        assert.equal(await testId(desktopPage, "detail-tab-summary").getAttribute("aria-selected"), "true");

        const throwingCtx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
        const throwingPage = await throwingCtx.newPage();
        throwingPage.setDefaultTimeout(15000);
        try {
          await throwingPage.addInitScript(() => {
            Storage.prototype.getItem = () => {
              throw new Error("storage read blocked");
            };
            Storage.prototype.setItem = () => {
              throw new Error("storage write blocked");
            };
          });
          await throwingPage.goto(baseUrl);
          await ensureListView(throwingPage);
          await row(throwingPage, "checks.dirty-timeout").click();
          await ensureDesktopRequestOpen(throwingPage);
          await ensureDesktopDetailOpen(throwingPage);
          await eventually(() => testId(throwingPage, "change-request-panel-slot").isVisible(), Boolean, "expected default request tab when storage throws");
          assert.equal(await testId(throwingPage, "detail-tab-summary").getAttribute("aria-selected"), "true");

          await testId(throwingPage, "agent-tab").click();
          await eventually(() => testId(throwingPage, "agent-sidebar").isVisible(), Boolean, "expected in-memory switch to agent");
          await testId(throwingPage, "detail-tab-values").click();
          assert.equal(await testId(throwingPage, "detail-tab-values").getAttribute("aria-selected"), "true");
        } finally {
          await throwingCtx.close();
        }
      } finally {
        await ctx.close();
      }
    },
  },
  {
    name: "should open one phone sheet inside the content area and close via toggle, X, and Escape without adding history",
    run: async ({ page, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");
      const ctx = await browser.newContext({ viewport: { width: 390, height: 844 } });
      const phonePage = await ctx.newPage();
      phonePage.setDefaultTimeout(15000);

      try {
        await phonePage.goto(baseUrl);
        await expectRendered(testId(phonePage, "phone-bottom-bar"));
        assert.equal(await phonePage.locator("[data-layout]").first().getAttribute("data-layout"), "phone");
        const historyBefore = await phonePage.evaluate(() => window.history.length);

        await testId(phonePage, "request-toggle").click();
        await eventually(() => testId(phonePage, "phone-sheet").isVisible(), Boolean, "expected phone-sheet for request");
        const sheetBox = await testId(phonePage, "phone-sheet").boundingBox();
        assert.ok(sheetBox, "expected phone-sheet bounding box");
        assert.ok(sheetBox.y >= 46 && sheetBox.y <= 52, `expected sheet top near 48px, got ${sheetBox.y}`);
        assert.ok(sheetBox.y + sheetBox.height <= 844 - 60, `expected sheet bottom above 64px bar, got ${sheetBox.y + sheetBox.height}`);
        await testId(phonePage, "request-toggle").click();
        await expectGone(testId(phonePage, "phone-sheet"));

        await testId(phonePage, "agent-toggle").click();
        await eventually(() => testId(phonePage, "phone-sheet").isVisible(), Boolean, "expected phone-sheet for agent");
        await testId(phonePage, "agent-close").click();
        await expectGone(testId(phonePage, "phone-sheet"));

        await testId(phonePage, "detail-toggle").click();
        await eventually(() => testId(phonePage, "phone-sheet").isVisible(), Boolean, "expected phone-sheet for detail");
        await phonePage.keyboard.press("Escape");
        await expectGone(testId(phonePage, "phone-sheet"));

        const historyAfter = await phonePage.evaluate(() => window.history.length);
        assert.equal(historyAfter, historyBefore, "phone sheet open/close must not add history entries");

        await phonePage.setViewportSize({ width: 760, height: 800 });
        await eventually(
          () => phonePage.locator("[data-layout]").first().getAttribute("data-layout"),
          (val) => val === "phone",
          "expected data-layout=phone at 760px",
        );
        await phonePage.setViewportSize({ width: 761, height: 800 });
        await eventually(
          () => phonePage.locator("[data-layout]").first().getAttribute("data-layout"),
          (val) => val === "desktop",
          "expected data-layout=desktop at 761px",
        );
      } finally {
        await ctx.close();
      }
    },
  },
  {
    name: "should preserve request draft, agent input, and selected record across tab switches, panel toggles, and 760px crossings",
    run: async ({ page, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");
      const ctx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
      const testPage = await ctx.newPage();
      testPage.setDefaultTimeout(15000);

      try {
        await testPage.goto(baseUrl);
        await ensureListView(testPage);
        await row(testPage, "checks.aligned-check").click();

        await ensureDesktopRequestOpen(testPage);
        await testId(testPage, "request-input").fill("Keep my request draft");
        await testId(testPage, "agent-tab").click();
        await eventually(() => testId(testPage, "agent-input").isVisible(), Boolean, "expected agent-input");
        await testId(testPage, "agent-input").fill("Keep my agent draft");

        await testId(testPage, "request-tab").click();
        assert.equal(await testId(testPage, "request-input").inputValue(), "Keep my request draft");

        await testId(testPage, "left-panel-close").click();
        await expectGone(testId(testPage, "left-panel"));
        await testId(testPage, "request-toggle").click();
        assert.equal(await testId(testPage, "request-input").inputValue(), "Keep my request draft");
        await testId(testPage, "agent-tab").click();
        assert.equal(await testId(testPage, "agent-input").inputValue(), "Keep my agent draft");

        await testPage.setViewportSize({ width: 761, height: 900 });
        await testPage.setViewportSize({ width: 760, height: 900 });
        await eventually(
          () => testPage.locator("[data-layout]").first().getAttribute("data-layout"),
          (val) => val === "phone",
          "expected phone layout at 760px",
        );
        await expectRendered(testId(testPage, "item-list"));
        await expectGone(testId(testPage, "phone-sheet"));

        await testPage.setViewportSize({ width: 761, height: 900 });
        await eventually(
          () => testPage.locator("[data-layout]").first().getAttribute("data-layout"),
          (val) => val === "desktop",
          "expected desktop layout at 761px",
        );
        await expectRendered(testId(testPage, "item-list"));
        await eventually(() => testId(testPage, "left-panel").isVisible(), Boolean, "expected left-panel restored after crossing back");
        assert.equal(await testId(testPage, "agent-input").inputValue(), "Keep my agent draft");

        await testId(testPage, "tab-graph").click();
        await expectRendered(testId(testPage, "graph-view-active"));
        await testPage.setViewportSize({ width: 760, height: 900 });
        await expectRendered(testId(testPage, "graph-view-active"));
        await expectGone(testId(testPage, "phone-sheet"));
        await testPage.setViewportSize({ width: 761, height: 900 });
        await expectRendered(testId(testPage, "graph-view-active"));
      } finally {
        await ctx.close();
      }
    },
  },
  {
    name: "should move focus inside on keyboard open, restore opener on close, and skip hidden panels in tab order",
    run: async ({ page, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");
      const ctx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
      const kbPage = await ctx.newPage();
      kbPage.setDefaultTimeout(15000);

      try {
        await kbPage.goto(baseUrl);
        await expectGone(testId(kbPage, "left-panel"));
        await expectGone(testId(kbPage, "detail-panel"));

        await testId(kbPage, "request-toggle").focus();
        for (let i = 0; i < 12; i += 1) {
          await kbPage.keyboard.press("Tab");
          const insideClosed = await kbPage.evaluate(() => {
            const active = document.activeElement;
            if (!active) return false;
            return Boolean(active.closest('[data-testid="left-panel"], [data-testid="detail-panel"]'));
          });
          assert.equal(insideClosed, false, "hidden side panels must not receive Tab focus");
        }

        await testId(kbPage, "request-toggle").focus();
        await kbPage.keyboard.press("Enter");
        await eventually(() => testId(kbPage, "left-panel").isVisible(), Boolean, "expected left-panel to open on Enter");
        const insideLeft = await kbPage.evaluate(() => Boolean(document.activeElement?.closest('[data-testid="left-panel"]')));
        assert.equal(insideLeft, true, "expected focus to move inside left-panel on open");

        await testId(kbPage, "left-panel-close").focus();
        await kbPage.keyboard.press("Enter");
        await expectGone(testId(kbPage, "left-panel"));
        const returnedToOpener = await kbPage.evaluate(
          () => document.activeElement?.getAttribute("data-testid") === "request-toggle",
        );
        assert.equal(returnedToOpener, true, "expected focus to return to request-toggle on close");
      } finally {
        await ctx.close();
      }
    },
  },
  {
    name: "should show empty states for detail and request, render full long summary without clipping, and mount summarize-result only in configuration detail",
    run: async ({ page }: Context) => {
      const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), "omhl-panel-long-summary-"));
      const fixture = seedPanelFixture("long-summary", path.join(tempRoot, "seed"));
      const scriptPath = path.join(tempRoot, "agent-script.json");
      fs.writeFileSync(scriptPath, JSON.stringify({ toolCalls: [], text: "Resumo longo traduzido." }));
      const tempPort = await freePort();
      const tempServer = await startPanel({
        args: panelArgs({ projectDir: fixture.projectDir, dbPath: fixture.dbPath, port: tempPort }),
        env: isolatedEnv({ PANEL_LLM_PROVIDER: "scripted", PANEL_LLM_SCRIPT: scriptPath }),
      });

      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");
      const ctx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
      const testPage = await ctx.newPage();
      testPage.setDefaultTimeout(15000);

      try {
        await testPage.goto(`http://127.0.0.1:${tempPort}`);
        await ensureListView(testPage);
        await ensureDesktopDetailOpen(testPage);
        await expectRendered(testId(testPage, "detail-empty"));
        await ensureDesktopRequestOpen(testPage);
        await expectRendered(testId(testPage, "change-request-panel-slot").getByTestId("request-empty"));

        await row(testPage, fixtureRecords.longSummary).click();
        const summaryText = testId(testPage, "summary-text");
        await expectRendered(summaryText);
        const longId = "identifier_".repeat(10) + "0123456789";
        await expectContains(summaryText, longId);

        await summaryText.scrollIntoViewIfNeeded();
        const summaryBox = await summaryText.boundingBox();
        assert.ok(summaryBox && summaryBox.height > 0, "expected visible summary-text box");
        const hitOk = await summaryText.evaluate((el) => {
          el.scrollIntoView({ block: "end" });
          const rect = el.getBoundingClientRect();
          const target = document.elementFromPoint(rect.left + Math.min(20, rect.width / 2), rect.bottom - 4);
          return Boolean(target && (target === el || el.contains(target)));
        });
        assert.equal(hitOk, true, "expected end of long summary-text to be reachable by hit-test");

        await testId(testPage, "summarize-item").click();
        await expectRendered(testId(testPage, "item-detail").getByTestId("summarize-result"));

        await testId(testPage, "tab-graph").click();
        await expectNotRendered(testId(testPage, "summarize-result"));

        await testPage.setViewportSize({ width: 390, height: 844 });
        await testId(testPage, "tab-list").click().catch(() => undefined);
        await testId(testPage, "detail-toggle").click();
        await expectRendered(testId(testPage, "phone-sheet"));
        await expectContains(testId(testPage, "summary-text"), longId);
      } finally {
        await ctx.close();
        await tempServer.kill();
        fs.rmSync(tempRoot, { recursive: true, force: true });
      }
    },
  },
  {
    name: "should clamp, persist, reload, and double-click reset desktop panel widths and omit handles on phone",
    run: async ({ page, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");
      const ctx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
      const testPage = await ctx.newPage();
      testPage.setDefaultTimeout(15000);

      try {
        await testPage.goto(baseUrl);
        await testId(testPage, "request-toggle").click();
        await testId(testPage, "detail-toggle").click();
        await eventually(() => testId(testPage, "left-panel-resize").isVisible(), Boolean, "expected left-panel-resize");
        await eventually(() => testId(testPage, "detail-panel-resize").isVisible(), Boolean, "expected detail-panel-resize");

        const leftHandle = await testId(testPage, "left-panel-resize").boundingBox();
        assert.ok(leftHandle, "expected left handle box");
        await testPage.mouse.move(leftHandle.x + leftHandle.width / 2, leftHandle.y + leftHandle.height / 2);
        await testPage.mouse.down();
        await testPage.mouse.move(leftHandle.x - 300, leftHandle.y + leftHandle.height / 2);
        await testPage.mouse.up();
        const leftClamped = await testId(testPage, "left-panel").boundingBox();
        assert.ok(leftClamped && Math.round(leftClamped.width) >= 280, `expected left-panel >= 280px, got ${leftClamped?.width}`);

        const rightHandle = await testId(testPage, "detail-panel-resize").boundingBox();
        assert.ok(rightHandle, "expected right handle box");
        await testPage.mouse.move(rightHandle.x + rightHandle.width / 2, rightHandle.y + rightHandle.height / 2);
        await testPage.mouse.down();
        await testPage.mouse.move(rightHandle.x + 300, rightHandle.y + rightHandle.height / 2);
        await testPage.mouse.up();
        const rightClamped = await testId(testPage, "detail-panel").boundingBox();
        assert.ok(rightClamped && Math.round(rightClamped.width) >= 320, `expected detail-panel >= 320px, got ${rightClamped?.width}`);

        const leftAfterClamp = await testId(testPage, "left-panel-resize").boundingBox();
        assert.ok(leftAfterClamp, "expected left handle box");
        await testPage.mouse.move(leftAfterClamp.x + leftAfterClamp.width / 2, leftAfterClamp.y + leftAfterClamp.height / 2);
        await testPage.mouse.down();
        await testPage.mouse.move(leftAfterClamp.x + 1200, leftAfterClamp.y + leftAfterClamp.height / 2);
        await testPage.mouse.up();
        const centerBox = await testId(testPage, "graph-view-active").boundingBox();
        assert.ok(centerBox && Math.round(centerBox.width) >= 480, `expected center >= 480px, got ${centerBox?.width}`);

        const storedLeft = await testPage.evaluate(() => window.localStorage.getItem("omhl.panel.leftWidth"));
        const storedRight = await testPage.evaluate(() => window.localStorage.getItem("omhl.panel.rightWidth"));
        assert.ok(storedLeft && Number.isFinite(Number.parseFloat(storedLeft)), `expected numeric leftWidth, got ${storedLeft}`);
        assert.ok(storedRight && Number.isFinite(Number.parseFloat(storedRight)), `expected numeric rightWidth, got ${storedRight}`);

        await testPage.reload();
        await testId(testPage, "request-toggle").click();
        await testId(testPage, "detail-toggle").click();
        const leftReloaded = await testId(testPage, "left-panel").boundingBox();
        assert.ok(leftReloaded && Math.abs(leftReloaded.width - Number.parseFloat(storedLeft)) <= 2, "expected left width to persist on reload");

        await testId(testPage, "left-panel-resize").dblclick();
        await testId(testPage, "detail-panel-resize").dblclick();
        const leftReset = await testId(testPage, "left-panel").boundingBox();
        const rightReset = await testId(testPage, "detail-panel").boundingBox();
        assert.ok(leftReset && Math.abs(leftReset.width - 380) <= 2, `expected left reset to 380px, got ${leftReset?.width}`);
        assert.ok(rightReset && Math.abs(rightReset.width - 440) <= 2, `expected right reset to 440px, got ${rightReset?.width}`);

        await testPage.setViewportSize({ width: 390, height: 844 });
        for (const toggleId of ["request-toggle", "agent-toggle", "detail-toggle"] as const) {
          await testId(testPage, toggleId).click();
          await expectRendered(testId(testPage, "phone-sheet"));
          await expectGone(testId(testPage, "left-panel-resize"));
          await expectGone(testId(testPage, "detail-panel-resize"));
          await testId(testPage, toggleId).click();
        }
      } finally {
        await ctx.close();
      }
    },
  },
  {
    name: "should fall back to default panel widths and remain resizable when width storage is missing, invalid, or throwing",
    run: async ({ page, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");
      const ctx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
      const testPage = await ctx.newPage();
      testPage.setDefaultTimeout(15000);

      try {
        await testPage.goto(baseUrl);
        await testPage.evaluate(() => {
          window.localStorage.setItem("omhl.panel.leftWidth", "not-a-number");
          window.localStorage.setItem("omhl.panel.rightWidth", "-100");
        });
        await testPage.reload();
        await testId(testPage, "request-toggle").click();
        await testId(testPage, "detail-toggle").click();
        const leftDefault = await testId(testPage, "left-panel").boundingBox();
        const rightDefault = await testId(testPage, "detail-panel").boundingBox();
        assert.ok(leftDefault && Math.abs(leftDefault.width - 380) <= 2, `expected default 380px, got ${leftDefault?.width}`);
        assert.ok(rightDefault && Math.abs(rightDefault.width - 440) <= 2, `expected default 440px, got ${rightDefault?.width}`);

        const throwingCtx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
        const throwingPage = await throwingCtx.newPage();
        throwingPage.setDefaultTimeout(15000);
        try {
          await throwingPage.addInitScript(() => {
            Storage.prototype.getItem = () => {
              throw new Error("storage read blocked");
            };
            Storage.prototype.setItem = () => {
              throw new Error("storage write blocked");
            };
          });
          await throwingPage.goto(baseUrl);
          await testId(throwingPage, "request-toggle").click();
          const handle = await testId(throwingPage, "left-panel-resize").boundingBox();
          assert.ok(handle, "expected left-panel-resize");
          await throwingPage.mouse.move(handle.x + handle.width / 2, handle.y + handle.height / 2);
          await throwingPage.mouse.down();
          await throwingPage.mouse.move(handle.x + 80, handle.y + handle.height / 2);
          await throwingPage.mouse.up();
          const resized = await testId(throwingPage, "left-panel").boundingBox();
          assert.ok(resized && resized.width > 400, `expected in-memory resize when storage throws, got ${resized?.width}`);
          await testId(throwingPage, "left-panel-resize").dblclick();
          const reset = await testId(throwingPage, "left-panel").boundingBox();
          assert.ok(reset && Math.abs(reset.width - 380) <= 2, `expected in-memory reset to 380px, got ${reset?.width}`);
        } finally {
          await throwingCtx.close();
        }
      } finally {
        await ctx.close();
      }
    },
  },
  {
    name: "should restore detail focus with fallback and preserve saved configuration right tab across Graph visits",
    run: async ({ page, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");
      const ctx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
      const testPage = await ctx.newPage();
      testPage.setDefaultTimeout(15000);

      try {
        await testPage.goto(baseUrl);
        await ensureListView(testPage);
        await row(testPage, "checks.dirty-timeout").click();
        await ensureDesktopDetailOpen(testPage);
        await testId(testPage, "detail-tab-values").click();
        assert.equal(await testPage.evaluate(() => window.localStorage.getItem("omhl.panel.rightTab")), "values");
        await testId(testPage, "detail-close").click();

        await testId(testPage, "tab-graph").click();
        await expectRendered(testId(testPage, "graph-view-active"));
        assert.equal(await testPage.evaluate(() => window.localStorage.getItem("omhl.panel.rightTab")), "values");

        await testId(testPage, "detail-toggle").focus();
        await testPage.keyboard.press("Enter");
        await eventually(() => testId(testPage, "detail-panel").isVisible(), Boolean, "expected detail-panel to open");
        const focusInside = await testPage.evaluate(() => Boolean(document.activeElement?.closest('[data-testid="detail-panel"]')));
        assert.equal(focusInside, true, "expected focus inside detail-panel on open");
        await testId(testPage, "detail-close").click();
        await expectGone(testId(testPage, "detail-panel"));
        const focusReturned = await testPage.evaluate(
          () => document.activeElement?.getAttribute("data-testid") === "detail-toggle",
        );
        assert.equal(focusReturned, true, "expected focus to return to detail-toggle on close");

        await testId(testPage, "tab-list").click();
        await testId(testPage, "detail-toggle").click();
        assert.equal(await testId(testPage, "detail-tab-values").getAttribute("aria-selected"), "true");
      } finally {
        await ctx.close();
      }
    },
  },
  {
    name: "should toggle theme in desktop and phone layouts, persist across reload, and honor reduced motion tokens",
    run: async ({ page, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");
      const ctx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
      const testPage = await ctx.newPage();
      testPage.setDefaultTimeout(15000);

      try {
        await testPage.goto(baseUrl);
        await testPage.evaluate(() => window.localStorage.removeItem("omhl.panel.theme"));
        await testPage.reload();
        assert.equal(await testPage.locator("html").getAttribute("data-theme"), "dark");

        await testId(testPage, "theme-toggle").click();
        assert.equal(await testPage.locator("html").getAttribute("data-theme"), "light");
        assert.equal(await testPage.evaluate(() => window.localStorage.getItem("omhl.panel.theme")), "light");

        await testPage.reload();
        assert.equal(await testPage.locator("html").getAttribute("data-theme"), "light");

        await testPage.setViewportSize({ width: 390, height: 844 });
        await testId(testPage, "theme-toggle").click();
        assert.equal(await testPage.locator("html").getAttribute("data-theme"), "dark");
        assert.equal(await testPage.evaluate(() => window.localStorage.getItem("omhl.panel.theme")), "dark");

        await testPage.emulateMedia({ reducedMotion: "reduce" });
        const motionValues = await testPage.evaluate(() => {
          const style = getComputedStyle(document.documentElement);
          return [
            "--motion-press",
            "--motion-hover",
            "--motion-tab",
            "--motion-panel-in",
            "--motion-panel-out",
            "--motion-zoom",
          ].map((token) => [token, style.getPropertyValue(token).trim()]);
        });
        for (const [token, value] of motionValues) {
          assert.ok(value === "0ms" || value === "0s", `expected ${token} to resolve to 0ms under reduced motion, got "${value}"`);
        }
      } finally {
        await ctx.close();
      }
    },
  },
  {
    name: "should open Graph with closed sides on desktop cold load and reload, and restore saved tabs on reopen",
    run: async ({ page, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");
      const ctx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
      const desktopPage = await ctx.newPage();
      desktopPage.setDefaultTimeout(15000);

      try {
        await desktopPage.goto(baseUrl);
        await expectRendered(testId(desktopPage, "graph-view-active"));
        await expectGone(testId(desktopPage, "left-panel"));
        await expectGone(testId(desktopPage, "detail-panel"));

        await testId(desktopPage, "tab-list").click();
        await row(desktopPage, "checks.dirty-timeout").click();
        await ensureDesktopAgentOpen(desktopPage);
        await ensureDesktopDetailOpen(desktopPage);
        await testId(desktopPage, "detail-tab-values").click();

        await desktopPage.reload();
        await expectRendered(testId(desktopPage, "graph-view-active"));
        await expectGone(testId(desktopPage, "left-panel"));
        await expectGone(testId(desktopPage, "detail-panel"));

        await testId(desktopPage, "agent-toggle").click();
        await testId(desktopPage, "detail-toggle").click();
        await testId(desktopPage, "tab-list").click();
        await eventually(() => testId(desktopPage, "agent-sidebar").isVisible(), Boolean, "expected restored agent tab");
        assert.equal(await testId(desktopPage, "detail-tab-values").getAttribute("aria-selected"), "true");
      } finally {
        await ctx.close();
      }
    },
  },
  {
    name: "should open List without a sheet on phone first load and reload even with a restored selection",
    run: async ({ page, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");
      const ctx = await browser.newContext({ viewport: { width: 390, height: 844 } });
      const phonePage = await ctx.newPage();
      phonePage.setDefaultTimeout(15000);

      try {
        await phonePage.goto(baseUrl);
        await expectRendered(testId(phonePage, "item-list"));
        await expectGone(testId(phonePage, "phone-sheet"));

        await row(phonePage, "checks.aligned-check").click();
        await phonePage.reload();
        await expectRendered(testId(phonePage, "item-list"));
        await expectGone(testId(phonePage, "phone-sheet"));

        await testId(phonePage, "detail-toggle").click();
        await eventually(() => testId(phonePage, "phone-sheet").isVisible(), Boolean, "expected phone-sheet on explicit detail-toggle");
        await expectContains(testId(phonePage, "item-detail"), "checks.aligned-check");
      } finally {
        await ctx.close();
      }
    },
  },
  {
    name: "should meet 4.5 contrast on enabled accent controls and user message bubble in dark and light themes",
    run: async ({ page }: Context) => {
      const profile = copyProfile(cachedProfiles().primary, "omhl-panel-accent-contrast-");
      const scriptFile = path.join(profile.root, "agent-script.json");
      fs.writeFileSync(scriptFile, JSON.stringify({ toolCalls: [], text: "Resposta de contraste." }));
      const port = await freePort();
      const server = await startPanel({
        args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath, port }),
        env: isolatedEnv({
          XDG_STATE_HOME: path.join(profile.root, "xdg-state"),
          PANEL_LLM_PROVIDER: "scripted",
          PANEL_LLM_SCRIPT: scriptFile,
        }),
      });

      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");
      const ctx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
      const testPage = await ctx.newPage();
      testPage.setDefaultTimeout(15000);

      const assertControlContrast = async (selector: string, themeLabel: string): Promise<void> => {
        const result = await testPage.evaluate((id) => {
          const el = document.querySelector(`[data-testid="${id}"]`);
          if (!el) return { ok: false, reason: `missing element ${id}` };
          if ((el as HTMLButtonElement).disabled) return { ok: false, reason: `element ${id} is disabled` };

          const canvas = document.createElement("canvas");
          canvas.width = 1;
          canvas.height = 1;
          const ctx2d = canvas.getContext("2d");
          if (!ctx2d) return { ok: false, reason: "no 2d canvas context" };

          const bgLayers: Array<[number, number, number, number]> = [];
          let cur: Element | null = el;
          while (cur) {
            ctx2d.clearRect(0, 0, 1, 1);
            ctx2d.fillStyle = "rgba(0, 0, 0, 0)";
            ctx2d.fillStyle = getComputedStyle(cur).backgroundColor;
            ctx2d.fillRect(0, 0, 1, 1);
            const data = ctx2d.getImageData(0, 0, 1, 1).data;
            bgLayers.push([data[0], data[1], data[2], data[3] / 255]);
            cur = cur.parentElement;
          }
          let resolvedBg: [number, number, number, number] = [0, 0, 0, 1];
          for (let i = bgLayers.length - 1; i >= 0; i -= 1) {
            const fgLayer = bgLayers[i];
            const a = fgLayer[3] + resolvedBg[3] * (1 - fgLayer[3]);
            resolvedBg =
              a === 0
                ? [0, 0, 0, 0]
                : [
                    (fgLayer[0] * fgLayer[3] + resolvedBg[0] * resolvedBg[3] * (1 - fgLayer[3])) / a,
                    (fgLayer[1] * fgLayer[3] + resolvedBg[1] * resolvedBg[3] * (1 - fgLayer[3])) / a,
                    (fgLayer[2] * fgLayer[3] + resolvedBg[2] * resolvedBg[3] * (1 - fgLayer[3])) / a,
                    a,
                  ];
          }

          ctx2d.clearRect(0, 0, 1, 1);
          ctx2d.fillStyle = "rgba(0, 0, 0, 0)";
          ctx2d.fillStyle = getComputedStyle(el).color;
          ctx2d.fillRect(0, 0, 1, 1);
          const fgData = ctx2d.getImageData(0, 0, 1, 1).data;
          const rawFg: [number, number, number, number] = [fgData[0], fgData[1], fgData[2], fgData[3] / 255];
          const fgAlpha = rawFg[3] + resolvedBg[3] * (1 - rawFg[3]);
          const resolvedFg: [number, number, number, number] =
            fgAlpha === 0
              ? [0, 0, 0, 0]
              : [
                  (rawFg[0] * rawFg[3] + resolvedBg[0] * resolvedBg[3] * (1 - rawFg[3])) / fgAlpha,
                  (rawFg[1] * rawFg[3] + resolvedBg[1] * resolvedBg[3] * (1 - rawFg[3])) / fgAlpha,
                  (rawFg[2] * rawFg[3] + resolvedBg[2] * resolvedBg[3] * (1 - rawFg[3])) / fgAlpha,
                  fgAlpha,
                ];

          const fgLumChannels = [resolvedFg[0] / 255, resolvedFg[1] / 255, resolvedFg[2] / 255].map((c) =>
            c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4),
          );
          const bgLumChannels = [resolvedBg[0] / 255, resolvedBg[1] / 255, resolvedBg[2] / 255].map((c) =>
            c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4),
          );
          const l1 = 0.2126 * fgLumChannels[0] + 0.7152 * fgLumChannels[1] + 0.0722 * fgLumChannels[2];
          const l2 = 0.2126 * bgLumChannels[0] + 0.7152 * bgLumChannels[1] + 0.0722 * bgLumChannels[2];
          const contrast = (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
          return {
            ok: true,
            contrast,
            fg: getComputedStyle(el).color,
            bg: getComputedStyle(el).backgroundColor,
          };
        }, selector);

        assert.equal(result.ok, true, result.reason ?? `contrast check failed for ${selector}`);
        assert.ok(
          typeof result.contrast === "number" && result.contrast >= 4.5,
          `expected ${selector} contrast >= 4.5 in ${themeLabel} theme, got ${result.contrast?.toFixed(2)} (fg=${result.fg}, bg=${result.bg})`,
        );
      };

      try {
        await testPage.goto(`http://127.0.0.1:${port}`);
        await testPage.evaluate(() => window.localStorage.removeItem("omhl.panel.theme"));
        await testPage.reload();
        assert.equal(await testPage.locator("html").getAttribute("data-theme"), "dark");

        await ensureDesktopAgentOpen(testPage);
        await testId(testPage, "agent-input").fill("Teste de contraste");
        await eventually(async () => !(await testId(testPage, "agent-send").isDisabled()), Boolean, "expected agent-send enabled");
        await assertControlContrast("agent-send", "dark");
        await testId(testPage, "agent-send").click();
        await expectRendered(testId(testPage, "agent-message-user"));
        await assertControlContrast("agent-message-user", "dark");

        await ensureListView(testPage);
        await row(testPage, "checks.dirty-timeout").click();
        await ensureDesktopRequestOpen(testPage);
        const windowId = await pageWindowId(testPage);
        const preview = await postAction(
          port,
          "preview_change_request",
          {
            id: "checks.dirty-timeout",
            prompt: "Make dirty-timeout non-blocking",
            proposedFiles: {
              ".omhl/checks/dirty-timeout.toml": CHECKS["dirty-timeout"].replace("blocking = true", "blocking = false"),
            },
          },
          "ui",
          windowId,
        );
        assert.equal(preview.status, 200, "preview_change_request failed");
        await expectRendered(testId(testPage, "request-run-now"));
        await eventually(
          async () => !(await testId(testPage, "request-run-now").isDisabled()),
          Boolean,
          "expected request-run-now enabled",
        );
        await assertControlContrast("request-run-now", "dark");

        await testId(testPage, "request-run-now").click();
        await expectRendered(testId(testPage, "loosening-modal"));
        await testId(testPage, "loosening-confirm-input").fill("checks.dirty-timeout");
        await eventually(
          async () => !(await testId(testPage, "loosening-confirm-submit").isDisabled()),
          Boolean,
          "expected loosening-confirm-submit enabled",
        );
        await assertControlContrast("loosening-confirm-submit", "dark");
        await testId(testPage, "loosening-confirm-cancel").click();
        await expectGone(testId(testPage, "loosening-modal"));

        await testId(testPage, "theme-toggle").click();
        assert.equal(await testPage.locator("html").getAttribute("data-theme"), "light");
        await assertControlContrast("request-run-now", "light");
        await testId(testPage, "request-run-now").click();
        await expectRendered(testId(testPage, "loosening-modal"));
        await testId(testPage, "loosening-confirm-input").fill("checks.dirty-timeout");
        await eventually(
          async () => !(await testId(testPage, "loosening-confirm-submit").isDisabled()),
          Boolean,
          "expected loosening-confirm-submit enabled in light",
        );
        await assertControlContrast("loosening-confirm-submit", "light");
        await testId(testPage, "loosening-confirm-cancel").click();
        await expectGone(testId(testPage, "loosening-modal"));

        await testId(testPage, "agent-tab").click();
        await expectRendered(testId(testPage, "agent-message-user"));
        await assertControlContrast("agent-message-user", "light");
        await testId(testPage, "agent-input").fill("Teste claro");
        await eventually(
          async () => !(await testId(testPage, "agent-send").isDisabled()),
          Boolean,
          "expected agent-send enabled in light",
        );
        await assertControlContrast("agent-send", "light");
      } finally {
        await ctx.close();
        await server.kill();
        removeProfile(profile);
      }
    },
  },
  {
    name: "should keep the center inert to keyboard navigation and Enter while a phone sheet is open and restore it on close",
    run: async ({ page, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");
      const ctx = await browser.newContext({ viewport: { width: 390, height: 844 } });
      const phonePage = await ctx.newPage();
      phonePage.setDefaultTimeout(15000);

      const assertFocusNotInCenter = async (stepLabel: string): Promise<void> => {
        const insideCenter = await phonePage.evaluate(() => {
          const active = document.activeElement;
          if (!active) return false;
          return Boolean(active.closest('[data-testid="item-list"], [data-testid="graph-view-active"]'));
        });
        assert.equal(insideCenter, false, `center must not receive focus while phone sheet is open (${stepLabel})`);
      };

      try {
        await phonePage.goto(baseUrl);
        await expectRendered(testId(phonePage, "item-list"));
        await row(phonePage, "checks.aligned-check").click();

        await testId(phonePage, "request-toggle").click();
        await eventually(() => testId(phonePage, "phone-sheet").isVisible(), Boolean, "expected phone-sheet for request");

        for (let i = 0; i < 30; i += 1) {
          await phonePage.keyboard.press("Tab");
          await assertFocusNotInCenter(`Tab ${i + 1}`);
        }
        for (let i = 0; i < 30; i += 1) {
          await phonePage.keyboard.press("Shift+Tab");
          await assertFocusNotInCenter(`Shift+Tab ${i + 1}`);
        }

        await phonePage.keyboard.press("Enter");
        await testId(phonePage, "agent-toggle").click();
        await eventually(() => testId(phonePage, "agent-sidebar").isVisible(), Boolean, "expected phone-bottom-bar agent-toggle to work");
        await testId(phonePage, "detail-toggle").click();
        await expectContains(testId(phonePage, "item-detail"), "checks.aligned-check");

        await testId(phonePage, "detail-close").click();
        await expectGone(testId(phonePage, "phone-sheet"));
        await row(phonePage, "checks.dirty-timeout").click();
        await testId(phonePage, "detail-toggle").click();
        await expectContains(testId(phonePage, "item-detail"), "checks.dirty-timeout");
      } finally {
        await ctx.close();
      }
    },
  },
  {
    name: "should move focus inside detail on Enter from a configuration row and return focus to the row on Escape and close",
    run: async ({ page, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");

      const desktopCtx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
      const desktopPage = await desktopCtx.newPage();
      desktopPage.setDefaultTimeout(15000);
      try {
        await desktopPage.goto(baseUrl);
        await ensureListView(desktopPage);
        await expectGone(testId(desktopPage, "detail-panel"));

        await row(desktopPage, "checks.dirty-timeout").focus();
        await desktopPage.keyboard.press("Enter");
        await eventually(() => testId(desktopPage, "detail-panel").isVisible(), Boolean, "expected detail-panel on Enter");
        const insideDesktopDetail = await desktopPage.evaluate(() =>
          Boolean(document.activeElement?.closest('[data-testid="detail-panel"]')),
        );
        assert.equal(insideDesktopDetail, true, "expected focus inside detail-panel on row Enter");

        await desktopPage.keyboard.press("Escape");
        await expectGone(testId(desktopPage, "detail-panel"));
        const returnedOnEscape = await desktopPage.evaluate(
          () => document.activeElement?.getAttribute("data-testid") === "item-row-checks.dirty-timeout",
        );
        assert.equal(returnedOnEscape, true, "expected focus to return to row on Escape");

        await desktopPage.keyboard.press("Enter");
        await eventually(() => testId(desktopPage, "detail-panel").isVisible(), Boolean, "expected detail-panel on second Enter");
        await testId(desktopPage, "detail-close").click();
        await expectGone(testId(desktopPage, "detail-panel"));
        const returnedOnClose = await desktopPage.evaluate(
          () => document.activeElement?.getAttribute("data-testid") === "item-row-checks.dirty-timeout",
        );
        assert.equal(returnedOnClose, true, "expected focus to return to row on detail-close");
      } finally {
        await desktopCtx.close();
      }

      const phoneCtx = await browser.newContext({ viewport: { width: 390, height: 844 } });
      const phonePage = await phoneCtx.newPage();
      phonePage.setDefaultTimeout(15000);
      try {
        await phonePage.goto(baseUrl);
        await expectRendered(testId(phonePage, "item-list"));
        await expectGone(testId(phonePage, "phone-sheet"));

        await row(phonePage, "checks.dirty-timeout").focus();
        await phonePage.keyboard.press("Enter");
        await eventually(() => testId(phonePage, "phone-sheet").isVisible(), Boolean, "expected phone-sheet on Enter");
        const insidePhoneSheet = await phonePage.evaluate(() =>
          Boolean(document.activeElement?.closest('[data-testid="phone-sheet"]')),
        );
        assert.equal(insidePhoneSheet, true, "expected focus inside phone-sheet on row Enter");

        await phonePage.keyboard.press("Escape");
        await expectGone(testId(phonePage, "phone-sheet"));
        const returnedPhoneEscape = await phonePage.evaluate(
          () => document.activeElement?.getAttribute("data-testid") === "item-row-checks.dirty-timeout",
        );
        assert.equal(returnedPhoneEscape, true, "expected phone focus to return to row on Escape");

        await phonePage.keyboard.press("Enter");
        await eventually(() => testId(phonePage, "phone-sheet").isVisible(), Boolean, "expected phone-sheet on second Enter");
        await testId(phonePage, "detail-close").click();
        await expectGone(testId(phonePage, "phone-sheet"));
        const returnedPhoneClose = await phonePage.evaluate(
          () => document.activeElement?.getAttribute("data-testid") === "item-row-checks.dirty-timeout",
        );
        assert.equal(returnedPhoneClose, true, "expected phone focus to return to row on detail-close");
      } finally {
        await phoneCtx.close();
      }
    },
  },
  {
    name: "should preserve the center minimum width when opening detail after dragging left panel to max and clamp out-of-range stored widths",
    run: async ({ page, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");
      const ctx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
      const testPage = await ctx.newPage();
      testPage.setDefaultTimeout(15000);

      try {
        await testPage.goto(baseUrl);
        await testId(testPage, "request-toggle").click();
        await eventually(() => testId(testPage, "left-panel").isVisible(), Boolean, "expected left-panel");

        const leftHandle = await testId(testPage, "left-panel-resize").boundingBox();
        assert.ok(leftHandle, "expected left-panel-resize box");
        await testPage.mouse.move(leftHandle.x + leftHandle.width / 2, leftHandle.y + leftHandle.height / 2);
        await testPage.mouse.down();
        await testPage.mouse.move(leftHandle.x + 1400, leftHandle.y + leftHandle.height / 2);
        await testPage.mouse.up();

        await testId(testPage, "detail-toggle").click();
        await eventually(() => testId(testPage, "detail-panel").isVisible(), Boolean, "expected detail-panel");
        const centerAfterBoth = await testId(testPage, "graph-view-active").boundingBox();
        assert.ok(
          centerAfterBoth && Math.round(centerAfterBoth.width) >= 480,
          `expected center >= 480px after opening detail, got ${centerAfterBoth?.width}`,
        );

        await testPage.evaluate(() => {
          window.localStorage.setItem("omhl.panel.leftWidth", "1400");
          window.localStorage.setItem("omhl.panel.rightWidth", "1400");
        });
        await testPage.reload();
        await testId(testPage, "request-toggle").click();
        await testId(testPage, "detail-toggle").click();
        await eventually(() => testId(testPage, "left-panel").isVisible(), Boolean, "expected left-panel after reload");
        await eventually(() => testId(testPage, "detail-panel").isVisible(), Boolean, "expected detail-panel after reload");

        const leftClamped = await testId(testPage, "left-panel").boundingBox();
        const rightClamped = await testId(testPage, "detail-panel").boundingBox();
        const centerClamped = await testId(testPage, "graph-view-active").boundingBox();
        assert.ok(leftClamped && Math.round(leftClamped.width) >= 280, `expected left >= 280px, got ${leftClamped?.width}`);
        assert.ok(rightClamped && Math.round(rightClamped.width) >= 320, `expected right >= 320px, got ${rightClamped?.width}`);
        assert.ok(centerClamped && Math.round(centerClamped.width) >= 480, `expected center >= 480px after clamped reload, got ${centerClamped?.width}`);
      } finally {
        await ctx.close();
      }
    },
  },
  {
    name: "should position the open phone sheet below the project header and keep header controls clickable",
    run: async ({ page, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");
      const ctx = await browser.newContext({ viewport: { width: 390, height: 844 } });
      const phonePage = await ctx.newPage();
      phonePage.setDefaultTimeout(15000);

      try {
        await phonePage.goto(baseUrl);
        await expectRendered(testId(phonePage, "project-header"));
        await testId(phonePage, "detail-toggle").click();
        await eventually(() => testId(phonePage, "phone-sheet").isVisible(), Boolean, "expected phone-sheet");

        const headerBox = await testId(phonePage, "project-header").boundingBox();
        const sheetBox = await testId(phonePage, "phone-sheet").boundingBox();
        assert.ok(headerBox && sheetBox, "expected bounding boxes for project-header and phone-sheet");
        assert.ok(
          sheetBox.y >= headerBox.y + headerBox.height - 0.5,
          `expected phone-sheet top (${sheetBox.y}) >= project-header bottom (${headerBox.y + headerBox.height})`,
        );

        const headerButtonsClickable = await phonePage.evaluate(() => {
          const header = document.querySelector('[data-testid="project-header"]');
          if (!header) return false;
          const buttons = Array.from(header.querySelectorAll("button")).filter((btn) => {
            const rect = btn.getBoundingClientRect();
            return rect.width > 0 && rect.height > 0;
          });
          if (buttons.length === 0) return false;
          return buttons.every((btn) => {
            const rect = btn.getBoundingClientRect();
            const hit = document.elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2);
            return Boolean(hit && (hit === btn || btn.contains(hit)));
          });
        });
        assert.equal(headerButtonsClickable, true, "expected all visible header controls to remain clickable");

        const themeBefore = await phonePage.locator("html").getAttribute("data-theme");
        await testId(phonePage, "theme-toggle").click();
        const themeAfter = await phonePage.locator("html").getAttribute("data-theme");
        assert.notEqual(themeAfter, themeBefore, "expected theme-toggle in header to remain clickable with sheet open");
      } finally {
        await ctx.close();
      }
    },
  },
  {
    name: "should style the selected configuration detail tab as a pill without an underline on desktop and phone",
    run: async ({ page, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");

      const assertDetailTabPill = async (targetPage: Page, tabId: string, layoutLabel: string): Promise<void> => {
        await testId(targetPage, tabId).click();
        assert.equal(await testId(targetPage, tabId).getAttribute("aria-selected"), "true");
        const style = await targetPage.evaluate((id) => {
          const el = document.querySelector(`[data-testid="${id}"]`);
          if (!el) return null;
          const computed = getComputedStyle(el);
          return {
            backgroundColor: computed.backgroundColor,
            borderRadius: computed.borderTopLeftRadius,
            borderBottomWidth: computed.borderBottomWidth,
            borderBottomStyle: computed.borderBottomStyle,
            textDecorationLine: computed.textDecorationLine,
          };
        }, tabId);
        assert.ok(style, `expected computed style for ${tabId} on ${layoutLabel}`);
        assert.ok(
          style.backgroundColor !== "transparent" && style.backgroundColor !== "rgba(0, 0, 0, 0)",
          `expected non-transparent background on ${tabId} (${layoutLabel}), got ${style.backgroundColor}`,
        );
        assert.ok(
          Number.parseFloat(style.borderRadius) > 0,
          `expected border-radius > 0 on ${tabId} (${layoutLabel}), got ${style.borderRadius}`,
        );
        assert.ok(
          style.borderBottomStyle === "none" || Number.parseFloat(style.borderBottomWidth) === 0,
          `expected no border-bottom on ${tabId} (${layoutLabel}), got ${style.borderBottomWidth} ${style.borderBottomStyle}`,
        );
        assert.equal(
          style.textDecorationLine.includes("underline"),
          false,
          `expected no underline text-decoration on ${tabId} (${layoutLabel}), got ${style.textDecorationLine}`,
        );
      };

      const desktopCtx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
      const desktopPage = await desktopCtx.newPage();
      desktopPage.setDefaultTimeout(15000);
      try {
        await desktopPage.goto(baseUrl);
        await ensureListView(desktopPage);
        await row(desktopPage, "checks.dirty-timeout").click();
        await ensureDesktopDetailOpen(desktopPage);
        for (const tabId of ["detail-tab-summary", "detail-tab-values", "detail-tab-timeline"] as const) {
          await assertDetailTabPill(desktopPage, tabId, "desktop");
        }
      } finally {
        await desktopCtx.close();
      }

      const phoneCtx = await browser.newContext({ viewport: { width: 390, height: 844 } });
      const phonePage = await phoneCtx.newPage();
      phonePage.setDefaultTimeout(15000);
      try {
        await phonePage.goto(baseUrl);
        await expectRendered(testId(phonePage, "item-list"));
        await row(phonePage, "checks.dirty-timeout").click();
        if (!(await testId(phonePage, "phone-sheet").isVisible().catch(() => false))) {
          await testId(phonePage, "detail-toggle").click();
        }
        await eventually(() => testId(phonePage, "phone-sheet").isVisible(), Boolean, "expected phone-sheet");
        for (const tabId of ["detail-tab-summary", "detail-tab-values", "detail-tab-timeline"] as const) {
          await assertDetailTabPill(phonePage, tabId, "phone");
        }
      } finally {
        await phoneCtx.close();
      }
    },
  },
];
