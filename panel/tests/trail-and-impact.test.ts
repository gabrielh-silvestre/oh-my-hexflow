import fs from "node:fs";
import path from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { omhl } from "../fixtures/omhl.ts";
import type { OccurredImpactEntry, TrailData, ZoomFrame } from "../web/src/state/types-graph.ts";
import { getState, isolatedEnv, panelArgs, postAction, request, startPanel, type PanelProcess } from "./helpers/panel.ts";
import { useProfile } from "./helpers/profile.ts";

type RevisionHistoryResponse = {
  id: string;
  retired: boolean;
  retirementMode: "tombstone" | "force-retired" | null;
  supersededBy: string[];
  supersedes: string[];
  entries: Array<{ seq: number; kind: string }>;
  afterChanges: unknown[];
  occurredImpact: OccurredImpactEntry[];
  stateVersion: number;
};

type AppendResult = {
  results: Array<{ record_id: string }>;
};

function appendRecords(projectDir: string, dbPath: string, items: unknown[]): AppendResult {
  return omhl(["append"], {
    projectDir,
    dbPath,
    input: JSON.stringify({ items }),
  }).parsed as AppendResult;
}

describe("Trail, revision history, occurredImpact, and zoomStack", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess;
  let projectDir: string;
  let dbPath: string;
  let windowA: string;
  let windowB: string;
  let shownSeqA: number;

  beforeAll(async () => {
    const profile = fresh();
    projectDir = profile.projectDir;
    dbPath = profile.dbPath;

    appendRecords(projectDir, dbPath, [
      { body: { kind: "node", id: "work-items.w-trail", type: "work-item", data: { title: "Trail WI", status: "open" } } },
    ]);
    appendRecords(projectDir, dbPath, [
      {
        body: {
          kind: "node",
          id: "premises.p-before",
          type: "premise",
          data: {
            text: "Premise before snapshot",
            status: "assumed",
            work_item: "work-items.w-trail",
          },
        },
      },
      {
        body: {
          kind: "node",
          id: "gaps.g-open",
          type: "gap",
          data: { question: "Unanswered question?", context: "Retro check", work_item: "work-items.w-trail" },
        },
      },
      {
        body: {
          kind: "node",
          id: "divergences.div-retro",
          type: "divergence",
          data: {
            source_ref: "premises.p-before",
            kind: "missing",
            text: "Divergence for retro",
            evidence: [{ source: "review", summary: "Observed mismatch" }],
            resolution: "open",
            work_item: "work-items.w-trail",
          },
        },
      },
    ]);

    fs.writeFileSync(
      path.join(projectDir, ".omhl", "guidelines", "impact-target.toml"),
      `kind = "architecture"\ntext = "Target guideline for relation impact"\n`,
    );
    omhl(["load"], { projectDir, dbPath });

    appendRecords(projectDir, dbPath, [
      {
        body: {
          kind: "node",
          id: "premises.p-nonconfig",
          type: "premise",
          data: {
            text: "Non-config target premise",
            status: "assumed",
            work_item: "work-items.w-trail",
          },
        },
      },
    ]);

    appendRecords(projectDir, dbPath, [
      {
        body: {
          kind: "node",
          id: "decisions.d-rel-only",
          type: "decision",
          data: {
            text: "Decision linked only by structural relations",
            evidence: [{ source: "spec", summary: "No prose id mention" }],
            work_item: "work-items.w-trail",
          },
        },
      },
      {
        body: {
          kind: "relation",
          relation_type: "rests-on",
          from: "decisions.d-rel-only",
          to: "guidelines.impact-target",
        },
      },
      {
        body: {
          kind: "relation",
          relation_type: "supports",
          from: "decisions.d-rel-only",
          to: "premises.p-nonconfig",
        },
      },
    ]);

    server = await startPanel({ args: panelArgs({ projectDir, dbPath }), env: isolatedEnv() });
    const stateA = (await getState(server.port(), { bootstrap: true })).json() as { windowId: string; shownSeq: number };
    const stateB = (await getState(server.port(), { clone: true })).json() as { windowId: string };
    windowA = stateA.windowId;
    shownSeqA = stateA.shownSeq;
    windowB = stateB.windowId;

    // Append records after windowA's snapshot to verify shownSeq bounding.
    appendRecords(projectDir, dbPath, [
      {
        body: {
          kind: "node",
          id: "premises.p-after",
          type: "premise",
          data: { text: "Premise appended after snapshot", status: "assumed", work_item: "work-items.w-trail" },
        },
      },
      {
        body: {
          kind: "node",
          id: "work-items.w-after",
          type: "work-item",
          data: { title: "Work item after snapshot", status: "open" },
        },
      },
    ]);
  });

  afterAll(async () => {
    await server?.kill();
  });

  it("should bound trail by shownSeq and match omhl report retro", async () => {
    const cliOutput = omhl(["report", "retro", "work-items.w-trail"], { projectDir, dbPath }).parsed as {
      retro: {
        divergences: unknown[];
        amendments: { approved: unknown[]; pending: unknown[] };
        no_criterion: Array<{ gap: string; answered_by: string }>;
        open_gaps: Array<{ gap: string } | string>;
      };
    };

    const res = await request(server.port(), "/api/window/trail?id=work-items.w-trail", {
      headers: { "x-panel-window": windowA },
    });

    expect(res.status, res.text).toBe(200);
    const { trail } = res.json() as { trail: TrailData };
    expect(trail.workItem.id).toBe("work-items.w-trail");
    expect(trail.chronological.every((entry) => entry.seq <= shownSeqA)).toBe(true);
    expect(trail.chronological.some((entry) => entry.id === "premises.p-after")).toBe(false);
    expect(trail.retro.divergences).toEqual(cliOutput.retro.divergences);
    expect(trail.retro.amendments).toEqual(cliOutput.retro.amendments);
    expect(trail.retro.openGaps).toEqual(cliOutput.retro.open_gaps);
  });

  it("should reject missing trail id with 400 and post-snapshot ids with 404", async () => {
    const missing = await request(server.port(), "/api/window/trail", {
      headers: { "x-panel-window": windowA },
    });
    const postSnapshotTrail = await request(server.port(), "/api/window/trail?id=work-items.w-after", {
      headers: { "x-panel-window": windowA },
    });
    const postSnapshotAction = await postAction(server.port(), "open_trail", { id: "work-items.w-after" }, "ui", windowA);
    const postSnapshotRevisions = await postAction(server.port(), "open_revisions", { id: "work-items.w-after" }, "ui", windowA);

    expect(missing.status).toBe(400);
    expect(missing.json()).toMatchObject({ error: { code: "invalid-input" } });
    expect(postSnapshotTrail.status).toBe(404);
    expect(postSnapshotTrail.json()).toMatchObject({ error: { code: "not-in-snapshot" } });
    expect(postSnapshotAction.status).toBe(404);
    expect(postSnapshotAction.json()).toMatchObject({ error: { code: "not-in-snapshot" } });
    expect(postSnapshotRevisions.status).toBe(404);
    expect(postSnapshotRevisions.json()).toMatchObject({ error: { code: "not-in-snapshot" } });
  });

  it("should not write to change-requests.jsonl or the database when opening a trail", async () => {
    const changeRequestsPath = path.join(projectDir, ".omhl", "change-requests.jsonl");
    const beforeVerify = omhl(["verify"], { projectDir, dbPath }).parsed as { total_records: number };

    const res = await postAction(server.port(), "open_trail", { id: "work-items.w-trail" }, "ui", windowA);

    const afterVerify = omhl(["verify"], { projectDir, dbPath }).parsed as { total_records: number };
    expect(res.status, res.text).toBe(200);
    expect(fs.existsSync(changeRequestsPath)).toBe(false);
    expect(afterVerify.total_records).toBe(beforeVerify.total_records);

    await postAction(server.port(), "zoom_back", {}, "ui", windowA);
  });

  it("should render retired records as tombstone or force-retired in open_revisions", async () => {
    const checkRes = await postAction(server.port(), "open_revisions", { id: "checks.retired-check" }, "ui", windowA);
    const guidelineRes = await postAction(server.port(), "open_revisions", { id: "guidelines.retired-rule" }, "ui", windowA);

    expect(checkRes.status, checkRes.text).toBe(200);
    expect(guidelineRes.status, guidelineRes.text).toBe(200);
    const checkBody = checkRes.json() as RevisionHistoryResponse;
    const guidelineBody = guidelineRes.json() as RevisionHistoryResponse;
    expect(checkBody.retired).toBe(true);
    expect(checkBody.retirementMode).toBe("tombstone");
    expect(checkBody.entries.at(-1)?.kind).toBe("retirement");
    expect(guidelineBody.retired).toBe(true);
    expect(guidelineBody.retirementMode).toBe("force-retired");
    expect(guidelineBody.entries.at(-1)?.kind).toBe("retirement");

    await postAction(server.port(), "zoom_back", {}, "ui", windowA);
    await postAction(server.port(), "zoom_back", {}, "ui", windowA);
  });

  it("should include relation-only impact on both config and non-config nodes and keep workflow.toml empty", async () => {
    const guidelineRes = await postAction(server.port(), "open_revisions", { id: "guidelines.impact-target" }, "ui", windowA);
    const premiseRes = await postAction(server.port(), "open_revisions", { id: "premises.p-nonconfig" }, "ui", windowA);
    const workflowRes = await postAction(server.port(), "open_revisions", { id: "workflow.toml" }, "ui", windowA);

    expect(guidelineRes.status, guidelineRes.text).toBe(200);
    expect(premiseRes.status, premiseRes.text).toBe(200);
    expect(workflowRes.status, workflowRes.text).toBe(200);

    const guidelineBody = guidelineRes.json() as RevisionHistoryResponse;
    const premiseBody = premiseRes.json() as RevisionHistoryResponse;
    const workflowBody = workflowRes.json() as RevisionHistoryResponse;

    expect(guidelineBody.occurredImpact.flatMap((entry) => entry.items)).toContainEqual({
      id: "decisions.d-rel-only",
      type: "decision",
      via: "rests-on",
    });
    expect(premiseBody.occurredImpact.flatMap((entry) => entry.items)).toContainEqual({
      id: "decisions.d-rel-only",
      type: "decision",
      via: "supports",
    });
    expect(workflowBody.entries).toEqual([]);
    expect(workflowBody.occurredImpact).toEqual([]);

    await postAction(server.port(), "zoom_back", {}, "ui", windowA);
    await postAction(server.port(), "zoom_back", {}, "ui", windowA);
    await postAction(server.port(), "zoom_back", {}, "ui", windowA);
  });

  it("should manage zoomStack and highlight_nodes per window without altering empty zoom_back stateVersion", async () => {
    const windowBBefore = (await getState(server.port(), { windowId: windowB })).json() as { state: { version: number } };

    const trailRes = await postAction(server.port(), "open_trail", { id: "work-items.w-trail" }, "ui", windowA);
    const revRes = await postAction(server.port(), "open_revisions", { id: "guidelines.impact-target" }, "ui", windowA);
    const popOne = await postAction(server.port(), "zoom_back", {}, "ui", windowA);
    const popTwo = await postAction(server.port(), "zoom_back", {}, "ui", windowA);
    const popEmpty = await postAction(server.port(), "zoom_back", {}, "ui", windowA);
    const highlightOk = await postAction(
      server.port(),
      "highlight_nodes",
      { ids: ["premises.p-before"], reason: "focused" },
      "ui",
      windowA,
    );
    const highlightMissing = await postAction(
      server.port(),
      "highlight_nodes",
      { ids: ["premises.p-before", "checks.missing"] },
      "ui",
      windowA,
    );
    const windowBAfter = (await getState(server.port(), { windowId: windowB })).json() as { state: { version: number } };

    expect(trailRes.status).toBe(200);
    expect(revRes.status).toBe(200);
    expect((popOne.json() as { zoomStack: ZoomFrame[] }).zoomStack).toEqual([{ kind: "trail", id: "work-items.w-trail" }]);
    const twoBody = popTwo.json() as { zoomStack: ZoomFrame[]; stateVersion: number };
    const emptyBody = popEmpty.json() as { zoomStack: ZoomFrame[]; stateVersion: number };
    expect(twoBody.zoomStack).toEqual([]);
    expect(emptyBody.zoomStack).toEqual([]);
    expect(emptyBody.stateVersion).toBe(twoBody.stateVersion);
    expect(highlightOk.status).toBe(200);
    expect(highlightOk.json()).toMatchObject({ highlightedIds: ["premises.p-before"] });
    expect(highlightMissing.status).toBe(404);
    expect(highlightMissing.json()).toMatchObject({ error: { code: "not-in-snapshot" } });
    expect(windowBAfter.state.version).toBe(windowBBefore.state.version);
  });
});
