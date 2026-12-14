import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { afterAll, describe, expect, it } from "vitest";

const PANEL_DIR = path.resolve(import.meta.dirname, "..");
const NPX_BIN = process.platform === "win32" ? "npx.cmd" : "npx";
const CHECKER_SCRIPT = "src/validation/check-ui-tokens.ts";

interface CliResult {
  status: number | null;
  stdout: string;
  stderr: string;
  lines: string[];
}

const tempDirs: string[] = [];

function createTempDir(prefix = ".tmp-check-ui-tokens-"): string {
  const dir = fs.mkdtempSync(path.join(PANEL_DIR, prefix));
  tempDirs.push(dir);
  return dir;
}

function writeTempFile(dir: string, relativePath: string, content: string): string {
  const filePath = path.join(dir, relativePath);
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  fs.writeFileSync(filePath, content, "utf8");
  return filePath;
}

function toPanelRelative(filePath: string): string {
  return path.relative(PANEL_DIR, filePath).split(path.sep).join("/");
}

function runChecker(args: string[]): CliResult {
  const result = spawnSync(NPX_BIN, ["tsx", CHECKER_SCRIPT, ...args], {
    cwd: PANEL_DIR,
    encoding: "utf8",
  });
  const stdout = result.stdout ?? "";
  const stderr = result.stderr ?? "";
  const lines = stdout
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
  return {
    status: result.status,
    stdout,
    stderr,
    lines,
  };
}

afterAll(() => {
  for (const dir of tempDirs) {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

describe("check-ui-tokens CLI scopes, exclusions, and exit codes", () => {
  it("should exit 0 for clean inputs and exit 1 for dirty inputs across single-file, multi-file, and directory scopes", () => {
    const cleanDir = createTempDir();
    const cleanCss = writeTempFile(
      cleanDir,
      "clean.css",
      ".card {\n  color: var(--text-primary);\n  transition: opacity 0ms ease;\n}\n",
    );
    const cleanTs = writeTempFile(
      cleanDir,
      "clean.ts",
      "export const label = 'issue #174';\nexport const style = { color: 'transparent' };\n",
    );
    const cleanTsx = writeTempFile(
      cleanDir,
      "clean.tsx",
      "export function Box() {\n  return <div style={{ color: 'currentColor' }}>ok</div>;\n}\n",
    );

    const cleanRelCss = toPanelRelative(cleanCss);
    const cleanRelTs = toPanelRelative(cleanTs);
    const cleanRelTsx = toPanelRelative(cleanTsx);
    const cleanRelDir = toPanelRelative(cleanDir);

    expect(runChecker([cleanRelCss]).status).toBe(0);
    expect(runChecker([cleanRelCss, cleanRelTs, cleanRelTsx]).status).toBe(0);
    expect(runChecker([cleanRelDir]).status).toBe(0);

    const dirtyDir = createTempDir();
    const dirtyCss = writeTempFile(
      dirtyDir,
      "dirty.css",
      ".card {\n  color: #ff0000;\n}\n",
    );
    const dirtyTs = writeTempFile(
      dirtyDir,
      "dirty.ts",
      "export const style = { backgroundColor: 'white' };\n",
    );
    const dirtyTsx = writeTempFile(
      dirtyDir,
      "dirty.tsx",
      "export function Box() {\n  return <div style={{ transitionDuration: '200ms' }} />;\n}\n",
    );

    const dirtyRelCss = toPanelRelative(dirtyCss);
    const dirtyRelTs = toPanelRelative(dirtyTs);
    const dirtyRelTsx = toPanelRelative(dirtyTsx);
    const dirtyRelDir = toPanelRelative(dirtyDir);

    const singleFile = runChecker([dirtyRelCss]);
    expect(singleFile.status).toBe(1);
    expect(singleFile.lines).toEqual([`${dirtyRelCss}:2:10 raw-color`]);

    const multiFile = runChecker([dirtyRelCss, dirtyRelTs, dirtyRelTsx]);
    expect(multiFile.status).toBe(1);
    expect(multiFile.lines).toContain(`${dirtyRelCss}:2:10 raw-color`);
    expect(
      multiFile.lines.some((line) => line.startsWith(`${dirtyRelTs}:1:`) && line.endsWith(" raw-color")),
    ).toBe(true);
    expect(
      multiFile.lines.some(
        (line) => line.startsWith(`${dirtyRelTsx}:2:`) && line.endsWith(" raw-transition-duration"),
      ),
    ).toBe(true);

    const dirScan = runChecker([dirtyRelDir]);
    expect(dirScan.status).toBe(1);
    expect(dirScan.lines).toHaveLength(3);
  });

  it("should accept absolute paths, recursively scan directories for CSS/TS/TSX only, and de-duplicate overlapping paths", () => {
    const dir = createTempDir();
    const nestedCss = writeTempFile(dir, "nested/panel.css", ".a { color: #123; }\n");
    writeTempFile(dir, "nested/notes.md", "Color #123 and 200ms in markdown.\n");
    writeTempFile(dir, "nested/data.json", '{"color": "#123"}\n');

    const relCss = toPanelRelative(nestedCss);
    const absCss = path.resolve(nestedCss);
    const relDir = toPanelRelative(dir);

    const result = runChecker([relDir, relCss, absCss]);
    expect(result.status).toBe(1);
    expect(result.lines).toEqual([`${relCss}:1:13 raw-color`]);
  });

  it("should check theme.css outside web/src/styles/theme.css so only web/src/styles/theme.css is excluded globally", () => {
    const dir = createTempDir();
    const nonGlobalTheme = writeTempFile(dir, "styles/theme.css", ":root { --accent: #ff00aa; }\n");
    const relTheme = toPanelRelative(nonGlobalTheme);

    const result = runChecker([relTheme]);
    expect(result.status).toBe(1);
    expect(result.lines).toEqual([`${relTheme}:1:19 raw-color`]);
  });

  it("should exit 2 for missing arguments, missing paths, or unsupported explicit file types", () => {
    expect(runChecker([]).status).toBe(2);
    expect(runChecker(["tests/does-not-exist-check-ui-tokens.css"]).status).toBe(2);

    const dir = createTempDir();
    const unsupported = writeTempFile(dir, "config.json", '{"ok": true}\n');
    expect(runChecker([toPanelRelative(unsupported)]).status).toBe(2);
  });

  it("should report exact panel-relative line and column locations for seeded faults", () => {
    const dir = createTempDir();
    const cssFile = writeTempFile(
      dir,
      "faults.css",
      [
        ".ok { color: var(--fg); }",
        ".bad-color { border-color: rgba(10, 20, 30, 0.5); }",
        ".bad-time { transition: transform 150ms ease-out; }",
        ".sample { color: #f00; }",
      ].join("\n") + "\n",
    );
    const relCss = toPanelRelative(cssFile);

    const result = runChecker([relCss]);
    expect(result.status).toBe(1);
    expect(result.lines).toEqual([
      `${relCss}:2:28 raw-color`,
      `${relCss}:3:35 raw-transition-duration`,
      `${relCss}:4:18 raw-color`,
    ]);
  });

  it("should exit 1 on a seeded legacy palette stylesheet and report raw-color findings", () => {
    const dir = createTempDir();
    const legacyCss = writeTempFile(
      dir,
      "styles.css",
      [
        ":root {",
        "  --bg: #0f1115;",
        "  --text: #e6edf3;",
        "  --accent: #3b9bd4;",
        "}",
      ].join("\n") + "\n",
    );
    const relLegacyCss = toPanelRelative(legacyCss);

    const result = runChecker([toPanelRelative(dir)]);
    expect(result.status).toBe(1);
    expect(result.lines).toEqual([
      `${relLegacyCss}:2:9 raw-color`,
      `${relLegacyCss}:3:11 raw-color`,
      `${relLegacyCss}:4:13 raw-color`,
    ]);
  });
});

describe("check-ui-tokens literal families and accepted controls", () => {
  it("should flag every raw CSS color family and named color in CSS, TS, and TSX", () => {
    const dir = createTempDir();
    const cssFile = writeTempFile(
      dir,
      "colors.css",
      [
        ".hex3 { color: #abc; }",
        ".hex4 { color: #abcd; }",
        ".hex6 { color: #aabbcc; }",
        ".hex8 { color: #aabbccdd; }",
        ".rgb { color: rgb(1, 2, 3); }",
        ".rgba { color: rgba(1, 2, 3, 0.5); }",
        ".hsl { color: hsl(120, 50%, 50%); }",
        ".hsla { color: hsla(120, 50%, 50%, 0.8); }",
        ".named-white { color: white; }",
        ".named-red { background-color: red; }",
      ].join("\n") + "\n",
    );
    const tsFile = writeTempFile(
      dir,
      "colors.ts",
      [
        "export const palette = {",
        "  color: '#112233',",
        "  backgroundColor: 'rgb(10, 20, 30)',",
        "  borderColor: 'red',",
        "};",
      ].join("\n") + "\n",
    );
    const tsxFile = writeTempFile(
      dir,
      "colors.tsx",
      [
        "export function Swatch() {",
        "  return <div style={{ color: 'white', borderColor: 'hsla(0, 100%, 50%, 0.5)' }} />;",
        "}",
      ].join("\n") + "\n",
    );

    const cssResult = runChecker([toPanelRelative(cssFile)]);
    expect(cssResult.status).toBe(1);
    expect(cssResult.lines).toHaveLength(10);
    expect(cssResult.lines.every((line) => line.endsWith(" raw-color"))).toBe(true);

    const tsResult = runChecker([toPanelRelative(tsFile)]);
    expect(tsResult.status).toBe(1);
    expect(tsResult.lines).toHaveLength(3);
    expect(tsResult.lines.every((line) => line.endsWith(" raw-color"))).toBe(true);

    const tsxResult = runChecker([toPanelRelative(tsxFile)]);
    expect(tsxResult.status).toBe(1);
    expect(tsxResult.lines).toHaveLength(2);
    expect(tsxResult.lines.every((line) => line.endsWith(" raw-color"))).toBe(true);
  });

  it("should flag raw colors in gradients, logical properties, var fallbacks, and TSX expression attributes", () => {
    const dir = createTempDir();
    const cssFile = writeTempFile(
      dir,
      "color-contexts.css",
      [
        ".gradient { background-image: linear-gradient(red, white); }",
        ".logical { border-inline-color: red; }",
        ".fallback { color: var(--foreground, #f00); }",
      ].join("\n") + "\n",
    );
    const tsxFile = writeTempFile(
      dir,
      "color-contexts.tsx",
      [
        "export function Icon() {",
        '  return <svg><circle fill={"#f00"} /></svg>;',
        "}",
      ].join("\n") + "\n",
    );

    const relCss = toPanelRelative(cssFile);
    const cssResult = runChecker([relCss]);
    expect(cssResult.status).toBe(1);
    expect(cssResult.lines).toEqual([
      `${relCss}:1:47 raw-color`,
      `${relCss}:1:52 raw-color`,
      `${relCss}:2:33 raw-color`,
      `${relCss}:3:38 raw-color`,
    ]);

    const relTsx = toPanelRelative(tsxFile);
    const tsxResult = runChecker([relTsx]);
    expect(tsxResult.status).toBe(1);
    expect(tsxResult.lines.some((line) => line.startsWith(`${relTsx}:2:`) && line.endsWith(" raw-color"))).toBe(true);
  });

  it("should flag raw CSS transition durations, React Flow viewport helper durations, Element.animate durations, and variables used as transition durations", () => {
    const dir = createTempDir();
    const cssFile = writeTempFile(
      dir,
      "transitions.css",
      [
        ".shorthand { transition: opacity 200ms ease, transform 0.25s linear; }",
        ".longhand { transition-duration: 150ms; }",
      ].join("\n") + "\n",
    );
    const tsFile = writeTempFile(
      dir,
      "viewport.ts",
      [
        "export function animateViewport(rf: any, el: Element) {",
        "  const stepDuration = 180;",
        "  rf.zoomIn({ duration: 200 });",
        "  rf.zoomOut({ duration: 200 });",
        "  rf.zoomTo(1.5, { duration: 220 });",
        "  rf.setViewport({ x: 0, y: 0, zoom: 1 }, { duration: 240 });",
        "  rf.setCenter(0, 0, { duration: 260 });",
        "  rf.fitBounds({ x: 0, y: 0, width: 100, height: 100 }, { duration: 280 });",
        "  rf.fitView({ duration: stepDuration });",
        "  el.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 300 });",
        "}",
      ].join("\n") + "\n",
    );
    const tsxFile = writeTempFile(
      dir,
      "motion.tsx",
      [
        "export function AnimatedCard({ rf }: { rf: any }) {",
        "  const duration = 250;",
        "  return (",
        "    <button",
        "      style={{ transition: 'background-color 120ms ease' }}",
        "      onClick={() => rf.fitView({ duration })}",
        "    >",
        "      Fit",
        "    </button>",
        "  );",
        "}",
      ].join("\n") + "\n",
    );

    const cssResult = runChecker([toPanelRelative(cssFile)]);
    expect(cssResult.status).toBe(1);
    expect(cssResult.lines).toHaveLength(3);
    expect(cssResult.lines.every((line) => line.endsWith(" raw-transition-duration"))).toBe(true);

    const tsResult = runChecker([toPanelRelative(tsFile)]);
    expect(tsResult.status).toBe(1);
    expect(tsResult.lines).toHaveLength(8);
    expect(tsResult.lines.every((line) => line.endsWith(" raw-transition-duration"))).toBe(true);

    const tsxResult = runChecker([toPanelRelative(tsxFile)]);
    expect(tsxResult.status).toBe(1);
    expect(tsxResult.lines).toHaveLength(2);
    expect(tsxResult.lines.every((line) => line.endsWith(" raw-transition-duration"))).toBe(true);
  });

  it("should flag nonzero transition delays and viewport helper calls receiving an options object", () => {
    const dir = createTempDir();
    const cssFile = writeTempFile(
      dir,
      "delays.css",
      [
        ".delay-longhand { transition-delay: 100ms; }",
        ".delay-shorthand { transition: opacity 0s 100ms; }",
      ].join("\n") + "\n",
    );
    const tsFile = writeTempFile(
      dir,
      "viewport-options.ts",
      [
        "export function fitWithOptions(flow: any) {",
        "  const options = { duration: 250 };",
        "  flow.fitView(options);",
        "}",
      ].join("\n") + "\n",
    );

    const relCss = toPanelRelative(cssFile);
    const cssResult = runChecker([relCss]);
    expect(cssResult.status).toBe(1);
    expect(
      cssResult.lines.some((line) => line.startsWith(`${relCss}:1:`) && line.endsWith(" raw-transition-duration")),
    ).toBe(true);
    expect(
      cssResult.lines.some((line) => line.startsWith(`${relCss}:2:`) && line.endsWith(" raw-transition-duration")),
    ).toBe(true);

    const relTs = toPanelRelative(tsFile);
    const tsResult = runChecker([relTs]);
    expect(tsResult.status).toBe(1);
    expect(tsResult.lines).toEqual([`${relTs}:2:31 raw-transition-duration`]);
  });

  it("should ignore color names inside CSS and JS url() values including quoted closing parens, while still flagging subsequent colors", () => {
    const dir = createTempDir();
    const cssFile = writeTempFile(
      dir,
      "url-with-paren.css",
      [
        '.a { background-image: url("icons/)red.svg"); }',
        ".b { color: #abc; }",
      ].join("\n") + "\n",
    );
    const tsFile = writeTempFile(
      dir,
      "url-style.ts",
      'const style = { backgroundImage: \'url("/assets/red.svg")\' };\n',
    );

    const relCss = toPanelRelative(cssFile);
    const cssResult = runChecker([relCss]);
    expect(cssResult.status).toBe(1);
    expect(cssResult.lines).toEqual([`${relCss}:2:13 raw-color`]);

    const tsResult = runChecker([toPanelRelative(tsFile)]);
    expect(tsResult.status).toBe(0);
    expect(tsResult.lines).toEqual([]);
  });

  it("should report a single raw-transition-duration for shared viewport options across multiple calls and for Element.animate options objects", () => {
    const dir = createTempDir();
    const viewportFile = writeTempFile(
      dir,
      "shared-viewport-options.ts",
      [
        "export function fitMultiple(flow: any) {",
        "  const options = { duration: 250 };",
        "  flow.fitView(options);",
        "  flow.fitView(options);",
        "}",
      ].join("\n") + "\n",
    );
    const animateFile = writeTempFile(
      dir,
      "animate-options.ts",
      [
        "export function animateWithOptions(el: Element, frames: Keyframe[]) {",
        "  const opts = { duration: 120 };",
        "  el.animate(frames, opts);",
        "}",
      ].join("\n") + "\n",
    );

    const relViewport = toPanelRelative(viewportFile);
    const viewportResult = runChecker([relViewport]);
    expect(viewportResult.status).toBe(1);
    expect(viewportResult.lines).toEqual([`${relViewport}:2:31 raw-transition-duration`]);

    const relAnimate = toPanelRelative(animateFile);
    const animateResult = runChecker([relAnimate]);
    expect(animateResult.status).toBe(1);
    expect(animateResult.lines).toEqual([`${relAnimate}:2:28 raw-transition-duration`]);
  });

  it("should flag raw named colors in border-inline-start shorthand", () => {
    const dir = createTempDir();
    const cssFile = writeTempFile(
      dir,
      "logical-shorthand.css",
      ".a { border-inline-start: 1px solid red; }\n",
    );

    const relCss = toPanelRelative(cssFile);
    const result = runChecker([relCss]);
    expect(result.status).toBe(1);
    expect(result.lines).toEqual([`${relCss}:1:37 raw-color`]);
  });

  it("should accept tokens, accepted color keywords, instant 0 durations, comments, selectors, ordinary prose, unrelated numbers, and infinite animations", () => {
    const dir = createTempDir();
    writeTempFile(
      dir,
      "accepted.css",
      [
        "/* Ignore #ff0000, rgb(1, 2, 3), white, and 200ms in comments */",
        ".color-red #hero-banner {",
        "  color: transparent;",
        "  border-color: currentColor;",
        "  outline-color: inherit;",
        "  background-color: initial;",
        "  fill: unset;",
        "  stroke: var(--accent-primary);",
        "  transition: opacity 0ms ease, transform var(--motion-fast);",
        "  transition-duration: 0s;",
        "  transition-delay: 0s;",
        "  animation: agent-thinking 1.4s ease-in-out infinite;",
        "}",
        ".a::before { content: 'issue #174'; }",
        '[data-note="content: #abc;"] { color: var(--fg); }',
        "@keyframes agent-thinking {",
        "  0% { opacity: 0.4; }",
        "  100% { opacity: 1; }",
        "}",
      ].join("\n") + "\n",
    );
    writeTempFile(
      dir,
      "accepted.ts",
      [
        "// Ignore #123456 and duration: 300 in comments",
        "export const ticket = 'issue #174';",
        "export const prose = 'Tracking white paper and rgb(1, 2, 3) example';",
        "export const redBadgeClass = 'badge-red';",
        "export const pollIntervalMs = 5000;",
        "export function scheduleCheck(rf: any) {",
        "  setTimeout(() => rf.fitView({ duration: 0 }), 250);",
        "}",
      ].join("\n") + "\n",
    );
    writeTempFile(
      dir,
      "accepted.tsx",
      [
        "export function AcceptedView() {",
        "  const width = 240;",
        "  return (",
        "    <section",
        "      aria-label='issue #174'",
        "      style={{",
        "        color: 'var(--text-primary)',",
        "        borderColor: 'transparent',",
        "        transitionDuration: '0ms',",
        "        width,",
        "      }}",
        "    >",
        "      Reference issue #174",
        "    </section>",
        "  );",
        "}",
      ].join("\n") + "\n",
    );

    const result = runChecker([toPanelRelative(dir)]);
    expect(result.status).toBe(0);
    expect(result.lines).toEqual([]);
  });
});
