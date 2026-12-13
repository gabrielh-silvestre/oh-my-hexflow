import fs from "node:fs";
import path from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { omhl } from "../fixtures/omhl.ts";
import { boundaryRegexForId, clearCitationCache, structuralEdgeKeys } from "../src/server/citations.ts";
import type { GraphEdge, GraphProjection } from "../web/src/state/types-graph.ts";
import { getState, isolatedEnv, panelArgs, postAction, request, startPanel, type PanelProcess } from "./helpers/panel.ts";
import { useProfile } from "./helpers/profile.ts";

const CHECK_BODY = `blocking = false\nhow = "Lint check"\ntimeout_secs = 30\nrun = ["sh", "-c", "exit 0"]\n[when]\nevent = "before-commit"\n[[expect]]\nexit = 0\noutcome = "passed"\n`;

type GraphResponse = {
  projection: GraphProjection;
};

function appendRecords(projectDir: string, dbPath: string, items: unknown[]): void {
  omhl(["append"], {
    projectDir,
    dbPath,
    input: JSON.stringify({ items }),
  });
}

async function fetchCitationEdges(port: number, windowId: string): Promise<GraphEdge[]> {
  const res = await request(port, "/api/graph", {
    headers: { "x-panel-window": windowId },
  });
  expect(res.status, res.text).toBe(200);
  const body = res.json() as GraphResponse;
  return body.projection.edges.filter((edge) => edge.kind === "citation");
}

describe("Citation index unit helpers", () => {
  it("should match exact record ids without matching prefix-extended ids", () => {
    const lintRegex = boundaryRegexForId("checks.lint");
    const lintDocsRegex = boundaryRegexForId("checks.lint-docs");

    expect("run checks.lint now".match(lintRegex)).toEqual(["checks.lint"]);
    expect("see checks.lint.".match(lintRegex)).toEqual(["checks.lint"]);
    expect("(checks.lint)".match(lintRegex)).toEqual(["checks.lint"]);
    expect("run checks.lint-docs now".match(lintRegex)).toBeNull();
    expect("run checks.lint.extra now".match(lintRegex)).toBeNull();
    expect("run my-checks.lint now".match(lintRegex)).toBeNull();
    expect("run x_checks.lint now".match(lintRegex)).toBeNull();
    expect("run checks.lint-docs now".match(lintDocsRegex)).toEqual(["checks.lint-docs"]);
    expect("run checks.lint now".match(lintDocsRegex)).toBeNull();
  });

  it("should include bidirectional keys only for field and relation edges", () => {
    const fieldEdge: GraphEdge = { from: "premises.p1", to: "work-items.w1", kind: "field", label: "work_item", retired: false };
    const relationEdge: GraphEdge = { from: "decisions.d1", to: "guidelines.arch-rule", kind: "relation", label: "rests-on", retired: false };
    const citationEdge: GraphEdge = { from: "decisions.d2", to: "checks.lint", kind: "citation", label: "citation", retired: false };

    const onlyCitation = structuralEdgeKeys([citationEdge]);
    const mixed = structuralEdgeKeys([fieldEdge, relationEdge, citationEdge]);

    expect(onlyCitation.size).toBe(0);
    expect(mixed.size).toBe(4);
  });

  it("should expose clearCitationCache without throwing", () => {
    expect(() => clearCitationCache()).not.toThrow();
  });
});

describe("Citation index projection behavior", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess;
  let projectDir: string;
  let dbPath: string;
  let windowId: string;

  beforeAll(async () => {
    const profile = fresh();
    projectDir = profile.projectDir;
    dbPath = profile.dbPath;

    fs.writeFileSync(
      path.join(projectDir, ".omhl", "checks", "lint.toml"),
      `blocking = false\nhow = "Self reference checks.lint"\ntimeout_secs = 30\nrun = ["sh", "-c", "exit 0"]\n[when]\nevent = "before-commit"\n[[expect]]\nexit = 0\noutcome = "passed"\n`,
    );
    fs.writeFileSync(path.join(projectDir, ".omhl", "checks", "lint-docs.toml"), CHECK_BODY);
    omhl(["load"], { projectDir, dbPath });

    appendRecords(projectDir, dbPath, [
      { body: { kind: "node", id: "work-items.w-cite", type: "work-item", data: { title: "Cite WI", status: "open" } } },
    ]);
    appendRecords(projectDir, dbPath, [
      {
        body: {
          kind: "node",
          id: "decisions.d-cite-docs",
          type: "decision",
          data: {
            text: "Requires checks.lint-docs before merge",
            evidence: [{ source: "spec", summary: "Docs lint" }],
            work_item: "work-items.w-cite",
          },
        },
      },
      {
        body: {
          kind: "node",
          id: "premises.p-workflow",
          type: "premise",
          data: {
            text: "Reads workflow.toml for native checks",
            status: "assumed",
            work_item: "work-items.w-cite",
          },
        },
      },
      {
        body: {
          kind: "node",
          id: "premises.p-target",
          type: "premise",
          data: {
            text: "Non-config target premise",
            status: "assumed",
            work_item: "work-items.w-cite",
          },
        },
      },
      {
        body: {
          kind: "node",
          id: "decisions.d-cite-premise",
          type: "decision",
          data: {
            text: "Mentions premises.p-target in prose",
            evidence: [{ source: "spec", summary: "Prose reference" }],
            work_item: "work-items.w-cite",
          },
        },
      },
      {
        body: {
          kind: "node",
          id: "decisions.d-struct",
          type: "decision",
          data: {
            text: "Follows guidelines.arch-rule strictly",
            evidence: [{ source: "spec", summary: "Structural and prose" }],
            work_item: "work-items.w-cite",
          },
        },
      },
      {
        body: {
          kind: "relation",
          relation_type: "rests-on",
          from: "decisions.d-struct",
          to: "guidelines.arch-rule",
        },
      },
      {
        body: {
          kind: "node",
          id: "decisions.d-cite-future",
          type: "decision",
          data: {
            text: "Will cite checks.lint-added once loaded",
            evidence: [{ source: "spec", summary: "Config set change" }],
            work_item: "work-items.w-cite",
          },
        },
      },
    ]);

    server = await startPanel({ args: panelArgs({ projectDir, dbPath }), env: isolatedEnv() });
    const state = (await getState(server.port(), { bootstrap: true })).json() as { windowId: string };
    windowId = state.windowId;
  });

  afterAll(async () => {
    await server?.kill();
  });

  it("should cite checks.lint-docs without false-positively citing checks.lint", async () => {
    const citations = await fetchCitationEdges(server.port(), windowId);

    expect(citations).toContainEqual({
      from: "decisions.d-cite-docs",
      to: "checks.lint-docs",
      kind: "citation",
      label: "citation",
      retired: false,
    });
    expect(citations.some((edge) => edge.from === "decisions.d-cite-docs" && edge.to === "checks.lint")).toBe(false);
  });

  it("should never emit citations targeting workflow.toml or non-config record ids", async () => {
    const citations = await fetchCitationEdges(server.port(), windowId);

    expect(citations.some((edge) => edge.to === "workflow.toml")).toBe(false);
    expect(citations.some((edge) => edge.to === "premises.p-target")).toBe(false);
  });

  it("should exclude self-citations and pairs already linked by a structural edge", async () => {
    const citations = await fetchCitationEdges(server.port(), windowId);

    expect(citations.some((edge) => edge.from === "checks.lint" && edge.to === "checks.lint")).toBe(false);
    expect(citations.some((edge) => edge.from === "decisions.d-struct" && edge.to === "guidelines.arch-rule")).toBe(false);
  });

  it("should invalidate cached citations when max seq or the config id set changes", async () => {
    const before = await fetchCitationEdges(server.port(), windowId);
    expect(before.some((edge) => edge.from === "premises.p-cache-seq" && edge.to === "checks.lint")).toBe(false);
    expect(before.some((edge) => edge.from === "decisions.d-cite-future" && edge.to === "checks.lint-added")).toBe(false);

    appendRecords(projectDir, dbPath, [
      {
        body: {
          kind: "node",
          id: "premises.p-cache-seq",
          type: "premise",
          data: {
            text: "Now mentions checks.lint after snapshot",
            status: "assumed",
            work_item: "work-items.w-cite",
          },
        },
      },
    ]);
    await postAction(server.port(), "refresh", {}, "ui", windowId);
    const afterSeq = await fetchCitationEdges(server.port(), windowId);

    expect(afterSeq).toContainEqual({
      from: "premises.p-cache-seq",
      to: "checks.lint",
      kind: "citation",
      label: "citation",
      retired: false,
    });

    fs.writeFileSync(path.join(projectDir, ".omhl", "checks", "lint-added.toml"), CHECK_BODY);
    omhl(["load"], { projectDir, dbPath });
    await postAction(server.port(), "refresh", {}, "ui", windowId);
    const afterConfigSet = await fetchCitationEdges(server.port(), windowId);

    expect(afterConfigSet).toContainEqual({
      from: "decisions.d-cite-future",
      to: "checks.lint-added",
      kind: "citation",
      label: "citation",
      retired: false,
    });
  });
});
