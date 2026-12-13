import { beforeAll, afterAll, describe, expect, it } from "vitest";
import { useProfile } from "./helpers/profile.ts";
import { isolatedEnv, panelArgs, startPanel, type PanelProcess } from "./helpers/panel.ts";
import { openTimeline } from "./helpers/actions.ts";
import { storedNodes, timelineAuthor } from "./helpers/fixture-db.ts";

const ID = "checks.retired-check";

describe("Timeline tombstones for retired checks", () => {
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

  it("should return the tombstone of a retired check with the data of its last revision", async () => {
    const stored = storedNodes(dbPath, ID);
    const creation = stored.find((record) => record.retired === 0)!;
    const tombstone = stored.find((record) => record.retired === 1)!;

    const timeline = await openTimeline(server.port(), ID);

    expect(timeline).toMatchObject({ id: ID, retired: true, retirementMode: "tombstone", supersededBy: [], supersedes: [], afterChanges: [] });
    expect(timeline.entries).toHaveLength(2);
    expect(timeline.entries[0]).toMatchObject({ seq: creation.seq, kind: "creation", diff: [] });
    expect(timeline.entries[1]).toMatchObject({
      seq: tombstone.seq,
      kind: "retirement",
      data: null,
      diff: [],
      at: tombstone.at,
      author: timelineAuthor(tombstone.author),
    });
    expect(timeline.entries[1]!.lastData).toEqual(timeline.entries[0]!.data);
  });
});
