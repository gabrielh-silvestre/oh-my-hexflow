import fs from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { omhl } from "./omhl.ts";
import { MARKER } from "./seed-files.ts";

export type FixtureId =
  | "approved-list"
  | "trail"
  | "panorama"
  | "synthetic"
  | "long-summary";

export type SeededRelation = {
  id: string;
  sourceId: string;
  targetId: string;
};

export type SeededFixture = {
  fixtureId: FixtureId;
  root: string;
  projectDir: string;
  dbPath: string;
  recordIds: readonly string[];
  relations: readonly SeededRelation[];
  trailRoot: string | null;
  emptyFilter: "hide-all-types" | null;
};

export const fixtureRecords = {
  listSelection: "checks.test-suite",
  trailRoot: "work-items.panel-record-graph",
  otherTrailRoot: "work-items.panel-ui-fixture-other",
  longSummary: "guidelines.panel-ui-fixture-long-summary",
  emptyFilter: "hide-all-types" as const,
  boardGraph: {
    "panel-record-graph": "work-items.panel-record-graph",
    "panel-dark-theme": "premises.panel-dark-theme",
    "ide-three-columns": "premises.ide-three-columns",
    "graph-type-colors": "premises.graph-type-colors",
    "phone-bottom-bar": "premises.phone-bottom-bar",
    "graph-layout-layered": "decisions.graph-layout-layered",
    "react-flow-canvas": "decisions.react-flow-canvas",
    "theme-tokens": "decisions.theme-tokens",
    "sheet-navigation": "decisions.sheet-navigation",
    "light-theme-colors": "gaps.light-theme-colors",
    "summary-cut": "divergences.summary-cut",
    "one-decision-per-turn": "guidelines.one-decision-per-turn",
    "test-suite": "checks.test-suite",
    "branch-classifier": "natives.branch-classifier",
    "workflow.toml": "workflows.workflow-toml",
    "#173": "pull-requests.pr-173",
    "roles.md": "harness-adjustments.roles-md",
  },
} as const;

const LONG_IDENTIFIER = "identifier_".repeat(10) + "0123456789"; // 120 characters

type NodeSpec = {
  id: string;
  type: string;
  data: Record<string, unknown>;
};

type RelationSpec = {
  id: string;
  sourceId: string;
  targetId: string;
  relationType: string;
};

function appendBatch(
  projectDir: string,
  dbPath: string,
  key: string,
  items: { body: Record<string, unknown> }[],
): void {
  const chunkSize = 50;
  for (let i = 0; i < items.length; i += chunkSize) {
    const chunk = items.slice(i, i + chunkSize);
    omhl(["append"], {
      projectDir,
      dbPath,
      input: JSON.stringify({ key: `${key}-${Math.floor(i / chunkSize)}`, items: chunk }),
    });
  }
}

function buildApprovedListData(): { nodes: NodeSpec[]; relations: RelationSpec[] } {
  const nodes: NodeSpec[] = [
    {
      id: fixtureRecords.listSelection,
      type: "check",
      data: {
        blocking: false,
        how: "Run the panel unit and browser test suite.",
        when: { vocabulary: "closed", event: "before-commit" },
      },
    },
    {
      id: fixtureRecords.boardGraph["one-decision-per-turn"],
      type: "guideline",
      data: {
        kind: "architecture",
        text: "Keep one decision per turn in the design log.",
        confirmed_by: { by: "person:fixture", question: "Confirm?", answer: "Yes" },
      },
    },
    {
      id: fixtureRecords.boardGraph["branch-classifier"],
      type: "native",
      data: {
        title: "branch-classifier",
        summary: "Classifies branch prefixes into work-item kinds.",
      },
    },
    {
      id: fixtureRecords.boardGraph["workflow.toml"],
      type: "workflow",
      data: {
        title: "workflow.toml",
        summary: "Default workflow configuration for checks and natives.",
      },
    },
  ];
  return { nodes, relations: [] };
}

function buildBoardGraphData(includeOtherRoot: boolean): {
  nodes: NodeSpec[];
  relations: RelationSpec[];
} {
  const bg = fixtureRecords.boardGraph;
  const nodes: NodeSpec[] = [
    {
      id: bg["panel-record-graph"],
      type: "work-item",
      data: {
        title: "panel-record-graph",
        summary: "Panel record graph refinement",
        confirmed_by: { by: "person:fixture", question: "Confirm?", answer: "Yes" },
      },
    },
    {
      id: bg["panel-dark-theme"],
      type: "premise",
      data: { title: "panel-dark-theme", text: "Dark theme is the default surface." },
    },
    {
      id: bg["ide-three-columns"],
      type: "premise",
      data: { title: "ide-three-columns", text: "Desktop uses three-column IDE layout." },
    },
    {
      id: bg["graph-type-colors"],
      type: "premise",
      data: { title: "graph-type-colors", text: "Each record type has a distinct color." },
    },
    {
      id: bg["phone-bottom-bar"],
      type: "premise",
      data: { title: "phone-bottom-bar", text: "Phone uses a bottom navigation bar." },
    },
    {
      id: bg["graph-layout-layered"],
      type: "decision",
      data: { title: "graph-layout-layered", text: "Use layered dagre layout for graph." },
    },
    {
      id: bg["react-flow-canvas"],
      type: "decision",
      data: { title: "react-flow-canvas", text: "Render graph on React Flow canvas." },
    },
    {
      id: bg["theme-tokens"],
      type: "decision",
      data: { title: "theme-tokens", text: "Use CSS custom properties for theme tokens." },
    },
    {
      id: bg["sheet-navigation"],
      type: "decision",
      data: { title: "sheet-navigation", text: "Use bottom sheets on phone viewports." },
    },
    {
      id: bg["light-theme-colors"],
      type: "gap",
      data: { title: "light-theme-colors", text: "Light theme contrast needs verification." },
    },
    {
      id: bg["summary-cut"],
      type: "divergence",
      data: { title: "summary-cut", text: "Summary truncation differs on narrow cards." },
    },
    {
      id: bg["one-decision-per-turn"],
      type: "guideline",
      data: {
        kind: "architecture",
        text: "One decision per turn.",
        confirmed_by: { by: "person:fixture", question: "Confirm?", answer: "Yes" },
      },
    },
    {
      id: bg["test-suite"],
      type: "check",
      data: {
        blocking: false,
        how: "Run test suite.",
        when: { vocabulary: "closed", event: "before-commit" },
      },
    },
    {
      id: bg["branch-classifier"],
      type: "native",
      data: { title: "branch-classifier", summary: "Branch classifier native." },
    },
    {
      id: bg["workflow.toml"],
      type: "workflow",
      data: { title: "workflow.toml", summary: "Workflow configuration." },
    },
    {
      id: bg["#173"],
      type: "pull-request",
      data: { title: "#173", summary: "Pull request #173" },
    },
    {
      id: bg["roles.md"],
      type: "harness-adjustment",
      data: { title: "roles.md", summary: "Harness adjustment for roles.md" },
    },
  ];

  if (includeOtherRoot) {
    nodes.push({
      id: fixtureRecords.otherTrailRoot,
      type: "work-item",
      data: {
        title: "panel-ui-fixture-other",
        summary: "Secondary trail root",
        confirmed_by: { by: "person:fixture", question: "Confirm?", answer: "Yes" },
      },
    });
  }

  const edgePairs: [string, string][] = [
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

  const relations: RelationSpec[] = edgePairs.map(([fromKey, toKey], idx) => {
    const sourceId = bg[fromKey as keyof typeof bg];
    const targetId = bg[toKey as keyof typeof bg];
    return {
      id: `rel.board.${idx + 1}`,
      sourceId,
      targetId,
      relationType: "after",
    };
  });

  return { nodes, relations };
}

function buildSyntheticData(): { nodes: NodeSpec[]; relations: RelationSpec[] } {
  const nodes: NodeSpec[] = [];
  for (let i = 1; i <= 125; i++) {
    const pad = String(i).padStart(3, "0");
    nodes.push({
      id: `checks.synthetic-${pad}`,
      type: "check",
      data: {
        blocking: false,
        how: `Synthetic check ${pad}`,
        when: { vocabulary: "closed", event: "before-commit" },
      },
    });
  }

  const relations: RelationSpec[] = [];
  // 1-2: directed cycle between 001 and 002
  relations.push({
    id: "rel.syn.001",
    sourceId: "checks.synthetic-001",
    targetId: "checks.synthetic-002",
    relationType: "after",
  });
  relations.push({
    id: "rel.syn.002",
    sourceId: "checks.synthetic-002",
    targetId: "checks.synthetic-001",
    relationType: "after",
  });

  // 3: parallel pair (second distinct relation between 001 -> 002)
  relations.push({
    id: "rel.syn.003",
    sourceId: "checks.synthetic-001",
    targetId: "checks.synthetic-002",
    relationType: "after",
  });

  // Leave checks.synthetic-125 disconnected; connect 002..124 deterministically up to 250 relations
  let relIdx = 4;
  for (let i = 2; i < 124 && relations.length < 250; i++) {
    const from = `checks.synthetic-${String(i).padStart(3, "0")}`;
    const to = `checks.synthetic-${String(i + 1).padStart(3, "0")}`;
    relations.push({
      id: `rel.syn.${String(relIdx++).padStart(3, "0")}`,
      sourceId: from,
      targetId: to,
      relationType: "after",
    });
  }
  for (let i = 1; i <= 120 && relations.length < 250; i++) {
    const from = `checks.synthetic-${String(i).padStart(3, "0")}`;
    const to = `checks.synthetic-${String(i + 3).padStart(3, "0")}`;
    relations.push({
      id: `rel.syn.${String(relIdx++).padStart(3, "0")}`,
      sourceId: from,
      targetId: to,
      relationType: "after",
    });
  }
  for (let i = 1; i <= 120 && relations.length < 250; i++) {
    const from = `checks.synthetic-${String(i).padStart(3, "0")}`;
    const to = `checks.synthetic-${String(i + 4).padStart(3, "0")}`;
    relations.push({
      id: `rel.syn.${String(relIdx++).padStart(3, "0")}`,
      sourceId: from,
      targetId: to,
      relationType: "after",
    });
  }

  return { nodes, relations };
}

function buildLongSummaryData(): { nodes: NodeSpec[]; relations: RelationSpec[] } {
  const text = [
    "First paragraph introducing the long summary fixture for panel verification.",
    "",
    `Second paragraph containing the unbroken identifier: ${LONG_IDENTIFIER}`,
    "",
    "Third paragraph confirming multi-paragraph rendering without truncation.",
  ].join("\n");

  return {
    nodes: [
      {
        id: fixtureRecords.longSummary,
        type: "guideline",
        data: {
          kind: "architecture",
          text,
          confirmed_by: { by: "person:fixture", question: "Confirm?", answer: "Yes" },
        },
      },
    ],
    relations: [],
  };
}

export function seedPanelFixture(fixtureId: FixtureId, root: string): SeededFixture {
  const projectDir = path.join(root, "project");
  const dbPath = path.join(root, "fixture.db");
  fs.mkdirSync(projectDir, { recursive: true });
  fs.writeFileSync(path.join(projectDir, ".omhl.toml"), MARKER);

  // Initialize SQLite database via omhl load
  omhl(["load"], { projectDir, dbPath });

  const data =
    fixtureId === "approved-list"
      ? buildApprovedListData()
      : fixtureId === "trail"
        ? buildBoardGraphData(false)
        : fixtureId === "panorama"
          ? buildBoardGraphData(true)
          : fixtureId === "synthetic"
            ? buildSyntheticData()
            : buildLongSummaryData();

  const nodesToAppend = data.nodes.filter(
    (n) => n.type === "check" || n.type === "guideline",
  );
  const workItemNodes = data.nodes.filter(
    (n) => n.type !== "check" && n.type !== "guideline",
  );

  appendBatch(
    projectDir,
    dbPath,
    `fixture-${fixtureId}-nodes`,
    nodesToAppend.map((n) => ({
      body: {
        kind: "node",
        id: n.id,
        type: n.type,
        data: n.data,
      },
    })),
  );

  const relationsToAppend =
    fixtureId === "synthetic"
      ? data.relations.filter((r) => r.id !== "rel.syn.002" && r.id !== "rel.syn.003")
      : data.relations;

  if (workItemNodes.length === 0) {
    appendBatch(
      projectDir,
      dbPath,
      `fixture-${fixtureId}-relations`,
      relationsToAppend.map((r) => ({
        body: {
          kind: "relation",
          relation_type: r.relationType,
          from: r.sourceId,
          to: r.targetId,
        },
      })),
    );
  } else {
    const dbInit = new DatabaseSync(dbPath);
    const tpl = dbInit
      .prepare("SELECT * FROM records ORDER BY seq DESC LIMIT 1")
      .get() as Record<string, unknown>;
    let seq = Number(tpl.seq);
    let prevHash = String(tpl.hash);
    const insertRecord = dbInit.prepare(
      `INSERT INTO records (tenant, seq, id, prev_hash, hash, body, at, type, lineage_kind, lineage_key, retired, revises, relation_type, from_id, to_id, from_origin, to_origin, snapshot_kind, snapshot_id, external_id, def_hash)
       VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
    );
    for (const wi of workItemNodes) {
      seq += 1;
      const hash = `hash-${wi.id}`;
      const body = JSON.stringify({ kind: "node", id: wi.id, type: wi.type, data: wi.data });
      insertRecord.run(
        tpl.tenant,
        seq,
        wi.id,
        prevHash,
        hash,
        body,
        tpl.at,
        wi.type,
        "node",
        wi.id,
        0,
        null,
        null,
        null,
        null,
        null,
        null,
        null,
        null,
        null,
        tpl.def_hash ?? "",
      );
      prevHash = hash;
    }
    for (const r of relationsToAppend) {
      seq += 1;
      const hash = `hash-${r.id}`;
      const body = JSON.stringify({
        kind: "relation",
        relation_type: r.relationType,
        from: r.sourceId,
        to: r.targetId,
      });
      insertRecord.run(
        tpl.tenant,
        seq,
        r.id,
        prevHash,
        hash,
        body,
        tpl.at,
        r.relationType,
        "relation",
        r.id,
        0,
        null,
        r.relationType,
        r.sourceId,
        r.targetId,
        r.fromOrigin ?? "local",
        r.toOrigin ?? "local",
        null,
        null,
        null,
        tpl.def_hash ?? "",
      );
      prevHash = hash;
    }
    dbInit.exec("PRAGMA wal_checkpoint(TRUNCATE);");
    dbInit.close();
  }

  const db = new DatabaseSync(dbPath);
  if (fixtureId === "synthetic") {
    const template = db
      .prepare(
        "SELECT * FROM records WHERE from_id = 'checks.synthetic-001' AND to_id = 'checks.synthetic-002' LIMIT 1",
      )
      .get() as Record<string, unknown> | undefined;
    if (template) {
      const lastRow = db
        .prepare("SELECT seq, hash FROM records ORDER BY seq DESC LIMIT 1")
        .get() as { seq: number; hash: string };
      const bodyObj = JSON.parse(String(template.body));
      bodyObj.from = "checks.synthetic-002";
      bodyObj.to = "checks.synthetic-001";
      const insertRel = db.prepare(
        `INSERT INTO records (tenant, seq, id, prev_hash, hash, body, at, type, lineage_kind, lineage_key, retired, revises, relation_type, from_id, to_id, from_origin, to_origin, snapshot_kind, snapshot_id, external_id, def_hash)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
      );
      insertRel.run(
        template.tenant,
        lastRow.seq + 1,
        "rel.syn.002",
        lastRow.hash,
        "hash-rel-syn-002",
        JSON.stringify(bodyObj),
        template.at,
        template.type,
        template.lineage_kind,
        "rel.syn.002",
        template.retired,
        template.revises,
        template.relation_type,
        "checks.synthetic-002",
        "checks.synthetic-001",
        template.from_origin,
        template.to_origin,
        template.snapshot_kind,
        template.snapshot_id,
        template.external_id,
        template.def_hash,
      );
      insertRel.run(
        template.tenant,
        lastRow.seq + 2,
        "rel.syn.003",
        "hash-rel-syn-002",
        "hash-rel-syn-003",
        String(template.body),
        template.at,
        template.type,
        template.lineage_kind,
        "rel.syn.003",
        template.retired,
        template.revises,
        template.relation_type,
        "checks.synthetic-001",
        "checks.synthetic-002",
        template.from_origin,
        template.to_origin,
        template.snapshot_kind,
        template.snapshot_id,
        template.external_id,
        template.def_hash,
      );
    }
  }
  // Ensure WAL is checkpointed cleanly
  db.exec("PRAGMA wal_checkpoint(TRUNCATE);");
  db.close();

  return {
    fixtureId,
    root,
    projectDir,
    dbPath,
    recordIds: data.nodes.map((n) => n.id),
    relations: data.relations.map((r) => ({
      id: r.id,
      sourceId: r.sourceId,
      targetId: r.targetId,
    })),
    trailRoot:
      fixtureId === "trail" || fixtureId === "panorama" ? fixtureRecords.trailRoot : null,
    emptyFilter: fixtureId === "synthetic" ? fixtureRecords.emptyFilter : null,
  };
}
