import { execFileSync, spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { PANEL_DIR } from "./helpers/paths.ts";

type Measurement<T> =
  | { status: "measured"; value: T }
  | { status: "unavailable"; reason: string; evidence: string };

type BoundingBox = {
  recordId: string;
  x: number;
  y: number;
  width: number;
  height: number;
};

type OverlapValue = {
  passed: boolean;
  pairs: [string, string][];
};

type BaselineCase = {
  fixtureId: string;
  viewport: { width: number; height: number };
  vision: unknown;
  filter: unknown;
  boundingBoxes: Measurement<BoundingBox[]>;
  overlap: Measurement<OverlapValue>;
  firstLayoutMs: Measurement<number>;
  panFrameMs: Measurement<number[]>;
  zoomFrameMs: Measurement<number[]>;
  dragFrameMs: Measurement<number[]>;
};

type AssetChunk = {
  path: string;
  kind: "initial" | "graph" | "other";
  gzipBytes: number;
};

type AssetLoad = {
  view: "list" | "desktop-graph" | "phone-graph";
  viewport: { width: number; height: number };
  chunkPaths: string[];
  fontTransferBytes: Measurement<number>;
};

type DeltaEntry = {
  key: string;
  stock: unknown;
  revised: unknown;
  delta: number | null;
};

type BaselineReport = {
  sha: string;
  variant: "stock" | "revised";
  environment: {
    nodeVersion: string;
    npmVersion: string;
    chromiumVersion: string;
    playwrightVersion: string;
    viteVersion: string;
    os: string;
    arch: string;
    cachePolicy: string;
    origin: string;
    lockfileSha256: string;
  };
  cases: BaselineCase[];
  assets: {
    chunks: AssetChunk[];
    initialGzipBytes: Measurement<number>;
    graphGzipBytes: Measurement<number>;
    loads: AssetLoad[];
  };
  comparison: null | {
    stockSha: string;
    caseDeltas: DeltaEntry[];
    assetDeltas: DeltaEntry[];
    lazyLoadingObservation: unknown;
  };
};

type CliResult = {
  exitCode: number | null;
  stdout: string;
  stderr: string;
};

const TSX_BIN = path.join(PANEL_DIR, "node_modules", ".bin", "tsx");
const CLI_SCRIPT = "src/validation/measure-graph-baseline.ts";
const VALID_DUMMY_SHA = "7115bbe10860457c7f1936dbc3fdf544851f4398";
const CLI_TIMEOUT_MS = 120000;

const tempDirs: string[] = [];

afterEach(() => {
  for (const dir of tempDirs.splice(0)) {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

function makeTempDir(prefix = "omhl-baseline-test-"): string {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), prefix));
  tempDirs.push(dir);
  return dir;
}

function runCli(args: string[], timeoutMs = 30000): Promise<CliResult> {
  return new Promise((resolve, reject) => {
    const child = spawn(TSX_BIN, [CLI_SCRIPT, ...args], {
      cwd: PANEL_DIR,
      env: {
        ...process.env,
        PLAYWRIGHT_BROWSERS_PATH: process.env.PLAYWRIGHT_BROWSERS_PATH ?? "/home/gabriel/.cache/ms-playwright",
      },
      stdio: ["ignore", "pipe", "pipe"],
    });

    let stdout = "";
    let stderr = "";
    child.stdout.on("data", (chunk: Buffer) => {
      stdout += chunk.toString();
    });
    child.stderr.on("data", (chunk: Buffer) => {
      stderr += chunk.toString();
    });

    const timer = setTimeout(() => {
      child.kill("SIGKILL");
      reject(new Error(`CLI timed out after ${timeoutMs}ms\nstdout:\n${stdout}\nstderr:\n${stderr}`));
    }, timeoutMs);

    child.once("close", (exitCode) => {
      clearTimeout(timer);
      resolve({ exitCode, stdout, stderr });
    });
  });
}

function initGitBuildRoot(options: { withDist?: boolean; withLockfile?: boolean; withServer?: boolean } = {}): {
  repoRoot: string;
  panelRoot: string;
  sha: string;
} {
  const repoRoot = makeTempDir("omhl-baseline-repo-");
  const panelRoot = path.join(repoRoot, "panel");
  fs.mkdirSync(panelRoot, { recursive: true });
  fs.writeFileSync(path.join(panelRoot, "package.json"), JSON.stringify({ name: "panel-test", private: true }));

  if (options.withLockfile ?? true) {
    fs.writeFileSync(path.join(panelRoot, "package-lock.json"), JSON.stringify({ name: "panel-test", lockfileVersion: 3 }));
  }

  if (options.withDist ?? true) {
    const assetsDir = path.join(panelRoot, "dist", "assets");
    fs.mkdirSync(assetsDir, { recursive: true });
    fs.writeFileSync(path.join(panelRoot, "dist", "index.html"), "<!doctype html><html><body></body></html>");
    fs.writeFileSync(path.join(assetsDir, "index-test.js"), "console.log('ok');");
  }

  if (options.withServer ?? true) {
    const serverDir = path.join(panelRoot, "src", "server");
    fs.mkdirSync(serverDir, { recursive: true });
    fs.writeFileSync(path.join(serverDir, "cli.ts"), "export {};\n");
  }

  execFileSync("git", ["init"], { cwd: repoRoot, stdio: "ignore" });
  execFileSync("git", ["config", "user.email", "test@example.com"], { cwd: repoRoot, stdio: "ignore" });
  execFileSync("git", ["config", "user.name", "Test User"], { cwd: repoRoot, stdio: "ignore" });
  execFileSync("git", ["add", "."], { cwd: repoRoot, stdio: "ignore" });
  execFileSync("git", ["commit", "-m", "init"], { cwd: repoRoot, stdio: "ignore" });
  const sha = execFileSync("git", ["rev-parse", "HEAD"], { cwd: repoRoot, encoding: "utf8" }).trim();

  return { repoRoot, panelRoot, sha };
}

function makeValidStockBaseline(sha = VALID_DUMMY_SHA): BaselineReport {
  const lockfileHash = crypto.createHash("sha256").update("lockfile").digest("hex");

  return {
    sha,
    variant: "stock",
    environment: {
      nodeVersion: process.version,
      npmVersion: "10.0.0",
      chromiumVersion: "130.0.0",
      playwrightVersion: "1.66.0",
      viteVersion: "8.4.2",
      os: process.platform,
      arch: process.arch,
      cachePolicy: "fresh-context-per-load",
      origin: "http://127.0.0.1:4173",
      lockfileSha256: lockfileHash,
    },
    cases: (
      [
        { fixtureId: "trail", viewport: { width: 1440, height: 900 }, vision: "trail" },
        { fixtureId: "trail", viewport: { width: 1920, height: 1080 }, vision: "trail" },
        { fixtureId: "panorama", viewport: { width: 1440, height: 900 }, vision: "panorama" },
        { fixtureId: "panorama", viewport: { width: 1920, height: 1080 }, vision: "panorama" },
        { fixtureId: "synthetic", viewport: { width: 1440, height: 900 }, vision: "panorama" },
        { fixtureId: "synthetic", viewport: { width: 1920, height: 1080 }, vision: "panorama" },
      ] as const
    ).map(({ fixtureId, viewport, vision }) => ({
      fixtureId,
      viewport,
      vision,
      filter: null,
      boundingBoxes: {
        status: "measured" as const,
        value: [
          { recordId: "rec-1", x: 10, y: 10, width: 100, height: 40 },
          { recordId: "rec-2", x: 110, y: 10, width: 100, height: 40 },
        ],
      },
      overlap: {
        status: "measured" as const,
        value: { passed: true, pairs: [] as [string, string][] },
      },
      firstLayoutMs: { status: "measured" as const, value: 0 },
      panFrameMs: { status: "measured" as const, value: [16, 17] },
      zoomFrameMs: { status: "measured" as const, value: [15, 16] },
      dragFrameMs: {
        status: "unavailable" as const,
        reason: "Node dragging is not supported in stock graph view",
        evidence: "GraphView renders static positioned buttons without drag handlers",
      },
    })),
    assets: {
      chunks: [{ path: "assets/index-abc.js", kind: "initial", gzipBytes: 12000 }],
      initialGzipBytes: { status: "measured", value: 12000 },
      graphGzipBytes: {
        status: "unavailable",
        reason: "Graph code is bundled inside the initial chunk",
        evidence: "No separate graph chunk exists in dist/assets",
      },
      loads: [
        {
          view: "list",
          viewport: { width: 1440, height: 900 },
          chunkPaths: ["assets/index-abc.js"],
          fontTransferBytes: { status: "measured", value: 0 },
        },
        {
          view: "desktop-graph",
          viewport: { width: 1440, height: 900 },
          chunkPaths: ["assets/index-abc.js"],
          fontTransferBytes: { status: "measured", value: 0 },
        },
        {
          view: "phone-graph",
          viewport: { width: 390, height: 844 },
          chunkPaths: ["assets/index-abc.js"],
          fontTransferBytes: { status: "measured", value: 0 },
        },
      ],
    },
    comparison: null,
  };
}

function computePositiveAreaOverlaps(boxes: BoundingBox[]): OverlapValue {
  const pairs: [string, string][] = [];

  for (let i = 0; i < boxes.length; i += 1) {
    for (let j = i + 1; j < boxes.length; j += 1) {
      const a = boxes[i];
      const b = boxes[j];
      const xOverlap = Math.min(a.x + a.width, b.x + b.width) - Math.max(a.x, b.x);
      const yOverlap = Math.min(a.y + a.height, b.y + b.height) - Math.max(a.y, b.y);
      if (xOverlap > 0 && yOverlap > 0) {
        pairs.push([a.recordId, b.recordId]);
      }
    }
  }

  return { passed: pairs.length === 0, pairs };
}

function assertMeasurementShape<T>(measurement: Measurement<T>): void {
  expect(["measured", "unavailable"]).toContain(measurement.status);
  if (measurement.status === "measured") {
    expect(measurement).toHaveProperty("value");
  } else {
    expect(typeof measurement.reason).toBe("string");
    expect(measurement.reason.trim().length).toBeGreaterThan(0);
    expect(typeof measurement.evidence).toBe("string");
    expect(measurement.evidence.trim().length).toBeGreaterThan(0);
  }
}

function canInspectPanelGitHead(): string | null {
  try {
    return execFileSync("git", ["rev-parse", "HEAD"], { cwd: PANEL_DIR, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
  } catch {
    return null;
  }
}

describe("Graph baseline measurement CLI and schema", () => {
  describe("argument and provenance validation", () => {
    it("should exit with code 2 when required CLI arguments are missing", async () => {
      const result = await runCli([]);

      expect(result.exitCode).toBe(2);
    });

    it("should exit with code 2 when --sha is missing", async () => {
      const { panelRoot } = initGitBuildRoot();
      const outputPath = path.join(makeTempDir(), "out.json");

      const result = await runCli(["--build-root", panelRoot, "--output", outputPath]);

      expect(result.exitCode).toBe(2);
    });

    it("should exit with code 2 when --output is missing", async () => {
      const { panelRoot, sha } = initGitBuildRoot();

      const result = await runCli(["--build-root", panelRoot, "--sha", sha]);

      expect(result.exitCode).toBe(2);
    });

    it("should exit with code 2 when --sha is not a full 40-character hex SHA", async () => {
      const { panelRoot } = initGitBuildRoot();
      const outputPath = path.join(makeTempDir(), "out.json");

      const result = await runCli(["--build-root", panelRoot, "--sha", "abc1234", "--output", outputPath]);

      expect(result.exitCode).toBe(2);
    });

    it("should exit with code 2 when --sha does not match the checkout SHA of --build-root", async () => {
      const { panelRoot, sha } = initGitBuildRoot();
      const mismatchedSha = sha.startsWith("0") ? `1${sha.slice(1)}` : `0${sha.slice(1)}`;
      const outputPath = path.join(makeTempDir(), "out.json");

      const result = await runCli(["--build-root", panelRoot, "--sha", mismatchedSha, "--output", outputPath]);

      expect(result.exitCode).toBe(2);
    });

    it("should exit with code 2 when --build-root does not exist", async () => {
      const missingRoot = path.join(makeTempDir(), "missing-panel");
      const outputPath = path.join(makeTempDir(), "out.json");

      const result = await runCli(["--build-root", missingRoot, "--sha", VALID_DUMMY_SHA, "--output", outputPath]);

      expect(result.exitCode).toBe(2);
    });

    it("should exit with code 2 when --build-root has no built dist directory", async () => {
      const { panelRoot, sha } = initGitBuildRoot({ withDist: false });
      const outputPath = path.join(makeTempDir(), "out.json");

      const result = await runCli(["--build-root", panelRoot, "--sha", sha, "--output", outputPath]);

      expect(result.exitCode).toBe(2);
    });

    it("should exit with code 2 when --build-root has no package-lock.json", async () => {
      const { panelRoot, sha } = initGitBuildRoot({ withLockfile: false });
      const outputPath = path.join(makeTempDir(), "out.json");

      const result = await runCli(["--build-root", panelRoot, "--sha", sha, "--output", outputPath]);

      expect(result.exitCode).toBe(2);
    });
  });

  describe("comparative input validation", () => {
    it("should exit with code 2 when --compare points to a missing file", async () => {
      const { panelRoot, sha } = initGitBuildRoot();
      const outputPath = path.join(makeTempDir(), "out.json");
      const missingCompare = path.join(makeTempDir(), "nonexistent-stock.json");

      const result = await runCli(["--build-root", panelRoot, "--sha", sha, "--output", outputPath, "--compare", missingCompare]);

      expect(result.exitCode).toBe(2);
    });

    it("should exit with code 2 when --compare contains invalid JSON", async () => {
      const { panelRoot, sha } = initGitBuildRoot();
      const dir = makeTempDir();
      const comparePath = path.join(dir, "broken.json");
      fs.writeFileSync(comparePath, "{not-valid-json");

      const result = await runCli(["--build-root", panelRoot, "--sha", sha, "--output", path.join(dir, "out.json"), "--compare", comparePath]);

      expect(result.exitCode).toBe(2);
    });

    it("should exit with code 2 when --compare JSON is not a stock baseline", async () => {
      const { panelRoot, sha } = initGitBuildRoot();
      const dir = makeTempDir();
      const comparePath = path.join(dir, "revised-as-stock.json");
      const nonStock = { ...makeValidStockBaseline(), variant: "revised" };
      fs.writeFileSync(comparePath, JSON.stringify(nonStock));

      const result = await runCli(["--build-root", panelRoot, "--sha", sha, "--output", path.join(dir, "out.json"), "--compare", comparePath]);

      expect(result.exitCode).toBe(2);
    });

    it("should exit with code 2 when --compare JSON has an unavailable entry without reason or evidence", async () => {
      const { panelRoot, sha } = initGitBuildRoot();
      const dir = makeTempDir();
      const comparePath = path.join(dir, "bad-unavailable.json");
      const baseline = makeValidStockBaseline();
      baseline.assets.graphGzipBytes = { status: "unavailable", reason: "", evidence: "" };
      fs.writeFileSync(comparePath, JSON.stringify(baseline));

      const result = await runCli(["--build-root", panelRoot, "--sha", sha, "--output", path.join(dir, "out.json"), "--compare", comparePath]);

      expect(result.exitCode).toBe(2);
    });

    it("should exit with code 2 and write no output when --compare only contains variant stock", async () => {
      const { panelRoot, sha } = initGitBuildRoot();
      const dir = makeTempDir();
      const comparePath = path.join(dir, "only-variant.json");
      const outputPath = path.join(dir, "out.json");
      fs.writeFileSync(comparePath, JSON.stringify({ variant: "stock" }));

      const result = await runCli(["--build-root", panelRoot, "--sha", sha, "--output", outputPath, "--compare", comparePath]);

      expect(result.exitCode).toBe(2);
      expect(fs.existsSync(outputPath)).toBe(false);
      expect(`${result.stderr}\n${result.stdout}`).toMatch(/\b(sha|environment|cases|assets)\b/);
    });

    it("should exit with code 2 and write no output when --compare is a non-JSON file", async () => {
      const { panelRoot, sha } = initGitBuildRoot();
      const dir = makeTempDir();
      const comparePath = path.join(dir, "plain.txt");
      const outputPath = path.join(dir, "out.json");
      fs.writeFileSync(comparePath, "not json at all\n");

      const result = await runCli(["--build-root", panelRoot, "--sha", sha, "--output", outputPath, "--compare", comparePath]);

      expect(result.exitCode).toBe(2);
      expect(fs.existsSync(outputPath)).toBe(false);
      expect(`${result.stderr}\n${result.stdout}`).toMatch(/json/i);
    });

    it("should exit with code 2 and write no output when --compare environment differs in chromiumVersion", async () => {
      const { panelRoot, sha } = initGitBuildRoot();
      const dir = makeTempDir();
      const comparePath = path.join(dir, "chromium-mismatch.json");
      const outputPath = path.join(dir, "out.json");
      const baseline = makeValidStockBaseline();
      baseline.environment.chromiumVersion = "0.0.0-mismatch";
      fs.writeFileSync(comparePath, JSON.stringify(baseline));

      const result = await runCli(["--build-root", panelRoot, "--sha", sha, "--output", outputPath, "--compare", comparePath]);

      expect(result.exitCode).toBe(2);
      expect(fs.existsSync(outputPath)).toBe(false);
      expect(`${result.stderr}\n${result.stdout}`).toContain("chromiumVersion");
    }, 30000);

    it("should exit with code 2 and write no output when --compare is missing cases", async () => {
      const { panelRoot, sha } = initGitBuildRoot();
      const dir = makeTempDir();
      const comparePath = path.join(dir, "missing-cases.json");
      const outputPath = path.join(dir, "out.json");
      const { cases: _cases, ...withoutCases } = makeValidStockBaseline();
      fs.writeFileSync(comparePath, JSON.stringify(withoutCases));

      const result = await runCli(["--build-root", panelRoot, "--sha", sha, "--output", outputPath, "--compare", comparePath]);

      expect(result.exitCode).toBe(2);
      expect(fs.existsSync(outputPath)).toBe(false);
      expect(`${result.stderr}\n${result.stdout}`).toContain("cases");
    });

    it("should exit with code 2 and write no output when --compare cases[0].firstLayoutMs is null", async () => {
      const { panelRoot, sha } = initGitBuildRoot();
      const dir = makeTempDir();
      const comparePath = path.join(dir, "null-first-layout.json");
      const outputPath = path.join(dir, "out.json");
      const baseline = makeValidStockBaseline();
      baseline.cases[0].firstLayoutMs = null as unknown as Measurement<number>;
      fs.writeFileSync(comparePath, JSON.stringify(baseline));

      const result = await runCli(["--build-root", panelRoot, "--sha", sha, "--output", outputPath, "--compare", comparePath]);

      expect(result.exitCode).toBe(2);
      expect(fs.existsSync(outputPath)).toBe(false);
      expect(`${result.stderr}\n${result.stdout}`).toContain("cases[0].firstLayoutMs");
    });

    it("should exit with code 2 and write no output when --compare assets.initialGzipBytes is measured without value", async () => {
      const { panelRoot, sha } = initGitBuildRoot();
      const dir = makeTempDir();
      const comparePath = path.join(dir, "missing-value-initial-gzip.json");
      const outputPath = path.join(dir, "out.json");
      const baseline = makeValidStockBaseline();
      baseline.assets.initialGzipBytes = { status: "measured" } as unknown as Measurement<number>;
      fs.writeFileSync(comparePath, JSON.stringify(baseline));

      const result = await runCli(["--build-root", panelRoot, "--sha", sha, "--output", outputPath, "--compare", comparePath]);

      expect(result.exitCode).toBe(2);
      expect(fs.existsSync(outputPath)).toBe(false);
      expect(`${result.stderr}\n${result.stdout}`).toContain("assets.initialGzipBytes");
    });
  });

  describe("overlap math and measurement envelope invariants", () => {
    it("should report a known positive-area overlap pair and fail overlap check", () => {
      const boxes: BoundingBox[] = [
        { recordId: "node-a", x: 0, y: 0, width: 100, height: 50 },
        { recordId: "node-b", x: 90, y: 40, width: 100, height: 50 },
      ];

      const overlap = computePositiveAreaOverlaps(boxes);

      expect(overlap).toEqual({ passed: false, pairs: [["node-a", "node-b"]] });
    });

    it("should treat edge-touching boxes with zero intersection area as non-overlapping", () => {
      const boxes: BoundingBox[] = [
        { recordId: "node-a", x: 0, y: 0, width: 100, height: 50 },
        { recordId: "node-b", x: 100, y: 0, width: 100, height: 50 },
        { recordId: "node-c", x: 0, y: 50, width: 100, height: 50 },
      ];

      const overlap = computePositiveAreaOverlaps(boxes);

      expect(overlap).toEqual({ passed: true, pairs: [] });
    });

    it("should distinguish a measured zero value from an unavailable measurement with reason and evidence", () => {
      const baseline = makeValidStockBaseline();
      const zeroMetric = baseline.assets.loads[0].fontTransferBytes;
      const unavailableMetric = baseline.assets.graphGzipBytes;

      assertMeasurementShape(zeroMetric);
      assertMeasurementShape(unavailableMetric);
      expect(zeroMetric).toEqual({ status: "measured", value: 0 });
      expect(unavailableMetric.status).toBe("unavailable");
      expect(baseline.comparison).toBeNull();
    });
  });

  describe("end-to-end collection and comparison", () => {
    it("should collect a valid stock baseline JSON and exit 0 when --compare is omitted", async () => {
      const headSha = canInspectPanelGitHead();
      const hasDist = fs.existsSync(path.join(PANEL_DIR, "dist", "index.html"));
      // Worktree git metadata lives outside the workspace sandbox; skip only when git HEAD or dist is unreachable.
      if (!headSha || !hasDist) return;

      const outputPath = path.join(makeTempDir(), "stock-baseline.json");
      const result = await runCli(["--build-root", PANEL_DIR, "--sha", headSha, "--output", outputPath], CLI_TIMEOUT_MS);

      expect(result.exitCode, result.stderr).toBe(0);
      const report = JSON.parse(fs.readFileSync(outputPath, "utf8")) as BaselineReport;
      expect(report.sha).toBe(headSha);
      expect(report.variant).toBe("stock");
      expect(report.comparison).toBeNull();
      expect(report.environment).toMatchObject({
        nodeVersion: expect.any(String),
        npmVersion: expect.any(String),
        chromiumVersion: expect.any(String),
        playwrightVersion: expect.any(String),
        viteVersion: expect.any(String),
        os: expect.any(String),
        arch: expect.any(String),
        cachePolicy: expect.any(String),
        origin: expect.any(String),
        lockfileSha256: expect.stringMatching(/^[0-9a-f]{64}$/),
      });
      expect(report.cases.length).toBeGreaterThanOrEqual(6);
      for (const entry of report.cases) {
        assertMeasurementShape(entry.boundingBoxes);
        assertMeasurementShape(entry.overlap);
        assertMeasurementShape(entry.firstLayoutMs);
        assertMeasurementShape(entry.panFrameMs);
        assertMeasurementShape(entry.zoomFrameMs);
        assertMeasurementShape(entry.dragFrameMs);
        if (entry.boundingBoxes.status === "measured" && entry.overlap.status === "measured") {
          expect(entry.overlap.value).toEqual(computePositiveAreaOverlaps(entry.boundingBoxes.value));
        }
      }
      assertMeasurementShape(report.assets.initialGzipBytes);
      assertMeasurementShape(report.assets.graphGzipBytes);
      expect(report.assets.loads.map((load) => load.view)).toEqual(
        expect.arrayContaining(["list", "desktop-graph", "phone-graph"]),
      );
      for (const load of report.assets.loads) {
        assertMeasurementShape(load.fontTransferBytes);
      }
    }, CLI_TIMEOUT_MS);

    it("should exit with code 1 and write comparison deltas when --compare is provided and revised has overlap", async () => {
      const headSha = canInspectPanelGitHead();
      const hasDist = fs.existsSync(path.join(PANEL_DIR, "dist", "index.html"));
      if (!headSha || !hasDist) return;

      const dir = makeTempDir();
      const stockPath = path.join(dir, "stock.json");
      const revisedPath = path.join(dir, "revised.json");
      const stockRun = await runCli(["--build-root", PANEL_DIR, "--sha", headSha, "--output", stockPath], CLI_TIMEOUT_MS);
      expect(stockRun.exitCode, stockRun.stderr).toBe(0);

      const stockReport = JSON.parse(fs.readFileSync(stockPath, "utf8")) as BaselineReport;
      const hasStockOverlap = stockReport.cases.some(
        (entry) => entry.overlap.status === "measured" && entry.overlap.value.passed === false,
      );
      if (!hasStockOverlap) return;

      const revisedRun = await runCli(
        ["--build-root", PANEL_DIR, "--sha", headSha, "--output", revisedPath, "--compare", stockPath],
        CLI_TIMEOUT_MS,
      );

      expect(revisedRun.exitCode).toBe(1);
      const revisedReport = JSON.parse(fs.readFileSync(revisedPath, "utf8")) as BaselineReport;
      expect(revisedReport.variant).toBe("revised");
      expect(revisedReport.comparison).toMatchObject({
        stockSha: headSha,
        caseDeltas: expect.any(Array),
        assetDeltas: expect.any(Array),
      });
    }, CLI_TIMEOUT_MS * 2);
  });
});
