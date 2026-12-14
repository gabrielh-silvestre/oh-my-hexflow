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

const BOARD_TOKEN_VALUES: Record<string, { dark: string; light: string }> = {
  "--bg-recessed": { dark: "#121F26", light: "#EFEAE1" },
  "--bg-canvas": { dark: "#1A2A33", light: "#F7F4EF" },
  "--surf-panel": { dark: "#1D303B", light: "#FCFAF6" },
  "--surf-card": { dark: "#223845", light: "#FFFFFF" },
  "--surf-hover": { dark: "#254354", light: "#F2EAE0" },
  "--surf-active": { dark: "#19465E", light: "#EFE3D3" },
  "--focus-ring": { dark: "#5FB8E6", light: "#01679D" },
};

const TYPOGRAPHY_TOKENS = ["--display", "--sans", "--mono"] as const;

function normalizeFontStack(value: string): string {
  return value
    .replaceAll('"', "")
    .replaceAll("'", "")
    .split(",")
    .map((part) => part.trim().toLowerCase())
    .filter(Boolean)
    .join(", ");
}

function assertTypographyStacks(tokens: Record<string, string>, label: string): void {
  const mono = normalizeFontStack(tokens["--mono"] ?? "");
  assert.equal(
    mono,
    "jetbrains mono, ui-monospace, sf mono, menlo, consolas, monospace",
    `${label} --mono fallback stack`,
  );

  const sans = normalizeFontStack(tokens["--sans"] ?? "");
  assert.equal(
    sans,
    "inter, ui-sans-serif, system-ui, -apple-system, segoe ui, roboto, sans-serif",
    `${label} --sans fallback stack`,
  );

  const display = normalizeFontStack(tokens["--display"] ?? "");
  assert.ok(
    display === "space grotesk, var(--sans)" ||
      display === `space grotesk, ${sans}`,
    `${label} --display fallback stack: got "${tokens["--display"]}"`,
  );
}

const MOTION_TOKENS_MS: Record<string, number> = {
  "--motion-press": 80,
  "--motion-hover": 120,
  "--motion-tab": 180,
  "--motion-panel-in": 180,
  "--motion-panel-out": 160,
  "--motion-zoom": 260,
};

function normalizeHexColor(value: string): string {
  const upper = value.trim().toUpperCase();
  const shortMatch = /^#([0-9A-F])([0-9A-F])([0-9A-F])$/.exec(upper);
  if (shortMatch) {
    return `#${shortMatch[1]}${shortMatch[1]}${shortMatch[2]}${shortMatch[2]}${shortMatch[3]}${shortMatch[3]}`;
  }
  return upper;
}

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
      __themeMutations: Array<{ oldValue: string | null }>;
      __firstPaintTheme: string | null;
    };
    win.__themeMutations = [];
    win.__firstPaintTheme = null;

    const observer = new MutationObserver((records) => {
      for (const record of records) {
        if (record.target === document.documentElement && record.attributeName === "data-theme") {
          win.__themeMutations.push({
            oldValue: record.oldValue,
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
    if (mutations.length > 0) {
      assert.ok(
        mutations[0].oldValue === null || mutations[0].oldValue === options.expectedTheme,
        `unexpected initial data-theme before first mutation: ${JSON.stringify(mutations)}`,
      );
    }
    const sequence = [...mutations.slice(1).map((m) => m.oldValue), finalTheme];
    for (const value of sequence) {
      assert.equal(
        value,
        options.expectedTheme,
        `unexpected intermediate data-theme in sequence ${JSON.stringify(sequence)} (mutations=${JSON.stringify(mutations)})`,
      );
    }
  } finally {
    await ctx.close();
  }
}

async function readDeclaredTokens(page: Page): Promise<Record<string, string>> {
  const tokenNames = [
    ...POC_COLOR_TOKENS,
    ...Object.keys(BOARD_TOKEN_VALUES),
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

type ThemeSheetDeclarations = {
  dark: Record<string, string>;
  light: Record<string, string>;
  reducedMotionDark: Record<string, string>;
  reducedMotionLight: Record<string, string>;
};

async function readThemeCssomDeclarations(page: Page): Promise<ThemeSheetDeclarations> {
  const tokenNames = [
    ...POC_COLOR_TOKENS,
    ...Object.keys(BOARD_TOKEN_VALUES),
    ...TYPOGRAPHY_TOKENS,
    ...Object.keys(MOTION_TOKENS_MS),
    ...Object.keys(GRAPH_TOKENS),
  ];

  return page.evaluate((names) => {
    const prevTheme = document.documentElement.getAttribute("data-theme");
    const themeRuleList: Array<{ selectorText: string; mediaText: string | null; props: Record<string, string> }> = [];

    const queue: Array<{ rules: CSSRuleList; mediaText: string | null; isDedicatedThemeSheet: boolean }> = [];
    for (const sheet of Array.from(document.styleSheets)) {
      const href = sheet.href || "";
      queue.push({
        rules: sheet.cssRules,
        mediaText: null,
        isDedicatedThemeSheet: href.includes("theme.css"),
      });
    }

    while (queue.length > 0) {
      const current = queue.shift()!;
      for (const rule of Array.from(current.rules)) {
        if (rule instanceof CSSImportRule && rule.styleSheet) {
          const href = rule.href || "";
          queue.push({
            rules: rule.styleSheet.cssRules,
            mediaText: current.mediaText,
            isDedicatedThemeSheet: current.isDedicatedThemeSheet || href.includes("theme.css"),
          });
          continue;
        }
        if (rule instanceof CSSMediaRule) {
          queue.push({
            rules: rule.cssRules,
            mediaText: rule.conditionText || rule.media.mediaText,
            isDedicatedThemeSheet: current.isDedicatedThemeSheet,
          });
          continue;
        }
        if (rule instanceof CSSStyleRule) {
          if (!current.isDedicatedThemeSheet) {
            const sel = rule.selectorText.trim();
            const hasLegacyMarker =
              rule.style.getPropertyValue("--r").trim() !== "" ||
              rule.style.getPropertyValue("--shadow").trim() !== "";
            const hasThemeOnlyMarker =
              rule.style.getPropertyValue("--bg-recessed").trim() !== "" ||
              rule.style.getPropertyValue("--motion-press").trim() !== "" ||
              rule.style.getPropertyValue("--graph-node-work-item").trim() !== "";
            if (sel === "*" || (hasLegacyMarker && !hasThemeOnlyMarker)) {
              break;
            }
          }
          const props: Record<string, string> = {};
          for (const name of names) {
            const val = rule.style.getPropertyValue(name).trim();
            if (val) {
              props[name] = val;
            }
          }
          if (Object.keys(props).length > 0) {
            themeRuleList.push({
              selectorText: rule.selectorText,
              mediaText: current.mediaText,
              props,
            });
          }
        }
      }
    }

    const dark: Record<string, string> = {};
    const light: Record<string, string> = {};
    const reducedMotionDark: Record<string, string> = {};
    const reducedMotionLight: Record<string, string> = {};

    for (const [theme, normalOut, reducedOut] of [
      ["dark", dark, reducedMotionDark],
      ["light", light, reducedMotionLight],
    ] as const) {
      document.documentElement.setAttribute("data-theme", theme);
      for (const entry of themeRuleList) {
        if (!document.documentElement.matches(entry.selectorText)) continue;
        const isReduced = Boolean(entry.mediaText && entry.mediaText.includes("prefers-reduced-motion"));
        Object.assign(isReduced ? reducedOut : normalOut, entry.props);
      }
    }

    if (prevTheme === null) {
      document.documentElement.removeAttribute("data-theme");
    } else {
      document.documentElement.setAttribute("data-theme", prevTheme);
    }

    return { dark, light, reducedMotionDark, reducedMotionLight };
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

        const cssom = await readThemeCssomDeclarations(p);

        for (const token of POC_COLOR_TOKENS) {
          assert.ok(cssom.dark[token] && cssom.dark[token].length > 0, `theme.css missing dark ${token}`);
          assert.ok(cssom.light[token] && cssom.light[token].length > 0, `theme.css missing light ${token}`);
        }

        assert.notEqual(cssom.dark["--bg"], cssom.light["--bg"], "expected theme.css --bg to differ between themes");
        assert.notEqual(
          cssom.dark["--surface"],
          cssom.light["--surface"],
          "expected theme.css --surface to differ between themes",
        );
        assert.notEqual(cssom.dark["--text"], cssom.light["--text"], "expected theme.css --text to differ between themes");

        for (const [token, expected] of Object.entries(BOARD_TOKEN_VALUES)) {
          assert.equal(
            normalizeHexColor(cssom.dark[token] ?? ""),
            normalizeHexColor(expected.dark),
            `theme.css dark ${token}`,
          );
          assert.equal(
            normalizeHexColor(cssom.light[token] ?? ""),
            normalizeHexColor(expected.light),
            `theme.css light ${token}`,
          );
        }

        for (const [token, expected] of Object.entries(GRAPH_TOKENS)) {
          assert.equal(
            normalizeHexColor(cssom.dark[token] ?? ""),
            normalizeHexColor(expected.dark),
            `theme.css dark ${token}`,
          );
          assert.equal(
            normalizeHexColor(cssom.light[token] ?? ""),
            normalizeHexColor(expected.light),
            `theme.css light ${token}`,
          );
        }

        assertTypographyStacks(cssom.dark, "theme.css dark");
        assertTypographyStacks(cssom.light, "theme.css light");

        for (const [token, expectedMs] of Object.entries(MOTION_TOKENS_MS)) {
          assert.equal(parseCssTimeMs(cssom.dark[token] ?? ""), expectedMs, `theme.css dark ${token}`);
          assert.equal(parseCssTimeMs(cssom.light[token] ?? ""), expectedMs, `theme.css light ${token}`);
          assert.equal(
            parseCssTimeMs(cssom.reducedMotionDark[token] ?? ""),
            0,
            `theme.css reduced-motion dark ${token}`,
          );
          assert.equal(
            parseCssTimeMs(cssom.reducedMotionLight[token] ?? ""),
            0,
            `theme.css reduced-motion light ${token}`,
          );
        }

        await p.evaluate(() => document.documentElement.setAttribute("data-theme", "dark"));
        const darkComputed = await readDeclaredTokens(p);
        assertTypographyStacks(darkComputed, "computed dark");
        for (const [token, expected] of Object.entries(BOARD_TOKEN_VALUES)) {
          assert.equal(
            normalizeHexColor(darkComputed[token]),
            normalizeHexColor(expected.dark),
            `computed dark ${token}`,
          );
        }
        for (const [token, expected] of Object.entries(GRAPH_TOKENS)) {
          assert.equal(
            normalizeHexColor(darkComputed[token]),
            normalizeHexColor(expected.dark),
            `computed dark ${token}`,
          );
        }
        for (const [token, expectedMs] of Object.entries(MOTION_TOKENS_MS)) {
          assert.equal(parseCssTimeMs(darkComputed[token]), expectedMs, `computed dark ${token}`);
        }

        await p.evaluate(() => document.documentElement.setAttribute("data-theme", "light"));
        const lightComputed = await readDeclaredTokens(p);
        assertTypographyStacks(lightComputed, "computed light");
        for (const [token, expected] of Object.entries(BOARD_TOKEN_VALUES)) {
          assert.equal(
            normalizeHexColor(lightComputed[token]),
            normalizeHexColor(expected.light),
            `computed light ${token}`,
          );
        }
        for (const [token, expected] of Object.entries(GRAPH_TOKENS)) {
          assert.equal(
            normalizeHexColor(lightComputed[token]),
            normalizeHexColor(expected.light),
            `computed light ${token}`,
          );
        }
        for (const [token, expectedMs] of Object.entries(MOTION_TOKENS_MS)) {
          assert.equal(parseCssTimeMs(lightComputed[token]), expectedMs, `computed light ${token}`);
        }

        await p.emulateMedia({ reducedMotion: "reduce" });
        for (const theme of ["dark", "light"] as const) {
          await p.evaluate((t) => document.documentElement.setAttribute("data-theme", t), theme);
          const reducedTokens = await readDeclaredTokens(p);
          for (const token of Object.keys(MOTION_TOKENS_MS)) {
            assert.equal(
              parseCssTimeMs(reducedTokens[token]),
              0,
              `computed reduced motion ${theme} ${token} (${reducedTokens[token]})`,
            );
          }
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

      const matchedWoff2Files = new Set<string>();
      for (const entry of EXPECTED_FONT_MANIFEST) {
        const slug = entry.family.toLowerCase().replaceAll(" ", "-");
        for (const subset of entry.subsets) {
          const escapedSlug = slug.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
          const escapedSubset = subset.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
          const pattern = new RegExp(`^${escapedSlug}-${escapedSubset}-${entry.weight}-normal-.*\\.woff2$`, "i");
          const matches = woff2Files.filter((file) => pattern.test(file));
          assert.equal(
            matches.length,
            1,
            `expected exactly 1 WOFF2 asset for ${entry.family} ${entry.weight} ${subset}, got ${JSON.stringify(matches)}`,
          );
          matchedWoff2Files.add(matches[0]);
        }
      }
      assert.equal(
        woff2Files.length,
        matchedWoff2Files.size,
        `expected only approved WOFF2 assets (${matchedWoff2Files.size}), found ${woff2Files.length}: ${JSON.stringify(woff2Files)}`,
      );

      const browser = getBrowser(page);
      const ctx = await browser.newContext();
      const baseOrigin = new URL(baseUrl).origin;
      const loggedRequests: string[] = [];
      const offOriginRequests: string[] = [];
      const pendingSizeReads: Array<Promise<void>> = [];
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
        p.on("response", (response) => {
          const url = response.url();
          const isWoff2 = url.endsWith(".woff2");
          const isJs = url.includes("/assets/") && url.endsWith(".js");
          if (!isWoff2 && !isJs) return;

          pendingSizeReads.push(
            (async () => {
              assert.ok(response.ok(), `expected HTTP 2xx for ${url}, got ${response.status()}`);
              await response.finished();
              const sizes = await response.request().sizes();
              const encodedBytes = sizes.responseBodySize;
              assert.ok(encodedBytes > 0, `expected positive encoded transfer bytes for ${url}, got ${encodedBytes}`);
              if (isWoff2) {
                fontTransferBytes += encodedBytes;
              } else {
                jsTransferBytes += encodedBytes;
              }
            })(),
          );
        });

        await p.goto(baseUrl, { waitUntil: "networkidle" });
        await Promise.all(pendingSizeReads);

        for (const file of LICENSE_FILES) {
          const res = await p.request.get(`${baseUrl}/licenses/${file}`);
          assert.equal(res.status(), 200, `expected HTTP 200 for /licenses/${file}`);
        }

        const fontAudit = await p.evaluate(
          async ({ manifest, glyphs }) => {
            const loadResults: Array<{
              family: string;
              weight: number;
              latinCount: number;
              latinExtCount: number;
              glyphsCount: number;
            }> = [];

            for (const entry of manifest) {
              const spec = `${entry.weight} 16px "${entry.family}"`;
              const latinFaces = await document.fonts.load(spec, "Abc123");
              const latinExtFaces = await document.fonts.load(spec, "ĀāĒēŁł");
              const glyphFaces = await document.fonts.load(spec, glyphs);
              const allFaces = [...latinFaces, ...latinExtFaces, ...glyphFaces];
              for (const face of allFaces) {
                if (face.status !== "loaded") {
                  throw new Error(`FontFace failed to load for ${entry.family} ${entry.weight}: ${face.status}`);
                }
              }
              loadResults.push({
                family: entry.family,
                weight: entry.weight,
                latinCount: latinFaces.length,
                latinExtCount: latinExtFaces.length,
                glyphsCount: glyphFaces.length,
              });
            }
            await document.fonts.ready;

            const container = document.createElement("div");
            container.setAttribute("data-testid", "theme-font-probe");
            container.style.position = "fixed";
            container.style.left = "0";
            container.style.top = "0";
            container.style.opacity = "0.01";
            container.style.pointerEvents = "none";

            const families = Array.from(new Set(manifest.map((m) => m.family)));
            for (const family of families) {
              const span = document.createElement("span");
              span.setAttribute("data-probe-family", family);
              span.style.fontFamily = `"${family}"`;
              span.style.fontWeight = String(manifest.find((m) => m.family === family)?.weight ?? 400);
              span.style.fontSize = "16px";
              span.textContent = glyphs;
              container.appendChild(span);
            }
            document.body.appendChild(container);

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

            return { loadResults, loadedFaces, missingChecks, families };
          },
          { manifest: EXPECTED_FONT_MANIFEST, glyphs: PORTUGUESE_GLYPHS },
        );

        for (const item of fontAudit.loadResults) {
          assert.ok(item.latinCount > 0, `FontFaceSet.load returned no latin face for ${item.family} ${item.weight}`);
          assert.ok(
            item.latinExtCount > 0,
            `FontFaceSet.load returned no latin-ext face for ${item.family} ${item.weight}`,
          );
          assert.ok(
            item.glyphsCount > 0,
            `FontFaceSet.load returned no Portuguese glyph face for ${item.family} ${item.weight}`,
          );
        }

        const cdp = await ctx.newCDPSession(p);
        await cdp.send("DOM.enable");
        await cdp.send("CSS.enable");
        const { root } = await cdp.send("DOM.getDocument");
        for (const family of fontAudit.families) {
          const { nodeId } = await cdp.send("DOM.querySelector", {
            nodeId: root.nodeId,
            selector: `[data-probe-family="${family}"]`,
          });
          assert.ok(nodeId > 0, `expected DOM probe node for font family ${family}`);
          const { fonts } = await cdp.send("CSS.getPlatformFontsForNode", { nodeId });
          const matchedPlatformFont = fonts.find(
            (f) =>
              f.isCustomFont &&
              f.familyName.toLowerCase().includes(family.toLowerCase()) &&
              f.glyphCount >= PORTUGUESE_GLYPHS.length,
          );
          assert.ok(
            matchedPlatformFont,
            `expected platform custom font ${family} to render >=${PORTUGUESE_GLYPHS.length} glyphs of ${PORTUGUESE_GLYPHS}, got ${JSON.stringify(fonts)}`,
          );
        }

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
