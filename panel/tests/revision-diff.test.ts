import { beforeAll, afterAll, describe, expect, it } from "vitest";
import { useProfile } from "./helpers/profile.ts";
import { callTool, getHealth, getState, isolatedEnv, openEvents, panelArgs, postAction, startPanel, toolResult, type PanelProcess } from "./helpers/panel.ts";
import { openTimeline } from "./helpers/actions.ts";
import { storedAfterRelations, storedNodes, timelineAuthor } from "./helpers/fixture-db.ts";

const ID = "checks.after-timeline";

describe("Check revision diffs and dependency history", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess;
  let dbPath: string;

  beforeAll(async () => {
    const profile = fresh();
    dbPath = profile.dbPath;
    server = await startPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), env: isolatedEnv() });
  });

  afterAll(async () => {
    await server?.kill();
  });

  it("should return the revisions of a check in seq order with sorted diff paths", async () => {
    const stored = storedNodes(dbPath, ID);

    const timeline = await openTimeline(server.port(), ID);

    expect(timeline).toMatchObject({ id: ID, retired: false, retirementMode: null });
    expect(timeline.entries.map((entry) => entry.seq)).toEqual(stored.map((record) => record.seq));
    expect(timeline.entries[0]).toMatchObject({ kind: "creation", diff: [] });
    expect(timeline.entries[1]).toMatchObject({ kind: "revision" });
    expect(timeline.entries[1]!.diff).toEqual([
      { path: "how", op: "replace", before: "After-timeline check", after: "After-timeline check v2" },
      { path: "timeout_secs", op: "replace", before: 30, after: 45 },
    ]);
    expect(timeline.entries[2]).toMatchObject({ kind: "revision" });
    expect(timeline.entries[2]!.diff).toEqual([
      { path: "how", op: "replace", before: "After-timeline check v2", after: "After-timeline check v3" },
    ]);
    for (const entry of timeline.entries) {
      const paths = entry.diff.map((change) => change.path);
      expect(paths).toEqual([...paths].sort((left, right) => left.localeCompare(right)));
    }
  });

  it("should return the after relation history with the added and the retired edge", async () => {
    const stored = storedAfterRelations(dbPath, ID);

    const timeline = await openTimeline(server.port(), ID);

    expect(timeline.afterChanges.map((change) => change.kind)).toEqual(["added", "retired"]);
    expect(timeline.afterChanges.map((change) => change.to)).toEqual(["checks.aligned-check", "checks.aligned-check"]);
    expect(timeline.afterChanges).toEqual(
      stored.map((record) => ({
        seq: record.seq,
        at: record.at,
        author: timelineAuthor(record.author),
        kind: record.retired === 1 ? "retired" : "added",
        to: record.to,
      })),
    );
  });

  it("should return history-unavailable with HTTP 400 and no version change for open_timeline on a file-only item", async () => {
    const win = ((await getState(server.port(), { bootstrap: true })).json() as { windowId: string }).windowId;
    const events = openEvents(server.port(), undefined, { windowId: win });
    try {
      const before = JSON.parse((await events.nextNamed("snapshot")).data) as { state: { version: number } };

      const rest = await postAction(server.port(), "open_timeline", { id: "workflow.toml" }, "ui", win);
      const mcp = await callTool(server.port(), "open_timeline", { id: "workflow.toml" });

      expect(rest.status).toBe(400);
      expect(rest.json()).toEqual({ error: { code: "history-unavailable", message: expect.any(String) } });
      expect(mcp.status).toBe(200);
      expect(toolResult(mcp).isError).toBe(true);
      expect(String(toolResult(mcp).text)).toContain("history-unavailable");
      expect(await events.idle(300, ["pending"])).toBeUndefined();
      expect(events.received.map((event) => event.event).filter((name) => name !== "pending")).toEqual(["snapshot"]);
      expect(((await getState(server.port(), { windowId: win })).json() as { state: { version: number } }).state).toMatchObject({ version: before.state.version });
    } finally {
      events.close();
    }
  });
});
