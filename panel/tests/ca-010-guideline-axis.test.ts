import { execFileSync } from "node:child_process";
import { afterEach, describe, expect, it } from "vitest";
import { omhl, runOmhl } from "../fixtures/omhl.ts";
import { useProfile } from "./helpers/profile.ts";
import { isolatedEnv, panelArgs, postAction, spawnPanel, type PanelProcess } from "./helpers/panel.ts";

const WORK_ITEM = "work-items.throwaway";
const ADJUSTMENT = "harness-adjustments.throwaway";

describe("CA-010 guideline axis preservation", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess | undefined;

  afterEach(async () => {
    await server?.kill();
    server = undefined;
  });

  it("should keep a guideline aligned when only a database-owned axis moved away from its default", async () => {
    const profile = fresh();
    const headSha = execFileSync("git", ["rev-parse", "HEAD"], { cwd: profile.projectDir, encoding: "utf8" }).trim();
    const context = { projectDir: profile.projectDir, dbPath: profile.dbPath };

    omhl(["append"], { ...context, input: JSON.stringify({ items: [{ body: { kind: "node", id: WORK_ITEM, type: "work-item", data: { type: "docs", title: "Throwaway CA-010", status: "open" } } }] }) });
    omhl(["append"], {
      ...context,
      input: JSON.stringify({
        items: [
          { body: { kind: "node", id: ADJUSTMENT, type: "harness-adjustment", data: { work_item: WORK_ITEM, commit: headSha, text: "Throwaway transposition" } } },
          { body: { kind: "relation", relation_type: "transposes", from: ADJUSTMENT, to: "guidelines.arch-rule" } },
        ],
      }),
    });
    const close = runOmhl(["close", WORK_ITEM], context);
    expect(close.exitCode, `omhl close refused:\n${close.stderr}`).toBe(0);
    const dryRun = omhl(["load", "--dry-run"], context).parsed as { unchanged: string[] };
    expect(dryRun.unchanged).toContain("guidelines.arch-rule");

    server = spawnPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), env: isolatedEnv() });
    const started = await server.started;
    const response = await postAction(started.port, "open_item", { id: "guidelines.arch-rule" });

    expect(response.json()).toMatchObject({
      item: { id: "guidelines.arch-rule", alignment: "aligned", dbValue: { data: { transposition: "partially-transposed" } } },
    });
  });
});
