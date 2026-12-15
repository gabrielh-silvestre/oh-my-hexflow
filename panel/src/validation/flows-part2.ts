import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import type { Locator, Page } from "playwright";
import { cachedProfiles, copyProfile, removeProfile } from "../../fixtures/builder.ts";
import { runOmhl } from "../../fixtures/omhl.ts";
import {
  fixtureRecords,
  seedPanelFixture,
  type FixtureId,
  type SeededFixture,
} from "../../fixtures/panel-ui-refinement.ts";
import { freePort, isolatedEnv, panelArgs, postAction, startPanel } from "../../tests/helpers/panel.ts";
import {
  eventually,
  expectContains,
  expectGone,
  expectNotRendered,
  expectRendered,
  expectSamePage,
  expectText,
  pageWindowId,
  resetFilters,
  row,
  setReloadMarker,
  testId,
  type Context,
  type FlowDef,
} from "./run-browser.ts";

const ALL_RECORD_TYPES = [
  "work-item",
  "premise",
  "decision",
  "gap",
  "divergence",
  "pull-request",
  "harness-adjustment",
  "guideline",
  "check",
  "native",
  "workflow",
] as const;

const THEME_GRAPH_COLORS = {
  dark: {
    nodes: {
      "work-item": "#3b9bd4",
      premise: "#5cc7a8",
      decision: "#9b8ce6",
      gap: "#e0a54a",
      divergence: "#e57a6b",
      "pull-request": "#7fcb6a",
      "harness-adjustment": "#d98acb",
      guideline: "#5fc0d6",
      check: "#c9b458",
      native: "#a7b3bd",
      workflow: "#e39a5c",
    },
    edge: "#6f8794",
    grid: "#2c4552",
  },
  light: {
    nodes: {
      "work-item": "#2475a5",
      premise: "#2a7c64",
      decision: "#6f5adb",
      gap: "#95651a",
      divergence: "#cc3824",
      "pull-request": "#3d7c2b",
      "harness-adjustment": "#b73ba1",
      guideline: "#24788c",
      check: "#7e6e29",
      native: "#5f717f",
      workflow: "#a65b1c",
    },
    edge: "#4e6370",
    grid: "#d8cebf",
  },
} as const;

function parseCssTimeMs(raw: string): number {
  const trimmed = raw.trim().toLowerCase();
  if (trimmed.endsWith("ms")) return parseFloat(trimmed.slice(0, -2));
  if (trimmed.endsWith("s")) return parseFloat(trimmed.slice(0, -1)) * 1000;
  return parseFloat(trimmed);
}

function normalizeHex(color: string): string {
  const trimmed = color.trim().toLowerCase();
  if (trimmed.startsWith("#")) {
    if (trimmed.length === 4) {
      return `#${trimmed[1]}${trimmed[1]}${trimmed[2]}${trimmed[2]}${trimmed[3]}${trimmed[3]}`;
    }
    return trimmed.slice(0, 7);
  }
  const match = trimmed.match(/^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)/);
  if (!match) return trimmed;
  const toHex = (n: string) => Number(n).toString(16).padStart(2, "0");
  return `#${toHex(match[1])}${toHex(match[2])}${toHex(match[3])}`;
}

function relativeLuminance(hex: string): number {
  const clean = normalizeHex(hex).slice(1);
  const channels = [0, 2, 4].map((idx) => {
    const c = parseInt(clean.slice(idx, idx + 2), 16) / 255;
    return c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
  });
  return 0.2126 * channels[0] + 0.7152 * channels[1] + 0.0722 * channels[2];
}

function contrastRatio(hexA: string, hexB: string): number {
  const l1 = relativeLuminance(hexA);
  const l2 = relativeLuminance(hexB);
  const lighter = Math.max(l1, l2);
  const darker = Math.min(l1, l2);
  return (lighter + 0.05) / (darker + 0.05);
}

async function withSeededPanel(
  fixtureId: FixtureId,
  fn: (ctx: { baseUrl: string; port: number; seeded: SeededFixture }) => Promise<void>,
): Promise<void> {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), `omhl-panel-${fixtureId}-`));
  const seeded = seedPanelFixture(fixtureId, root);
  const port = await freePort();
  const server = await startPanel({
    args: panelArgs({ projectDir: seeded.projectDir, dbPath: seeded.dbPath, port }),
    env: isolatedEnv(),
  });
  try {
    await fn({ baseUrl: `http://127.0.0.1:${port}`, port, seeded });
  } finally {
    await server.kill();
    fs.rmSync(root, { recursive: true, force: true });
  }
}

async function ensureDesktopGraph(page: Page, port: number): Promise<void> {
  await resetFilters(page, port);
  const canvas = testId(page, "graph-canvas");
  const alreadyVisible = (await canvas.count()) > 0 && (await canvas.isVisible().catch(() => false));
  if (!alreadyVisible) {
    await testId(page, "tab-graph").click();
  }
  await expectRendered(canvas);
  await eventually(
    () => canvas.isVisible(),
    Boolean,
    "expected graph-canvas to be visible on desktop",
  );
}

async function closeDesktopPanelsIfOpen(page: Page): Promise<void> {
  const leftClose = testId(page, "left-panel-close");
  if ((await leftClose.count()) > 0 && (await leftClose.isVisible().catch(() => false))) {
    await leftClose.click();
  }
  const detailClose = testId(page, "detail-close");
  if ((await detailClose.count()) > 0 && (await detailClose.isVisible().catch(() => false))) {
    await detailClose.click();
  }
}

async function expectDesktopColdStartInGraph(page: Page): Promise<void> {
  await expectRendered(testId(page, "graph-view-active"));
  await expectRendered(testId(page, "graph-canvas"));
  await expectGone(testId(page, "left-panel"));
  await expectGone(testId(page, "detail-panel"));
  await expectNotRendered(testId(page, "graph-detail"));
}

async function expectPhoneColdStartInList(page: Page): Promise<void> {
  await expectRendered(testId(page, "item-list"));
  await expectRendered(testId(page, "phone-bottom-bar"));
  await expectGone(testId(page, "phone-sheet"));
  await expectNotRendered(testId(page, "graph-mobile-groups"));
}

async function readNodeFlowPositions(
  page: Page,
  ids: string[],
): Promise<Record<string, { x: number; y: number }>> {
  return page.evaluate((targetIds) => {
    const out: Record<string, { x: number; y: number }> = {};
    for (const id of targetIds) {
      const inner = document.querySelector(`[data-testid="graph-node-${id}"]`);
      const rfNode = inner?.closest(".react-flow__node");
      if (!(rfNode instanceof HTMLElement)) continue;
      const raw = getComputedStyle(rfNode).transform;
      if (!raw || raw === "none") {
        out[id] = { x: 0, y: 0 };
        continue;
      }
      const matrix = new DOMMatrixReadOnly(raw);
      out[id] = { x: matrix.e, y: matrix.f };
    }
    return out;
  }, ids);
}

function expectPointsNear(
  actual: { x: number; y: number },
  expected: { x: number; y: number },
  tolerance: number,
  label: string,
): void {
  const dx = Math.abs(actual.x - expected.x);
  const dy = Math.abs(actual.y - expected.y);
  assert.ok(
    dx <= tolerance && dy <= tolerance,
    `${label}: expected (${expected.x.toFixed(1)}, ${expected.y.toFixed(1)}) ±${tolerance}, got (${actual.x.toFixed(1)}, ${actual.y.toFixed(1)})`,
  );
}

function expectCameraNear(
  actual: { scale: number; x: number; y: number },
  expected: { scale: number; x: number; y: number },
  label: string,
): void {
  assert.ok(
    Math.abs(actual.scale - expected.scale) <= 0.04,
    `${label}: expected scale ${expected.scale.toFixed(2)}, got ${actual.scale.toFixed(2)}`,
  );
  expectPointsNear(actual, expected, 8, `${label} camera`);
}

async function ensureVision(page: Page, vision: "trail" | "panorama"): Promise<void> {
  const toggle = testId(page, "graph-vision-toggle");
  const targetName = vision === "trail" ? "Rastro" : "Panorama";
  const targetButton = toggle.getByRole("button", { name: targetName });
  const isAlreadyActive = await targetButton.evaluate((el) => el.classList.contains("on"));
  if (!isAlreadyActive) {
    await targetButton.click();
    await eventually(
      () => targetButton.evaluate((el) => el.classList.contains("on")),
      Boolean,
      `expected ${vision} vision button to become active`,
    );
  }
}

async function readViewportTransform(page: Page): Promise<{ scale: number; x: number; y: number }> {
  return page.evaluate(() => {
    const el = document.querySelector('[data-testid="graph-canvas"] .react-flow__viewport');
    if (!(el instanceof HTMLElement)) {
      return { scale: NaN, x: NaN, y: NaN };
    }
    const raw = getComputedStyle(el).transform;
    if (!raw || raw === "none") {
      return { scale: 1, x: 0, y: 0 };
    }
    const matrix = new DOMMatrixReadOnly(raw);
    return { scale: matrix.a, x: matrix.e, y: matrix.f };
  });
}

async function collectVisibleNodeBoxes(
  page: Page,
): Promise<Array<{ id: string; x: number; y: number; width: number; height: number }>> {
  const nodes = testId(page, "graph-canvas").locator('[data-testid^="graph-node-"]');
  await eventually(
    async () => (await nodes.count()) > 0,
    Boolean,
    "expected at least one visible graph node",
  );
  const count = await nodes.count();
  const boxes: Array<{ id: string; x: number; y: number; width: number; height: number }> = [];
  for (let i = 0; i < count; i += 1) {
    const node = nodes.nth(i);
    if (!(await node.isVisible())) continue;
    const testIdAttr = (await node.getAttribute("data-testid")) ?? "";
    const box = await node.boundingBox();
    assert.ok(box && box.width > 0 && box.height > 0, `expected non-zero bounding box for ${testIdAttr}`);
    boxes.push({
      id: testIdAttr.replace(/^graph-node-/, ""),
      x: box.x,
      y: box.y,
      width: box.width,
      height: box.height,
    });
  }
  return boxes;
}

function assertZeroPositiveOverlap(
  boxes: Array<{ id: string; x: number; y: number; width: number; height: number }>,
  label: string,
): void {
  for (let i = 0; i < boxes.length; i += 1) {
    for (let j = i + 1; j < boxes.length; j += 1) {
      const a = boxes[i];
      const b = boxes[j];
      const overlapX = Math.min(a.x + a.width, b.x + b.width) - Math.max(a.x, b.x);
      const overlapY = Math.min(a.y + a.height, b.y + b.height) - Math.max(a.y, b.y);
      assert.ok(
        !(overlapX > 0 && overlapY > 0),
        `${label}: positive-area overlap between ${a.id} and ${b.id} (${overlapX.toFixed(1)}x${overlapY.toFixed(1)})`,
      );
    }
  }
}

async function uncheckAllLegendTypes(legend: Locator): Promise<void> {
  const checkboxes = legend.locator('input[type="checkbox"]');
  const checkboxCount = await checkboxes.count();
  if (checkboxCount > 0) {
    for (let i = 0; i < checkboxCount; i += 1) {
      const cb = checkboxes.nth(i);
      if (await cb.isChecked()) {
        await cb.uncheck();
      }
    }
    return;
  }
  const buttons = legend.locator("button");
  const buttonCount = await buttons.count();
  assert.ok(buttonCount >= ALL_RECORD_TYPES.length, "expected legend controls for all 11 types");
  for (let i = 0; i < buttonCount; i += 1) {
    const btn = buttons.nth(i);
    const pressed = await btn.getAttribute("aria-pressed");
    if (pressed === "true" || pressed === null) {
      await btn.click();
    }
  }
}

export const flowsPart2: FlowDef[] = [
  {
    ca: "CA-009",
    name: "should open the graph view on desktop with legend, filters, canvas, and detail",
    run: async ({ page, port, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");
      const desktopContext = await browser.newContext({ viewport: { width: 1440, height: 980 } });
      const desktopPage = await desktopContext.newPage();
      desktopPage.setDefaultTimeout(15000);
      try {
        await desktopPage.goto(baseUrl);
        await resetFilters(desktopPage, port);
        await expectDesktopColdStartInGraph(desktopPage);
        await expectText(testId(desktopPage, "tab-graph"), "Grafo");

        await expectRendered(testId(desktopPage, "graph-legend"));
        await expectRendered(testId(desktopPage, "graph-filter-liveness"));
        await expectRendered(testId(desktopPage, "graph-vision-toggle"));
        await expectRendered(testId(desktopPage, "graph-canvas"));

        const firstNode = testId(desktopPage, "graph-canvas").locator('[data-testid^="graph-node-"]').first();
        await expectRendered(firstNode);
        await firstNode.click();
        await expectRendered(testId(desktopPage, "detail-panel").getByTestId("graph-detail"));
      } finally {
        await desktopContext.close();
      }
    },
  },
  {
    ca: "CA-009",
    name: "should bridge between configuration detail and graph detail via open-in-graph and open-in-config",
    run: async ({ page, port, baseUrl }: Context) => {
      await page.goto(baseUrl);
      await resetFilters(page, port);
      await testId(page, "tab-list").click();
      await expectRendered(testId(page, "item-list"));

      await row(page, "guidelines.arch-rule").click();
      await expectRendered(testId(page, "detail-panel").getByTestId("item-detail"));
      await expectText(testId(page, "open-in-graph"), "Ver no grafo");

      await testId(page, "open-in-graph").click();
      await expectRendered(testId(page, "graph-canvas"));
      await expectRendered(testId(page, "detail-panel").getByTestId("graph-detail"));
      await expectContains(testId(page, "graph-detail"), "guidelines.arch-rule");
      await expectText(testId(page, "open-in-config"), "Abrir na configuração");

      await testId(page, "open-in-config").click();
      await expectRendered(testId(page, "item-list"));
      await expectRendered(testId(page, "detail-panel").getByTestId("item-detail"));
      await expectContains(testId(page, "item-detail"), "guidelines.arch-rule");
    },
  },
  {
    ca: "CA-009",
    name: "should render mobile group cards and graph-back on phone viewport",
    run: async ({ page, port, baseUrl }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");
      const phoneContext = await browser.newContext({ viewport: { width: 390, height: 844 } });
      const phonePage = await phoneContext.newPage();
      phonePage.setDefaultTimeout(15000);
      try {
        await phonePage.goto(baseUrl);
        await resetFilters(phonePage, port);
        await expectPhoneColdStartInList(phonePage);
        await testId(phonePage, "tab-graph").click();

        await expectRendered(testId(phonePage, "graph-view-active"));
        await expectRendered(testId(phonePage, "graph-mobile-groups"));
        await expectRendered(testId(phonePage, "graph-back"));
        await expectText(testId(phonePage, "graph-back"), "← Voltar");

        await testId(phonePage, "graph-back").click();
        await eventually(
          () => testId(phonePage, "item-list").isVisible(),
          Boolean,
          "expected graph-back to return from the mobile graph view",
        );
      } finally {
        await phoneContext.close();
      }
    },
  },
  {
    ca: "CA-009",
    name: "should navigate phone Rastro group cards, record list, revision detail, and graph-back levels",
    run: async ({ page }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");

      const tempProfile = copyProfile(cachedProfiles().primary, "omhl-panel-mobile-groups-");
      const appendWorkItem = runOmhl(["append"], {
        projectDir: tempProfile.projectDir,
        dbPath: tempProfile.dbPath,
        input: JSON.stringify({
          items: [
            {
              body: {
                kind: "node",
                id: "work-items.w-mobile",
                type: "work-item",
                data: { title: "Mobile Rastro WI", status: "open" },
              },
            },
          ],
        }),
      });
      assert.equal(appendWorkItem.exitCode, 0, `omhl append work-item failed: ${appendWorkItem.stderr}`);

      const appendPremiseAndGap = runOmhl(["append"], {
        projectDir: tempProfile.projectDir,
        dbPath: tempProfile.dbPath,
        input: JSON.stringify({
          items: [
            {
              body: {
                kind: "node",
                id: "premises.p-mobile",
                type: "premise",
                data: {
                  text: "Mobile premise text",
                  status: "assumed",
                  work_item: "work-items.w-mobile",
                },
              },
            },
            {
              body: {
                kind: "node",
                id: "gaps.g-mobile",
                type: "gap",
                data: {
                  question: "Mobile gap question?",
                  context: "Mobile gap context",
                  work_item: "work-items.w-mobile",
                },
              },
            },
          ],
        }),
      });
      assert.equal(appendPremiseAndGap.exitCode, 0, `omhl append premise/gap failed: ${appendPremiseAndGap.stderr}`);

      const appendRest = runOmhl(["append"], {
        projectDir: tempProfile.projectDir,
        dbPath: tempProfile.dbPath,
        input: JSON.stringify({
          items: [
            {
              body: {
                kind: "node",
                id: "divergences.d-mobile",
                type: "divergence",
                data: {
                  source_ref: "premises.p-mobile",
                  kind: "missing",
                  text: "Mobile divergence text",
                  evidence: [{ source: "review", summary: "Observed on phone" }],
                  resolution: "open",
                  work_item: "work-items.w-mobile",
                },
              },
            },
            {
              body: {
                kind: "node",
                id: "decisions.dec-mobile",
                type: "decision",
                data: {
                  text: "Mobile decision text",
                  evidence: [{ source: "spec", summary: "Phone decision" }],
                  work_item: "work-items.w-mobile",
                },
              },
            },
            {
              body: {
                kind: "relation",
                relation_type: "supports",
                from: "decisions.dec-mobile",
                to: "premises.p-mobile",
              },
            },
          ],
        }),
      });
      assert.equal(appendRest.exitCode, 0, `omhl append rest failed: ${appendRest.stderr}`);

      const tempPort = await freePort();
      const tempServer = await startPanel({
        args: panelArgs({ projectDir: tempProfile.projectDir, dbPath: tempProfile.dbPath, port: tempPort }),
        env: isolatedEnv(),
      });
      const phoneContext = await browser.newContext({ viewport: { width: 390, height: 844 } });
      const phonePage = await phoneContext.newPage();
      phonePage.setDefaultTimeout(15000);
      try {
        await phonePage.goto(`http://127.0.0.1:${tempPort}`);
        await resetFilters(phonePage, tempPort);
        await expectPhoneColdStartInList(phonePage);
        await testId(phonePage, "tab-graph").click();

        const groupsContainer = testId(phonePage, "graph-mobile-groups");
        await expectRendered(groupsContainer);
        await expectRendered(testId(phonePage, "trail-lens-retro"));
        await expectRendered(testId(phonePage, "trail-lens-chrono"));

        const groupButtons = groupsContainer.locator(
          'button:not([data-testid^="trail-lens-"]):not([data-testid="retro-ask-agent"])',
        );
        await eventually(
          async () => (await groupButtons.count()) === 4,
          Boolean,
          "expected 4 group card buttons",
        );

        for (let i = 0; i < 4; i += 1) {
          const box = await groupButtons.nth(i).boundingBox();
          assert.ok(box && box.width >= 24 && box.height >= 24, `expected group card ${i} to be at least 24x24 px`);
          await expectContains(groupButtons.nth(i), "›");
        }

        // Reach a group card with Tab and open it with Enter.
        let focusedCardIndex = -1;
        for (let step = 0; step < 30; step += 1) {
          await phonePage.keyboard.press("Tab");
          focusedCardIndex = await phonePage.evaluate(() => {
            const container = document.querySelector('[data-testid="graph-mobile-groups"]');
            const active = document.activeElement;
            if (!container || !(active instanceof HTMLButtonElement) || !container.contains(active)) return -1;
            const buttons = Array.from(
              container.querySelectorAll('button:not([data-testid^="trail-lens-"]):not([data-testid="retro-ask-agent"])'),
            );
            return buttons.indexOf(active);
          });
          if (focusedCardIndex >= 0) break;
        }
        assert.ok(focusedCardIndex >= 0, "expected a group card button to be reachable via Tab");

        const firstCardText = (await groupButtons.nth(focusedCardIndex).textContent()) ?? "";
        await phonePage.keyboard.press("Enter");

        const heading = groupsContainer.getByRole("heading");
        await expectRendered(heading);
        const firstHeading = ((await heading.textContent()) ?? "").trim();
        assert.ok(firstHeading.length > 0 && firstCardText.includes(firstHeading), `expected open group heading "${firstHeading}" to match card "${firstCardText}"`);
        await expectGone(testId(phonePage, "trail-lens-retro"));
        await expectGone(testId(phonePage, "trail-lens-chrono"));

        // Return to the four cards, then open another card with a click.
        await testId(phonePage, "graph-back").click();
        await eventually(async () => (await groupButtons.count()) === 4, Boolean, "expected 4 group cards after graph-back");
        await expectRendered(testId(phonePage, "trail-lens-retro"));

        const secondIndex = focusedCardIndex === 0 ? 1 : 0;
        const secondCardText = (await groupButtons.nth(secondIndex).textContent()) ?? "";
        await groupButtons.nth(secondIndex).click();

        await expectRendered(heading);
        const secondHeading = ((await heading.textContent()) ?? "").trim();
        assert.ok(secondHeading.length > 0 && secondCardText.includes(secondHeading), `expected second group heading "${secondHeading}" to match card "${secondCardText}"`);

        const recordRows = groupsContainer.locator("button");
        await eventually(async () => (await recordRows.count()) >= 1, Boolean, "expected at least one record row in open group");
        const rowBox = await recordRows.first().boundingBox();
        assert.ok(rowBox && rowBox.width >= 24 && rowBox.height >= 24, "expected record row to be at least 24x24 px");

        // Open revision history for the first record row inside the shell sheet.
        await recordRows.first().click();
        await expectRendered(testId(phonePage, "phone-sheet").getByTestId("graph-detail"));
        await expectContains(testId(phonePage, "graph-detail"), "Histórico de revisões");

        // Close revision detail sheet via shell detail-close so center is no longer inert.
        await testId(phonePage, "detail-close").click();
        await expectGone(testId(phonePage, "graph-detail"));
        await expectGone(testId(phonePage, "phone-sheet"));
        await expectRendered(heading);
        await expectText(heading, secondHeading);

        // graph-back 2: open group -> four cards with lens tabs.
        await testId(phonePage, "graph-back").click();
        await eventually(async () => (await groupButtons.count()) === 4, Boolean, "expected 4 group cards after second graph-back");
        await expectRendered(testId(phonePage, "trail-lens-retro"));
        await expectRendered(testId(phonePage, "trail-lens-chrono"));

        // graph-back 3: top level -> list view.
        await testId(phonePage, "graph-back").click();
        await eventually(
          () => testId(phonePage, "item-list").isVisible(),
          Boolean,
          "expected third graph-back to return to item-list",
        );
      } finally {
        await phoneContext.close();
        await tempServer.kill();
        removeProfile(tempProfile);
      }
    },
  },
  {
    name: "Desktop graph lays out visible records without overlap",
    run: async ({ page }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");

      const profiles: Array<{ id: FixtureId; vision: "trail" | "panorama" }> = [
        { id: "trail", vision: "panorama" },
        { id: "panorama", vision: "panorama" },
        { id: "synthetic", vision: "panorama" },
      ];
      const viewports = [
        { width: 1440, height: 900 },
        { width: 1920, height: 1080 },
      ];

      for (const profile of profiles) {
        await withSeededPanel(profile.id, async ({ baseUrl, port, seeded }) => {
          for (const viewport of viewports) {
            const ctx = await browser.newContext({ viewport });
            const desktopPage = await ctx.newPage();
            desktopPage.setDefaultTimeout(15000);
            try {
              await desktopPage.goto(baseUrl);
              await ensureDesktopGraph(desktopPage, port);
              await ensureVision(desktopPage, profile.vision);

              const boxes = await collectVisibleNodeBoxes(desktopPage);
              assertZeroPositiveOverlap(boxes, `${profile.id} @ ${viewport.width}x${viewport.height}`);

              const visibleIds = new Set(boxes.map((b) => b.id));
              if (profile.id === "synthetic") {
                for (const id of seeded.recordIds) {
                  assert.ok(
                    visibleIds.has(id),
                    `expected synthetic node ${id} to be visible in panorama`,
                  );
                }
              }

              // Verify rendered edges preserve projected edge identities including parallel pairs.
              const renderedEdges = await desktopPage.evaluate(() => {
                const edges = Array.from(
                  document.querySelectorAll('[data-testid="graph-canvas"] .react-flow__edge'),
                );
                return edges.map((el) => {
                  const pathEl = el.querySelector("path.react-flow__edge-path");
                  return {
                    id: el.getAttribute("data-id") ?? el.id ?? "",
                    d: pathEl?.getAttribute("d") ?? "",
                  };
                });
              });

              const uniqueEdgeIds = new Set(renderedEdges.map((e) => e.id).filter(Boolean));
              assert.equal(
                uniqueEdgeIds.size,
                renderedEdges.length,
                `${profile.id}: expected every rendered edge to have a unique identity`,
              );

              const expectedVisibleRelations = seeded.relations.filter(
                (r) => visibleIds.has(r.sourceId) && visibleIds.has(r.targetId),
              );
              assert.ok(
                renderedEdges.length >= expectedVisibleRelations.length,
                `${profile.id}: expected at least ${expectedVisibleRelations.length} rendered edges, got ${renderedEdges.length}`,
              );

              if (profile.id === "synthetic") {
                const pairCounts = new Map<string, number>();
                for (const rel of expectedVisibleRelations) {
                  const key = `${rel.sourceId}->${rel.targetId}`;
                  pairCounts.set(key, (pairCounts.get(key) ?? 0) + 1);
                }
                const parallelEntry = Array.from(pairCounts.entries()).find(([, count]) => count >= 2);
                assert.ok(parallelEntry, "expected synthetic fixture to include a parallel edge pair");
                const [parallelKey, expectedCount] = parallelEntry;
                const [src, dst] = parallelKey.split("->");
                const matchingEdges = renderedEdges.filter(
                  (e) => e.id.includes(src) && e.id.includes(dst),
                );
                assert.ok(
                  matchingEdges.length >= expectedCount,
                  `expected at least ${expectedCount} rendered edges for parallel pair ${parallelKey}, got ${matchingEdges.length}`,
                );
                const distinctPaths = new Set(matchingEdges.map((e) => e.d).filter(Boolean));
                assert.ok(
                  distinctPaths.size >= 2,
                  `expected distinct SVG paths for parallel edges ${parallelKey}`,
                );
              }

              // Exercise empty filter and container resize on synthetic at 1920x1080.
              if (profile.id === "synthetic" && viewport.width === 1920) {
                const initialCanvasBox = await testId(desktopPage, "graph-canvas").boundingBox();
                assert.ok(initialCanvasBox, "expected initial graph-canvas bounding box");

                await desktopPage.setViewportSize({ width: 1280, height: 760 });
                await eventually(async () => {
                  const resizedBox = await testId(desktopPage, "graph-canvas").boundingBox();
                  return (
                    resizedBox !== null &&
                    resizedBox.width < initialCanvasBox.width &&
                    resizedBox.height < initialCanvasBox.height
                  );
                }, Boolean, "expected graph-canvas bounds to shrink with container");

                await uncheckAllLegendTypes(testId(desktopPage, "graph-legend"));
                await eventually(
                  async () =>
                    (await testId(desktopPage, "graph-canvas").locator('[data-testid^="graph-node-"]').count()) === 0 &&
                    (await testId(desktopPage, "graph-canvas").locator(".react-flow__edge").count()) === 0,
                  Boolean,
                  "expected empty filter to clear rendered nodes and edges",
                );
              }
            } finally {
              await ctx.close();
            }
          }
        });
      }
    },
  },
  {
    name: "Graph consumes the approved palette in both themes",
    run: async ({ page }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");

      const boardNodeEntries: Array<{ type: (typeof ALL_RECORD_TYPES)[number]; id: string }> = [
        { type: "premise", id: fixtureRecords.boardGraph["panel-dark-theme"] },
        { type: "decision", id: fixtureRecords.boardGraph["graph-layout-layered"] },
        { type: "gap", id: fixtureRecords.boardGraph["light-theme-colors"] },
        { type: "divergence", id: fixtureRecords.boardGraph["summary-cut"] },
        { type: "pull-request", id: fixtureRecords.boardGraph["#173"] },
        { type: "harness-adjustment", id: fixtureRecords.boardGraph["roles.md"] },
        { type: "guideline", id: fixtureRecords.boardGraph["one-decision-per-turn"] },
        { type: "check", id: fixtureRecords.boardGraph["test-suite"] },
        { type: "native", id: fixtureRecords.boardGraph["branch-classifier"] },
        { type: "workflow", id: fixtureRecords.boardGraph["workflow.toml"] },
      ];

      // Seed a clean builder profile with a valid work-item so all 11 node types are verified.
      const wiProfile = copyProfile(cachedProfiles().primary, "omhl-panel-g1-palette-");
      const appendWi = runOmhl(["append"], {
        projectDir: wiProfile.projectDir,
        dbPath: wiProfile.dbPath,
        input: JSON.stringify({
          items: [
            {
              body: {
                kind: "node",
                id: "work-items.w-palette",
                type: "work-item",
                data: { title: "Palette WI", status: "open" },
              },
            },
          ],
        }),
      });
      assert.equal(appendWi.exitCode, 0, `omhl append work-item failed: ${appendWi.stderr}`);
      const wiPort = await freePort();
      const wiServer = await startPanel({
        args: panelArgs({ projectDir: wiProfile.projectDir, dbPath: wiProfile.dbPath, port: wiPort }),
        env: isolatedEnv(),
      });

      try {
        await withSeededPanel("trail", async ({ baseUrl, port }) => {
          const ctx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
          const desktopPage = await ctx.newPage();
          desktopPage.setDefaultTimeout(15000);
          try {
            for (const theme of ["dark", "light"] as const) {
              await desktopPage.addInitScript((t) => {
                window.localStorage.setItem("omhl.panel.theme", t);
              }, theme);
              await desktopPage.goto(baseUrl);
              await ensureDesktopGraph(desktopPage, port);
              await ensureVision(desktopPage, "panorama");
              await closeDesktopPanelsIfOpen(desktopPage);

              const activeTheme = await desktopPage.evaluate(() =>
                document.documentElement.getAttribute("data-theme"),
              );
              assert.equal(activeTheme, theme, `expected data-theme="${theme}"`);

              const expectedPalette = THEME_GRAPH_COLORS[theme];
              const computedTokens = await desktopPage.evaluate((types) => {
                const style = getComputedStyle(document.documentElement);
                const nodes: Record<string, string> = {};
                for (const t of types) {
                  nodes[t] = style.getPropertyValue(`--graph-node-${t}`).trim();
                }
                return {
                  nodes,
                  edge: style.getPropertyValue("--graph-edge").trim(),
                  grid: style.getPropertyValue("--graph-grid").trim(),
                };
              }, [...ALL_RECORD_TYPES]);

              for (const type of ALL_RECORD_TYPES) {
                assert.equal(
                  normalizeHex(computedTokens.nodes[type]),
                  expectedPalette.nodes[type],
                  `${theme}: expected --graph-node-${type} to be ${expectedPalette.nodes[type]}`,
                );
              }
              assert.equal(
                normalizeHex(computedTokens.edge),
                expectedPalette.edge,
                `${theme}: expected --graph-edge to be ${expectedPalette.edge}`,
              );
              assert.equal(
                normalizeHex(computedTokens.grid),
                expectedPalette.grid,
                `${theme}: expected --graph-grid to be ${expectedPalette.grid}`,
              );

              // Verify 10 node types on the board dataset and work-item on the clean builder profile.
              const shapeSignatures = new Set<string>();
              const checkNodePaletteAndShape = async (
                targetPage: Page,
                nodeId: string,
                type: (typeof ALL_RECORD_TYPES)[number],
              ) => {
                const nodeLocator = testId(targetPage, `graph-node-${nodeId}`);
                await expectRendered(nodeLocator);

                const info = await nodeLocator.evaluate((el) => {
                  const cs = getComputedStyle(el);
                  const svg = el.querySelector("svg");
                  const shapeChild = svg?.querySelector("path, rect, circle, polygon, polyline, ellipse");
                  const shapeKey =
                    el.getAttribute("data-shape") ??
                    svg?.getAttribute("data-shape") ??
                    (shapeChild
                      ? `${shapeChild.tagName}:${shapeChild.getAttribute("d") ?? shapeChild.getAttribute("points") ?? shapeChild.getAttribute("rx") ?? ""}`
                      : `${cs.borderRadius}:${cs.clipPath}`);
                  const colors = [cs.borderColor, cs.color, cs.backgroundColor];
                  if (shapeChild) {
                    const scs = getComputedStyle(shapeChild);
                    colors.push(scs.fill, scs.stroke);
                  }
                  return { shapeKey, colors };
                });

                shapeSignatures.add(info.shapeKey);
                const expectedHex = expectedPalette.nodes[type];
                const normalizedColors = info.colors.map(normalizeHex);
                assert.ok(
                  normalizedColors.includes(expectedHex),
                  `${theme}: expected node ${nodeId} (${type}) to use ${expectedHex}, got ${normalizedColors.join(", ")}`,
                );
              };

              for (const entry of boardNodeEntries) {
                await checkNodePaletteAndShape(desktopPage, entry.id, entry.type);
              }

              // Verify legend includes types and omits deprecated status-color copy.
              const legendText = (await testId(desktopPage, "graph-legend").textContent()) ?? "";
              assert.ok(legendText.trim().length > 0, `${theme}: expected non-empty graph-legend`);
              assert.ok(!legendText.includes("COR É A SITUAÇÃO"), `${theme}: expected legend not to include "COR É A SITUAÇÃO"`);
              assert.ok(legendText.includes("TIPO É A FORMA"), `${theme}: expected legend to include "TIPO É A FORMA"`);
              assert.ok(legendText.includes("LIGAÇÕES"), `${theme}: expected legend to include "LIGAÇÕES"`);

              // Verify edges use --graph-edge.
              const edgeStrokes = await desktopPage.evaluate(() => {
                const paths = Array.from(
                  document.querySelectorAll('[data-testid="graph-canvas"] path.react-flow__edge-path'),
                );
                return paths.map((p) => getComputedStyle(p).stroke);
              });
              assert.ok(edgeStrokes.length > 0, `${theme}: expected rendered edge paths`);
              for (const stroke of edgeStrokes) {
                assert.equal(
                  normalizeHex(stroke),
                  expectedPalette.edge,
                  `${theme}: expected edge stroke ${expectedPalette.edge}, got ${stroke}`,
                );
              }

              // Verify grid uses --graph-grid and 22px pitch.
              const gridInfo = await desktopPage.evaluate(() => {
                const bg = document.querySelector('[data-testid="graph-canvas"] .react-flow__background');
                if (!bg) return null;
                const pattern = bg.querySelector("pattern");
                const shape = pattern?.querySelector("circle, path, rect, line");
                const scs = shape ? getComputedStyle(shape) : null;
                return {
                  width: pattern?.getAttribute("width"),
                  height: pattern?.getAttribute("height"),
                  color: scs ? (scs.fill !== "none" ? scs.fill : scs.stroke) : getComputedStyle(bg).backgroundColor,
                };
              });
              assert.ok(gridInfo, `${theme}: expected .react-flow__background grid`);
              assert.equal(gridInfo.width, "22", `${theme}: expected 22px grid width`);
              assert.equal(gridInfo.height, "22", `${theme}: expected 22px grid height`);
              if (gridInfo.color) {
                assert.equal(
                  normalizeHex(gridInfo.color),
                  expectedPalette.grid,
                  `${theme}: expected grid color ${expectedPalette.grid}, got ${gridInfo.color}`,
                );
              }

              // Verify work-item type on the clean builder profile in the same theme.
              await desktopPage.goto(`http://127.0.0.1:${wiPort}`);
              await ensureDesktopGraph(desktopPage, wiPort);
              await ensureVision(desktopPage, "panorama");
              await closeDesktopPanelsIfOpen(desktopPage);
              await checkNodePaletteAndShape(desktopPage, "work-items.w-palette", "work-item");

              assert.equal(
                shapeSignatures.size,
                ALL_RECORD_TYPES.length,
                `${theme}: expected 11 distinct node type shapes, got ${shapeSignatures.size}`,
              );

              // Verify paper node colors meet >= 4.5:1 contrast against #F7F4EF and #FFFFFF.
              if (theme === "light") {
                for (const type of ALL_RECORD_TYPES) {
                  const nodeColor = expectedPalette.nodes[type];
                  const ratioBg = contrastRatio(nodeColor, "#F7F4EF");
                  const ratioCard = contrastRatio(nodeColor, "#FFFFFF");
                  assert.ok(
                    ratioBg >= 4.5,
                    `expected paper ${type} (${nodeColor}) vs #F7F4EF >= 4.5:1, got ${ratioBg.toFixed(2)}`,
                  );
                  assert.ok(
                    ratioCard >= 4.5,
                    `expected paper ${type} (${nodeColor}) vs #FFFFFF >= 4.5:1, got ${ratioCard.toFixed(2)}`,
                  );
                }
              }
            }
          } finally {
            await ctx.close();
          }
        });
      } finally {
        await wiServer.kill();
        removeProfile(wiProfile);
      }
    },
  },
  {
    name: "Graph responds to pointer movement and bounded zoom",
    run: async ({ page }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");

      await withSeededPanel("trail", async ({ baseUrl, port }) => {
        const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
        const desktopPage = await ctx.newPage();
        desktopPage.setDefaultTimeout(15000);
        const dispatchedActions: string[] = [];
        desktopPage.on("request", (req) => {
          if (req.method() === "POST" && req.url().includes("/api/action")) {
            const body = req.postData() ?? "";
            dispatchedActions.push(body);
          }
        });

        try {
          await desktopPage.goto(baseUrl);
          await ensureDesktopGraph(desktopPage, port);
          await closeDesktopPanelsIfOpen(desktopPage);

          const node = testId(desktopPage, `graph-node-${fixtureRecords.boardGraph["panel-dark-theme"]}`);
          await expectRendered(node);
          const beforeBox = await node.boundingBox();
          assert.ok(beforeBox, "expected node bounding box before drag");
          const beforeStorageKeys = await desktopPage.evaluate(() => Object.keys(window.localStorage));

          // Drag node without triggering select_node or persisting coordinates.
          const startX = beforeBox.x + beforeBox.width / 2;
          const startY = beforeBox.y + beforeBox.height / 2;
          await desktopPage.mouse.move(startX, startY);
          await desktopPage.mouse.down();
          await desktopPage.mouse.move(startX + 120, startY + 80, { steps: 10 });
          await desktopPage.mouse.up();

          const afterBox = await node.boundingBox();
          assert.ok(afterBox, "expected node bounding box after drag");
          assert.ok(
            Math.abs(afterBox.x - beforeBox.x) > 40 || Math.abs(afterBox.y - beforeBox.y) > 40,
            "expected node display coordinates to move after drag",
          );
          assert.ok(
            !dispatchedActions.some((payload) => payload.includes("select_node")),
            "expected node drag not to dispatch select_node",
          );
          const afterStorageKeys = await desktopPage.evaluate(() => Object.keys(window.localStorage));
          assert.deepEqual(
            afterStorageKeys.filter((k) => k.includes("graph") || k.includes("pos")),
            beforeStorageKeys.filter((k) => k.includes("graph") || k.includes("pos")),
            "expected node drag not to persist position in localStorage",
          );

          // Pan camera on empty pane.
          const paneBox = await desktopPage.locator('[data-testid="graph-canvas"] .react-flow__pane').boundingBox();
          assert.ok(paneBox, "expected react-flow__pane bounding box");
          const beforePan = await readViewportTransform(desktopPage);
          const panStartX = paneBox.x + 24;
          const panStartY = paneBox.y + 24;
          await desktopPage.mouse.move(panStartX, panStartY);
          await desktopPage.mouse.down();
          await desktopPage.mouse.move(panStartX + 90, panStartY + 60, { steps: 8 });
          await desktopPage.mouse.up();
          const afterPan = await readViewportTransform(desktopPage);
          assert.ok(
            Math.abs(afterPan.x - beforePan.x) > 20 || Math.abs(afterPan.y - beforePan.y) > 20,
            "expected camera pan to change viewport translation",
          );

          // Test zoom step 0.15, bounds [0.7, 1.6], and graph-fit to 1.0.
          await testId(desktopPage, "graph-fit").click();
          await eventually(async () => {
            const t = await readViewportTransform(desktopPage);
            return Math.abs(t.scale - 1.0) <= 0.03;
          }, Boolean, "expected graph-fit to restore design-normal 1.0 scale on board fixture");

          await testId(desktopPage, "graph-zoom-in").click();
          await eventually(async () => {
            const t = await readViewportTransform(desktopPage);
            return Math.abs(t.scale - 1.15) <= 0.03;
          }, Boolean, "expected graph-zoom-in to step by +0.15 to 1.15");

          await testId(desktopPage, "graph-zoom-out").click();
          await eventually(async () => {
            const t = await readViewportTransform(desktopPage);
            return Math.abs(t.scale - 1.0) <= 0.03;
          }, Boolean, "expected graph-zoom-out to step by -0.15 back to 1.0");

          for (let i = 0; i < 8; i += 1) {
            await testId(desktopPage, "graph-zoom-in").click();
          }
          await eventually(async () => {
            const t = await readViewportTransform(desktopPage);
            return Math.abs(t.scale - 1.6) <= 0.03;
          }, Boolean, "expected zoom-in to clamp at 1.6");

          for (let i = 0; i < 10; i += 1) {
            await testId(desktopPage, "graph-zoom-out").click();
          }
          await eventually(async () => {
            const t = await readViewportTransform(desktopPage);
            return Math.abs(t.scale - 0.7) <= 0.03;
          }, Boolean, "expected zoom-out to clamp at 0.7");

          await testId(desktopPage, "graph-fit").click();
          await eventually(async () => {
            const t = await readViewportTransform(desktopPage);
            return Math.abs(t.scale - 1.0) <= 0.03;
          }, Boolean, "expected graph-fit to restore 1.0 after clamping");

          // Verify --motion-zoom in normal and reduced motion.
          const normalMotionZoom = await desktopPage.evaluate(() =>
            getComputedStyle(document.documentElement).getPropertyValue("--motion-zoom").trim(),
          );
          assert.equal(parseCssTimeMs(normalMotionZoom), 260, `expected --motion-zoom to be 260ms, got ${normalMotionZoom}`);

          await desktopPage.emulateMedia({ reducedMotion: "reduce" });
          const reducedMotionZoom = await desktopPage.evaluate(() =>
            getComputedStyle(document.documentElement).getPropertyValue("--motion-zoom").trim(),
          );
          assert.equal(parseCssTimeMs(reducedMotionZoom), 0, `expected --motion-zoom to be 0ms under reduced motion, got ${reducedMotionZoom}`);

          await testId(desktopPage, "graph-zoom-in").click();
          await eventually(async () => {
            const t = await readViewportTransform(desktopPage);
            return Math.abs(t.scale - 1.15) <= 0.03;
          }, Boolean, "expected zoom-in to still step under reduced motion");
        } finally {
          await ctx.close();
        }
      });
    },
  },
  {
    name: "Phone graph keeps grouped records",
    run: async ({ page }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");

      const tempProfile = copyProfile(cachedProfiles().primary, "omhl-panel-g1-phone-");
      const appendWi = runOmhl(["append"], {
        projectDir: tempProfile.projectDir,
        dbPath: tempProfile.dbPath,
        input: JSON.stringify({
          items: [
            {
              body: {
                kind: "node",
                id: "work-items.w-phone-g1",
                type: "work-item",
                data: { title: "Phone G1 WI", status: "open" },
              },
            },
          ],
        }),
      });
      assert.equal(appendWi.exitCode, 0, `omhl append work-item failed: ${appendWi.stderr}`);

      const appendPremise = runOmhl(["append"], {
        projectDir: tempProfile.projectDir,
        dbPath: tempProfile.dbPath,
        input: JSON.stringify({
          items: [
            {
              body: {
                kind: "node",
                id: "premises.p-phone-g1",
                type: "premise",
                data: {
                  text: "Phone G1 premise",
                  status: "assumed",
                  work_item: "work-items.w-phone-g1",
                },
              },
            },
          ],
        }),
      });
      assert.equal(appendPremise.exitCode, 0, `omhl append premise failed: ${appendPremise.stderr}`);

      const tempPort = await freePort();
      const tempServer = await startPanel({
        args: panelArgs({ projectDir: tempProfile.projectDir, dbPath: tempProfile.dbPath, port: tempPort }),
        env: isolatedEnv(),
      });
      const phoneContext = await browser.newContext({ viewport: { width: 390, height: 844 } });
      const phonePage = await phoneContext.newPage();
      phonePage.setDefaultTimeout(15000);
      try {
        await phonePage.goto(`http://127.0.0.1:${tempPort}`);
        await resetFilters(phonePage, tempPort);
        await expectPhoneColdStartInList(phonePage);
        await testId(phonePage, "tab-graph").click();

        await expectRendered(testId(phonePage, "graph-view-active"));
        await expectRendered(testId(phonePage, "graph-mobile-groups"));
        await expectNotRendered(testId(phonePage, "graph-canvas"));
        await expectNotRendered(testId(phonePage, "graph-vision-toggle"));
        await expectNotRendered(testId(phonePage, "graph-legend"));
        await expectNotRendered(testId(phonePage, "graph-filter-liveness"));

        const premiseGroup = testId(phonePage, "graph-group-premise");
        const recordButton = testId(phonePage, "graph-node-premises.p-phone-g1");
        await expectRendered(premiseGroup);
        await eventually(
          async () => {
            if ((await recordButton.count()) > 0) return true;
            if (await premiseGroup.isVisible().catch(() => false)) {
              await premiseGroup.click().catch(() => {});
            }
            return (await recordButton.count()) > 0;
          },
          Boolean,
          "expected graph-node-premises.p-phone-g1 to be rendered after opening premise group",
        );
        await recordButton.click();

        await expectRendered(testId(phonePage, "phone-sheet").getByTestId("graph-detail"));
        await testId(phonePage, "detail-close").click();
        await expectGone(testId(phonePage, "graph-detail"));
        await expectGone(testId(phonePage, "phone-sheet"));
      } finally {
        await phoneContext.close();
        await tempServer.kill();
        removeProfile(tempProfile);
      }

      await withSeededPanel("trail", async ({ baseUrl, port }) => {
        const desktopContext = await browser.newContext({ viewport: { width: 1440, height: 900 } });
        const desktopPage = await desktopContext.newPage();
        desktopPage.setDefaultTimeout(15000);
        try {
          await desktopPage.goto(baseUrl);
          await ensureDesktopGraph(desktopPage, port);

          await expectRendered(testId(desktopPage, "graph-view-active"));
          await expectRendered(testId(desktopPage, "graph-vision-toggle"));
          await expectRendered(testId(desktopPage, "graph-legend"));
          await expectRendered(testId(desktopPage, "graph-filter-liveness"));
          await expectRendered(testId(desktopPage, `graph-node-${fixtureRecords.boardGraph["panel-dark-theme"]}`));
          await expectNotRendered(testId(desktopPage, "graph-mobile-groups"));
        } finally {
          await desktopContext.close();
        }
      });
    },
  },
  {
    name: "Desktop legend lists all eleven record types in order and hides all nodes when unchecked",
    run: async ({ page }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");

      const expectedLabels = [
        "Work item",
        "Premissa",
        "Decisão",
        "Lacuna",
        "Divergência",
        "Pull request",
        "Ajuste de harness",
        "Diretriz",
        "Check",
        "Nativo",
        "Workflow",
      ];

      await withSeededPanel("panorama", async ({ baseUrl, port }) => {
        const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
        const desktopPage = await ctx.newPage();
        desktopPage.setDefaultTimeout(15000);
        try {
          await desktopPage.goto(baseUrl);
          await ensureDesktopGraph(desktopPage, port);
          await ensureVision(desktopPage, "panorama");

          await expectRendered(testId(desktopPage, `graph-node-${fixtureRecords.boardGraph["#173"]}`));
          await expectRendered(testId(desktopPage, `graph-node-${fixtureRecords.boardGraph["roles.md"]}`));

          const legend = testId(desktopPage, "graph-legend");
          const checkboxes = legend.locator('input[type="checkbox"]');
          assert.equal(await checkboxes.count(), 11, "expected exactly 11 legend type checkboxes");

          const labels: string[] = [];
          for (let i = 0; i < 11; i += 1) {
            labels.push((await checkboxes.nth(i).getAttribute("aria-label")) ?? "");
          }
          assert.deepEqual(labels, expectedLabels, "expected legend checkboxes in board order");

          await uncheckAllLegendTypes(legend);
          await eventually(
            async () =>
              (await testId(desktopPage, "graph-canvas").locator('[data-testid^="graph-node-"]').count()) === 0 &&
              (await testId(desktopPage, "graph-canvas").locator(".react-flow__edge").count()) === 0 &&
              (await testId(desktopPage, "graph-empty-state").isVisible().catch(() => false)),
            Boolean,
            "expected unchecking all 11 legend types to leave zero nodes, zero edges, and show graph-empty-state",
          );
        } finally {
          await ctx.close();
        }
      });
    },
  },
  {
    name: "Desktop graph updates a renamed node label on refresh without moving the node",
    run: async ({ page }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");

      const tempProfile = copyProfile(cachedProfiles().primary, "omhl-panel-rename-");
      const recordId = "work-items.w-rename";
      const initialTitle = "Original node title";
      const updatedTitle = "Updated node title";

      const createRes = runOmhl(["append"], {
        projectDir: tempProfile.projectDir,
        dbPath: tempProfile.dbPath,
        input: JSON.stringify({
          items: [
            {
              body: {
                kind: "node",
                id: recordId,
                type: "work-item",
                data: { title: initialTitle, status: "open" },
              },
            },
          ],
        }),
      });
      assert.equal(createRes.exitCode, 0, `omhl append work-item failed: ${createRes.stderr}`);

      const tempPort = await freePort();
      const tempServer = await startPanel({
        args: panelArgs({ projectDir: tempProfile.projectDir, dbPath: tempProfile.dbPath, port: tempPort }),
        env: isolatedEnv(),
      });
      const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
      const desktopPage = await ctx.newPage();
      desktopPage.setDefaultTimeout(15000);
      try {
        await desktopPage.goto(`http://127.0.0.1:${tempPort}`);
        await ensureDesktopGraph(desktopPage, tempPort);
        await ensureVision(desktopPage, "panorama");
        await closeDesktopPanelsIfOpen(desktopPage);

        const marker = await setReloadMarker(desktopPage);
        const node = testId(desktopPage, `graph-node-${recordId}`);
        await expectRendered(node);

        const beforeBox = await node.boundingBox();
        assert.ok(beforeBox, "expected node bounding box before rename");

        const probe = runOmhl(["append"], {
          projectDir: tempProfile.projectDir,
          dbPath: tempProfile.dbPath,
          input: JSON.stringify({
            items: [
              {
                body: {
                  kind: "node",
                  id: recordId,
                  type: "work-item",
                  data: { title: updatedTitle, status: "open" },
                },
              },
            ],
          }),
        });
        const currentHash = (JSON.parse(probe.stderr.trim()) as { error?: { details?: Array<{ current?: string }> } }).error?.details?.[0]?.current;
        assert.ok(currentHash, `expected current hash from omhl append probe: ${probe.stderr}`);

        const reviseRes = runOmhl(["append"], {
          projectDir: tempProfile.projectDir,
          dbPath: tempProfile.dbPath,
          input: JSON.stringify({
            items: [
              {
                base: currentHash,
                body: {
                  kind: "node",
                  id: recordId,
                  type: "work-item",
                  data: { title: updatedTitle, status: "open" },
                },
              },
            ],
          }),
        });
        assert.equal(reviseRes.exitCode, 0, `omhl append revision failed: ${reviseRes.stderr}`);

        const windowId = await pageWindowId(desktopPage);
        const refreshRes = await postAction(tempPort, "refresh", {}, "ui", windowId);
        assert.equal(refreshRes.status, 200, "expected refresh action to succeed");

        await eventually(
          async () => {
            const ariaLabel = (await node.getAttribute("aria-label")) ?? "";
            const titleAttr = (await node.getAttribute("title")) ?? "";
            return ariaLabel.includes(updatedTitle) && titleAttr.includes(updatedTitle);
          },
          Boolean,
          "expected node aria-label and title to show the updated title after refresh",
        );

        await expectSamePage(desktopPage, marker);
        const afterBox = await node.boundingBox();
        assert.ok(afterBox, "expected node bounding box after rename");
        assert.ok(
          Math.abs(afterBox.x - beforeBox.x) <= 2 && Math.abs(afterBox.y - beforeBox.y) <= 2,
          `expected node position to stay within 2px, moved (${(afterBox.x - beforeBox.x).toFixed(2)}, ${(afterBox.y - beforeBox.y).toFixed(2)})`,
        );
      } finally {
        await ctx.close();
        await tempServer.kill();
        removeProfile(tempProfile);
      }
    },
  },
  {
    name: "Desktop graph renders distinct paths for parallel relations with different kinds",
    run: async ({ page }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");

      const tempProfile = copyProfile(cachedProfiles().primary, "omhl-panel-parallel-");
      const wiId = "work-items.w-parallel";
      const srcId = "premises.p-parallel";
      const dstId = "decisions.d-parallel";

      const appendWi = runOmhl(["append"], {
        projectDir: tempProfile.projectDir,
        dbPath: tempProfile.dbPath,
        input: JSON.stringify({
          items: [
            {
              body: {
                kind: "node",
                id: wiId,
                type: "work-item",
                data: { title: "Parallel work item", status: "open" },
              },
            },
          ],
        }),
      });
      assert.equal(appendWi.exitCode, 0, `omhl append work-item failed: ${appendWi.stderr}`);

      const appendNodes = runOmhl(["append"], {
        projectDir: tempProfile.projectDir,
        dbPath: tempProfile.dbPath,
        input: JSON.stringify({
          items: [
            {
              body: {
                kind: "node",
                id: srcId,
                type: "premise",
                data: { text: "Parallel source premise", status: "assumed", work_item: wiId },
              },
            },
            {
              body: {
                kind: "node",
                id: dstId,
                type: "decision",
                data: {
                  text: "Parallel target decision",
                  evidence: [{ source: "spec", summary: "Parallel target" }],
                  work_item: wiId,
                },
              },
            },
          ],
        }),
      });
      assert.equal(appendNodes.exitCode, 0, `omhl append parallel nodes failed: ${appendNodes.stderr}`);

      const appendRelations = runOmhl(["append"], {
        projectDir: tempProfile.projectDir,
        dbPath: tempProfile.dbPath,
        input: JSON.stringify({
          items: [
            { body: { kind: "relation", relation_type: "supports", from: srcId, to: dstId } },
            { body: { kind: "relation", relation_type: "contradicts", from: srcId, to: dstId } },
          ],
        }),
      });
      assert.equal(appendRelations.exitCode, 0, `omhl append parallel relations failed: ${appendRelations.stderr}`);

      const tempPort = await freePort();
      const tempServer = await startPanel({
        args: panelArgs({ projectDir: tempProfile.projectDir, dbPath: tempProfile.dbPath, port: tempPort }),
        env: isolatedEnv(),
      });
      const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
      const desktopPage = await ctx.newPage();
      desktopPage.setDefaultTimeout(15000);
      try {
        await desktopPage.goto(`http://127.0.0.1:${tempPort}`);
        await ensureDesktopGraph(desktopPage, tempPort);
        await ensureVision(desktopPage, "panorama");
        await closeDesktopPanelsIfOpen(desktopPage);

        await expectRendered(testId(desktopPage, `graph-node-${srcId}`));
        await expectRendered(testId(desktopPage, `graph-node-${dstId}`));

        const parallelPaths = await eventually(
          async () => {
            const paths = await desktopPage.evaluate(
              ({ source, target }) => {
                const edges = Array.from(
                  document.querySelectorAll('[data-testid="graph-canvas"] .react-flow__edge'),
                );
                return edges
                  .filter((el) => {
                    const edgeId = el.getAttribute("data-id") ?? el.id ?? "";
                    return edgeId.includes(source) && edgeId.includes(target);
                  })
                  .map((el) => el.querySelector("path.react-flow__edge-path")?.getAttribute("d") ?? "");
              },
              { source: srcId, target: dstId },
            );
            return paths.length === 2 && new Set(paths.filter(Boolean)).size === 2 ? paths : null;
          },
          (value): value is string[] => value !== null,
          "expected two parallel edges between the same ordered pair with distinct d attributes",
        );

        assert.equal(parallelPaths.length, 2);
        assert.notEqual(parallelPaths[0], parallelPaths[1]);
      } finally {
        await ctx.close();
        await tempServer.kill();
        removeProfile(tempProfile);
      }
    },
  },
  {
    name: "Graph detail opens inside the shell portal, restores focus on close, and stays closed on passive refresh",
    run: async ({ page }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");

      const targetId = fixtureRecords.boardGraph["test-suite"];
      await withSeededPanel("panorama", async ({ baseUrl, port }) => {
        const desktopCtx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
        const desktopPage = await desktopCtx.newPage();
        desktopPage.setDefaultTimeout(15000);
        const actionRequests: Array<{ url: string; body: string }> = [];
        desktopPage.on("request", (req) => {
          if (req.method() === "POST" && req.url().includes("/api/action")) {
            actionRequests.push({ url: req.url(), body: req.postData() ?? "" });
          }
        });

        try {
          await desktopPage.goto(baseUrl);
          await resetFilters(desktopPage, port);
          await expectDesktopColdStartInGraph(desktopPage);
          await ensureVision(desktopPage, "panorama");

          // Activate node to verify select_node dispatch and late-mounted shell portal.
          const node = testId(desktopPage, `graph-node-${targetId}`);
          await expectRendered(node);
          await node.click();

          await eventually(
            async () =>
              actionRequests.some(
                (p) => p.url.includes("select_node") && p.body.includes(targetId),
              ),
            Boolean,
            "expected activating a graph node to dispatch select_node",
          );
          await expectRendered(testId(desktopPage, "detail-panel").getByTestId("graph-detail"));
          await expectContains(testId(desktopPage, "graph-detail"), targetId);
          assert.equal(
            await testId(desktopPage, "graph-view-active").getByTestId("graph-detail").count(),
            0,
            "expected no graph-owned detail inside graph-view-active",
          );

          // Close via shell and verify focus returns to the opener node.
          await testId(desktopPage, "detail-close").click();
          await expectGone(testId(desktopPage, "graph-detail"));
          await expectGone(testId(desktopPage, "detail-panel"));
          await eventually(
            () =>
              desktopPage.evaluate(
                (id) => document.activeElement?.getAttribute("data-testid") === `graph-node-${id}`,
                targetId,
              ),
            Boolean,
            "expected detail-close to restore focus to the opener graph node",
          );

          // Passive refresh must not reopen a closed detail panel.
          const windowId = await pageWindowId(desktopPage);
          const refreshRes = await postAction(port, "refresh", {}, "ui", windowId);
          assert.equal(refreshRes.status, 200, "expected passive refresh action to succeed");
          await eventually(
            async () =>
              (await testId(desktopPage, "graph-detail").count()) === 0 &&
              !(await testId(desktopPage, "detail-panel").isVisible().catch(() => false)),
            Boolean,
            "expected passive refresh not to reopen closed detail panel",
          );

          // Detach the opener via legend filter so close falls back to detail-toggle.
          await node.click();
          await expectRendered(testId(desktopPage, "detail-panel").getByTestId("graph-detail"));
          const checkCheckbox = testId(desktopPage, "graph-legend").locator('input[aria-label="Check"]');
          await checkCheckbox.uncheck();
          await expectNotRendered(node);

          await testId(desktopPage, "detail-close").click();
          await expectGone(testId(desktopPage, "graph-detail"));
          await eventually(
            () =>
              desktopPage.evaluate(
                () => document.activeElement?.getAttribute("data-testid") === "detail-toggle",
              ),
            Boolean,
            "expected detail-close to fall back to detail-toggle when opener is detached",
          );

          // Reopen explicitly from list via open-in-graph.
          await checkCheckbox.check();
          await testId(desktopPage, "tab-list").click();
          await expectRendered(testId(desktopPage, "item-list"));
          await row(desktopPage, targetId).click();
          await expectRendered(testId(desktopPage, "detail-panel").getByTestId("item-detail"));
          await testId(desktopPage, "open-in-graph").click();
          await expectRendered(testId(desktopPage, "graph-canvas"));
          await expectRendered(testId(desktopPage, "detail-panel").getByTestId("graph-detail"));
          await expectContains(testId(desktopPage, "graph-detail"), targetId);
        } finally {
          await desktopCtx.close();
        }

        // Verify phone sheet portaling for graph-detail using a fixture without work items.
        await withSeededPanel("approved-list", async ({ baseUrl: phoneBaseUrl, port: phonePort }) => {
          const phoneCtx = await browser.newContext({ viewport: { width: 390, height: 844 } });
          const phonePage = await phoneCtx.newPage();
          phonePage.setDefaultTimeout(15000);
          try {
            await phonePage.goto(phoneBaseUrl);
            await resetFilters(phonePage, phonePort);
            await expectPhoneColdStartInList(phonePage);
            await testId(phonePage, "tab-graph").click();
            await expectRendered(testId(phonePage, "graph-mobile-groups"));

            await testId(phonePage, "graph-group-check").click();
            const phoneNode = testId(phonePage, `graph-node-${targetId}`);
            await expectRendered(phoneNode);
            await phoneNode.click();

            await expectRendered(testId(phonePage, "phone-sheet").getByTestId("graph-detail"));
            assert.equal(
              await testId(phonePage, "graph-view-active").getByTestId("graph-detail").count(),
              0,
              "expected no graph-owned detail inside graph-view-active on phone",
            );

            await testId(phonePage, "detail-close").click();
            await expectGone(testId(phonePage, "graph-detail"));
            await expectGone(testId(phonePage, "phone-sheet"));
          } finally {
            await phoneCtx.close();
          }
        });
      });
    },
  },
  {
    name: "Graph session preserves manual node layout and camera across in-key events and resets at boundaries",
    run: async ({ page }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");

      const nodeA = fixtureRecords.boardGraph["panel-dark-theme"];
      const nodeB = fixtureRecords.boardGraph["graph-layout-layered"];
      const trackedIds = [nodeA, nodeB];

      await withSeededPanel("panorama", async ({ baseUrl, port }) => {
        const ctx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
        const desktopPage = await ctx.newPage();
        desktopPage.setDefaultTimeout(15000);

        const establishManualState = async (
          baselinePos: Record<string, { x: number; y: number }>,
          baselineCam: { scale: number; x: number; y: number },
        ) => {
          const targetNode = testId(desktopPage, `graph-node-${nodeA}`);
          await expectRendered(targetNode);
          const box = await targetNode.boundingBox();
          assert.ok(box, "expected nodeA bounding box before drag");

          const startX = box.x + box.width / 2;
          const startY = box.y + box.height / 2;
          await desktopPage.mouse.move(startX, startY);
          await desktopPage.mouse.down();
          await desktopPage.mouse.move(startX + 120, startY + 80, { steps: 10 });
          await desktopPage.mouse.up();

          const paneBox = await desktopPage
            .locator('[data-testid="graph-canvas"] .react-flow__pane')
            .boundingBox();
          assert.ok(paneBox, "expected react-flow__pane bounding box");
          await desktopPage.mouse.move(paneBox.x + 24, paneBox.y + 24);
          await desktopPage.mouse.down();
          await desktopPage.mouse.move(paneBox.x + 114, paneBox.y + 84, { steps: 8 });
          await desktopPage.mouse.up();
          await testId(desktopPage, "graph-zoom-in").click();

          const manualPos = await readNodeFlowPositions(desktopPage, trackedIds);
          const manualCam = await readViewportTransform(desktopPage);
          assert.ok(
            Math.abs(manualPos[nodeA].x - baselinePos[nodeA].x) > 30 ||
              Math.abs(manualPos[nodeA].y - baselinePos[nodeA].y) > 30,
            "expected manual drag to displace nodeA from automatic layout",
          );
          assert.ok(
            Math.abs(manualCam.scale - baselineCam.scale) > 0.05 ||
              Math.abs(manualCam.x - baselineCam.x) > 20 ||
              Math.abs(manualCam.y - baselineCam.y) > 20,
            "expected manual pan/zoom to offset camera from automatic layout",
          );
          return { manualPos, manualCam };
        };

        try {
          await desktopPage.goto(baseUrl);
          await resetFilters(desktopPage, port);
          await expectDesktopColdStartInGraph(desktopPage);
          await ensureVision(desktopPage, "panorama");
          await expectRendered(testId(desktopPage, `graph-node-${nodeA}`));
          await expectRendered(testId(desktopPage, `graph-node-${nodeB}`));

          const autoPos = await readNodeFlowPositions(desktopPage, trackedIds);
          const autoCam = await readViewportTransform(desktopPage);

          const { manualPos, manualCam } = await establishManualState(autoPos, autoCam);

          // Select another node within key and close detail: manual layout and camera survive.
          await testId(desktopPage, `graph-node-${nodeB}`).click();
          await expectRendered(testId(desktopPage, "detail-panel").getByTestId("graph-detail"));
          expectPointsNear((await readNodeFlowPositions(desktopPage, trackedIds))[nodeA], manualPos[nodeA], 4, "after select");
          expectCameraNear(await readViewportTransform(desktopPage), manualCam, "after select");

          await testId(desktopPage, "detail-close").click();
          await expectGone(testId(desktopPage, "detail-panel"));
          expectPointsNear((await readNodeFlowPositions(desktopPage, trackedIds))[nodeA], manualPos[nodeA], 4, "after detail-close");
          expectCameraNear(await readViewportTransform(desktopPage), manualCam, "after detail-close");

          // Passive same-projection refresh preserves manual layout and camera.
          const windowId = await pageWindowId(desktopPage);
          const refreshRes = await postAction(port, "refresh", {}, "ui", windowId);
          assert.equal(refreshRes.status, 200, "expected refresh action to succeed");
          expectPointsNear((await readNodeFlowPositions(desktopPage, trackedIds))[nodeA], manualPos[nodeA], 4, "after refresh");
          expectCameraNear(await readViewportTransform(desktopPage), manualCam, "after refresh");

          // Legend toggle preserves surviving node position and camera.
          const checkLegendBox = testId(desktopPage, "graph-legend").locator('input[aria-label="Check"]');
          await checkLegendBox.uncheck();
          await checkLegendBox.check();
          expectPointsNear((await readNodeFlowPositions(desktopPage, trackedIds))[nodeA], manualPos[nodeA], 4, "after legend toggle");
          expectCameraNear(await readViewportTransform(desktopPage), manualCam, "after legend toggle");

          // Liveness filter toggle preserves surviving node position and camera.
          const liveness = testId(desktopPage, "graph-filter-liveness");
          const livenessButtons = liveness.locator("button");
          if ((await livenessButtons.count()) >= 2) {
            await livenessButtons.nth(1).click();
            await livenessButtons.nth(0).click();
          } else {
            await liveness.click();
            await liveness.click();
          }
          expectPointsNear((await readNodeFlowPositions(desktopPage, trackedIds))[nodeA], manualPos[nodeA], 4, "after liveness toggle");
          expectCameraNear(await readViewportTransform(desktopPage), manualCam, "after liveness toggle");

          // Shell left-panel and detail-panel open/close/resize preserve manual layout and camera.
          await testId(desktopPage, "request-toggle").click();
          await expectRendered(testId(desktopPage, "left-panel"));
          await testId(desktopPage, "left-panel-close").click();
          await expectGone(testId(desktopPage, "left-panel"));
          await testId(desktopPage, "detail-toggle").click();
          await expectRendered(testId(desktopPage, "detail-panel"));
          await testId(desktopPage, "detail-close").click();
          await expectGone(testId(desktopPage, "detail-panel"));
          await desktopPage.setViewportSize({ width: 1440, height: 900 });
          await desktopPage.setViewportSize({ width: 1920, height: 1080 });
          expectPointsNear((await readNodeFlowPositions(desktopPage, trackedIds))[nodeA], manualPos[nodeA], 4, "after panel/desktop resize");
          expectCameraNear(await readViewportTransform(desktopPage), manualCam, "after panel/desktop resize");

          // Reset boundary 1: graph-fit resets camera to automatic fit.
          await testId(desktopPage, "graph-fit").click();
          await eventually(async () => {
            const cam = await readViewportTransform(desktopPage);
            return Math.abs(cam.scale - autoCam.scale) <= 0.04;
          }, Boolean, "expected graph-fit to reset camera scale to automatic fit");

          // Reset boundary 2: vision toggle resets manual layout for the key.
          await establishManualState(autoPos, autoCam);
          await ensureVision(desktopPage, "trail");
          await ensureVision(desktopPage, "panorama");
          await expectRendered(testId(desktopPage, `graph-node-${nodeA}`));
          expectPointsNear((await readNodeFlowPositions(desktopPage, trackedIds))[nodeA], autoPos[nodeA], 4, "after vision toggle");

          // Reset boundary 3: different windowId starts with fresh automatic layout.
          await establishManualState(autoPos, autoCam);
          const secondCtx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
          const secondPage = await secondCtx.newPage();
          secondPage.setDefaultTimeout(15000);
          try {
            await secondPage.goto(baseUrl);
            await resetFilters(secondPage, port);
            await ensureVision(secondPage, "panorama");
            await expectRendered(testId(secondPage, `graph-node-${nodeA}`));
            expectPointsNear((await readNodeFlowPositions(secondPage, trackedIds))[nodeA], autoPos[nodeA], 4, "different windowId");
            expectCameraNear(await readViewportTransform(secondPage), autoCam, "different windowId");
          } finally {
            await secondCtx.close();
          }

          // Reset boundary 4: page reload resets manual layout and camera.
          await desktopPage.reload();
          await ensureVision(desktopPage, "panorama");
          await expectRendered(testId(desktopPage, `graph-node-${nodeA}`));
          expectPointsNear((await readNodeFlowPositions(desktopPage, trackedIds))[nodeA], autoPos[nodeA], 4, "after reload");
          expectCameraNear(await readViewportTransform(desktopPage), autoCam, "after reload");

          // Reset boundary 5: exiting via graph-back to list and returning resets layout.
          await establishManualState(autoPos, autoCam);
          await closeDesktopPanelsIfOpen(desktopPage);
          await testId(desktopPage, "graph-back").click();
          await expectRendered(testId(desktopPage, "item-list"));
          await testId(desktopPage, "tab-graph").click();
          await ensureVision(desktopPage, "panorama");
          await expectRendered(testId(desktopPage, `graph-node-${nodeA}`));
          expectPointsNear((await readNodeFlowPositions(desktopPage, trackedIds))[nodeA], autoPos[nodeA], 4, "after graph-back to list");
          expectCameraNear(await readViewportTransform(desktopPage), autoCam, "after graph-back to list");

          // Reset boundary 6: crossing 1920 -> 760 and returning resets layout.
          await establishManualState(autoPos, autoCam);
          await desktopPage.setViewportSize({ width: 760, height: 844 });
          await expectRendered(testId(desktopPage, "graph-mobile-groups"));
          await desktopPage.setViewportSize({ width: 1920, height: 1080 });
          await expectRendered(testId(desktopPage, "graph-canvas"));
          await ensureVision(desktopPage, "panorama");
          await expectRendered(testId(desktopPage, `graph-node-${nodeA}`));
          expectPointsNear((await readNodeFlowPositions(desktopPage, trackedIds))[nodeA], autoPos[nodeA], 4, "after crossing 1920->760->1920");
          expectCameraNear(await readViewportTransform(desktopPage), autoCam, "after crossing 1920->760->1920");
        } finally {
          await ctx.close();
        }
      });
    },
  },
  {
    name: "Graph back navigates detail and list levels and open-in-config opens the record in list",
    run: async ({ page }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");

      const targetId = fixtureRecords.boardGraph["test-suite"];
      await withSeededPanel("panorama", async ({ baseUrl, port }) => {
        // Desktop: open node detail, bridge via open-in-config, then navigate back via graph-back.
        const desktopCtx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
        const desktopPage = await desktopCtx.newPage();
        desktopPage.setDefaultTimeout(15000);
        try {
          await desktopPage.goto(baseUrl);
          await resetFilters(desktopPage, port);
          await expectDesktopColdStartInGraph(desktopPage);
          await ensureVision(desktopPage, "panorama");

          await testId(desktopPage, `graph-node-${targetId}`).click();
          await expectRendered(testId(desktopPage, "detail-panel").getByTestId("graph-detail"));

          await testId(desktopPage, "open-in-config").click();
          await expectRendered(testId(desktopPage, "item-list"));
          await expectRendered(testId(desktopPage, "detail-panel").getByTestId("item-detail"));
          await expectContains(testId(desktopPage, "item-detail"), targetId);

          await testId(desktopPage, "open-in-graph").click();
          await expectRendered(testId(desktopPage, "graph-canvas"));
          await expectRendered(testId(desktopPage, "detail-panel").getByTestId("graph-detail"));
          await testId(desktopPage, "graph-back").click();
          await expectGone(testId(desktopPage, "graph-detail"));
          await testId(desktopPage, "graph-back").click();
          await expectRendered(testId(desktopPage, "item-list"));
        } finally {
          await desktopCtx.close();
        }

        // Phone: group list -> node detail sheet -> close sheet -> graph-back levels down to list.
        await withSeededPanel("approved-list", async ({ baseUrl: phoneBaseUrl, port: phonePort }) => {
          const phoneCtx = await browser.newContext({ viewport: { width: 390, height: 844 } });
          const phonePage = await phoneCtx.newPage();
          phonePage.setDefaultTimeout(15000);
          try {
            await phonePage.goto(phoneBaseUrl);
            await resetFilters(phonePage, phonePort);
            await expectPhoneColdStartInList(phonePage);

            await testId(phonePage, "tab-graph").click();
            await expectRendered(testId(phonePage, "graph-mobile-groups"));

            await testId(phonePage, "graph-group-check").click();
            const phoneNode = testId(phonePage, `graph-node-${targetId}`);
            await expectRendered(phoneNode);
            await phoneNode.click();
            await expectRendered(testId(phonePage, "phone-sheet").getByTestId("graph-detail"));

            await testId(phonePage, "detail-close").click();
            await expectGone(testId(phonePage, "graph-detail"));
            await expectGone(testId(phonePage, "phone-sheet"));
            await expectRendered(phoneNode);

            await testId(phonePage, "graph-back").click();
            await expectRendered(testId(phonePage, "graph-group-check"));

            await testId(phonePage, "graph-back").click();
            await expectRendered(testId(phonePage, "item-list"));
          } finally {
            await phoneCtx.close();
          }
        });
      });
    },
  },
  {
    name: "Desktop opens in graph with panels closed independently of saved rightTab, while phone opens in list",
    run: async ({ page }: Context) => {
      const browser = page.context().browser();
      assert.ok(browser, "expected browser instance");

      const targetId = fixtureRecords.boardGraph["test-suite"];
      await withSeededPanel("panorama", async ({ baseUrl, port }) => {
        const desktopCtx = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
        const desktopPage = await desktopCtx.newPage();
        desktopPage.setDefaultTimeout(15000);
        try {
          await desktopPage.addInitScript(() => {
            window.localStorage.setItem("omhl.panel.rightTab", "timeline");
          });
          await desktopPage.goto(baseUrl);
          await resetFilters(desktopPage, port);
          await expectDesktopColdStartInGraph(desktopPage);

          await desktopPage.reload();
          await expectDesktopColdStartInGraph(desktopPage);

          // Explicit node selection opens graph-detail regardless of saved omhl.panel.rightTab.
          await ensureVision(desktopPage, "panorama");
          await testId(desktopPage, `graph-node-${targetId}`).click();
          await expectRendered(testId(desktopPage, "detail-panel").getByTestId("graph-detail"));

          // Returning to List preserves the saved rightTab preference for item-detail.
          await testId(desktopPage, "tab-list").click();
          await expectRendered(testId(desktopPage, "item-list"));
          await row(desktopPage, targetId).click();
          await expectRendered(testId(desktopPage, "detail-panel").getByTestId("item-detail"));
          const savedRightTab = await desktopPage.evaluate(() =>
            window.localStorage.getItem("omhl.panel.rightTab"),
          );
          assert.equal(savedRightTab, "timeline", "expected omhl.panel.rightTab to remain available in List");
        } finally {
          await desktopCtx.close();
        }

        // Phone cold start and reload open in List with no sheet.
        await withSeededPanel("approved-list", async ({ baseUrl: phoneBaseUrl, port: phonePort }) => {
          const phoneCtx = await browser.newContext({ viewport: { width: 390, height: 844 } });
          const phonePage = await phoneCtx.newPage();
          phonePage.setDefaultTimeout(15000);
          try {
            await phonePage.goto(phoneBaseUrl);
            await resetFilters(phonePage, phonePort);
            await expectPhoneColdStartInList(phonePage);

            await phonePage.reload();
            await expectPhoneColdStartInList(phonePage);

            await testId(phonePage, "tab-graph").click();
            await expectRendered(testId(phonePage, "graph-mobile-groups"));
            await testId(phonePage, "graph-group-check").click();
            await testId(phonePage, `graph-node-${targetId}`).click();
            await expectRendered(testId(phonePage, "phone-sheet").getByTestId("graph-detail"));
            await testId(phonePage, "detail-close").click();
            await expectGone(testId(phonePage, "phone-sheet"));
          } finally {
            await phoneCtx.close();
          }
        });
      });
    },
  },
];
