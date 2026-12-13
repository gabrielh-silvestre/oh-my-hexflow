import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { omhl } from "../fixtures/omhl.ts";
import { emptyGraphProjection, graphNodeById } from "../src/server/graph.ts";
import type { GraphEdge, GraphFilter, GraphNode, GraphProjection } from "../web/src/state/types-graph.ts";
import { getState, isolatedEnv, panelArgs, postAction, request, startPanel, type PanelProcess } from "./helpers/panel.ts";
import { useProfile } from "./helpers/profile.ts";

type GraphResponse = {
  windowId: string;
  shownSeq: number | null;
  filter: GraphFilter;
  selectedId: string | null;
  projection: GraphProjection;
};

type SelectNodeResponse = {
  selectedId: string;
  stateVersion: number;
  projection: GraphProjection;
};

function appendRecords(projectDir: string, dbPath: string, items: unknown[]): void {
  omhl(["append"], {
    projectDir,
    dbPath,
    input: JSON.stringify({ items }),
  });
}

function appendNode(projectDir: string, dbPath: string, id: string, type: string, data: Record<string, unknown>): void {
  appendRecords(projectDir, dbPath, [{ body: { kind: "node", id, type, data } }]);
}

function appendRelation(projectDir: string, dbPath: string, relationType: string, from: string, to: string): void {
  appendRecords(projectDir, dbPath, [
    { body: { kind: "relation", relation_type: relationType, from, to } },
  ]);
}

async function fetchGraph(port: number, windowId: string): Promise<GraphResponse> {
  const res = await request(port, "/api/graph", {
    headers: { "x-panel-window": windowId },
  });
  expect(res.status, res.text).toBe(200);
  return res.json() as GraphResponse;
}

describe("Graph projection unit helpers", () => {
  it("should return an empty projection with the default live filter", () => {
    const empty = emptyGraphProjection();

    expect(empty).toEqual({
      nodes: [],
      edges: [],
      verificationMarks: [],
      defaultFilter: {
        liveness: ["live"],
        types: [],
        edgeKinds: ["field", "relation", "citation"],
        period: null,
        includeRetiredRelations: false,
      },
    });
  });

  it("should look up a graph node by id or return undefined", () => {
    const node: GraphNode = {
      id: "checks.aligned-check",
      type: "check",
      workItem: null,
      liveness: "live",
      revisionCount: 1,
      createdAt: "2026-01-01T00:00:00Z",
      updatedAt: "2026-01-01T00:00:00Z",
      colorState: "info",
    };
    const projection: GraphProjection = {
      ...emptyGraphProjection(),
      nodes: [node],
    };

    const found = graphNodeById(projection, "checks.aligned-check");
    const missing = graphNodeById(projection, "checks.does-not-exist");

    expect(found).toEqual(node);
    expect(missing).toBeUndefined();
  });
});

describe("Graph projection HTTP and action behavior", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess;
  let windowId: string;

  beforeAll(async () => {
    const profile = fresh();
    const { projectDir, dbPath } = profile;

    appendNode(projectDir, dbPath, "work-items.w-live", "work-item", {
      title: "Live work item",
      status: "open",
    });
    appendNode(projectDir, dbPath, "premises.p-live", "premise", {
      text: "Live premise for graph projection",
      status: "assumed",
      work_item: "work-items.w-live",
    });
    appendNode(projectDir, dbPath, "decisions.d-live", "decision", {
      text: "Live decision for graph projection",
      evidence: [{ source: "spec", summary: "Confirmed requirement" }],
      work_item: "work-items.w-live",
    });
    appendNode(projectDir, dbPath, "gaps.g-live", "gap", {
      question: "Which rule applies?",
      context: "Graph projection check",
      work_item: "work-items.w-live",
    });
    appendNode(projectDir, dbPath, "divergences.div-open", "divergence", {
      source_ref: "decisions.d-live",
      kind: "partial",
      text: "Open divergence for warn color state",
      evidence: [{ source: "review", summary: "Partial match" }],
      resolution: "open",
      work_item: "work-items.w-live",
    });
    appendNode(projectDir, dbPath, "harness-adjustments.ha-live", "harness-adjustment", {
      text: "Transpose arch rule into harness",
      work_item: "work-items.w-live",
    });
    fs.writeFileSync(
      path.join(projectDir, ".omhl", "guidelines", "g-superseder.toml"),
      `kind = "architecture"\ntext = "Replacement live guideline"\n`,
    );
    fs.writeFileSync(
      path.join(projectDir, ".omhl", "guidelines", "g-superseded.toml"),
      `kind = "architecture"\ntext = "Superseded live guideline"\n`,
    );
    fs.writeFileSync(
      path.join(projectDir, ".omhl", "checks", "attest-fail.toml"),
      `blocking = false\nhow = "Manual attestation check"\n[when]\nevent = "before-commit"\n`,
    );
    omhl(["load"], { projectDir, dbPath });

    appendRelation(projectDir, dbPath, "supports", "premises.p-live", "decisions.d-live");
    appendRelation(projectDir, dbPath, "contradicts", "premises.p-live", "guidelines.arch-rule");
    appendRelation(projectDir, dbPath, "answers", "decisions.d-live", "gaps.g-live");
    appendRelation(projectDir, dbPath, "rests-on", "decisions.d-live", "guidelines.arch-rule");
    appendRelation(projectDir, dbPath, "supersedes", "guidelines.g-superseder", "guidelines.g-superseded");
    appendRelation(projectDir, dbPath, "transposes", "harness-adjustments.ha-live", "guidelines.arch-rule");

    execFileSync("git", ["add", "-A"], { cwd: projectDir, stdio: "pipe" });
    execFileSync(
      "git",
      ["-c", "commit.gpgsign=false", "-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-q", "-m", "seed"],
      { cwd: projectDir, stdio: "pipe" },
    );

    omhl(["attest", "checks.attest-fail", "work-items.w-live", "--outcome", "failed", "--note", "failed in test"], {
      projectDir,
      dbPath,
    });

    appendNode(projectDir, dbPath, "work-items.w-closed", "work-item", {
      title: "Closed work item",
      status: "open",
    });
    appendNode(projectDir, dbPath, "decisions.d-closed-linker", "decision", {
      text: "Decision from closed work item",
      evidence: [{ source: "spec", summary: "Closed WI link" }],
      work_item: "work-items.w-closed",
    });
    appendRelation(projectDir, dbPath, "rests-on", "decisions.d-closed-linker", "guidelines.arch-rule");

    omhl(["close", "work-items.w-closed", "--abandon", "--reason", "test", "--note", "closed for graph test"], {
      projectDir,
      dbPath,
    });

    server = await startPanel({ args: panelArgs({ projectDir, dbPath }), env: isolatedEnv() });
    const state = (await getState(server.port(), { bootstrap: true })).json() as { windowId: string };
    windowId = state.windowId;
  });

  afterAll(async () => {
    await server?.kill();
  });

  it("should default to the live overview excluding retired and closed records", async () => {
    const graph = await fetchGraph(server.port(), windowId);
    const nodeIds = new Set(graph.projection.nodes.map((node) => node.id));

    expect(graph.windowId).toBe(windowId);
    expect(graph.filter).toEqual({
      liveness: ["live"],
      types: [],
      edgeKinds: ["field", "relation", "citation"],
      period: null,
      includeRetiredRelations: false,
    });
    expect(nodeIds.has("work-items.w-live")).toBe(true);
    expect(nodeIds.has("checks.retired-check")).toBe(false);
    expect(nodeIds.has("guidelines.retired-rule")).toBe(false);
    expect(nodeIds.has("work-items.w-closed")).toBe(false);
    expect(nodeIds.has("decisions.d-closed-linker")).toBe(false);
  });

  it("should include retired nodes and retired relations only when requested by filter_graph", async () => {
    const filtered = await postAction(
      server.port(),
      "filter_graph",
      { liveness: ["live", "retired"], includeRetiredRelations: true },
      "ui",
      windowId,
    );
    const graph = await fetchGraph(server.port(), windowId);
    const nodeIds = new Set(graph.projection.nodes.map((node) => node.id));
    const retiredAfterEdge = graph.projection.edges.find(
      (edge) => edge.kind === "relation" && edge.label === "after" && edge.from === "checks.after-timeline" && edge.retired,
    );

    expect(filtered.status).toBe(200);
    expect(nodeIds.has("checks.retired-check")).toBe(true);
    expect(nodeIds.has("guidelines.retired-rule")).toBe(true);
    expect(retiredAfterEdge).toMatchObject({
      from: "checks.after-timeline",
      to: "checks.aligned-check",
      kind: "relation",
      label: "after",
      retired: true,
    });

    await postAction(
      server.port(),
      "filter_graph",
      { liveness: ["live"], includeRetiredRelations: false },
      "ui",
      windowId,
    );
  });

  it("should project all seven relation types including supersedes", async () => {
    const graph = await fetchGraph(server.port(), windowId);
    const relationLabels = new Set(
      graph.projection.edges.filter((edge) => edge.kind === "relation").map((edge) => edge.label),
    );

    expect(relationLabels).toEqual(
      new Set(["after", "supports", "contradicts", "answers", "rests-on", "supersedes", "transposes"]),
    );
  });

  it("should emit verification marks only for attestations and compute warn and bad color states", async () => {
    const graph = await fetchGraph(server.port(), windowId);
    const attestCheck = graph.projection.nodes.find((node) => node.id === "checks.attest-fail");
    const openDivergence = graph.projection.nodes.find((node) => node.id === "divergences.div-open");
    const liveWorkItem = graph.projection.nodes.find((node) => node.id === "work-items.w-live");

    expect(graph.projection.verificationMarks).toEqual([
      {
        check: "checks.attest-fail",
        workItem: "work-items.w-live",
        outcome: "failed",
        at: expect.any(String),
      },
    ]);
    expect(attestCheck).toMatchObject({
      colorState: "bad",
      lastVerification: [
        {
          check: "checks.attest-fail",
          workItem: "work-items.w-live",
          outcome: "failed",
          at: expect.any(String),
        },
      ],
    });
    expect(openDivergence?.colorState).toBe("warn");
    expect(liveWorkItem?.colorState).toBe("info");
  });

  it("should set null revision metadata on workflow.toml and native nodes", async () => {
    const graph = await fetchGraph(server.port(), windowId);
    const workflowNode = graph.projection.nodes.find((node) => node.id === "workflow.toml");
    const nativeNode = graph.projection.nodes.find((node) => node.type === "native");
    const dbCheck = graph.projection.nodes.find((node) => node.id === "checks.after-timeline");

    expect(workflowNode).toMatchObject({
      id: "workflow.toml",
      type: "workflow",
      revisionCount: null,
      createdAt: null,
      updatedAt: null,
    });
    expect(nativeNode).toMatchObject({
      type: "native",
      revisionCount: null,
      createdAt: null,
      updatedAt: null,
    });
    expect(dbCheck).toMatchObject({
      revisionCount: expect.any(Number),
      createdAt: expect.any(String),
      updatedAt: expect.any(String),
    });
  });

  it("should extend the projection with dimmed closed-work-item linkers when selecting a guideline", async () => {
    const res = await postAction(server.port(), "select_node", { id: "guidelines.arch-rule" }, "ui", windowId);

    expect(res.status, res.text).toBe(200);
    const body = res.json() as SelectNodeResponse;
    const closedLinker = body.projection.nodes.find((node) => node.id === "decisions.d-closed-linker");
    expect(body.selectedId).toBe("guidelines.arch-rule");
    expect(closedLinker).toMatchObject({
      id: "decisions.d-closed-linker",
      workItem: "work-items.w-closed",
      dimmed: true,
    });
  });

  it("should reject invalid or missing select_node targets with 400 and 404", async () => {
    const missingId = await postAction(server.port(), "select_node", {}, "ui", windowId);
    const unknownId = await postAction(server.port(), "select_node", { id: "checks.no-such-node" }, "ui", windowId);

    expect(missingId.status).toBe(400);
    expect(missingId.json()).toMatchObject({ error: { code: "invalid-input" } });
    expect(unknownId.status).toBe(404);
    expect(unknownId.json()).toMatchObject({ error: { code: "not-in-snapshot" } });
  });

  it("should reject graph routes and actions without X-Panel-Window", async () => {
    const getRes = await request(server.port(), "/api/graph");
    const actionRes = await postAction(server.port(), "filter_graph", { liveness: ["live"] }, "ui");

    expect(getRes.status).toBe(400);
    expect(actionRes.status).toBe(400);
    expect(actionRes.json()).toMatchObject({ error: { code: "no-window" } });
  });
});
