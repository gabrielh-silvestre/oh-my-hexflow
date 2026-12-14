import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import {
  approvedBoards,
  type BoardAction,
  type BoardFixture,
  type BoardId,
} from "../fixtures/approved-boards.ts";
import {
  fixtureRecords,
  seedPanelFixture,
  type FixtureId,
  type SeededFixture,
} from "../fixtures/panel-ui-refinement.ts";
import { getState, isolatedEnv, panelArgs, request, startPanel, type PanelProcess } from "./helpers/panel.ts";
import { all, openDb } from "./helpers/sqlite.ts";

const EXPECTED_BOARD_IDS: readonly BoardId[] = [
  "ApDesktopReq",
  "ApDesktopAgent",
  "ApDesktopClosed",
  "ApPaper",
  "ApPhoneList",
  "ApPhoneReq",
  "ApPhoneAgent",
  "ApPhoneDetail",
  "ApGraphDark",
  "ApGraphPaper",
];

const DESKTOP_LIST_IDS: readonly BoardId[] = [
  "ApDesktopReq",
  "ApDesktopAgent",
  "ApDesktopClosed",
  "ApPaper",
];

const PHONE_IDS: readonly BoardId[] = [
  "ApPhoneList",
  "ApPhoneReq",
  "ApPhoneAgent",
  "ApPhoneDetail",
];

const GRAPH_IDS: readonly BoardId[] = ["ApGraphDark", "ApGraphPaper"];

const LIGHT_IDS: readonly BoardId[] = ["ApPaper", "ApGraphPaper"];

const AGENT_STORAGE_IDS: readonly BoardId[] = ["ApDesktopAgent", "ApPaper"];

const ALL_FIXTURE_IDS: readonly FixtureId[] = [
  "approved-list",
  "trail",
  "panorama",
  "synthetic",
  "long-summary",
];

const BOARD_GRAPH_IDENTITIES = [
  "panel-record-graph",
  "panel-dark-theme",
  "ide-three-columns",
  "graph-type-colors",
  "phone-bottom-bar",
  "graph-layout-layered",
  "react-flow-canvas",
  "theme-tokens",
  "sheet-navigation",
  "light-theme-colors",
  "summary-cut",
  "one-decision-per-turn",
  "test-suite",
  "branch-classifier",
  "workflow.toml",
  "#173",
  "roles.md",
] as const;

const BOARD_GRAPH_EDGES: readonly (readonly [
  (typeof BOARD_GRAPH_IDENTITIES)[number],
  (typeof BOARD_GRAPH_IDENTITIES)[number],
])[] = [
  ["panel-record-graph", "panel-dark-theme"],
  ["panel-record-graph", "ide-three-columns"],
  ["panel-record-graph", "graph-type-colors"],
  ["panel-record-graph", "phone-bottom-bar"],
  ["panel-dark-theme", "theme-tokens"],
  ["ide-three-columns", "sheet-navigation"],
  ["graph-type-colors", "graph-layout-layered"],
  ["graph-type-colors", "react-flow-canvas"],
  ["theme-tokens", "light-theme-colors"],
  ["sheet-navigation", "summary-cut"],
  ["graph-layout-layered", "one-decision-per-turn"],
  ["react-flow-canvas", "test-suite"],
  ["test-suite", "workflow.toml"],
  ["one-decision-per-turn", "branch-classifier"],
  ["panel-record-graph", "#173"],
  ["#173", "roles.md"],
];

function createTempRoots(): string[] {
  return [];
}

function makeTempRoot(roots: string[]): string {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "omhl-approved-boards-"));
  roots.push(dir);
  return dir;
}

function cleanupTempRoots(roots: string[]): void {
  for (const dir of roots.splice(0, roots.length)) {
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

function boardById(id: BoardId): BoardFixture {
  const found = approvedBoards.find((board) => board.id === id);
  if (!found) {
    throw new Error(`Missing board ${id}`);
  }
  return found;
}

function hasDirectedCycle(
  nodeIds: readonly string[],
  relations: readonly { sourceId: string; targetId: string }[],
): boolean {
  const adjacency = new Map<string, string[]>();
  for (const id of nodeIds) {
    adjacency.set(id, []);
  }
  for (const rel of relations) {
    adjacency.get(rel.sourceId)?.push(rel.targetId);
  }

  const state = new Map<string, "visiting" | "visited">();
  const visit = (node: string): boolean => {
    state.set(node, "visiting");
    for (const next of adjacency.get(node) ?? []) {
      const nextState = state.get(next);
      if (nextState === "visiting") {
        return true;
      }
      if (!nextState && visit(next)) {
        return true;
      }
    }
    state.set(node, "visited");
    return false;
  };

  return nodeIds.some((id) => !state.has(id) && visit(id));
}

function countWeakComponents(
  nodeIds: readonly string[],
  relations: readonly { sourceId: string; targetId: string }[],
): number {
  const neighbors = new Map<string, string[]>();
  for (const id of nodeIds) {
    neighbors.set(id, []);
  }
  for (const rel of relations) {
    neighbors.get(rel.sourceId)?.push(rel.targetId);
    neighbors.get(rel.targetId)?.push(rel.sourceId);
  }

  const visited = new Set<string>();
  let components = 0;

  for (const start of nodeIds) {
    if (visited.has(start)) {
      continue;
    }
    components += 1;
    const queue = [start];
    visited.add(start);
    while (queue.length > 0) {
      const current = queue.shift()!;
      for (const next of neighbors.get(current) ?? []) {
        if (!visited.has(next)) {
          visited.add(next);
          queue.push(next);
        }
      }
    }
  }

  return components;
}

describe("Approved boards manifest", () => {
  const tempRoots = createTempRoots();

  afterAll(() => {
    cleanupTempRoots(tempRoots);
  });

  it("should define the exact ten approved board ids without duplicates", () => {
    const ids = approvedBoards.map((board) => board.id);

    expect(approvedBoards).toHaveLength(10);
    expect(new Set(ids)).toEqual(new Set(EXPECTED_BOARD_IDS));
  });

  it("should assign expected themes and viewports for desktop and phone boards", () => {
    const lightSet = new Set<BoardId>(LIGHT_IDS);
    const phoneSet = new Set<BoardId>(PHONE_IDS);

    for (const board of approvedBoards) {
      const expectedTheme = lightSet.has(board.id) ? "light" : "dark";
      const expectedViewport = phoneSet.has(board.id)
        ? { width: 390, height: 844 }
        : { width: 1920, height: 1080 };
      const expectedReference = phoneSet.has(board.id)
        ? { width: 390, height: 844 }
        : { width: 1440, height: 900 };

      expect(board.theme).toBe(expectedTheme);
      expect(board.viewport).toEqual(expectedViewport);
      expect(board.referenceViewport).toEqual(expectedReference);
    }
  });

  it("should set agent leftTab storage only for ApDesktopAgent and ApPaper and keep rightTab null", () => {
    const agentStorageSet = new Set<BoardId>(AGENT_STORAGE_IDS);

    for (const board of approvedBoards) {
      const expectedLeft = agentStorageSet.has(board.id) ? "agent" : null;

      expect(board.tabStorage).toEqual({
        "omhl.panel.leftTab": expectedLeft,
        "omhl.panel.rightTab": null,
      });
    }
  });

  it("should specify capture initialState and rightTab summary for every board", () => {
    const listIds = new Set<BoardId>([...DESKTOP_LIST_IDS, ...PHONE_IDS]);

    for (const board of approvedBoards) {
      expect(board.initialState.rightTab).toBe("summary");
      expect(board.initialState.filter).toBe("all");
      if (listIds.has(board.id)) {
        expect(board.profileId).toBe("approved-list");
        expect(board.initialState).toMatchObject({
          view: "list",
          selectedId: fixtureRecords.listSelection,
          vision: null,
          trailRoot: null,
          trailLens: null,
        });
      }
    }

    expect(boardById("ApDesktopReq").initialState).toMatchObject({
      leftOpen: true,
      leftTab: "request",
      detailOpen: true,
      sheet: null,
    });
    expect(boardById("ApDesktopAgent").initialState).toMatchObject({
      leftOpen: true,
      leftTab: "agent",
      detailOpen: true,
      sheet: null,
    });
    expect(boardById("ApDesktopClosed").initialState).toMatchObject({
      leftOpen: false,
      detailOpen: false,
      sheet: null,
    });
    expect(boardById("ApPaper").initialState).toMatchObject({
      leftOpen: true,
      leftTab: "agent",
      detailOpen: true,
      sheet: null,
    });
    expect(boardById("ApPhoneList").initialState.sheet).toBeNull();
    expect(boardById("ApPhoneReq").initialState.sheet).toBe("request");
    expect(boardById("ApPhoneAgent").initialState.sheet).toBe("agent");
    expect(boardById("ApPhoneDetail").initialState.sheet).toBe("detail");

    for (const graphId of GRAPH_IDS) {
      const graphBoard = boardById(graphId);
      expect(graphBoard.profileId).toBe("trail");
      expect(graphBoard.initialState).toMatchObject({
        view: "graph",
        selectedId: null,
        leftOpen: false,
        detailOpen: false,
        sheet: null,
        vision: "trail",
        trailRoot: fixtureRecords.trailRoot,
        trailLens: "chrono",
      });
    }
  });

  it("should include an explicit openList action for every desktop list board", () => {
    for (const id of DESKTOP_LIST_IDS) {
      const board = boardById(id);
      const hasOpenList = board.openingSequence.some((action) => action.type === "openList");

      expect(board.initialState.view).toBe("list");
      expect(hasOpenList).toBe(true);
    }
  });

  it("should resolve all opening sequence action payloads and initial ids against seeded profiles", () => {
    const root = makeTempRoot(tempRoots);
    const seededByProfile = new Map<FixtureId, SeededFixture>([
      ["approved-list", seedPanelFixture("approved-list", path.join(root, "approved-list"))],
      ["trail", seedPanelFixture("trail", path.join(root, "trail"))],
    ]);

    for (const board of approvedBoards) {
      const seeded = seededByProfile.get(board.profileId);
      expect(seeded).toBeDefined();
      const recordIds = new Set(seeded!.recordIds);

      if (board.initialState.selectedId !== null) {
        expect(recordIds.has(board.initialState.selectedId)).toBe(true);
      }
      if (board.initialState.trailRoot !== null) {
        expect(recordIds.has(board.initialState.trailRoot)).toBe(true);
      }

      expect(board.openingSequence.length).toBeGreaterThan(0);
      for (const action of board.openingSequence) {
        assertValidAction(action, recordIds);
      }
    }
  });
});

function assertValidAction(action: BoardAction, recordIds: ReadonlySet<string>): void {
  switch (action.type) {
    case "openList":
      expect(Object.keys(action)).toEqual(["type"]);
      return;
    case "selectRecord":
    case "activateNode":
      expect(recordIds.has(action.recordId)).toBe(true);
      return;
    case "setLeftPanel":
    case "setDetailPanel":
      expect(typeof action.open).toBe("boolean");
      return;
    case "setLeftTab":
      expect(["request", "agent"]).toContain(action.tab);
      return;
    case "setSheet":
      expect(["request", "agent", "detail", null]).toContain(action.sheet);
      return;
    case "openGraph":
      expect(["trail", "panorama"]).toContain(action.vision);
      if (action.rootId !== null) {
        expect(recordIds.has(action.rootId)).toBe(true);
      }
      return;
    case "setTrailLens":
      expect(["chrono", "retro"]).toContain(action.lens);
      return;
    default: {
      const unreachable: never = action;
      throw new Error(`Unexpected action: ${JSON.stringify(unreachable)}`);
    }
  }
}

describe("Refinement fixture seeding and datasets", () => {
  const tempRoots = createTempRoots();
  let server: PanelProcess | undefined;

  afterAll(async () => {
    await server?.kill();
    server = undefined;
    cleanupTempRoots(tempRoots);
  });

  it("should produce identical ids, relations, db content and board actions across two independent roots", () => {
    const rootA = makeTempRoot(tempRoots);
    const rootB = makeTempRoot(tempRoots);
    const boardsSnapshotBefore = JSON.stringify(approvedBoards);

    for (const fixtureId of ALL_FIXTURE_IDS) {
      const seededA = seedPanelFixture(fixtureId, path.join(rootA, fixtureId));
      const seededB = seedPanelFixture(fixtureId, path.join(rootB, fixtureId));

      expect(seededA.fixtureId).toBe(fixtureId);
      expect(seededB.fixtureId).toBe(fixtureId);
      expect(seededA.recordIds).toEqual(seededB.recordIds);
      expect(seededA.relations).toEqual(seededB.relations);
      expect(seededA.trailRoot).toBe(seededB.trailRoot);
      expect(seededA.emptyFilter).toBe(seededB.emptyFilter);

      const dbA = openDb(seededA.dbPath, { readOnly: true });
      const dbB = openDb(seededB.dbPath, { readOnly: true });
      try {
        expect(all(dbA, "SELECT id, type, data_json FROM nodes ORDER BY id")).toEqual(
          all(dbB, "SELECT id, type, data_json FROM nodes ORDER BY id"),
        );
        expect(all(dbA, "SELECT id, relation_type, source_id, target_id FROM relations ORDER BY id")).toEqual(
          all(dbB, "SELECT id, relation_type, source_id, target_id FROM relations ORDER BY id"),
        );
      } finally {
        dbA.close();
        dbB.close();
      }
    }

    expect(JSON.stringify(approvedBoards)).toBe(boardsSnapshotBefore);
  });

  it("should expose the required fixture record constants and 17-node 16-edge boardGraph mapping", async () => {
    const root = makeTempRoot(tempRoots);
    const trail = seedPanelFixture("trail", path.join(root, "trail"));
    const mappedIds = Object.values(fixtureRecords.boardGraph);

    expect(fixtureRecords.listSelection).toBe("checks.test-suite");
    expect(fixtureRecords.trailRoot).toBe("work-items.panel-record-graph");
    expect(fixtureRecords.otherTrailRoot).toBe("work-items.panel-ui-fixture-other");
    expect(fixtureRecords.longSummary).toBe("guidelines.panel-ui-fixture-long-summary");
    expect(fixtureRecords.emptyFilter).toBe("hide-all-types");

    expect(Object.keys(fixtureRecords.boardGraph).sort()).toEqual([...BOARD_GRAPH_IDENTITIES].sort());
    expect(new Set(mappedIds).size).toBe(17);
    for (const fullId of mappedIds) {
      expect(trail.recordIds).toContain(fullId);
    }

    const trailServer = await startPanel({
      args: panelArgs({ projectDir: trail.projectDir, dbPath: trail.dbPath }),
      env: isolatedEnv(),
    });
    server = trailServer;
    const state = (await getState(trailServer.port(), { bootstrap: true })).json() as { windowId: string };
    const graphRes = await request(trailServer.port(), "/api/graph", {
      headers: { "x-panel-window": state.windowId },
    });

    expect(graphRes.status, graphRes.text).toBe(200);
    const graphBody = graphRes.json() as {
      projection: {
        nodes: { id: string }[];
        edges: { from: string; to: string }[];
      };
    };
    const projectedNodeIds = new Set(graphBody.projection.nodes.map((node) => node.id));
    for (const fullId of mappedIds) {
      expect(projectedNodeIds.has(fullId)).toBe(true);
    }

    const edgePairs = new Set(graphBody.projection.edges.map((edge) => `${edge.from}->${edge.to}`));
    for (const [fromSlug, toSlug] of BOARD_GRAPH_EDGES) {
      const fromId = fixtureRecords.boardGraph[fromSlug];
      const toId = fixtureRecords.boardGraph[toSlug];
      expect(edgePairs.has(`${fromId}->${toId}`)).toBe(true);
    }

    await trailServer.kill();
    server = undefined;
  });

  it("should seed synthetic with exactly 125 nodes and 250 directed relations", () => {
    const root = makeTempRoot(tempRoots);

    const synthetic = seedPanelFixture("synthetic", path.join(root, "synthetic"));

    expect(synthetic.recordIds).toHaveLength(125);
    expect(new Set(synthetic.recordIds).size).toBe(125);
    expect(synthetic.relations).toHaveLength(250);
    expect(new Set(synthetic.relations.map((rel) => rel.id)).size).toBe(250);
  });

  it("should include a directed cycle in the synthetic graph", () => {
    const root = makeTempRoot(tempRoots);

    const synthetic = seedPanelFixture("synthetic", path.join(root, "synthetic"));

    expect(hasDirectedCycle(synthetic.recordIds, synthetic.relations)).toBe(true);
  });

  it("should include parallel relations with distinct ids between the same ordered pair in synthetic", () => {
    const root = makeTempRoot(tempRoots);
    const synthetic = seedPanelFixture("synthetic", path.join(root, "synthetic"));

    const idsByPair = new Map<string, Set<string>>();
    for (const rel of synthetic.relations) {
      const key = `${rel.sourceId}\0${rel.targetId}`;
      const ids = idsByPair.get(key) ?? new Set<string>();
      ids.add(rel.id);
      idsByPair.set(key, ids);
    }

    const hasParallelPair = [...idsByPair.values()].some((ids) => ids.size >= 2);
    expect(hasParallelPair).toBe(true);
  });

  it("should include a disconnected component in the synthetic graph", () => {
    const root = makeTempRoot(tempRoots);

    const synthetic = seedPanelFixture("synthetic", path.join(root, "synthetic"));

    expect(countWeakComponents(synthetic.recordIds, synthetic.relations)).toBeGreaterThan(1);
  });

  it("should parse a nonempty synthetic graph result before verifying the emptyFilter marker", async () => {
    const root = makeTempRoot(tempRoots);
    const synthetic = seedPanelFixture("synthetic", path.join(root, "synthetic"));
    const approvedList = seedPanelFixture("approved-list", path.join(root, "approved-list"));
    const synthServer = await startPanel({
      args: panelArgs({ projectDir: synthetic.projectDir, dbPath: synthetic.dbPath }),
      env: isolatedEnv(),
    });
    server = synthServer;
    const state = (await getState(synthServer.port(), { bootstrap: true })).json() as { windowId: string };

    const graphRes = await request(synthServer.port(), "/api/graph", {
      headers: { "x-panel-window": state.windowId },
    });
    const graphBody = graphRes.json() as {
      projection: { nodes: unknown[]; edges: unknown[] };
    };

    expect(graphRes.status, graphRes.text).toBe(200);
    expect(graphBody.projection.nodes.length).toBeGreaterThan(0);
    expect(graphBody.projection.edges.length).toBeGreaterThan(0);
    expect(synthetic.emptyFilter).toBe("hide-all-types");
    expect(approvedList.emptyFilter).toBeNull();

    await synthServer.kill();
    server = undefined;
  });

  it("should seed long-summary with multiple paragraphs and a 120-character unbroken identifier", () => {
    const root = makeTempRoot(tempRoots);
    const longSummary = seedPanelFixture("long-summary", path.join(root, "long-summary"));
    const db = openDb(longSummary.dbPath, { readOnly: true });

    try {
      const rows = all(db, "SELECT data_json FROM nodes WHERE id = ?", fixtureRecords.longSummary);
      expect(rows).toHaveLength(1);
      const data = JSON.parse(String(rows[0]!.data_json)) as { text?: string };
      const text = data.text ?? "";
      const paragraphs = text
        .split(/\n\s*\n/)
        .map((part) => part.trim())
        .filter((part) => part.length > 0);
      const tokens = text.split(/\s+/);

      expect(longSummary.recordIds).toContain(fixtureRecords.longSummary);
      expect(paragraphs.length).toBeGreaterThanOrEqual(2);
      expect(tokens.some((token) => /^[A-Za-z0-9_-]{120}$/.test(token))).toBe(true);
    } finally {
      db.close();
    }
  });
});
