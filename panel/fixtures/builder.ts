import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { OmhlRefusalError, omhl, runOmhl } from "./omhl.ts";
import {
  AFTER_TIMELINE_EDGE,
  AFTER_TIMELINE_REVISIONS,
  BROKEN_CHECK,
  CHECKS,
  DB_ONLY_CHECK_APPEND,
  FROZEN_FINAL_DRY_RUN,
  GUIDELINES,
  INITIAL_EXTENSIONS,
  LOOSENING_EDITS,
  MARKER,
  OTHER_MARKER,
  OTHER_TENANT_CHECK,
  PHASE_C_EDITS,
  WORKFLOW,
} from "./seed-files.ts";

export type ProfileName = "primary" | "invalid-toml" | "loosening";

export type Profile = {
  profile: ProfileName;
  root: string;
  projectDir: string;
  dbPath: string;
  otherProjectDir: string;
};

export class FixtureSetupError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "FixtureSetupError";
  }
}

function write(file: string, content: string): void {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, content);
}

function remove(file: string): void {
  fs.rmSync(file);
}

function git(cwd: string, args: string[]): void {
  execFileSync("git", ["-c", "commit.gpgsign=false", ...args], { cwd, encoding: "utf8", stdio: "pipe" });
}

function dryRun(projectDir: string, dbPath: string): unknown {
  return omhl(["load", "--dry-run"], { projectDir, dbPath }).parsed;
}

function load(projectDir: string, dbPath: string): void {
  omhl(["load"], { projectDir, dbPath });
}

function append(projectDir: string, dbPath: string, request: unknown): unknown {
  return omhl(["append"], { projectDir, dbPath, input: JSON.stringify(request) }).parsed;
}

function checkFile(root: string, stem: string): string {
  return path.join(root, "project", ".omhl", "checks", `${stem}.toml`);
}

function guidelineFile(root: string, stem: string): string {
  return path.join(root, "project", ".omhl", "guidelines", `${stem}.toml`);
}

function createProjectSkeleton(root: string): { projectDir: string; otherProjectDir: string } {
  const projectDir = path.join(root, "project");
  const otherProjectDir = path.join(root, "other-project");

  write(path.join(projectDir, ".omhl.toml"), MARKER);
  write(path.join(projectDir, ".omhl", "workflow.toml"), WORKFLOW);
  for (const [stem, content] of Object.entries(CHECKS)) {
    if (stem === "retired-check") continue;
    write(checkFile(root, stem), content);
  }
  for (const [stem, content] of Object.entries(GUIDELINES)) {
    write(guidelineFile(root, stem), content);
  }

  git(projectDir, ["init", "-q", "-b", "main"]);
  git(projectDir, ["add", "-A"]);
  git(projectDir, ["-c", "user.name=Panel Fixture", "-c", "user.email=panel-fixture@example.invalid", "commit", "-q", "-m", "chore: initial extensions"]);
  const head = gitOutput(projectDir, ["rev-parse", "HEAD"]).trim();
  git(projectDir, ["update-ref", "refs/remotes/origin/main", head]);

  write(checkFile(root, "retired-check"), CHECKS["retired-check"]);

  write(path.join(otherProjectDir, ".omhl.toml"), OTHER_MARKER);
  write(path.join(otherProjectDir, ".omhl", "checks", "other-tenant-check.toml"), OTHER_TENANT_CHECK);

  return { projectDir, otherProjectDir };
}

function gitOutput(cwd: string, args: string[]): string {
  return execFileSync("git", args, { cwd, encoding: "utf8", stdio: "pipe" });
}

function seedPrimary(root: string): Profile {
  const { projectDir, otherProjectDir } = createProjectSkeleton(root);
  const dbPath = path.join(root, "fixture.db");

  try {
    const first = dryRun(projectDir, dbPath) as { created?: string[] };
    const created = [...(first.created ?? [])].sort();
    const expected = [...INITIAL_EXTENSIONS].sort();
    if (JSON.stringify(created) !== JSON.stringify(expected)) {
      throw new FixtureSetupError(
        `first dry-run must list the 10 initial extensions in created; got ${JSON.stringify(created)}`,
      );
    }

    // Phase A: every omhl load.
    load(projectDir, dbPath);
    for (const content of Object.values(AFTER_TIMELINE_REVISIONS)) {
      write(checkFile(root, "after-timeline"), content);
      load(projectDir, dbPath);
    }
    write(guidelineFile(root, "business-rule"), `kind = "business"\ntext = "Keep domain terms consistent across every module."\n`);
    load(projectDir, dbPath);
    load(otherProjectDir, dbPath);

    // Phase B: appends and retirements.
    append(projectDir, dbPath, DB_ONLY_CHECK_APPEND);

    const edgeProbe = { items: [{ body: { kind: "retirement", lineage: AFTER_TIMELINE_EDGE } }] };
    const probe = runOmhl(["append"], { projectDir, dbPath, input: JSON.stringify(edgeProbe) });
    const edgeRecordId = readForkRejectedCurrent(probe);
    append(projectDir, dbPath, {
      items: [{ base: edgeRecordId, body: { kind: "retirement", lineage: AFTER_TIMELINE_EDGE } }],
    });

    remove(checkFile(root, "retired-check"));
    omhl(["check", "retire", "checks.retired-check", "--owner-override"], { projectDir, dbPath });

    remove(guidelineFile(root, "retired-rule"));
    omhl(["guideline", "retire", "guidelines.retired-rule", "--by", "guidelines.business-rule"], {
      projectDir,
      dbPath,
    });

    // Phase C: disk-only edits and the remaining file removal.
    // The frozen dry-run lists guidelines.retired-rule under skipped/extension-retired, which only happens with its file back on disk.
    write(guidelineFile(root, "retired-rule"), GUIDELINES["retired-rule"]);
    for (const [stem, content] of Object.entries(PHASE_C_EDITS)) {
      write(checkFile(root, stem), content);
    }
    remove(checkFile(root, "deleted-orphan"));
  } catch (error) {
    throw new FixtureSetupError(error instanceof OmhlRefusalError ? error.message : String(error));
  }

  assertFrozenDryRun(projectDir, dbPath);
  checkpoint(dbPath);

  return { profile: "primary", root, projectDir, dbPath, otherProjectDir };
}

function readForkRejectedCurrent(probe: { exitCode: number | null; stdout: string; stderr: string }): string {
  // omhl prints a refusal as one JSON line on stderr and leaves stdout empty.
  let parsed: unknown = null;
  try {
    parsed = JSON.parse(probe.stderr.trim());
  } catch {
    // Reported below with the raw output.
  }
  const details = (parsed as { error?: { code?: string; details?: Array<{ current?: unknown }> } } | null)?.error;
  const current = details?.details?.[0]?.current;
  if (probe.exitCode === 0 || details?.code !== "FORK_REJECTED" || typeof current !== "string" || current === "") {
    throw new FixtureSetupError(
      `the base-less after-edge retirement must be refused with FORK_REJECTED carrying details[0].current; exit ${probe.exitCode}, stdout ${probe.stdout}, stderr ${probe.stderr}`,
    );
  }
  return current;
}

export function assertFrozenDryRun(projectDir: string, dbPath: string): void {
  let actual: unknown;
  try {
    actual = dryRun(projectDir, dbPath);
  } catch (error) {
    throw new FixtureSetupError(`final dry-run refused: ${String(error)}`);
  }
  if (!isDeepEqual(actual, FROZEN_FINAL_DRY_RUN)) {
    throw new FixtureSetupError(
      `final dry-run of primary must equal the frozen literal JSON.\nexpected: ${JSON.stringify(FROZEN_FINAL_DRY_RUN)}\nactual:   ${JSON.stringify(actual)}`,
    );
  }
}

function isDeepEqual(left: unknown, right: unknown): boolean {
  if (Object.is(left, right)) return true;
  if (typeof left !== "object" || typeof right !== "object" || left === null || right === null) return false;
  const leftKeys = Object.keys(left as object);
  const rightKeys = Object.keys(right as object);
  if (leftKeys.length !== rightKeys.length) return false;
  return leftKeys.every((key) => isDeepEqual((left as Record<string, unknown>)[key], (right as Record<string, unknown>)[key]));
}

function checkpoint(dbPath: string): void {
  const db = new DatabaseSync(dbPath);
  try {
    db.exec("PRAGMA wal_checkpoint(TRUNCATE)");
  } finally {
    db.close();
  }
}

function copyPrimary(primary: Profile, root: string, profile: ProfileName): Profile {
  fs.cpSync(primary.root, root, { recursive: true, dereference: true });
  const copy: Profile = {
    profile,
    root,
    projectDir: path.join(root, "project"),
    dbPath: path.join(root, "fixture.db"),
    otherProjectDir: path.join(root, "other-project"),
  };
  if (profile === "invalid-toml") {
    write(checkFile(root, "broken"), BROKEN_CHECK);
  } else if (profile === "loosening") {
    for (const [stem, content] of Object.entries(LOOSENING_EDITS)) {
      write(checkFile(root, stem), content);
    }
  }
  return copy;
}

export function buildProfiles(root: string): Record<ProfileName, Profile> {
  const primary = seedPrimary(path.join(root, "primary"));
  return {
    primary,
    "invalid-toml": copyPrimary(primary, path.join(root, "invalid-toml"), "invalid-toml"),
    loosening: copyPrimary(primary, path.join(root, "loosening"), "loosening"),
  };
}

export function makeTempRoot(prefix: string): string {
  return fs.mkdtempSync(path.join(os.tmpdir(), prefix));
}

const CACHE_DIR = path.join(os.tmpdir(), "omhl-panel-fixtures");
const CACHE_VERSION = "1";

// One seed serves every file: the build takes dozens of omhl calls and must happen once per checkout.
export function cachedProfiles(): Record<ProfileName, Profile> {
  const cacheRoot = path.join(CACHE_DIR, CACHE_VERSION);
  const ready = path.join(cacheRoot, "ready.json");
  if (!fs.existsSync(ready)) {
    acquireCacheLock();
    if (!fs.existsSync(ready)) {
      fs.rmSync(cacheRoot, { recursive: true, force: true });
      fs.mkdirSync(cacheRoot, { recursive: true });
      const profiles = buildProfiles(path.join(cacheRoot, "seed"));
      write(ready, JSON.stringify(profiles, null, 2));
    }
    releaseCacheLock();
  }
  return JSON.parse(fs.readFileSync(ready, "utf8")) as Record<ProfileName, Profile>;
}

const LOCK_DIR = path.join(CACHE_DIR, `lock-${CACHE_VERSION}`);

function acquireCacheLock(): void {
  fs.mkdirSync(CACHE_DIR, { recursive: true });
  const deadline = Date.now() + 180000;
  for (;;) {
    try {
      fs.mkdirSync(LOCK_DIR);
      return;
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "EEXIST") throw error;
      if (Date.now() > deadline) {
        throw new FixtureSetupError(`timed out waiting for the fixture cache lock at ${LOCK_DIR}`);
      }
      sleep(500);
    }
  }
}

function releaseCacheLock(): void {
  fs.rmdirSync(LOCK_DIR);
}

function sleep(ms: number): void {
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
}

// A profile is single-use: tests edit files, hold locks and delete the database, so each takes its own copy.
export function copyProfile(source: Profile, prefix: string): Profile {
  const root = makeTempRoot(prefix);
  const copy: Profile = {
    profile: source.profile,
    root,
    projectDir: path.join(root, "project"),
    dbPath: path.join(root, "fixture.db"),
    otherProjectDir: path.join(root, "other-project"),
  };
  fs.mkdirSync(copy.projectDir);
  fs.mkdirSync(copy.otherProjectDir);
  fs.cpSync(source.projectDir, copy.projectDir, { recursive: true });
  fs.cpSync(source.otherProjectDir, copy.otherProjectDir, { recursive: true });
  for (const suffix of ["", "-wal", "-shm"]) {
    if (fs.existsSync(source.dbPath + suffix)) fs.copyFileSync(source.dbPath + suffix, copy.dbPath + suffix);
  }
  if (fs.existsSync(copy.dbPath + "-wal")) {
    throw new FixtureSetupError(`the cached ${source.profile} database still has a -wal file`);
  }
  return copy;
}

export function removeProfile(profile: Profile): void {
  fs.rmSync(profile.root, { recursive: true, force: true });
}
