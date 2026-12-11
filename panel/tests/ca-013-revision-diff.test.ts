import { beforeAll, afterAll, describe, expect, it } from "vitest";
import { useProfile } from "./helpers/profile.ts";
import { isolatedEnv, panelArgs, startPanel, type PanelProcess } from "./helpers/panel.ts";
import { openTimeline } from "./helpers/actions.ts";
import { storedAfterRelations, storedNodes, timelineAuthor } from "./helpers/fixture-db.ts";

const ID = "checks.after-timeline";

describe("CA-013 revision diff and after history", () => {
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
});
