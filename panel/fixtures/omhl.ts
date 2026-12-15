import { spawnSync } from "node:child_process";
import path from "node:path";

export const OMHL_BIN = process.env.OMHL_FIXTURE_BIN ?? "/home/gabriel/.local/bin/omhl";

export class OmhlRefusalError extends Error {
  readonly args: string[];
  readonly exitCode: number | null;
  readonly stdout: string;
  readonly stderr: string;

  constructor(args: string[], result: { exitCode: number | null; stdout: string; stderr: string }) {
    super(`omhl ${args.join(" ")} exited with ${result.exitCode}\nstdout: ${result.stdout}\nstderr: ${result.stderr}`);
    this.name = "OmhlRefusalError";
    this.args = args;
    this.exitCode = result.exitCode;
    this.stdout = result.stdout;
    this.stderr = result.stderr;
  }
}

export type OmhlRun = { exitCode: number | null; stdout: string; stderr: string };

// CLAUDECODE unset is what makes omhl accept --owner-override outside an agent session.
export function omhlEnv(extra: NodeJS.ProcessEnv = {}): NodeJS.ProcessEnv {
  const env: NodeJS.ProcessEnv = { ...process.env, ...extra };
  delete env.CLAUDECODE;
  delete env.OMHL_ROLE;
  return env;
}

export function runOmhl(
  args: string[],
  options: { projectDir: string; dbPath: string; input?: string; env?: NodeJS.ProcessEnv },
): OmhlRun {
  const fullArgs = [...args, "--format", "json", "--project-dir", options.projectDir, "--db", options.dbPath];
  const result = spawnSync(OMHL_BIN, fullArgs, {
    cwd: options.projectDir,
    env: omhlEnv(options.env),
    input: options.input,
    encoding: "utf8",
    timeout: 60000,
  });
  return { exitCode: result.status, stdout: result.stdout, stderr: result.stderr };
}

export function omhl(
  args: string[],
  options: { projectDir: string; dbPath: string; input?: string },
): { stdout: string; parsed: unknown } {
  const run = runOmhl(args, options);
  if (run.exitCode !== 0) {
    throw new OmhlRefusalError(args, run);
  }
  return { stdout: run.stdout, parsed: JSON.parse(run.stdout) };
}

export function isInside(child: string, parent: string): boolean {
  const relative = path.relative(path.resolve(parent), path.resolve(child));
  return relative === "" || (!relative.startsWith("..") && !path.isAbsolute(relative));
}
