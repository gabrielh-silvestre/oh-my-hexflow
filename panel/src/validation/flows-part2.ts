import assert from "node:assert/strict";
import { cachedProfiles, copyProfile, removeProfile } from "../../fixtures/builder.ts";
import { runOmhl } from "../../fixtures/omhl.ts";
import { freePort, isolatedEnv, panelArgs, startPanel } from "../../tests/helpers/panel.ts";
import {
  eventually,
  expectContains,
  expectGone,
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

        // Open revision history for the first record row.
        await recordRows.first().click();
        await expectRendered(testId(phonePage, "graph-detail"));
        await expectContains(testId(phonePage, "graph-detail"), "Histórico de revisões");

        // graph-back 1: revision detail -> open group's record list.
        await testId(phonePage, "graph-back").click();
        await expectGone(testId(phonePage, "graph-detail"));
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
];
