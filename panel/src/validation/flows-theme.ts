import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import * as esbuild from "esbuild";
import type { Browser, BrowserContext, Page } from "playwright";
import { PANEL_DIR } from "../../tests/helpers/paths.ts";
import { eventually, type Context, type FlowDef } from "./run-browser.ts";

type ThemeName = "dark" | "light";

type ThemeMutation = {
  oldValue: string | null;
  newValue: string | null;
};

type FontManifestEntry = {
  family: string;
  weight: number;
  subsets: string[];
};

const THEME_STORAGE_KEY = "omhl.panel.theme";
const PORTUGUESE_GLYPHS = "áéíóúãõç";

const POC_COLOR_TOKENS = [
  "--bg",
  "--surface",
  "--surface-2",
  "--surface-3",
  "--line",
  "--line-strong",
  "--text",
  "--text-2",
  "--text-3",
  "--accent",
  "--accent-soft",
  "--accent-text",
  "--ok",
  "--ok-soft",
  "--warn",
  "--warn-soft",
  "--bad",
  "--bad-soft",
  "--info",
  "--info-soft",
  "--violet",
  "--violet-soft",
  "--muted-soft",
  "--hl",
  "--hl-soft",
] as const;

const BOARD_TOKENS = [
  "--bg-recessed",
  "--bg-canvas",
  "--surf-panel",
  "--surf-card",
  "--surf-hover",
  "--surf-active",
  "--focus-ring",
] as const;

const TYPOGRAPHY_TOKENS = ["--display", "--sans", "--mono"] as const;

const MOTION_TOKENS_MS: Record<string, number> = {
  "--motion-press": 80,
  "--motion-hover": 120,
  "--motion-tab": 180,
  "--motion-panel-in": 180,
  "--motion-panel-out": 160,
  "--motion-zoom": 260,
};

function parseCssTimeMs(value: string): number {
  const trimmed = value.trim();
  if (trimmed.endsWith("ms")) {
    const ms = Number.parseFloat(trimmed.slice(0, -2));
    assert.ok(Number.isFinite(ms), `invalid ms duration: ${value}`);
    return ms;
  }
  if (trimmed.endsWith("s")) {
    const s = Number.parseFloat(trimmed.slice(0, -1));
    assert.ok(Number.isFinite(s), `invalid s duration: ${value}`);
    return Math.round(s * 1000);
  }
  assert.fail(`expected CSS time value in ms or s, got "${value}"`);
}

const GRAPH_TOKENS: Record<string, { dark: string; light: string }> = {
  "--graph-node-work-item": { dark: "#3B9BD4", light: "#2475A5" },
  "--graph-node-premise": { dark: "#5CC7A8", light: "#2A7C64" },
  "--graph-node-decision": { dark: "#9B8CE6", light: "#6F5ADB" },
  "--graph-node-gap": { dark: "#E0A54A", light: "#95651A" },
  "--graph-node-divergence": { dark: "#E57A6B", light: "#CC3824" },
  "--graph-node-pull-request": { dark: "#7FCB6A", light: "#3D7C2B" },
  "--graph-node-harness-adjustment": { dark: "#D98ACB", light: "#B73BA1" },
  "--graph-node-guideline": { dark: "#5FC0D6", light: "#24788C" },
  "--graph-node-check": { dark: "#C9B458", light: "#7E6E29" },
  "--graph-node-native": { dark: "#A7B3BD", light: "#5F717F" },
  "--graph-node-workflow": { dark: "#E39A5C", light: "#A65B1C" },
  "--graph-edge": { dark: "#6F8794", light: "#4E6370" },
  "--graph-grid": { dark: "#2C4552", light: "#D8CEBF" },
};

const EXPECTED_FONT_MANIFEST: FontManifestEntry[] = [
  { family: "Inter", weight: 400, subsets: ["latin", "latin-ext"] },
  { family: "Inter", weight: 500, subsets: ["latin", "latin-ext"] },
  { family: "Inter", weight: 600, subsets: ["latin", "latin-ext"] },
  { family: "Space Grotesk", weight: 600, subsets: ["latin", "latin-ext"] },
  { family: "JetBrains Mono", weight: 400, subsets: ["latin", "latin-ext"] },
  { family: "JetBrains Mono", weight: 500, subsets: ["latin", "latin-ext"] },
  { family: "JetBrains Mono", weight: 600, subsets: ["latin", "latin-ext"] },
];

const LICENSE_FILES = ["Inter-OFL.txt", "SpaceGrotesk-OFL.txt", "JetBrainsMono-OFL.txt"] as const;

function getBrowser(page: Page): Browser {
  const browser = page.context().browser();
  assert.ok(browser, "expected Playwright browser instance");
  return browser;
}

async function bundleThemeModule(): Promise<string> {
  const themePath = path.join(PANEL_DIR, "web", "src", "theme.ts");
  assert.ok(fs.existsSync(themePath), `missing production theme module at ${themePath}`);
  const result = await esbuild.build({
    entryPoints: [themePath],
    bundle: true,
    write: false,
    format: "iife",
    globalName: "__omhlTheme",
    loader: {
      ".css": "empty",
      ".woff2": "empty",
      ".woff": "empty",
      ".ttf": "empty",
      ".svg": "empty",
    },
  });
  const code = result.outputFiles[0]?.text;
  assert.ok(code && code.length > 0, "expected esbuild output for web/src/theme.ts");
  return code;
}

async function instrumentFirstPaint(ctx: BrowserContext): Promise<void> {
  await ctx.addInitScript(() => {
    const win = window as unknown as {
      __themeMutations: Array<{ oldValue: string | null; newValue: string | null }>;
      __firstPaintTheme: string | null;
    };
    win.__themeMutations = [];
    win.__firstPaintTheme = null;

    const observer = new MutationObserver((records) => {
      for (const record of records) {
        if (record.target === document.documentElement && record.attributeName === "data-theme") {
          win.__themeMutations.push({
            oldValue: record.oldValue,
            newValue: document.documentElement.getAttribute("data-theme"),
          });
        }
      }
    });
    observer.observe(document, {
      attributes: true,
      attributeFilter: ["data-theme"],
      attributeOldValue: true,
      subtree: true,
    });

    requestAnimationFrame(() => {
      win.__firstPaintTheme = document.documentElement?.getAttribute("data-theme") ?? null;
    });
  });
}

async function verifyBootstrapWithDelayedModule(options: {
  page: Page;
  baseUrl: string;
  expectedTheme: ThemeName;
  storageValue?: string;
  throwOnRead?: boolean;
  reloadAfterSeed?: boolean;
}): Promise<void> {
  const browser = getBrowser(options.page);
  const ctx = await browser.newContext({ colorScheme: "light" });

  try {
    await instrumentFirstPaint(ctx);

    if (options.throwOnRead) {
      await ctx.addInitScript(() => {
        Storage.prototype.getItem = () => {
          throw new Error("storage read blocked");
        };
      });
    }

    const p = await ctx.newPage();

    if (options.reloadAfterSeed && options.storageValue !== undefined) {
      await p.goto(options.baseUrl, { waitUntil: "domcontentloaded" });
      await p.evaluate(
        ([key, val]) => {
          window.localStorage.setItem(key, val);
        },
        [THEME_STORAGE_KEY, options.storageValue],
      );
    }

    let moduleRequested = false;
    let releaseModule: () => void = () => {};
    const moduleGate = new Promise<void>((resolve) => {
      releaseModule = resolve;
    });

    await ctx.route("**/assets/*.js", async (route) => {
      moduleRequested = true;
      await moduleGate;
      await route.continue();
    });

    const navigation = options.reloadAfterSeed
      ? p.reload({ waitUntil: "load" })
      : p.goto(options.baseUrl, { waitUntil: "load" });

    await eventually(
      async () => moduleRequested,
      Boolean,
      "expected module script request while testing pre-paint bootstrap",
    );

    const themeBeforeModule = await eventually(
      () => p.evaluate(() => document.documentElement?.getAttribute("data-theme") ?? null),
      (val) => val !== null,
      `expected html[data-theme] before module loads (expected ${options.expectedTheme})`,
    );
    assert.equal(themeBeforeModule, options.expectedTheme);

    const firstPaintTheme = await eventually(
      () => p.evaluate(() => (window as unknown as { __firstPaintTheme: string | null }).__firstPaintTheme),
      (val) => val !== null,
      "expected first-paint rAF to observe html[data-theme] while module load was delayed",
    );
    assert.equal(firstPaintTheme, options.expectedTheme);

    releaseModule();
    await navigation;

    const { finalTheme, mutations } = await p.evaluate(() => {
      const win = window as unknown as { __themeMutations: ThemeMutation[] };
      return {
        finalTheme: document.documentElement.getAttribute("data-theme"),
        mutations: win.__themeMutations,
      };
    });

    assert.equal(finalTheme, options.expectedTheme);
    for (const m of mutations) {
      assert.equal(
        m.newValue,
        options.expectedTheme,
        `unexpected intermediate theme mutation: ${JSON.stringify(m)}`,
      );
    }
  } finally {
    await ctx.close();
  }
}

async function readDeclaredTokens(page: Page): Promise<Record<string, string>> {
  const tokenNames = [
    ...POC_COLOR_TOKENS,
    ...BOARD_TOKENS,
    ...TYPOGRAPHY_TOKENS,
    ...Object.keys(MOTION_TOKENS_MS),
    ...Object.keys(GRAPH_TOKENS),
  ];

  return page.evaluate((names) => {
    const style = getComputedStyle(document.documentElement);
    const out: Record<string, string> = {};
    for (const name of names) {
      out[name] = style.getPropertyValue(name).trim();
    }
    return out;
  }, tokenNames);
}

export const flowsTheme: FlowDef[] = [
  {
    name: "Theme preference applies before first paint",
    run: async ({ page, baseUrl }: Context) => {
      await verifyBootstrapWithDelayedModule({
        page,
        baseUrl,
        expectedTheme: "dark",
      });

      await verifyBootstrapWithDelayedModule({
        page,
        baseUrl,
        expectedTheme: "dark",
        storageValue: "sepia",
        reloadAfterSeed: true,
      });

      await verifyBootstrapWithDelayedModule({
        page,
        baseUrl,
        expectedTheme: "dark",
        throwOnRead: true,
      });

      await verifyBootstrapWithDelayedModule({
        page,
        baseUrl,
        expectedTheme: "light",
        storageValue: "light",
        reloadAfterSeed: true,
      });

      const themeBundle = await bundleThemeModule();
      const browser = getBrowser(page);

      const memoryCtx = await browser.newContext({ colorScheme: "light" });
      try {
        await memoryCtx.addInitScript(() => {
          Storage.prototype.getItem = () => {
            throw new Error("storage read blocked");
          };
          Storage.prototype.setItem = () => {
            throw new Error("storage write blocked");
          };
        });
        const p = await memoryCtx.newPage();
        await p.goto(baseUrl, { waitUntil: "domcontentloaded" });
        await p.addScriptTag({ content: themeBundle });

        const firstFlip = await p.evaluate(() => {
          const api = (window as unknown as { __omhlTheme: { toggleTheme: () => string } }).__omhlTheme;
          return {
            returned: api.toggleTheme(),
            attr: document.documentElement.getAttribute("data-theme"),
          };
        });
        assert.deepEqual(firstFlip, { returned: "light", attr: "light" });

        const secondFlip = await p.evaluate(() => {
          const api = (window as unknown as { __omhlTheme: { toggleTheme: () => string } }).__omhlTheme;
          return {
            returned: api.toggleTheme(),
            attr: document.documentElement.getAttribute("data-theme"),
          };
        });
        assert.deepEqual(secondFlip, { returned: "dark", attr: "dark" });
      } finally {
        await memoryCtx.close();
      }

      const persistCtx = await browser.newContext({ colorScheme: "light" });
      try {
        const p = await persistCtx.newPage();
        await p.goto(baseUrl, { waitUntil: "domcontentloaded" });
        await p.addScriptTag({ content: themeBundle });

        const toggled = await p.evaluate((key) => {
          const api = (window as unknown as { __omhlTheme: { toggleTheme: () => string } }).__omhlTheme;
          const returned = api.toggleTheme();
          return {
            returned,
            attr: document.documentElement.getAttribute("data-theme"),
            stored: window.localStorage.getItem(key),
          };
        }, THEME_STORAGE_KEY);
        assert.deepEqual(toggled, { returned: "light", attr: "light", stored: "light" });

        const secondVisit = await persistCtx.newPage();
        await secondVisit.goto(baseUrl, { waitUntil: "domcontentloaded" });
        const secondVisitTheme = await secondVisit.evaluate(() =>
          document.documentElement.getAttribute("data-theme"),
        );
        assert.equal(secondVisitTheme, "light");
      } finally {
        await persistCtx.close();
      }
    },
  },
  {
    name: "Theme defines both palettes and reduced motion",
    run: async ({ page, baseUrl }: Context) => {
      const browser = getBrowser(page);
      const ctx = await browser.newContext({ reducedMotion: "no-preference" });

      try {
        const p = await ctx.newPage();
        await p.goto(baseUrl, { waitUntil: "domcontentloaded" });

        await p.evaluate(() => document.documentElement.setAttribute("data-theme", "dark"));
        const darkTokens = await readDeclaredTokens(p);

        await p.evaluate(() => document.documentElement.setAttribute("data-theme", "light"));
        const lightTokens = await readDeclaredTokens(p);

        for (const [name, value] of Object.entries(darkTokens)) {
          assert.ok(value.length > 0, `dark theme token ${name} is empty`);
        }
        for (const [name, value] of Object.entries(lightTokens)) {
          assert.ok(value.length > 0, `light theme token ${name} is empty`);
        }

        assert.notEqual(darkTokens["--bg"], lightTokens["--bg"], "expected --bg to differ between themes");
        assert.notEqual(
          darkTokens["--surface"],
          lightTokens["--surface"],
          "expected --surface to differ between themes",
        );
        assert.notEqual(darkTokens["--text"], lightTokens["--text"], "expected --text to differ between themes");

        for (const [token, expected] of Object.entries(GRAPH_TOKENS)) {
          assert.equal(darkTokens[token].toUpperCase(), expected.dark.toUpperCase(), `dark ${token}`);
          assert.equal(lightTokens[token].toUpperCase(), expected.light.toUpperCase(), `light ${token}`);
        }

        assert.match(darkTokens["--display"], /Space Grotesk/i);
        assert.match(darkTokens["--display"], /sans-serif|system-ui/i);
        assert.match(darkTokens["--sans"], /Inter/i);
        assert.match(darkTokens["--sans"], /sans-serif|system-ui/i);
        assert.match(darkTokens["--mono"], /JetBrains Mono/i);
        assert.match(darkTokens["--mono"], /monospace/i);

        for (const [token, expectedMs] of Object.entries(MOTION_TOKENS_MS)) {
          assert.equal(parseCssTimeMs(darkTokens[token]), expectedMs, `dark ${token} (${darkTokens[token]})`);
          assert.equal(parseCssTimeMs(lightTokens[token]), expectedMs, `light ${token} (${lightTokens[token]})`);
        }

        await p.emulateMedia({ reducedMotion: "reduce" });
        const reducedTokens = await readDeclaredTokens(p);
        for (const token of Object.keys(MOTION_TOKENS_MS)) {
          assert.equal(parseCssTimeMs(reducedTokens[token]), 0, `reduced motion ${token} (${reducedTokens[token]})`);
        }
      } finally {
        await ctx.close();
      }
    },
  },
  {
    name: "Local fonts render without external requests",
    run: async ({ page, baseUrl }: Context) => {
      const themeModulePath = path.join(PANEL_DIR, "web", "src", "theme.ts");
      assert.ok(fs.existsSync(themeModulePath), `missing production theme module at ${themeModulePath}`);
      const themeModule = (await import(themeModulePath)) as { fontManifest?: FontManifestEntry[] };
      assert.ok(Array.isArray(themeModule.fontManifest), "expected export const fontManifest in web/src/theme.ts");
      assert.deepEqual(themeModule.fontManifest, EXPECTED_FONT_MANIFEST);

      const distDir = path.join(PANEL_DIR, "dist");
      const licensesDir = path.join(distDir, "licenses");
      for (const file of LICENSE_FILES) {
        const licensePath = path.join(licensesDir, file);
        assert.ok(fs.existsSync(licensePath), `missing license file ${licensePath}`);
        const content = fs.readFileSync(licensePath, "utf8");
        assert.match(content, /SIL OPEN FONT LICENSE/i, `expected OFL-1.1 text in ${file}`);
      }

      const assetsDir = path.join(distDir, "assets");
      const woff2Files = fs.existsSync(assetsDir)
        ? fs.readdirSync(assetsDir).filter((f) => f.endsWith(".woff2"))
        : [];
      assert.ok(woff2Files.length > 0, "expected bundled .woff2 files in dist/assets");

      for (const entry of EXPECTED_FONT_MANIFEST) {
        const slug = entry.family.toLowerCase().replaceAll(" ", "-");
        for (const subset of entry.subsets) {
          const match = woff2Files.find(
            (file) =>
              file.toLowerCase().includes(slug) &&
              file.includes(String(entry.weight)) &&
              file.toLowerCase().includes(subset),
          );
          assert.ok(match, `missing WOFF2 asset for ${entry.family} ${entry.weight} ${subset}`);
        }
      }

      const browser = getBrowser(page);
      const ctx = await browser.newContext();
      const baseOrigin = new URL(baseUrl).origin;
      const loggedRequests: string[] = [];
      const offOriginRequests: string[] = [];
      let fontTransferBytes = 0;
      let jsTransferBytes = 0;

      try {
        await ctx.route("**/*", async (route) => {
          const url = route.request().url();
          loggedRequests.push(url);
          if (!url.startsWith("data:") && !url.startsWith("blob:") && new URL(url).origin !== baseOrigin) {
            offOriginRequests.push(url);
            await route.abort();
            return;
          }
          await route.continue();
        });

        const p = await ctx.newPage();
        p.on("response", async (response) => {
          const url = response.url();
          if (url.endsWith(".woff2")) {
            const body = await response.body().catch(() => Buffer.alloc(0));
            fontTransferBytes += body.byteLength;
          } else if (url.includes("/assets/") && url.endsWith(".js")) {
            const body = await response.body().catch(() => Buffer.alloc(0));
            jsTransferBytes += body.byteLength;
          }
        });

        await p.goto(baseUrl, { waitUntil: "networkidle" });

        for (const file of LICENSE_FILES) {
          const res = await p.request.get(`${baseUrl}/licenses/${file}`);
          assert.equal(res.status(), 200, `expected HTTP 200 for /licenses/${file}`);
        }

        const fontAudit = await p.evaluate(
          async ({ manifest, glyphs }) => {
            await Promise.all(
              manifest.map((entry) => document.fonts.load(`${entry.weight} 16px "${entry.family}"`, glyphs)),
            );
            await document.fonts.ready;

            const loadedFaces = Array.from(document.fonts)
              .filter((face) => face.status === "loaded")
              .map((face) => ({
                family: face.family.replaceAll('"', ""),
                weight: face.weight,
                unicodeRange: face.unicodeRange,
              }));

            const missingChecks: string[] = [];
            for (const entry of manifest) {
              const okAscii = document.fonts.check(`${entry.weight} 16px "${entry.family}"`, "Abc123");
              const okGlyphs = document.fonts.check(`${entry.weight} 16px "${entry.family}"`, glyphs);
              if (!okAscii || !okGlyphs) {
                missingChecks.push(`${entry.family}@${entry.weight}`);
              }
            }

            return { loadedFaces, missingChecks };
          },
          { manifest: EXPECTED_FONT_MANIFEST, glyphs: PORTUGUESE_GLYPHS },
        );

        assert.deepEqual(offOriginRequests, [], `off-origin requests attempted: ${offOriginRequests.join(", ")}`);
        assert.deepEqual(
          fontAudit.missingChecks,
          [],
          `fonts failed check for ${PORTUGUESE_GLYPHS}: ${fontAudit.missingChecks.join(", ")}`,
        );
        assert.ok(fontTransferBytes > 0, "expected non-zero WOFF2 font transfer");
        assert.ok(jsTransferBytes > 0, "expected non-zero JS transfer");
        assert.ok(loggedRequests.length > 0, "expected logged local requests");

        console.log(
          `[fonts] woff2=${woff2Files.length} loadedFaces=${fontAudit.loadedFaces.length} fontBytes=${fontTransferBytes} jsBytes=${jsTransferBytes}`,
        );
      } finally {
        await ctx.close();
      }
    },
  },
];
