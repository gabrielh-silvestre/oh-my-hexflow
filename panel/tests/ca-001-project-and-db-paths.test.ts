import fs from "node:fs";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { useProfile } from "./helpers/profile.ts";
import { getHealth, isolatedEnv, panelArgs, request, spawnPanel, type PanelProcess } from "./helpers/panel.ts";
import { PANEL_DIR } from "./helpers/paths.ts";

const TENANT = "panel-fixture";

describe("CA-001 project and database path resolution", () => {
  const profileOf = useProfile("primary");
  let server: PanelProcess | undefined;

  afterEach(async () => {
    await server?.kill();
    server = undefined;
  });

  function start(args: string[], env: Record<string, string | undefined> = {}) {
    server = spawnPanel({ args, env: isolatedEnv(env) });
    return server;
  }

  function placeDatabase(file: string): string {
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.copyFileSync(profileOf().dbPath, file);
    return file;
  }

  it("should load the tenant of the project given by --project-dir", async () => {
    const profile = profileOf();

    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath })).started;

    expect(started).toEqual({ tenant: TENANT, port: started.port, dbPath: profile.dbPath });
    const health = await getHealth(started.port);

    expect(health.status).toBe(200);
    expect(health.json()).toEqual({
      ok: true,
      tenant: TENANT,
      version: 1,
      dbPath: profile.dbPath,
      dbStatus: "ok",
    });
  });

  it("should walk up from --project-dir until it finds the project marker", async () => {
    const profile = profileOf();
    const nested = path.join(profile.projectDir, "packages", "app");
    fs.mkdirSync(nested, { recursive: true });

    const health = await getHealth((await start(panelArgs({ projectDir: nested, dbPath: profile.dbPath })).started).port);

    expect(health.json()).toMatchObject({ tenant: TENANT, dbStatus: "ok" });
  });

  it("should read the project directory from OMHL_PROJECT_DIR when --project-dir is omitted", async () => {
    const profile = profileOf();

    const started = await start(panelArgs({ dbPath: profile.dbPath }), { OMHL_PROJECT_DIR: profile.projectDir }).started;

    expect((await getHealth(started.port)).json()).toMatchObject({ tenant: TENANT, dbStatus: "ok" });
  });

  it("should exit with code 1 and project-not-marked for a directory without a project marker", async () => {
    const profile = profileOf();
    const unmarked = path.join(profile.root, "unmarked");
    fs.mkdirSync(unmarked);

    const exit = await start(panelArgs({ projectDir: unmarked, dbPath: profile.dbPath })).exited;

    expect(exit.code).toBe(1);
    expect(exit.stderr.trim().split("\n")).toHaveLength(1);
    expect(JSON.parse(exit.stderr.trim())).toEqual({
      error: { code: "project-not-marked", message: expect.any(String) },
    });
  });

  it("should exit with code 1 and project-not-marked when the marker has no tenant", async () => {
    const profile = profileOf();
    const noTenant = path.join(profile.root, "no-tenant");
    fs.mkdirSync(noTenant);
    fs.writeFileSync(path.join(noTenant, ".omhl.toml"), "version = 1\n");

    const exit = await start(panelArgs({ projectDir: noTenant, dbPath: profile.dbPath })).exited;

    expect(exit.code).toBe(1);
    expect(JSON.parse(exit.stderr.trim())).toEqual({
      error: { code: "project-not-marked", message: expect.any(String) },
    });
  });

  function candidateLocations(): { dbPath: string; envPath: string; xdgPath: string; homePath: string; env: Record<string, string | undefined> } {
    const profile = profileOf();
    const candidates = path.join(profile.root, "candidates");
    const dbPath = placeDatabase(path.join(candidates, "flag", "fixture.db"));
    const envPath = placeDatabase(path.join(candidates, "env", "fixture.db"));
    const xdgPath = placeDatabase(path.join(candidates, "xdg-data", "omhl", "omhl.db"));
    const homePath = placeDatabase(path.join(candidates, "home", ".local", "share", "omhl", "omhl.db"));
    const env = {
      OMHL_DB_PATH: envPath,
      XDG_DATA_HOME: path.join(candidates, "xdg-data"),
      HOME: path.join(candidates, "home"),
    };
    return { dbPath, envPath, xdgPath, homePath, env };
  }

  it("should prefer --db over OMHL_DB_PATH, XDG_DATA_HOME and HOME", async () => {
    const { dbPath, env } = candidateLocations();

    const started = await start(panelArgs({ projectDir: profileOf().projectDir, dbPath }), env).started;

    expect((await getHealth(started.port)).json()).toMatchObject({ dbPath, dbStatus: "ok" });
  });

  it("should fall back to OMHL_DB_PATH when --db is omitted", async () => {
    const { envPath, env } = candidateLocations();

    const started = await start(panelArgs({ projectDir: profileOf().projectDir }), env).started;

    expect((await getHealth(started.port)).json()).toMatchObject({ dbPath: envPath, dbStatus: "ok" });
  });

  it("should fall back to an absolute XDG_DATA_HOME when --db and OMHL_DB_PATH are omitted", async () => {
    const { xdgPath, env } = candidateLocations();
    const withoutEnvPath = { ...env, OMHL_DB_PATH: undefined };

    const started = await start(panelArgs({ projectDir: profileOf().projectDir }), withoutEnvPath).started;

    expect((await getHealth(started.port)).json()).toMatchObject({ dbPath: xdgPath, dbStatus: "ok" });
  });

  it("should fall back to HOME when only HOME points to a database", async () => {
    const { homePath, env } = candidateLocations();
    const onlyHome = { ...env, OMHL_DB_PATH: undefined, XDG_DATA_HOME: undefined };

    const started = await start(panelArgs({ projectDir: profileOf().projectDir }), onlyHome).started;

    expect((await getHealth(started.port)).json()).toMatchObject({ dbPath: homePath, dbStatus: "ok" });
  });

  it("should ignore a relative XDG_DATA_HOME and fall back to HOME", async () => {
    const { homePath, env } = candidateLocations();
    const relativeXdg = { ...env, OMHL_DB_PATH: undefined, XDG_DATA_HOME: "relative-data" };

    const started = await start(panelArgs({ projectDir: profileOf().projectDir }), relativeXdg).started;

    expect((await getHealth(started.port)).json()).toMatchObject({ dbPath: homePath, dbStatus: "ok" });
  });

  it("should refuse GET / when dist/index.html is a symlink pointing outside dist", async () => {
    const profile = profileOf();
    const distIndex = path.join(PANEL_DIR, "dist", "index.html");
    const hadOriginal = fs.existsSync(distIndex);
    const original = hadOriginal ? fs.readFileSync(distIndex) : null;
    const outside = path.join(profile.root, "outside.html");
    fs.writeFileSync(outside, "<html>outside-secret</html>");
    const started = await start(panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath })).started;

    try {
      fs.mkdirSync(path.dirname(distIndex), { recursive: true });
      if (fs.existsSync(distIndex)) fs.unlinkSync(distIndex);
      fs.symlinkSync(outside, distIndex);

      const res = await request(started.port, "/");

      expect([403, 404]).toContain(res.status);
      expect(res.text).not.toContain("outside-secret");
    } finally {
      if (fs.existsSync(distIndex) || fs.lstatSync(distIndex, { throwIfNoEntry: false })) {
        fs.rmSync(distIndex, { force: true });
      }
      if (original !== null) fs.writeFileSync(distIndex, original);
    }
  });
});
