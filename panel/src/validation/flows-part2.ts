import assert from "node:assert/strict";
import {
  eventually,
  expectContains,
  expectRendered,
  expectText,
  resetFilters,
  row,
  testId,
  type Context,
  type FlowDef,
} from "./run-browser.ts";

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
        await expectText(testId(desktopPage, "tab-graph"), "Grafo");

        await testId(desktopPage, "tab-graph").click();

        await expectRendered(testId(desktopPage, "graph-legend"));
        await expectRendered(testId(desktopPage, "graph-filter-liveness"));
        await expectRendered(testId(desktopPage, "graph-vision-toggle"));
        await expectRendered(testId(desktopPage, "graph-canvas"));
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
      await expectRendered(testId(page, "item-list"));

      await row(page, "guidelines.arch-rule").click();
      await expectRendered(testId(page, "item-detail"));
      await expectText(testId(page, "open-in-graph"), "Ver no grafo");

      await testId(page, "open-in-graph").click();
      await expectRendered(testId(page, "graph-canvas"));
      await expectRendered(testId(page, "graph-detail"));
      await expectContains(testId(page, "graph-detail"), "guidelines.arch-rule");
      await expectText(testId(page, "open-in-config"), "Abrir na configuração");

      await testId(page, "open-in-config").click();
      await expectRendered(testId(page, "item-list"));
      await expectRendered(testId(page, "item-detail"));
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
        await testId(phonePage, "tab-graph").click();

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
];
