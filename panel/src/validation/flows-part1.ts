import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { copyProfile, cachedProfiles, removeProfile } from "../../fixtures/builder.ts";
import { runOmhl } from "../../fixtures/omhl.ts";
import { freePort, getState, isolatedEnv, panelArgs, postAction, rawRequest, startPanel } from "../../tests/helpers/panel.ts";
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
      await testId(page, "filter-alignment").selectOption("misaligned");
      const dirty = row(page, "checks.dirty-timeout");
      await expectText(dirty.getByTestId("row-status-badge"), "não carregado");
      await expectText(dirty.getByTestId("field-event"), "Antes do commit");
      await expectText(dirty.getByTestId("field-blocking"), "sim");
      await expectText(dirty.getByTestId("field-after"), "—");

      await dirty.click();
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
        await expectRendered(row(page, "checks.aligned-check"));
        await row(page, "checks.aligned-check").click();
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
    ca: "top answer and counts",
    name: "should show top-answer and top-counts instead of KPI strip across default and aligned filters",
    run: async ({ page, port, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await resetFilters(page, port);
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
      await expectRendered(row(page, "checks.dirty-timeout"));

      await row(page, "checks.dirty-timeout").click();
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

        await expectRendered(testId(narrowPage, "detail-close"));
        await expectRendered(testId(narrowPage, "item-detail"));

        await testId(narrowPage, "detail-close").click();

        await expectGone(testId(narrowPage, "detail-close"));
        await expectRendered(testId(narrowPage, "item-list"));
        await expectNotRendered(testId(narrowPage, "agent-fab"));
        await expectRendered(testId(narrowPage, "agent-sidebar"));
        await expectRendered(testId(narrowPage, "agent-input"));
        await expectRendered(testId(narrowPage, "agent-send"));
        await eventually(
          () => testId(narrowPage, "agent-input").isVisible(),
          Boolean,
          "expected agent-input to be visible in footer bar",
        );
        await eventually(
          () => testId(narrowPage, "agent-send").isVisible(),
          Boolean,
          "expected agent-send to be visible in footer bar",
        );

        const rows = testId(narrowPage, "item-list").locator('[data-testid^="item-row-"]');
        const lastRow = rows.last();
        await lastRow.scrollIntoViewIfNeeded();
        const lastRowBox = await lastRow.boundingBox();
        const sidebarBox = await testId(narrowPage, "agent-sidebar").boundingBox();
        assert.ok(lastRowBox, "expected last item row bounding box");
        assert.ok(sidebarBox, "expected agent-sidebar bounding box");
        assert.ok(
          lastRowBox.y + lastRowBox.height <= sidebarBox.y + 1,
          `expected last item row (bottom ${lastRowBox.y + lastRowBox.height}) not to overlap agent-sidebar (top ${sidebarBox.y})`,
        );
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
      await testId(page, "agent-collapse").click();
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
      await page.goto(baseUrl);
      await resetFilters(page, port);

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
      await resetFilters(page, port);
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

      await expectGone(testId(page, "agent-messages"));
      await expectRendered(testId(page, "agent-input"));
      await expectRendered(testId(page, "agent-send"));

      await row(page, "checks.dirty-timeout").click();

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
        const agentBox = await testId(narrowPage, "agent-sidebar").boundingBox();
        assert.ok(topAnswerBox && filtersBox && listBox && agentBox, "expected bounding boxes on 390x844");
        assert.ok(topAnswerBox.y < filtersBox.y, "expected top-answer above filters-bar");
        assert.ok(filtersBox.y < listBox.y, "expected filters-bar above item-list");
        assert.ok(listBox.y < agentBox.y, "expected item-list above agent-sidebar");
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
      await expectRendered(row(page, "checks.aligned-check"));

      await row(page, "checks.aligned-check").click();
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
      await resetFilters(page, port);
      await expectRendered(testId(page, "item-list"));

      await testId(page, "item-list").locator('[data-testid^="item-row-"]').first().click();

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
];
