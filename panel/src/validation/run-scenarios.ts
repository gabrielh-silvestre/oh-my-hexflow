import fs from "node:fs";
import path from "node:path";
import { copyProfile, cachedProfiles, removeProfile, type Profile, type ProfileName } from "../../fixtures/builder.ts";
import { isolatedEnv, panelArgs, startPanel, type PanelProcess } from "../../tests/helpers/panel.ts";
import { PANEL_DIR, REPORTS_DIR } from "../../tests/helpers/paths.ts";

type Scenario = { id: string; title: string; profile: ProfileName; prompt: string; expected: string };

type ReportEntry = { scenario: string; actionsCalled: string[]; expected: string; observed: string; verdict: string };

const SCENARIOS_FILE = path.join(PANEL_DIR, "scenarios", "scenarios.json");
const REPORT_FILE = process.env.PANEL_SCENARIOS_REPORT ?? path.join(REPORTS_DIR, "scenarios-report.json");

// A validator agent writes the report while the servers stay up; this runner only reads and checks it.
async function main(): Promise<number> {
  const scenarios = readScenarios();
  const startedAt = Date.now();
  const servers: PanelProcess[] = [];
  const profiles: Profile[] = [];
  const shutdown = async () => {
    for (const server of servers.reverse()) await server.kill();
    for (const profile of profiles) removeProfile(profile);
  };
  process.once("SIGINT", () => {
    void shutdown().then(() => process.exit(130));
  });
  process.once("SIGTERM", () => {
    void shutdown().then(() => process.exit(143));
  });

  try {
    for (const profileName of [...new Set(scenarios.map((scenario) => scenario.profile))]) {
      const profile = copyProfile(cachedProfiles()[profileName], "omhl-panel-scenario-");
      profiles.push(profile);
      const server = await startPanel({
        args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
        env: isolatedEnv(),
      });
      servers.push(server);
      const baseUrl = `http://127.0.0.1:${server.port()}`;
      console.log(JSON.stringify({ event: "scenarios_ready", profile: profileName, baseUrl, mcpUrl: `${baseUrl}/mcp` }));
    }
    await waitForReport(startedAt);
    return validateReport(scenarios, fs.readFileSync(REPORT_FILE, "utf8"));
  } finally {
    await shutdown();
  }
}

function readScenarios(): Scenario[] {
  const scenarios = JSON.parse(fs.readFileSync(SCENARIOS_FILE, "utf8")) as Scenario[];
  if (!Array.isArray(scenarios) || scenarios.length === 0) {
    throw new Error(`${SCENARIOS_FILE} must be a non-empty array of scenarios`);
  }
  return scenarios;
}

async function waitForReport(startedAt: number): Promise<void> {
  let warned = false;
  for (;;) {
    if (fs.existsSync(REPORT_FILE)) {
      if (fs.statSync(REPORT_FILE).mtimeMs >= startedAt) return;
      if (!warned) {
        console.error(`ignoring ${REPORT_FILE}: it was written before this run started`);
        warned = true;
      }
    }
    await new Promise((resolve) => setTimeout(resolve, 1000));
  }
}

function malformedEntry(entry: unknown): string | null {
  if (typeof entry !== "object" || entry === null || Array.isArray(entry)) return "entry is not an object";
  const { scenario, actionsCalled, expected, observed, verdict } = entry as Partial<ReportEntry>;
  if (typeof scenario !== "string" || scenario === "") return "scenario must be a non-empty string";
  if (!Array.isArray(actionsCalled) || actionsCalled.length === 0 || actionsCalled.some((action) => typeof action !== "string" || action === "")) {
    return "actionsCalled must be a non-empty array of non-empty strings";
  }
  if (typeof expected !== "string" || expected.trim() === "") return "expected must be a non-empty string";
  if (typeof observed !== "string" || observed.trim() === "") return "observed must be a non-empty string";
  if (verdict !== "PASS" && verdict !== "FAIL") return "verdict must be PASS or FAIL";
  return null;
}

function validateReport(scenarios: Scenario[], text: string): number {
  let entries: unknown;
  try {
    entries = JSON.parse(text);
  } catch {
    return fail(["the report is not valid JSON"]);
  }
  if (!Array.isArray(entries)) return fail(["the report must be an array"]);

  const ids = scenarios.map((scenario) => scenario.id);
  const problems: string[] = [];
  if (new Set(ids).size !== ids.length) problems.push("scenarios.json has duplicate ids");
  const seen = new Set<string>();
  for (const entry of entries) {
    const malformed = malformedEntry(entry);
    if (malformed) {
      problems.push(`${JSON.stringify(entry)?.slice(0, 120)}: ${malformed}`);
      continue;
    }
    const report = entry as ReportEntry;
    if (!ids.includes(report.scenario)) problems.push(`extra scenario "${report.scenario}"`);
    if (seen.has(report.scenario)) problems.push(`duplicate scenario "${report.scenario}"`);
    seen.add(report.scenario);
    console.log(`${report.verdict}  ${report.scenario}  actions: ${report.actionsCalled.join(", ")}`);
    if (report.verdict !== "PASS") {
      console.log(`  expected: ${report.expected}`);
      console.log(`  observed: ${report.observed}`);
    }
  }
  for (const id of ids) {
    if (!seen.has(id)) problems.push(`missing scenario "${id}"`);
  }
  const failed = (entries as ReportEntry[]).filter((entry) => entry?.verdict !== "PASS").length;
  if (failed > 0) problems.push(`${failed} of ${ids.length} scenarios are not PASS`);
  return fail(problems);
}

function fail(problems: string[]): number {
  if (problems.length > 0) {
    for (const problem of problems) console.error(`FAIL  ${problem}`);
    console.error(`scenarios: FAIL`);
    return 1;
  }
  console.log(`scenarios: PASS`);
  return 0;
}

process.exitCode = await main();
