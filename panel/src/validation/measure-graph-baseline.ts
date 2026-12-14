import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import zlib from "node:zlib";
import { chromium, type Browser, type Page } from "playwright";
import {
  seedPanelFixture,
  type FixtureId,
  type SeededFixture,
} from "../../fixtures/panel-ui-refinement.ts";

export type Measured<T> =
  | { status: "measured"; value: T }
  | { status: "unavailable"; reason: string; evidence: string };

export type BoundingBox = {
  recordId: string;
  x: number;
  y: number;
  width: number;
  height: number;
};

export type OverlapResult = {
  passed: boolean;
  pairs: [string, string][];
};

export type CaseReport = {
  fixtureId: FixtureId;
  viewport: { width: number; height: number };
  vision: "trail" | "panorama";
  filter: string | null;
  boundingBoxes: Measured<BoundingBox[]>;
  overlap: Measured<OverlapResult>;
  firstLayoutMs: Measured<number>;
  panFrameMs: Measured<number[]>;
  zoomFrameMs: Measured<number[]>;
  dragFrameMs: Measured<number[]>;
};

export type AssetChunk = {
  path: string;
  kind: "initial" | "graph" | "other";
  gzipBytes: number;
};

export type AssetLoadObservation = {
  view: "list" | "desktop-graph" | "phone-graph";
  viewport: { width: number; height: number };
  chunkPaths: string[];
  fontTransferBytes: Measured<number>;
};

export type AssetsReport = {
  chunks: AssetChunk[];
  initialGzipBytes: Measured<number>;
  graphGzipBytes: Measured<number>;
  loads: AssetLoadObservation[];
};

export type DeltaEntry = {
  key: string;
  stock: number | null;
  revised: number | null;
  delta: number | null;
};

export type ComparisonReport = {
  stockSha: string;
  caseDeltas: DeltaEntry[];
  assetDeltas: DeltaEntry[];
  lazyLoadingObservation: string;
};

export type BaselineReport = {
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
  cases: CaseReport[];
  assets: AssetsReport;
  comparison: ComparisonReport | null;
};

type CliArgs = {
  buildRoot: string;
  sha: string;
  output: string;
  compare: string | null;
};

const CASE_FIXTURES: readonly { fixtureId: FixtureId; vision: "trail" | "panorama" }[] = [
  { fixtureId: "trail", vision: "trail" },
  { fixtureId: "panorama", vision: "panorama" },
  { fixtureId: "synthetic", vision: "panorama" },
];

const DESKTOP_VIEWPORTS = [
  { width: 1440, height: 900 },
  { width: 1920, height: 1080 },
] as const;

const PHONE_VIEWPORT = { width: 390, height: 844 } as const;

function parseArgs(argv: string[]): CliArgs {
  let buildRoot = "";
  let sha = "";
  let output = "";
  let compare: string | null = null;

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    const next = argv[i + 1];
    if (arg === "--build-root" && next) {
      buildRoot = path.resolve(next);
      i++;
    } else if (arg === "--sha" && next) {
      sha = next.trim();
      i++;
    } else if (arg === "--output" && next) {
      output = path.resolve(next);
      i++;
    } else if (arg === "--compare" && next) {
      compare = path.resolve(next);
      i++;
    } else {
      throw new Error(`Unknown or incomplete argument: ${arg}`);
    }
  }

  if (!buildRoot || !sha || !output) {
    throw new Error(
      "Usage: npx tsx src/validation/measure-graph-baseline.ts --build-root <panel-dir> --sha <full-sha> --output <json-path> [--compare <stock-json-path>]",
    );
  }
  if (!/^[0-9a-f]{40}$/i.test(sha)) {
    throw new Error(`--sha must be a full 40-character hex SHA, got: ${sha}`);
  }
  return { buildRoot, sha, output, compare };
}

function validateBuildRoot(buildRoot: string, expectedSha: string): { lockfileSha256: string; viteVersion: string } {
  if (!fs.existsSync(buildRoot)) {
    throw new Error(`Build root does not exist: ${buildRoot}`);
  }
  const distIndex = path.join(buildRoot, "dist", "index.html");
  if (!fs.existsSync(distIndex)) {
    throw new Error(`Missing built dist/index.html in ${buildRoot}`);
  }
  const serverCli = path.join(buildRoot, "src", "server", "cli.ts");
  if (!fs.existsSync(serverCli)) {
    throw new Error(`Missing src/server/cli.ts in ${buildRoot}`);
  }
  const lockfilePath = path.join(buildRoot, "package-lock.json");
  if (!fs.existsSync(lockfilePath)) {
    throw new Error(`Missing package-lock.json in ${buildRoot}`);
  }
  const lockfileSha256 = crypto
    .createHash("sha256")
    .update(fs.readFileSync(lockfilePath))
    .digest("hex");

  try {
    const actualSha = execFileSync("git", ["-C", buildRoot, "rev-parse", "HEAD"], {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
    }).trim();
    if (actualSha.toLowerCase() !== expectedSha.toLowerCase()) {
      throw new Error(`Checkout SHA mismatch: expected ${expectedSha}, got ${actualSha}`);
    }
  } catch (err) {
    if (err instanceof Error && err.message.startsWith("Checkout SHA mismatch")) {
      throw err;
    }
    throw new Error(`Failed to verify git SHA in ${buildRoot}: ${String(err)}`);
  }

  const pkgPath = path.join(buildRoot, "package.json");
  const pkg = JSON.parse(fs.readFileSync(pkgPath, "utf8")) as {
    devDependencies?: Record<string, string>;
    dependencies?: Record<string, string>;
  };
  const viteVersion = pkg.devDependencies?.vite ?? pkg.dependencies?.vite ?? "unknown";
  return { lockfileSha256, viteVersion };
}

function getFreePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.listen(0, "127.0.0.1", () => {
      const addr = srv.address();
      if (addr && typeof addr === "object") {
        const port = addr.port;
        srv.close(() => resolve(port));
      } else {
        srv.close(() => reject(new Error("Could not allocate free port")));
      }
    });
    srv.on("error", reject);
  });
}

async function startPanelServer(
  buildRoot: string,
  fixture: SeededFixture,
): Promise<{ port: number; origin: string; stop: () => Promise<void> }> {
  const port = await getFreePort();
  const origin = `http://127.0.0.1:${port}`;
  const tsxBin = path.join(buildRoot, "node_modules", ".bin", "tsx");
  const cliPath = path.join(buildRoot, "src", "server", "cli.ts");

  const child: ChildProcess = spawn(
    tsxBin,
    [cliPath, "--port", String(port), "--db", fixture.dbPath, "--project-dir", fixture.projectDir],
    {
      cwd: buildRoot,
      env: {
        ...process.env,
        OMHL_DB_PATH: fixture.dbPath,
        OMHL_PROJECT_DIR: fixture.projectDir,
        PANEL_PORT: String(port),
      },
      stdio: ["ignore", "pipe", "pipe"],
    },
  );

  await new Promise<void>((resolve, reject) => {
    const timeout = setTimeout(() => {
      reject(new Error(`Panel server timed out starting on port ${port}`));
    }, 15000);

    let stderr = "";
    child.stderr?.on("data", (chunk: Buffer) => {
      stderr += chunk.toString("utf8");
    });
    child.stdout?.on("data", (chunk: Buffer) => {
      const text = chunk.toString("utf8");
      if (text.includes(`127.0.0.1:${port}`)) {
        clearTimeout(timeout);
        resolve();
      }
    });
    child.once("exit", (code) => {
      clearTimeout(timeout);
      reject(new Error(`Panel server exited early with code ${code}: ${stderr}`));
    });
  });

  const stop = async () => {
    if (child.exitCode !== null) return;
    child.kill("SIGTERM");
    await new Promise<void>((resolve) => {
      const t = setTimeout(() => {
        child.kill("SIGKILL");
        resolve();
      }, 3000);
      child.once("exit", () => {
        clearTimeout(t);
        resolve();
      });
    });
  };

  return { port, origin, stop };
}

function computeOverlaps(boxes: BoundingBox[]): OverlapResult {
  const pairs: [string, string][] = [];
  for (let i = 0; i < boxes.length; i++) {
    const a = boxes[i];
    if (a.width <= 0 || a.height <= 0) continue;
    for (let j = i + 1; j < boxes.length; j++) {
      const b = boxes[j];
      if (b.width <= 0 || b.height <= 0) continue;
      const intersects =
        a.x < b.x + b.width &&
        a.x + a.width > b.x &&
        a.y < b.y + b.height &&
        a.y + a.height > b.y;
      if (intersects) {
        pairs.push([a.recordId, b.recordId]);
      }
    }
  }
  return { passed: pairs.length === 0, pairs };
}

async function collectGraphCase(
  browser: Browser,
  origin: string,
  fixtureId: FixtureId,
  vision: "trail" | "panorama",
  viewport: { width: number; height: number },
): Promise<CaseReport> {
  const context = await browser.newContext({ viewport });
  const page: Page = await context.newPage();

  try {
    await page.goto(origin, { waitUntil: "networkidle" });

    const tabGraph = page.getByTestId("tab-graph");
    await tabGraph.click();

    const toggle = page.getByTestId("graph-vision-toggle");
    const buttonName = vision === "trail" ? "Rastro" : "Panorama";
    try {
      await toggle.waitFor({ state: "visible", timeout: 10000 });
      const visionBtn = toggle.getByRole("button", { name: buttonName });
      await visionBtn.waitFor({ state: "visible", timeout: 10000 });
      await visionBtn.click();
      await page.waitForFunction(
        (name) => {
          const btns = Array.from(
            document.querySelectorAll('[data-testid="graph-vision-toggle"] button'),
          );
          const target = btns.find((b) => b.textContent?.trim() === name);
          return Boolean(target && target.classList.contains("on"));
        },
        buttonName,
        { timeout: 10000 },
      );

      if (vision === "trail") {
        const graphApi = await page.evaluate(async () => {
          const windowId = sessionStorage.getItem("omhl.panel.windowId");
          const headers: Record<string, string> = windowId ? { "x-panel-window": windowId } : {};
          const res = await fetch("/api/graph", { headers });
          if (!res.ok) {
            return {
              ok: false as const,
              status: res.status,
              errorText: (await res.text()).slice(0, 200),
            };
          }
          const data = (await res.json()) as {
            defaultTrailId?: string | null;
            projection?: { nodes?: { type?: string }[] };
          };
          const nodes = Array.isArray(data.projection?.nodes) ? data.projection.nodes : [];
          const workItemCount = nodes.filter((n) => n.type === "work-item").length;
          const defaultTrailId = data.defaultTrailId ?? null;
          let trailStatus: number | null = null;
          let trailError: string | null = null;
          if (defaultTrailId) {
            const params = new URLSearchParams({ id: defaultTrailId });
            const trailRes = await fetch(`/api/window/trail?${params}`, {
              headers,
            });
            trailStatus = trailRes.status;
            if (!trailRes.ok) {
              trailError = (await trailRes.text()).slice(0, 200);
            }
          }
          return {
            ok: true as const,
            status: res.status,
            defaultTrailId,
            workItemCount,
            trailStatus,
            trailError,
          };
        });
        if (!graphApi.ok) {
          const unavailable = {
            status: "unavailable" as const,
            reason: `GET /api/graph failed with HTTP ${graphApi.status}`,
            evidence: `GET /api/graph: HTTP ${graphApi.status} ${graphApi.errorText}`,
          };
          return {
            fixtureId,
            viewport,
            vision,
            filter: "all",
            boundingBoxes: unavailable,
            overlap: unavailable,
            firstLayoutMs: unavailable,
            panFrameMs: unavailable,
            zoomFrameMs: unavailable,
            dragFrameMs: unavailable,
          };
        }
        if (graphApi.workItemCount === 0 || !graphApi.defaultTrailId || (graphApi.trailStatus !== null && graphApi.trailStatus >= 400)) {
          const trailPart = graphApi.defaultTrailId
            ? `; GET /api/window/trail?id=${encodeURIComponent(graphApi.defaultTrailId)}: HTTP ${String(graphApi.trailStatus)} ${graphApi.trailError ?? ""}`.trim()
            : "";
          const unavailable = {
            status: "unavailable" as const,
            reason: `stock trail unavailable: GET /api/graph returned HTTP ${graphApi.status} with workItemNodes=${graphApi.workItemCount}, defaultTrailId=${String(graphApi.defaultTrailId)}${trailPart}`,
            evidence: `GET /api/graph: HTTP ${graphApi.status}, workItemNodes=${graphApi.workItemCount}, defaultTrailId=${String(graphApi.defaultTrailId)}${trailPart}`,
          };
          return {
            fixtureId,
            viewport,
            vision,
            filter: "all",
            boundingBoxes: unavailable,
            overlap: unavailable,
            firstLayoutMs: unavailable,
            panFrameMs: unavailable,
            zoomFrameMs: unavailable,
            dragFrameMs: unavailable,
          };
        }

        await page.getByTestId("graph-canvas").waitFor({ state: "visible", timeout: 10000 });
        const workItemNode = page.locator(".graph-node-btn.graph-shape-work-item").first();
        await workItemNode.waitFor({ state: "visible", timeout: 10000 });
        await workItemNode.click();
        await page.waitForFunction(
          () => Boolean(document.querySelector(".graph-canvas-title")?.textContent?.includes("Rastro ·")),
          null,
          { timeout: 10000 },
        );
      } else {
        await page.waitForFunction(
          () => !document.querySelector(".graph-canvas-title")?.textContent?.includes("Rastro ·"),
          null,
          { timeout: 10000 },
        );
      }
    } catch (err) {
      const unavailable = {
        status: "unavailable" as const,
        reason: `Failed to select or confirm ${vision} vision`,
        evidence: String(err).replace(/\s+/g, " ").trim(),
      };
      return {
        fixtureId,
        viewport,
        vision,
        filter: "all",
        boundingBoxes: unavailable,
        overlap: unavailable,
        firstLayoutMs: unavailable,
        panFrameMs: unavailable,
        zoomFrameMs: unavailable,
        dragFrameMs: unavailable,
      };
    }

    await page.evaluate(() => {
      performance.mark("graph-entry-start");
    });

    await page.getByTestId("graph-canvas").waitFor({ state: "visible", timeout: 10000 });
    await page.locator(".graph-node-btn").first().waitFor({ state: "visible", timeout: 10000 });

    const firstLayoutMsVal = await page.evaluate(() => {
      performance.mark("graph-first-layout");
      const m = performance.measure("graph-first-layout-ms", "graph-entry-start", "graph-first-layout");
      return Math.round(m.duration * 100) / 100;
    });

    const rawBoxes = await page.evaluate(() => {
      const buttons = Array.from(document.querySelectorAll<HTMLElement>(".graph-node-btn"));
      return buttons.map((btn, idx) => {
        const rect = btn.getBoundingClientRect();
        const label = btn.getAttribute("aria-label") || `node-${idx}`;
        return {
          recordId: label,
          x: Math.round(rect.x * 100) / 100,
          y: Math.round(rect.y * 100) / 100,
          width: Math.round(rect.width * 100) / 100,
          height: Math.round(rect.height * 100) / 100,
        };
      });
    });

    const boundingBoxes: Measured<BoundingBox[]> =
      rawBoxes.length > 0
        ? { status: "measured", value: rawBoxes }
        : {
            status: "unavailable",
            reason: "No .graph-node-btn elements rendered in graph-canvas",
            evidence: "document.querySelectorAll('.graph-node-btn').length === 0",
          };

    const overlap: Measured<OverlapResult> =
      boundingBoxes.status === "measured"
        ? { status: "measured", value: computeOverlaps(boundingBoxes.value) }
        : {
            status: "unavailable",
            reason: "Cannot compute overlap without bounding boxes",
            evidence: "boundingBoxes unavailable",
          };

    const isStaticSvg = await page.evaluate(() => {
      const canvas = document.querySelector('[data-testid="graph-canvas"]');
      return canvas !== null && canvas.tagName.toLowerCase() === "svg";
    });

    const unavailableStatic = (op: string): Measured<number[]> => ({
      status: "unavailable",
      reason: `Stock GraphView renders a static SVG without ${op} handlers`,
      evidence: "web/src/components/GraphView.tsx:708-714",
    });

    let panFrameMs: Measured<number[]>;
    let zoomFrameMs: Measured<number[]>;
    let dragFrameMs: Measured<number[]>;

    if (isStaticSvg) {
      panFrameMs = unavailableStatic("pan");
      zoomFrameMs = unavailableStatic("zoom");
      dragFrameMs = unavailableStatic("drag");
    } else {
      panFrameMs = await measureRafFrames(page, async () => {
        const box = await page.getByTestId("graph-canvas").boundingBox();
        if (box) {
          await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
          await page.mouse.down();
          await page.mouse.move(box.x + box.width / 2 + 80, box.y + box.height / 2 + 40, { steps: 5 });
          await page.mouse.up();
        }
      });
      zoomFrameMs = await measureRafFrames(page, async () => {
        const box = await page.getByTestId("graph-canvas").boundingBox();
        if (box) {
          await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
          await page.mouse.wheel(0, -120);
        }
      });
      dragFrameMs = await measureRafFrames(page, async () => {
        const nodeBox = await page.locator(".graph-node-btn").first().boundingBox();
        if (nodeBox) {
          await page.mouse.move(nodeBox.x + nodeBox.width / 2, nodeBox.y + nodeBox.height / 2);
          await page.mouse.down();
          await page.mouse.move(nodeBox.x + nodeBox.width / 2 + 50, nodeBox.y + nodeBox.height / 2 + 30, {
            steps: 5,
          });
          await page.mouse.up();
        }
      });
    }

    return {
      fixtureId,
      viewport,
      vision,
      filter: null,
      boundingBoxes,
      overlap,
      firstLayoutMs: { status: "measured", value: firstLayoutMsVal },
      panFrameMs,
      zoomFrameMs,
      dragFrameMs,
    };
  } finally {
    await context.close();
  }
}

async function measureRafFrames(page: Page, action: () => Promise<void>): Promise<Measured<number[]>> {
  await page.evaluate(() => {
    const win = window as unknown as { __rafSamples?: number[]; __rafRunning?: boolean };
    win.__rafSamples = [];
    win.__rafRunning = true;
    let last = performance.now();
    function tick(now: number) {
      if (!win.__rafRunning) return;
      win.__rafSamples!.push(Math.round((now - last) * 100) / 100);
      last = now;
      requestAnimationFrame(tick);
    }
    requestAnimationFrame(tick);
  });
  await action();
  await page.waitForTimeout(120);
  const samples = await page.evaluate(() => {
    const win = window as unknown as { __rafSamples?: number[]; __rafRunning?: boolean };
    win.__rafRunning = false;
    return win.__rafSamples ?? [];
  });
  return { status: "measured", value: samples };
}

function collectBuildChunks(buildRoot: string): AssetChunk[] {
  const distDir = path.join(buildRoot, "dist");
  const indexHtml = fs.readFileSync(path.join(distDir, "index.html"), "utf8");
  const assetsDir = path.join(distDir, "assets");
  if (!fs.existsSync(assetsDir)) return [];

  const files = fs.readdirSync(assetsDir);
  const chunks: AssetChunk[] = [];
  for (const file of files) {
    if (!file.endsWith(".js") && !file.endsWith(".css")) continue;
    const relPath = `assets/${file}`;
    const fullPath = path.join(assetsDir, file);
    const gzipBytes = zlib.gzipSync(fs.readFileSync(fullPath)).length;
    let kind: "initial" | "graph" | "other" = "other";
    if (/graph/i.test(file)) {
      kind = "graph";
    } else if (indexHtml.includes(file)) {
      kind = "initial";
    }
    chunks.push({ path: relPath, kind, gzipBytes });
  }
  return chunks.sort((a, b) => a.path.localeCompare(b.path));
}

async function collectAssetLoad(
  browser: Browser,
  origin: string,
  view: "list" | "desktop-graph" | "phone-graph",
  viewport: { width: number; height: number },
): Promise<AssetLoadObservation> {
  const context = await browser.newContext({ viewport });
  const page = await context.newPage();
  const chunkPaths = new Set<string>();
  let fontBytes = 0;

  page.on("response", async (res) => {
    const url = res.url();
    if (url.includes("/assets/")) {
      const m = url.match(/\/(assets\/[^?#]+)/);
      if (m && (m[1].endsWith(".js") || m[1].endsWith(".css"))) {
        chunkPaths.add(m[1]);
      }
      if (/\.(woff2?|ttf|otf)(\?|$)/i.test(url)) {
        try {
          const buf = await res.body();
          fontBytes += buf.length;
        } catch {
          // ignore
        }
      }
    }
  });

  try {
    await page.goto(origin, { waitUntil: "networkidle" });
    if (view === "desktop-graph" || view === "phone-graph") {
      const tabGraph = page.getByTestId("tab-graph");
      if (await tabGraph.isVisible()) {
        await tabGraph.click();
        await page.waitForTimeout(500);
      }
    }
    return {
      view,
      viewport,
      chunkPaths: Array.from(chunkPaths).sort(),
      fontTransferBytes: { status: "measured", value: fontBytes },
    };
  } finally {
    await context.close();
  }
}

function buildComparison(
  stock: BaselineReport,
  revisedCases: CaseReport[],
  revisedAssets: AssetsReport,
): ComparisonReport {
  const caseDeltas: DeltaEntry[] = [];
  for (const rev of revisedCases) {
    const stk = stock.cases.find(
      (c) =>
        c.fixtureId === rev.fixtureId &&
        c.viewport.width === rev.viewport.width &&
        c.viewport.height === rev.viewport.height,
    );
    const key = `${rev.fixtureId}@${rev.viewport.width}x${rev.viewport.height}.firstLayoutMs`;
    const sVal = stk?.firstLayoutMs.status === "measured" ? stk.firstLayoutMs.value : null;
    const rVal = rev.firstLayoutMs.status === "measured" ? rev.firstLayoutMs.value : null;
    caseDeltas.push({
      key,
      stock: sVal,
      revised: rVal,
      delta: sVal !== null && rVal !== null ? Math.round((rVal - sVal) * 100) / 100 : null,
    });
  }

  const assetDeltas: DeltaEntry[] = [];
  const sInit = stock.assets.initialGzipBytes.status === "measured" ? stock.assets.initialGzipBytes.value : null;
  const rInit = revisedAssets.initialGzipBytes.status === "measured" ? revisedAssets.initialGzipBytes.value : null;
  assetDeltas.push({
    key: "initialGzipBytes",
    stock: sInit,
    revised: rInit,
    delta: sInit !== null && rInit !== null ? rInit - sInit : null,
  });

  const sGraph = stock.assets.graphGzipBytes.status === "measured" ? stock.assets.graphGzipBytes.value : null;
  const rGraph = revisedAssets.graphGzipBytes.status === "measured" ? revisedAssets.graphGzipBytes.value : null;
  assetDeltas.push({
    key: "graphGzipBytes",
    stock: sGraph,
    revised: rGraph,
    delta: sGraph !== null && rGraph !== null ? rGraph - sGraph : null,
  });

  const listLoad = revisedAssets.loads.find((l) => l.view === "list");
  const graphLoad = revisedAssets.loads.find((l) => l.view === "desktop-graph");
  const lazyLoadingObservation = `list loaded ${listLoad?.chunkPaths.length ?? 0} chunks; desktop-graph loaded ${graphLoad?.chunkPaths.length ?? 0} chunks`;

  return {
    stockSha: stock.sha,
    caseDeltas,
    assetDeltas,
    lazyLoadingObservation,
  };
}

function getPlaywrightVersion(buildRoot: string): string {
  try {
    const pwPkg = path.join(buildRoot, "node_modules", "playwright", "package.json");
    if (fs.existsSync(pwPkg)) {
      return (JSON.parse(fs.readFileSync(pwPkg, "utf8")) as { version: string }).version;
    }
  } catch {
    // ignore
  }
  return "unknown";
}

function getNpmVersion(): string {
  try {
    return execFileSync("npm", ["--version"], { encoding: "utf8" }).trim();
  } catch {
    return "unknown";
  }
}

function validateEnvelope(
  raw: unknown,
  fieldPath: string,
  checkValue: (v: unknown) => boolean,
  expectedDesc: string,
): void {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    throw new Error(`invalid ${fieldPath}: expected measurement envelope object`);
  }
  const env = raw as Record<string, unknown>;
  if (env.status === "measured") {
    if (!checkValue(env.value)) {
      throw new Error(`invalid ${fieldPath}.value: expected ${expectedDesc}`);
    }
    return;
  }
  if (env.status === "unavailable") {
    if (typeof env.reason !== "string" || env.reason.length === 0 || typeof env.evidence !== "string" || env.evidence.length === 0) {
      throw new Error(`invalid ${fieldPath}: unavailable envelope requires non-empty reason and evidence`);
    }
    return;
  }
  throw new Error(`invalid ${fieldPath}.status: expected "measured" or "unavailable", got ${String(env.status)}`);
}

function isFiniteNumber(v: unknown): boolean {
  return typeof v === "number" && Number.isFinite(v);
}

function isFiniteNumberArray(v: unknown): boolean {
  return Array.isArray(v) && v.every(isFiniteNumber);
}

function validateCompareReport(raw: unknown): BaselineReport {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    throw new Error("root must be a JSON object");
  }
  const obj = raw as Record<string, unknown>;
  if (typeof obj.sha !== "string" || obj.sha.length === 0) {
    throw new Error("missing or invalid sha");
  }
  if (obj.variant !== "stock") {
    throw new Error(`variant must be "stock", got ${String(obj.variant)}`);
  }
  if (!obj.environment || typeof obj.environment !== "object" || Array.isArray(obj.environment)) {
    throw new Error("missing or invalid environment");
  }
  const env = obj.environment as Record<string, unknown>;
  const envFields = [
    "nodeVersion",
    "npmVersion",
    "chromiumVersion",
    "playwrightVersion",
    "viteVersion",
    "os",
    "arch",
    "cachePolicy",
    "origin",
    "lockfileSha256",
  ] as const;
  for (const field of envFields) {
    if (typeof env[field] !== "string" || (env[field] as string).length === 0) {
      throw new Error(`missing or invalid environment.${field}`);
    }
  }
  if (env.cachePolicy !== "fresh-context-per-load") {
    throw new Error(`environment.cachePolicy mismatch: expected fresh-context-per-load, got ${String(env.cachePolicy)}`);
  }
  if (!Array.isArray(obj.cases) || obj.cases.length === 0) {
    throw new Error("missing or empty cases array");
  }
  for (const { fixtureId, vision } of CASE_FIXTURES) {
    for (const vp of DESKTOP_VIEWPORTS) {
      const found = obj.cases.some(
        (c: unknown) =>
          c &&
          typeof c === "object" &&
          (c as Record<string, unknown>).fixtureId === fixtureId &&
          (c as Record<string, unknown>).vision === vision &&
          typeof (c as Record<string, unknown>).viewport === "object" &&
          (c as Record<string, unknown>).viewport !== null &&
          ((c as Record<string, unknown>).viewport as Record<string, unknown>).width === vp.width &&
          ((c as Record<string, unknown>).viewport as Record<string, unknown>).height === vp.height,
      );
      if (!found) {
        throw new Error(`cases missing required entry for ${fixtureId}/${vision}/${vp.width}x${vp.height}`);
      }
    }
  }
  for (let i = 0; i < obj.cases.length; i += 1) {
    const c = obj.cases[i];
    if (!c || typeof c !== "object" || Array.isArray(c)) {
      throw new Error(`invalid cases[${i}]: expected object`);
    }
    const caseObj = c as Record<string, unknown>;
    validateEnvelope(caseObj.boundingBoxes, `cases[${i}].boundingBoxes`, Array.isArray, "array");
    validateEnvelope(
      caseObj.overlap,
      `cases[${i}].overlap`,
      (v) =>
        Boolean(
          v &&
            typeof v === "object" &&
            !Array.isArray(v) &&
            typeof (v as Record<string, unknown>).passed === "boolean" &&
            Array.isArray((v as Record<string, unknown>).pairs),
        ),
      "{passed: boolean, pairs: array}",
    );
    validateEnvelope(caseObj.firstLayoutMs, `cases[${i}].firstLayoutMs`, isFiniteNumber, "finite number");
    validateEnvelope(caseObj.panFrameMs, `cases[${i}].panFrameMs`, isFiniteNumberArray, "number[]");
    validateEnvelope(caseObj.zoomFrameMs, `cases[${i}].zoomFrameMs`, isFiniteNumberArray, "number[]");
    validateEnvelope(caseObj.dragFrameMs, `cases[${i}].dragFrameMs`, isFiniteNumberArray, "number[]");
  }
  if (!obj.assets || typeof obj.assets !== "object" || Array.isArray(obj.assets)) {
    throw new Error("missing or invalid assets");
  }
  const assets = obj.assets as Record<string, unknown>;
  if (!Array.isArray(assets.chunks)) {
    throw new Error("missing or invalid assets.chunks");
  }
  validateEnvelope(assets.initialGzipBytes, "assets.initialGzipBytes", isFiniteNumber, "finite number");
  validateEnvelope(assets.graphGzipBytes, "assets.graphGzipBytes", isFiniteNumber, "finite number");
  if (!Array.isArray(assets.loads)) {
    throw new Error("missing or invalid assets.loads");
  }
  return raw as BaselineReport;
}

async function main(): Promise<void> {
  let args: CliArgs;
  try {
    args = parseArgs(process.argv.slice(2));
  } catch (err) {
    console.error(String(err));
    process.exit(2);
  }

  let provenance: { lockfileSha256: string; viteVersion: string };
  try {
    provenance = validateBuildRoot(args.buildRoot, args.sha);
  } catch (err) {
    console.error(String(err));
    process.exit(2);
  }

  let stockReport: BaselineReport | null = null;
  if (args.compare) {
    try {
      const parsed: unknown = JSON.parse(fs.readFileSync(args.compare, "utf8"));
      stockReport = validateCompareReport(parsed);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      console.error(`Invalid --compare file: ${msg.replace(/\s+/g, " ").trim()}`);
      process.exit(2);
    }
  }

  const variant: "stock" | "revised" = stockReport ? "revised" : "stock";
  const browser = await chromium.launch({ headless: true });
  if (stockReport && stockReport.environment.chromiumVersion !== browser.version()) {
    await browser.close();
    console.error(
      `Invalid --compare file: environment.chromiumVersion mismatch (stock=${stockReport.environment.chromiumVersion}, current=${browser.version()})`,
    );
    process.exit(2);
  }
  const tempRoots: string[] = [];
  const cases: CaseReport[] = [];
  let firstOrigin = "";

  try {
    for (const { fixtureId, vision } of CASE_FIXTURES) {
      const root = fs.mkdtempSync(path.join(os.tmpdir(), "omhl-baseline-"));
      tempRoots.push(root);
      const fixture = seedPanelFixture(fixtureId, root);
      const server = await startPanelServer(args.buildRoot, fixture);
      if (!firstOrigin) firstOrigin = server.origin;
      try {
        for (const viewport of DESKTOP_VIEWPORTS) {
          const c = await collectGraphCase(browser, server.origin, fixtureId, vision, { ...viewport });
          cases.push(c);
        }
      } finally {
        await server.stop();
      }
    }

    const chunks = collectBuildChunks(args.buildRoot);
    const initialSum = chunks
      .filter((c) => c.kind === "initial")
      .reduce((acc, c) => acc + c.gzipBytes, 0);
    const graphChunks = chunks.filter((c) => c.kind === "graph");
    const graphGzipBytes: Measured<number> =
      graphChunks.length > 0
        ? { status: "measured", value: graphChunks.reduce((acc, c) => acc + c.gzipBytes, 0) }
        : {
            status: "unavailable",
            reason: "Graph code is bundled into the initial chunk; no separate graph chunk exists",
            evidence: `dist/assets contains ${chunks.map((c) => c.path).join(", ")}`,
          };

    const assetRoot = fs.mkdtempSync(path.join(os.tmpdir(), "omhl-baseline-"));
    tempRoots.push(assetRoot);
    const assetFixture = seedPanelFixture("panorama", assetRoot);
    const assetServer = await startPanelServer(args.buildRoot, assetFixture);
    let loads: AssetLoadObservation[] = [];
    try {
      loads = [
        await collectAssetLoad(browser, assetServer.origin, "list", { width: 1440, height: 900 }),
        await collectAssetLoad(browser, assetServer.origin, "desktop-graph", { width: 1440, height: 900 }),
        await collectAssetLoad(browser, assetServer.origin, "phone-graph", { ...PHONE_VIEWPORT }),
      ];
    } finally {
      await assetServer.stop();
    }

    const assets: AssetsReport = {
      chunks,
      initialGzipBytes: { status: "measured", value: initialSum },
      graphGzipBytes,
      loads,
    };

    const report: BaselineReport = {
      sha: args.sha,
      variant,
      environment: {
        nodeVersion: process.version,
        npmVersion: getNpmVersion(),
        chromiumVersion: browser.version(),
        playwrightVersion: getPlaywrightVersion(args.buildRoot),
        viteVersion: provenance.viteVersion,
        os: `${os.platform()} ${os.release()}`,
        arch: os.arch(),
        cachePolicy: "fresh-context-per-load",
        origin: firstOrigin,
        lockfileSha256: provenance.lockfileSha256,
      },
      cases,
      assets,
      comparison: stockReport ? buildComparison(stockReport, cases, assets) : null,
    };

    fs.mkdirSync(path.dirname(args.output), { recursive: true });
    fs.writeFileSync(args.output, JSON.stringify(report, null, 2) + "\n", "utf8");

    for (const c of cases) {
      const overlapStr =
        c.overlap.status === "measured"
          ? c.overlap.value.passed
            ? "PASS"
            : `FAIL (${c.overlap.value.pairs.length} pairs)`
          : `UNAVAILABLE (${c.overlap.reason})`;
      const layoutStr =
        c.firstLayoutMs.status === "measured"
          ? `${c.firstLayoutMs.value}ms`
          : `UNAVAILABLE (${c.firstLayoutMs.reason})`;
      console.log(
        `[${c.fixtureId} ${c.viewport.width}x${c.viewport.height}] overlap=${overlapStr} firstLayout=${layoutStr}`,
      );
    }
    console.log(
      `[assets] initialGzip=${initialSum}B graphGzip=${
        graphGzipBytes.status === "measured" ? `${graphGzipBytes.value}B` : `UNAVAILABLE (${graphGzipBytes.reason})`
      }`,
    );
    for (const l of loads) {
      const fBytes = l.fontTransferBytes.status === "measured" ? `${l.fontTransferBytes.value}B` : "UNAVAILABLE";
      console.log(`[load:${l.view}] chunks=${l.chunkPaths.length} fontBytes=${fBytes}`);
    }

    if (variant === "revised") {
      const hasOverlap = cases.some((c) => c.overlap.status === "measured" && !c.overlap.value.passed);
      if (hasOverlap) {
        console.error("Revised build has graph node overlaps.");
        process.exit(1);
      }
    }
  } finally {
    await browser.close();
    for (const r of tempRoots) {
      fs.rmSync(r, { recursive: true, force: true });
    }
  }
}

main().catch((err) => {
  console.error(err instanceof Error ? err.stack ?? err.message : String(err));
  process.exit(1);
});
