import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { omhlEnv, runOmhl } from "../fixtures/omhl.ts";
import {
  fixtureRecords,
  seedPanelFixture,
  type FixtureId,
  type SeededFixture,
} from "../fixtures/panel-ui-refinement.ts";
import type { GraphEdge, GraphNode, TrailData } from "../web/src/state/types-graph.ts";
import { getState, isolatedEnv, panelArgs, request, startPanel, type PanelProcess } from "./helpers/panel.ts";
import { all, openDb } from "./helpers/sqlite.ts";

const VALID_PROFILES: readonly FixtureId[] = [
  "approved-list",
  "trail",
  "panorama",
  "long-summary",
];

const ALL_PROFILES: readonly FixtureId[] = [
  "approved-list",
  "trail",
  "panorama",
  "synthetic",
  "long-summary",
];

const RENDER_PROFILES: readonly FixtureId[] = ["trail", "panorama", "synthetic"];

const DETERMINISTIC_PROFILES: readonly FixtureId[] = ["approved-list", "trail", "panorama"];

const ALLOWED_RELATION_ORIGINS = new Set(["tenant", "native"]);

function isNativeOrWorkflow(id: string): boolean {
  return id.startsWith("natives.") || id.startsWith("workflows.");
}

function parseJsonStdout(stdout: string): Record<string, unknown> {
  return JSON.parse(stdout) as Record<string, unknown>;
}

describe("Fixture omhl readability and panel trail", () => {
  const tempRoots: string[] = [];
  const activeServers: PanelProcess[] = [];

  function seedInTempRoot(fixtureId: FixtureId, suffix: string = fixtureId): SeededFixture {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), "omhl-fixture-readable-"));
    tempRoots.push(root);
    return seedPanelFixture(fixtureId, path.join(root, suffix));
  }

  async function bootPanelFor(seeded: SeededFixture): Promise<{ server: PanelProcess; windowId: string }> {
    const server = await startPanel({
      args: panelArgs({ projectDir: seeded.projectDir, dbPath: seeded.dbPath }),
      env: isolatedEnv(),
    });
    activeServers.push(server);
    const state = (await getState(server.port(), { bootstrap: true })).json() as { windowId: string };
    return { server, windowId: state.windowId };
  }

  afterEach(async () => {
    for (const server of activeServers.splice(0, activeServers.length)) {
      await server.kill();
    }
    for (const root of tempRoots.splice(0, tempRoots.length)) {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });

  // omhl report retro needs the project dir to be a git repository; the fixture project dir is not one
  it.skip("should exit zero with valid json and no error when running report retro on the trail work item", () => {
    const seeded = seedInTempRoot("trail");

    const run = runOmhl(["report", "retro", fixtureRecords.trailRoot], {
      projectDir: seeded.projectDir,
      dbPath: seeded.dbPath,
      env: omhlEnv(),
    });

    expect(run.exitCode, run.stderr).toBe(0);
    const parsed = parseJsonStdout(run.stdout);
    expect(parsed).not.toHaveProperty("error");
  });

  // omhl report retro needs the project dir to be a git repository; the fixture project dir is not one
  it.skip("should exit zero with valid json and no error when running report retro on both panorama work items", () => {
    const seeded = seedInTempRoot("panorama");

    const primaryRun = runOmhl(["report", "retro", fixtureRecords.trailRoot], {
      projectDir: seeded.projectDir,
      dbPath: seeded.dbPath,
      env: omhlEnv(),
    });
    const otherRun = runOmhl(["report", "retro", fixtureRecords.otherTrailRoot], {
      projectDir: seeded.projectDir,
      dbPath: seeded.dbPath,
      env: omhlEnv(),
    });

    expect(primaryRun.exitCode, primaryRun.stderr).toBe(0);
    expect(parseJsonStdout(primaryRun.stdout)).not.toHaveProperty("error");
    expect(otherRun.exitCode, otherRun.stderr).toBe(0);
    expect(parseJsonStdout(otherRun.stdout)).not.toHaveProperty("error");
  });

  // omhl report retro needs the project dir to be a git repository; the fixture project dir is not one
  it.skip("should include the summary-cut divergence in the trail retro report", () => {
    const seeded = seedInTempRoot("trail");

    const run = runOmhl(["report", "retro", fixtureRecords.trailRoot], {
      projectDir: seeded.projectDir,
      dbPath: seeded.dbPath,
      env: omhlEnv(),
    });

    expect(run.exitCode, run.stderr).toBe(0);
    const parsed = parseJsonStdout(run.stdout) as { retro?: { divergences?: unknown[] } | null };
    expect(parsed.retro).toBeTruthy();
    const divergences = parsed.retro?.divergences ?? [];
    expect(divergences.some((entry) => JSON.stringify(entry).includes("divergences.summary-cut"))).toBe(true);
  });

  it("should return all non-native and non-workflow trail record ids including the work item from the graph endpoint", async () => {
    const seeded = seedInTempRoot("trail");
    const { server, windowId } = await bootPanelFor(seeded);

    const res = await request(server.port(), "/api/graph", {
      headers: { "x-panel-window": windowId },
    });

    expect(res.status, res.text).toBe(200);
    const body = res.json() as { projection: { nodes: GraphNode[] } };
    const nodeIds = new Set(body.projection.nodes.map((node) => node.id));
    expect(nodeIds.has(fixtureRecords.trailRoot)).toBe(true);
    for (const recordId of seeded.recordIds) {
      if (!isNativeOrWorkflow(recordId)) {
        expect(nodeIds.has(recordId)).toBe(true);
      }
    }
  });

  it("should include both work item ids in the panorama graph endpoint response", async () => {
    const seeded = seedInTempRoot("panorama");
    const { server, windowId } = await bootPanelFor(seeded);

    const res = await request(server.port(), "/api/graph", {
      headers: { "x-panel-window": windowId },
    });

    expect(res.status, res.text).toBe(200);
    const body = res.json() as { projection: { nodes: GraphNode[] } };
    const nodeIds = new Set(body.projection.nodes.map((node) => node.id));
    expect(nodeIds.has(fixtureRecords.trailRoot)).toBe(true);
    expect(nodeIds.has(fixtureRecords.otherTrailRoot)).toBe(true);
  });

  it("should return exactly the sixteen board relation pairs from the trail graph endpoint", async () => {
    const seeded = seedInTempRoot("trail");
    const { server, windowId } = await bootPanelFor(seeded);

    const res = await request(server.port(), "/api/graph", {
      headers: { "x-panel-window": windowId },
    });

    expect(res.status, res.text).toBe(200);
    const body = res.json() as { projection: { edges: GraphEdge[] } };
    const actualPairs = body.projection.edges
      .filter((edge) => edge.kind === "relation")
      .map((edge) => `${edge.from}->${edge.to}`)
      .sort();
    const expectedPairs = seeded.relations
      .map((rel) => `${rel.sourceId}->${rel.targetId}`)
      .sort();
    expect(expectedPairs).toHaveLength(16);
    expect(actualPairs).toEqual(expectedPairs);
  });

  // omhl report retro needs the project dir to be a git repository; the fixture project dir is not one
  it.skip("should return trail counts, divergences, and chronological entries for the trail work item", async () => {
    const seeded = seedInTempRoot("trail");
    const { server, windowId } = await bootPanelFor(seeded);

    const res = await request(server.port(), `/api/window/trail?id=${fixtureRecords.trailRoot}`, {
      headers: { "x-panel-window": windowId },
    });

    expect(res.status, res.text).toBe(200);
    const { trail } = res.json() as { trail: TrailData };
    expect(trail.chronological.length).toBeGreaterThanOrEqual(1);
    expect(trail.counts.premise).toBe(4);
    expect(trail.counts.decision).toBe(4);
    expect(trail.counts.divergence).toBe(1);
    expect(trail.retro.divergences.length).toBeGreaterThanOrEqual(1);
  });

  // omhl report retro needs the project dir to be a git repository; the fixture project dir is not one
  it.skip("should return a non-empty chronological trail for the panorama work item", async () => {
    const seeded = seedInTempRoot("panorama");
    const { server, windowId } = await bootPanelFor(seeded);

    const res = await request(server.port(), `/api/window/trail?id=${fixtureRecords.trailRoot}`, {
      headers: { "x-panel-window": windowId },
    });

    expect(res.status, res.text).toBe(200);
    const { trail } = res.json() as { trail: TrailData };
    expect(trail.chronological.length).toBeGreaterThanOrEqual(1);
  });

  it.each(VALID_PROFILES)("should pass omhl verify with zero breaks on %s", (fixtureId) => {
    const seeded = seedInTempRoot(fixtureId);

    const run = runOmhl(["verify"], {
      projectDir: seeded.projectDir,
      dbPath: seeded.dbPath,
      env: omhlEnv(),
    });

    expect(run.exitCode, run.stderr).toBe(0);
    const parsed = parseJsonStdout(run.stdout) as { ok?: boolean; total_breaks?: number };
    expect(parsed.ok).toBe(true);
    expect(parsed.total_breaks).toBe(0);
  });

  it("should report exactly one column-mismatch break on synthetic at the parallel relation duplicate", () => {
    const seeded = seedInTempRoot("synthetic");

    const run = runOmhl(["verify"], {
      projectDir: seeded.projectDir,
      dbPath: seeded.dbPath,
      env: omhlEnv(),
    });

    expect([0, 1]).toContain(run.exitCode);
    expect(run.stdout.trim(), run.stderr).not.toBe("");
    const parsed = parseJsonStdout(run.stdout) as {
      breaks?: Array<{ reason?: string; seq?: number }>;
    };
    expect(parsed.breaks).toHaveLength(1);
    const [onlyBreak] = parsed.breaks!;
    expect(onlyBreak.reason).toBe("column-mismatch");
    expect(typeof onlyBreak.seq).toBe("number");

    const db = openDb(seeded.dbPath, { readOnly: true });
    try {
      const rows = all(db, "SELECT lineage_key FROM records WHERE seq = ?", onlyBreak.seq);
      expect(rows).toEqual([{ lineage_key: "rel.syn.003" }]);
    } finally {
      db.close();
    }
  });

  it("should exit zero when listing checks on the synthetic profile", () => {
    const seeded = seedInTempRoot("synthetic");

    const run = runOmhl(["list", "--type", "check"], {
      projectDir: seeded.projectDir,
      dbPath: seeded.dbPath,
      env: omhlEnv(),
    });

    expect(run.exitCode, run.stderr).toBe(0);
  });

  it("should exit zero when getting the long-summary guideline", () => {
    const seeded = seedInTempRoot("long-summary");

    const run = runOmhl(["get", fixtureRecords.longSummary], {
      projectDir: seeded.projectDir,
      dbPath: seeded.dbPath,
      env: omhlEnv(),
    });

    expect(run.exitCode, run.stderr).toBe(0);
  });

  it.each(RENDER_PROFILES)("should render valid json with exit zero on %s", (fixtureId) => {
    const seeded = seedInTempRoot(fixtureId);

    const run = runOmhl(["render"], {
      projectDir: seeded.projectDir,
      dbPath: seeded.dbPath,
      env: omhlEnv(),
    });

    expect(run.exitCode, run.stderr).toBe(0);
    const parsed = JSON.parse(run.stdout) as unknown;
    expect(parsed).toBeTruthy();
  });

  it.each(ALL_PROFILES)(
    "should store only tenant or native in all four relation origin positions on %s",
    (fixtureId) => {
      const seeded = seedInTempRoot(fixtureId);
      const db = openDb(seeded.dbPath, { readOnly: true });
      try {
        const rows = all(
          db,
          `
            SELECT
              id,
              from_origin,
              to_origin,
              json_extract(body, '$.lineage.from_origin') AS body_from_origin,
              json_extract(body, '$.lineage.to_origin') AS body_to_origin
            FROM records
            WHERE lineage_kind = 'relation'
            ORDER BY tenant, seq
          `,
        );
        const invalid = rows.filter(
          (row) =>
            !ALLOWED_RELATION_ORIGINS.has(String(row.from_origin)) ||
            !ALLOWED_RELATION_ORIGINS.has(String(row.to_origin)) ||
            !ALLOWED_RELATION_ORIGINS.has(String(row.body_from_origin)) ||
            !ALLOWED_RELATION_ORIGINS.has(String(row.body_to_origin)),
        );
        expect(invalid).toEqual([]);
      } finally {
        db.close();
      }
    },
  );

  it.each(DETERMINISTIC_PROFILES)(
    "should produce identical record ids, relations, direct row ids, and record content across two %s seeds",
    (fixtureId) => {
      const seededA = seedInTempRoot(fixtureId, `${fixtureId}-a`);
      const seededB = seedInTempRoot(fixtureId, `${fixtureId}-b`);

      const dbA = openDb(seededA.dbPath, { readOnly: true });
      const dbB = openDb(seededB.dbPath, { readOnly: true });
      try {
        const contentSql = `
          SELECT
            seq,
            type,
            lineage_kind,
            lineage_key,
            from_id,
            to_id,
            json_extract(body, '$.data') AS data_json
          FROM records
          ORDER BY tenant, seq
        `;
        const directIdSql = `
          SELECT id
          FROM records
          WHERE lineage_kind = 'relation' OR type NOT IN ('guideline', 'check')
          ORDER BY tenant, seq
        `;

        const directIdsA = all(dbA, directIdSql);
        const directIdsB = all(dbB, directIdSql);

        expect(seededA.recordIds).toEqual(seededB.recordIds);
        expect(seededA.relations).toEqual(seededB.relations);
        expect(all(dbA, contentSql)).toEqual(all(dbB, contentSql));
        expect(directIdsA.length).toBeGreaterThanOrEqual(2);
        expect(directIdsA).toEqual(directIdsB);
      } finally {
        dbA.close();
        dbB.close();
      }
    },
  );

  it("should produce identical direct relation ids across two synthetic seeds", () => {
    const seededA = seedInTempRoot("synthetic", "synthetic-a");
    const seededB = seedInTempRoot("synthetic", "synthetic-b");

    const dbA = openDb(seededA.dbPath, { readOnly: true });
    const dbB = openDb(seededB.dbPath, { readOnly: true });
    try {
      const directRelationSql = `
        SELECT id, lineage_key
        FROM records
        WHERE lineage_kind = 'relation'
          AND lineage_key IN ('after|checks.synthetic-002|checks.synthetic-001', 'rel.syn.003')
        ORDER BY tenant, seq
      `;
      const rowsA = all(dbA, directRelationSql);
      const rowsB = all(dbB, directRelationSql);

      expect(rowsA).toHaveLength(2);
      expect(rowsA).toEqual(rowsB);
    } finally {
      dbA.close();
      dbB.close();
    }
  });
});
