import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, expect, it, vi } from "vitest";
import { flowsPart1 } from "../src/validation/flows-part1.ts";
import { flowsPart2 } from "../src/validation/flows-part2.ts";
import { flowsPart3 } from "../src/validation/flows-part3.ts";
import { flowsTheme } from "../src/validation/flows-theme.ts";
import {
  currentServer,
  executeBrowserRun,
  getRegisteredFlows,
  main,
  partitionBrowserFlows,
  resolveBrowserPhase,
  type Context,
  type FlowDef,
} from "../src/validation/run-browser.ts";
import { PANEL_DIR } from "./helpers/paths.ts";

const STOCK_DEFAULT_NAMES = [
  "should show the project navigation, item origins, and type-specific fields",
  "should compare file and database values for an edited check and show only the database value for a deleted file",
  "should apply an external MCP filter to the open page without reloading",
  "should show the replacement guideline after one MCP open_timeline action without dispatching it again",
  "should ignore a late timeline response for a previously selected item",
  "should show that history is unavailable for a file-only item without changing shared state",
];

const HIGHLIGHT_FLOW_NAME =
  "should highlight the blocking check through the embedded agent and keep it highlighted when filters change";

const tempDirs: string[] = [];

function makeTempDir(): string {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "omhl-browser-reg-"));
  tempDirs.push(dir);
  return dir;
}

const dummyContext = {} as Context;

afterEach(() => {
  vi.restoreAllMocks();
  for (const dir of tempDirs.splice(0)) {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

describe("browser flow registration", () => {
  it("should keep browser and server stopped when importing the runner", () => {
    expect(currentServer).toBeUndefined();
  });

  it("should export flowsTheme as an array of flow definitions registered before Part1", () => {
    expect(Array.isArray(flowsTheme)).toBe(true);
    for (const flow of flowsTheme) {
      expect(typeof flow.name).toBe("string");
      expect(flow.name.length).toBeGreaterThan(0);
      expect(typeof flow.run).toBe("function");
    }

    const registeredNames = getRegisteredFlows().map((flow) => flow.name);
    const themeNames = flowsTheme.map((flow) => flow.name);
    expect(registeredNames.slice(0, themeNames.length)).toEqual(themeNames);
    expect(registeredNames.slice(themeNames.length, themeNames.length + flowsPart1.length)).toEqual(
      flowsPart1.map((flow) => flow.name),
    );
  });

  it("should register theme, part1, part2, and part3 flows in order", () => {
    const expectedNames = [...flowsTheme, ...flowsPart1, ...flowsPart2, ...flowsPart3].map((flow) => flow.name);

    expect(getRegisteredFlows().map((flow) => flow.name)).toEqual(expectedNames);
  });

  it("should resolve explicit phase before stock default names and fall back to scripted", () => {
    for (const name of STOCK_DEFAULT_NAMES) {
      expect(resolveBrowserPhase({ name, run: async () => {} })).toBe("default");
    }

    expect(resolveBrowserPhase({ name: HIGHLIGHT_FLOW_NAME, run: async () => {} })).toBe("scripted");
    expect(resolveBrowserPhase({ name: "should run a custom flow", run: async () => {} })).toBe("scripted");
    expect(resolveBrowserPhase({ name: "should run a custom default flow", phase: "default", run: async () => {} })).toBe(
      "default",
    );
    expect(
      resolveBrowserPhase({ name: STOCK_DEFAULT_NAMES[0], phase: "scripted", run: async () => {} }),
    ).toBe("scripted");
  });

  it("should run an inserted default-phase flow once in default while keeping stock phases and order", async () => {
    const reportsDir = makeTempDir();
    const stockFlows = [...flowsPart1, ...flowsPart2, ...flowsPart3];
    const executions: Array<{ name: string; phase: "default" | "scripted" }> = [];
    let activePhase: "default" | "scripted" = "default";

    const wrappedStock: FlowDef[] = stockFlows.map((flow) => ({
      name: flow.name,
      ca: flow.ca,
      phase: flow.phase,
      run: async () => {
        executions.push({ name: flow.name, phase: activePhase });
      },
    }));

    const insertedFlow: FlowDef = {
      name: "should verify theme default insertion",
      phase: "default",
      run: async () => {
        executions.push({ name: "should verify theme default insertion", phase: activePhase });
      },
    };

    const { defaultFlows, scriptedFlows } = partitionBrowserFlows([insertedFlow, ...wrappedStock]);
    expect(defaultFlows.map((flow) => flow.name)).toEqual([
      "should verify theme default insertion",
      ...STOCK_DEFAULT_NAMES,
    ]);
    expect(scriptedFlows[0]?.name).toBe(HIGHLIGHT_FLOW_NAME);

    const exitCode = await executeBrowserRun({
      registeredFlows: [insertedFlow, ...wrappedStock],
      reportsDir,
      setupDefault: async () => dummyContext,
      switchToScripted: async () => {
        activePhase = "scripted";
      },
      cleanup: async () => {},
    });

    expect(exitCode).toBe(0);
    expect(executions).toHaveLength(1 + stockFlows.length);
    expect(executions.filter((entry) => entry.name === "should verify theme default insertion")).toEqual([
      { name: "should verify theme default insertion", phase: "default" },
    ]);
    expect(executions.filter((entry) => entry.phase === "default").map((entry) => entry.name)).toEqual([
      "should verify theme default insertion",
      ...STOCK_DEFAULT_NAMES,
    ]);
    expect(executions.filter((entry) => entry.phase === "scripted").map((entry) => entry.name)).toEqual(
      stockFlows.slice(6).map((flow) => flow.name),
    );
  });

  it("should truncate console failure output to six lines, write full error to report, omit missing ca, and exit 1", async () => {
    const reportsDir = makeTempDir();
    const logSpy = vi.spyOn(console, "log").mockImplementation(() => {});
    const fullError = ["line 1", "line 2", "line 3", "line 4", "line 5", "line 6", "line 7", "line 8"].join("\n");

    const exitCode = await executeBrowserRun({
      registeredFlows: [
        { name: STOCK_DEFAULT_NAMES[0], ca: "legacy-ca", run: async () => {} },
        {
          name: "should fail with multiline error",
          run: async () => {
            throw new Error(fullError);
          },
        },
      ],
      reportsDir,
      setupDefault: async () => dummyContext,
      switchToScripted: async () => {},
      cleanup: async () => {},
    });

    expect(exitCode).toBe(1);

    const failLog = logSpy.mock.calls.map((args) => String(args[0])).find((line) => line.startsWith("FAIL  "));
    expect(failLog).toBeDefined();
    expect(failLog).toContain("line 6");
    expect(failLog).not.toContain("line 7");

    const report = JSON.parse(fs.readFileSync(path.join(reportsDir, "browser-report.json"), "utf8")) as Array<
      Record<string, unknown>
    >;
    expect(report).toEqual([
      { name: STOCK_DEFAULT_NAMES[0], status: "PASS", ca: "legacy-ca" },
      { name: "should fail with multiline error", status: "FAIL", error: fullError },
    ]);
    expect("ca" in report[1]).toBe(false);
  });

  it("should exit 1 on setup error and never leave a passing report", async () => {
    const reportsDir = makeTempDir();
    const reportPath = path.join(reportsDir, "browser-report.json");
    fs.writeFileSync(reportPath, JSON.stringify([{ name: "stale", status: "PASS" }]));
    vi.spyOn(console, "error").mockImplementation(() => {});

    let cleanedUp = false;
    const exitCode = await executeBrowserRun({
      registeredFlows: [{ name: STOCK_DEFAULT_NAMES[0], run: async () => {} }],
      reportsDir,
      setupDefault: async () => {
        throw new Error("browser launch failed");
      },
      switchToScripted: async () => {},
      cleanup: async () => {
        cleanedUp = true;
      },
    });

    expect(exitCode).toBe(1);
    expect(cleanedUp).toBe(true);
    expect(fs.existsSync(reportPath)).toBe(false);
  });

  it("should exit 1 and remove any previous passing report when fixture initialization fails through main", async () => {
    const reportsDir = makeTempDir();
    const reportPath = path.join(reportsDir, "browser-report.json");
    fs.writeFileSync(reportPath, JSON.stringify([{ name: "stale", status: "PASS" }]));
    const errorSpy = vi.spyOn(console, "error").mockImplementation(() => {});

    const exitCode = await main({
      reportsDir,
      initProfile: () => {
        throw new Error("corrupted fixture manifest");
      },
    });

    expect(exitCode).toBe(1);
    expect(fs.existsSync(reportPath)).toBe(false);
    expect(errorSpy).toHaveBeenCalledWith("corrupted fixture manifest");
  });
});
