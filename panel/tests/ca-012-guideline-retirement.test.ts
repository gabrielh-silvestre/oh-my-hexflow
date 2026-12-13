import { beforeAll, afterAll, describe, expect, it } from "vitest";
import { useProfile } from "./helpers/profile.ts";
import { isolatedEnv, panelArgs, startPanel, type PanelProcess } from "./helpers/panel.ts";
import { openTimeline } from "./helpers/actions.ts";
import { storedNodes, timelineAuthor } from "./helpers/fixture-db.ts";

const ID = "guidelines.retired-rule";

describe("Guideline retirement and replacement history", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess;
  let dbPath: string;

  beforeAll(async () => {
    const profile = fresh();
    dbPath = profile.dbPath;
    server = await startPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath }), env: isolatedEnv() });
  });

  afterAll(async () => {
    await server?.kill();
  });

  it("should return a retired guideline as a revision whose force changed to retired, superseded by its replacement", async () => {
    const stored = storedNodes(dbPath, ID);
    const creation = stored[0]!;
    const retirement = stored.at(-1)!;

    const timeline = await openTimeline(server.port(), ID);

    expect(timeline).toMatchObject({
      id: ID,
      retired: true,
      retirementMode: "force-retired",
      supersededBy: ["guidelines.business-rule"],
      supersedes: [],
    });
    expect(timeline.entries).toHaveLength(2);
    expect(timeline.entries[0]).toMatchObject({ seq: creation.seq, kind: "creation", diff: [] });
    expect(timeline.entries[1]).toMatchObject({
      seq: retirement.seq,
      kind: "retirement",
      at: retirement.at,
      author: timelineAuthor(retirement.author),
    });
    expect(timeline.entries[1]!.data).toMatchObject({ kind: "business", force: "retired" });
    expect(timeline.entries[1]!.diff).toEqual([{ path: "force", op: "replace", before: "in-force", after: "retired" }]);
  });
});
