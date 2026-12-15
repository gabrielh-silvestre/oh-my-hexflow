import fs from "node:fs";
import path from "node:path";
import { OMHL_BIN } from "../../fixtures/omhl.ts";

export type SpyMode = "passthrough" | "garbage" | "hang" | "snapshot";

export type SpyCall = {
  phase: "start" | "copy" | "end";
  argv: string[];
  db: string | null;
  exitCode?: number | null;
  stdout?: string;
  copyDirEntries?: string[];
};

export type Spy = { bin: string; calls: () => SpyCall[]; dumps: () => string[] };

// The paths are baked into the generated script, so the spy does not depend on what the server hands a child's env.
export function createSpy(root: string, mode: SpyMode): Spy {
  const dir = path.join(root, "spy");
  const dumpDir = path.join(dir, "dumps");
  fs.mkdirSync(dumpDir, { recursive: true });
  const logFile = path.join(dir, "calls.jsonl");
  const bin = path.join(dir, "omhl-spy");
  fs.writeFileSync(
    bin,
    [
      "#!/usr/bin/env node",
      'import { spawnSync } from "node:child_process";',
      'import fs from "node:fs";',
      'import path from "node:path";',
      `const logFile = ${JSON.stringify(logFile)};`,
      `const dumpDir = ${JSON.stringify(dumpDir)};`,
      `const target = ${JSON.stringify(OMHL_BIN)};`,
      `const mode = ${JSON.stringify(mode)};`,
      "const argv = process.argv.slice(2);",
      'const dbIndex = argv.indexOf("--db");',
      "const db = dbIndex === -1 ? null : argv[dbIndex + 1] ?? null;",
      'const lines = fs.existsSync(logFile) ? fs.readFileSync(logFile, "utf8").split("\\n").filter(Boolean) : [];',
      'const ordinal = lines.filter((line) => JSON.parse(line).phase === "start").length;',
      'const record = (entry) => fs.appendFileSync(logFile, JSON.stringify(entry) + "\\n");',
      'record({ phase: "start", argv, db });',
      'if (mode === "hang") {',
      "  setTimeout(() => {}, 15000);",
      "} else if (mode === \"snapshot\" && db) {",
      "  fs.copyFileSync(db, path.join(dumpDir, `copy-${ordinal}.db`));",
      '  record({ phase: "copy", db, copyDirEntries: fs.readdirSync(path.dirname(db)).sort() });',
      "}",
      'if (mode === "garbage") {',
      '  record({ phase: "end", argv, db, exitCode: 0 });',
      '  process.stdout.write("not json");',
      "} else if (mode !== \"hang\") {",
      '  const result = spawnSync(target, argv, { stdio: ["inherit", "pipe", "inherit"] });',
      '  record({ phase: "end", argv, db, exitCode: result.status, stdout: result.stdout?.toString("utf8") });',
      '  process.stdout.write(result.stdout ?? "");',
      "  process.exit(result.status ?? 1);",
      "}",
      "",
    ].join("\n"),
  );
  fs.chmodSync(bin, 0o755);
  return {
    bin,
    dumps: () => (fs.existsSync(dumpDir) ? fs.readdirSync(dumpDir).sort() : []),
    calls: () =>
      fs.existsSync(logFile)
        ? fs
            .readFileSync(logFile, "utf8")
            .split("\n")
            .filter((line) => line !== "")
            .map((line) => JSON.parse(line) as SpyCall)
        : [],
  };
}

export function startedCalls(spy: Spy): SpyCall[] {
  return spy.calls().filter((call) => call.phase === "start");
}
