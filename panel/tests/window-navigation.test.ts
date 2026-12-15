import fs from "node:fs";
import path from "node:path";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { runOmhl } from "../fixtures/omhl.ts";
import {
  callTool,
  getState,
  isolatedEnv,
  jsonHeaders,
  openEvents,
  panelArgs,
  postAction,
  postAgui,
  request,
  startPanel,
  toolResult,
  type PanelProcess,
} from "./helpers/panel.ts";
import { useProfile } from "./helpers/profile.ts";
import { createSpy, startedCalls } from "./helpers/spy.ts";

const TENANT = "panel-fixture";

type AddressedEnvelope = {
  windowId: string;
  shownSeq?: number;
  state: {
    version: number;
    lastActor: string | null;
    updatedAt: string;
    tenant: string;
    activeView: string;
    selectedId: string | null;
    highlightedIds: string[];
    highlightReason: string | null;
    activeTimeline: string | null;
    filter: Record<string, unknown>;
  };
  config: { items: Array<{ id: string; fileValue?: { data?: Record<string, unknown> }; dbValue?: { data?: Record<string, unknown> } }>; counts: Record<string, number> };
};

const EXPECTED_STATE_KEYS = [
  "activeTimeline",
  "activeView",
  "filter",
  "highlightReason",
  "highlightedIds",
  "lastActor",
  "selectedId",
  "tenant",
  "updatedAt",
  "version",
];

const INVALID_WINDOW_ERROR = { error: { code: "invalid-input", message: "Invalid window request" } };
const WINDOW_NOT_FOUND_ERROR = { error: { code: "window-not-found", message: "Window not found" } };

async function bootstrapWindow(port: number): Promise<AddressedEnvelope> {
  const res = await getState(port, { bootstrap: true });
  expect(res.status).toBe(200);
  return res.json() as AddressedEnvelope;
}

describe("Window navigation over REST and SSE", () => {
  const profileOf = useProfile("primary");
  let server: PanelProcess;
  let port: number;

  beforeAll(async () => {
    const profile = profileOf();
    server = await startPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), env: isolatedEnv() });
    port = server.port();
  });

  afterAll(async () => {
    await server?.kill();
  });

  it("should allocate distinct windows with exact addressed envelope defaults on first load", async () => {
    const firstRes = await getState(port, { bootstrap: true });
    const secondRes = await getState(port, { bootstrap: true });

    expect(firstRes.status).toBe(200);
    expect(firstRes.headers["content-type"]).toContain("application/json");
    const first = firstRes.json() as AddressedEnvelope;
    const second = secondRes.json() as AddressedEnvelope;

    expect(Object.keys(first).sort()).toEqual(["config", "shownSeq", "state", "windowId"]);
    expect(typeof first.shownSeq).toBe("number");
    expect(first.windowId).toMatch(/^[^\s,]+$/);
    expect(second.windowId).toMatch(/^[^\s,]+$/);
    expect(second.windowId).not.toBe(first.windowId);
    expect(Object.keys(first.state).sort()).toEqual(EXPECTED_STATE_KEYS);
    expect(first.state).toMatchObject({
      version: 1,
      lastActor: null,
      tenant: TENANT,
      activeView: "config",
      selectedId: null,
      highlightedIds: [],
      highlightReason: null,
      activeTimeline: null,
      filter: {
        type: "all",
        origin: "all",
        alignment: "all",
        search: "",
        blockingOnly: false,
        event: null,
        guidelineKind: null,
      },
    });
  });

  it("should isolate UI actions and SSE events between two addressed windows", async () => {
    const first = await bootstrapWindow(port);
    const second = await bootstrapWindow(port);
    const firstEvents = openEvents(port, undefined, { windowId: first.windowId });
    const secondEvents = openEvents(port, undefined, { windowId: second.windowId });

    try {
      const firstSnapshot = JSON.parse((await firstEvents.nextNamed("snapshot")).data) as AddressedEnvelope;
      const secondSnapshot = JSON.parse((await secondEvents.nextNamed("snapshot")).data) as AddressedEnvelope;
      expect(firstSnapshot.windowId).toBe(first.windowId);
      expect(secondSnapshot.windowId).toBe(second.windowId);

      const filterRes = await postAction(port, "filter_items", { search: "arch-rule" }, "ui", first.windowId);
      expect(filterRes.status).toBe(200);
      const filterBody = filterRes.json() as { filter: Record<string, unknown>; items: unknown[]; counts: Record<string, number>; stateVersion: number };
      expect(Object.keys(filterBody).sort()).toEqual(["counts", "filter", "items", "stateVersion"]);
      expect(filterBody.stateVersion).toBe(2);

      const firstChanged = JSON.parse((await firstEvents.nextNamed("state_changed")).data) as AddressedEnvelope;
      expect(firstChanged.windowId).toBe(first.windowId);
      expect(firstChanged.state.version).toBe(filterBody.stateVersion);
      expect(firstChanged.state.lastActor).toBe("ui");
      expect(firstChanged.config).toEqual({ items: filterBody.items, counts: filterBody.counts });
      expect(await secondEvents.idle(150, ["pending"])).toBeUndefined();

      const openRes = await postAction(port, "open_item", { id: "checks.aligned-check" }, "ui", second.windowId);
      expect(openRes.status).toBe(200);
      const openBody = openRes.json() as { item: { id: string }; stateVersion: number };
      expect(Object.keys(openBody).sort()).toEqual(["item", "stateVersion"]);
      expect(openBody.stateVersion).toBe(2);

      const secondChanged = JSON.parse((await secondEvents.nextNamed("state_changed")).data) as AddressedEnvelope;
      expect(secondChanged.windowId).toBe(second.windowId);
      expect(secondChanged.state.version).toBe(openBody.stateVersion);
      expect(secondChanged.state.selectedId).toBe("checks.aligned-check");
      expect(await firstEvents.idle(150, ["pending"])).toBeUndefined();

      const firstRead = (await getState(port, { windowId: first.windowId })).json() as AddressedEnvelope;
      const secondRead = (await getState(port, { windowId: second.windowId })).json() as AddressedEnvelope;
      expect(firstRead.state.filter).toMatchObject({ search: "arch-rule" });
      expect(firstRead.state.selectedId).toBeNull();
      expect(secondRead.state.filter).toMatchObject({ search: "" });
      expect(secondRead.state.selectedId).toBe("checks.aligned-check");
    } finally {
      firstEvents.close();
      secondEvents.close();
    }
  });

  it("should keep navigation version unchanged and emit no SSE event on an action validation error", async () => {
    const win = await bootstrapWindow(port);
    const events = openEvents(port, undefined, { windowId: win.windowId });

    try {
      await events.nextNamed("snapshot");

      const errorRes = await postAction(port, "open_item", { id: "checks.does-not-exist" }, "ui", win.windowId);

      expect(errorRes.status).toBeGreaterThanOrEqual(400);
      expect(await events.idle(150, ["pending"])).toBeUndefined();
      const stateAfter = (await getState(port, { windowId: win.windowId })).json() as AddressedEnvelope;
      expect(stateAfter.state.version).toBe(1);
    } finally {
      events.close();
    }
  });

  it("should preserve navigation on reload and isolate cloned windows from their source", async () => {
    const source = await bootstrapWindow(port);
    expect((await postAction(port, "filter_items", { search: "dirty" }, "ui", source.windowId)).status).toBe(200);
    expect((await postAction(port, "open_item", { id: "checks.dirty-timeout" }, "ui", source.windowId)).status).toBe(200);
    expect((await postAction(port, "open_timeline", { id: "checks.dirty-timeout" }, "ui", source.windowId)).status).toBe(200);
    expect(
      (await postAction(port, "highlight_items", { ids: ["checks.aligned-check"], reason: "agent" }, "ui", source.windowId)).status,
    ).toBe(200);

    const reloadedRes = await getState(port, { bootstrap: true, windowId: source.windowId });
    expect(reloadedRes.status).toBe(200);
    const reloaded = reloadedRes.json() as AddressedEnvelope;
    expect(reloaded.windowId).toBe(source.windowId);
    expect(reloaded.state.version).toBe(5);
    expect(reloaded.state.activeView).toBe("timeline");
    expect(reloaded.state.selectedId).toBe("checks.dirty-timeout");

    const clonedRes = await getState(port, { bootstrap: true, clone: true, windowId: source.windowId });
    expect(clonedRes.status).toBe(200);
    const cloned = clonedRes.json() as AddressedEnvelope;
    expect(cloned.windowId).not.toBe(source.windowId);
    expect(cloned.state.version).toBe(1);
    expect(cloned.state.lastActor).toBeNull();
    expect(cloned.state.activeView).toBe("timeline");
    expect(cloned.state.selectedId).toBe("checks.dirty-timeout");
    expect(cloned.state.activeTimeline).toBe(reloaded.state.activeTimeline);
    expect(cloned.state.highlightedIds).toEqual(["checks.aligned-check"]);
    expect(cloned.state.highlightReason).toBe("agent");
    expect(cloned.state.filter).toMatchObject({ search: "dirty" });

    await postAction(port, "filter_items", { search: "arch-rule" }, "ui", cloned.windowId);

    const sourceAfter = (await getState(port, { windowId: source.windowId })).json() as AddressedEnvelope;
    const clonedAfter = (await getState(port, { windowId: cloned.windowId })).json() as AddressedEnvelope;
    expect(sourceAfter.state.filter).toMatchObject({ search: "dirty" });
    expect(sourceAfter.state.version).toBe(5);
    expect(clonedAfter.state.filter).toMatchObject({ search: "arch-rule" });
    expect(clonedAfter.state.version).toBe(2);
  });

  it("should deliver the latest navigation in snapshot when reconnecting addressed SSE", async () => {
    const win = await bootstrapWindow(port);
    const firstStream = openEvents(port, undefined, { windowId: win.windowId });
    await firstStream.nextNamed("snapshot");
    firstStream.close();

    const actionRes = await postAction(port, "open_item", { id: "checks.aligned-check" }, "ui", win.windowId);
    expect(actionRes.status).toBe(200);

    const reconnected = openEvents(port, undefined, { windowId: win.windowId });
    try {
      const snapshot = JSON.parse((await reconnected.nextNamed("snapshot")).data) as AddressedEnvelope;
      expect(snapshot.windowId).toBe(win.windowId);
      expect(snapshot.state.version).toBe(2);
      expect(snapshot.state.selectedId).toBe("checks.aligned-check");
    } finally {
      reconnected.close();
    }
  });

  it("should serve retained timeline passively per window and reject invalid or unknown timeline reads", async () => {
    const first = await bootstrapWindow(port);
    const second = await bootstrapWindow(port);
    const firstEvents = openEvents(port, undefined, { windowId: first.windowId });

    try {
      await firstEvents.nextNamed("snapshot");

      const openRes = await postAction(port, "open_timeline", { id: "checks.dirty-timeout" }, "ui", first.windowId);
      expect(openRes.status).toBe(200);
      const { stateVersion, ...expectedTimelineData } = openRes.json() as Record<string, unknown> & { stateVersion: number };
      await firstEvents.nextNamed("state_changed");

      const firstTimelineRes = await request(port, "/api/timeline", {
        headers: jsonHeaders({ "x-panel-window": first.windowId }),
      });
      expect(firstTimelineRes.status).toBe(200);
      expect(firstTimelineRes.headers["content-type"]).toContain("application/json");
      expect(firstTimelineRes.json()).toEqual({
        windowId: first.windowId,
        stateVersion,
        timeline: { id: "checks.dirty-timeout", data: expectedTimelineData },
      });

      const secondTimelineRes = await request(port, "/api/timeline", {
        headers: jsonHeaders({ "x-panel-window": second.windowId }),
      });
      expect(secondTimelineRes.status).toBe(200);
      expect(secondTimelineRes.headers["content-type"]).toContain("application/json");
      expect(secondTimelineRes.json()).toEqual({
        windowId: second.windowId,
        stateVersion: 1,
        timeline: null,
      });

      // Passive timeline reads must not mutate window state or emit SSE navigation events.
      expect(await firstEvents.idle(150, ["pending"])).toBeUndefined();
      const stateAfter = (await getState(port, { windowId: first.windowId })).json() as AddressedEnvelope;
      expect(stateAfter.state.version).toBe(stateVersion);
      expect(stateAfter.state.activeTimeline).toBe("checks.dirty-timeout");

      const invalidCases = await Promise.all([
        request(port, "/api/timeline", { headers: jsonHeaders() }),
        request(port, "/api/timeline", { headers: jsonHeaders({ "x-panel-window": "" }) }),
        request(port, "/api/timeline", { headers: jsonHeaders({ "x-panel-window": [first.windowId, first.windowId] }) }),
      ]);
      for (const res of invalidCases) {
        expect(res.status).toBe(400);
        expect(res.headers["content-type"]).toContain("application/json");
        expect(res.json()).toEqual(INVALID_WINDOW_ERROR);
      }

      const missingRes = await request(port, "/api/timeline", {
        headers: jsonHeaders({ "x-panel-window": "missing-window" }),
      });
      expect(missingRes.status).toBe(404);
      expect(missingRes.headers["content-type"]).toContain("application/json");
      expect(missingRes.json()).toEqual(WINDOW_NOT_FOUND_ERROR);
    } finally {
      firstEvents.close();
    }
  });

  it("should reject malformed window requests with 400 invalid-input", async () => {
    const valid = await bootstrapWindow(port);

    const cases = await Promise.all([
      request(port, "/api/state", { headers: jsonHeaders({ "x-panel-window": "" }) }),
      request(port, "/api/state?bootstrap=1", { headers: jsonHeaders({ "x-panel-window": "" }) }),
      request(port, "/api/actions/filter_items", {
        method: "POST",
        headers: jsonHeaders({ "x-panel-window": "" }),
        body: JSON.stringify({ actor: "ui", params: {} }),
      }),
      request(port, "/api/events?window="),
      request(port, "/api/state", { headers: jsonHeaders({ "x-panel-window": [valid.windowId, valid.windowId] }) }),
      request(port, "/api/actions/filter_items", {
        method: "POST",
        headers: jsonHeaders({ "x-panel-window": [valid.windowId, valid.windowId] }),
        body: JSON.stringify({ actor: "ui", params: {} }),
      }),
      request(port, "/api/state", { headers: jsonHeaders({ "x-panel-window": `${valid.windowId},other` }) }),
      request(port, "/api/actions/filter_items", {
        method: "POST",
        headers: jsonHeaders({ "x-panel-window": `${valid.windowId},other` }),
        body: JSON.stringify({ actor: "ui", params: {} }),
      }),
      request(port, `/api/events?window=${encodeURIComponent(valid.windowId)}&window=other`),
      request(port, "/api/state?bootstrap=1&bootstrap=1"),
      request(port, "/api/state?bootstrap=1&clone=1&clone=1", { headers: jsonHeaders({ "x-panel-window": valid.windowId }) }),
      request(port, "/api/state?bootstrap=0"),
      request(port, "/api/state?bootstrap=true"),
      request(port, "/api/state?bootstrap=1&clone=0", { headers: jsonHeaders({ "x-panel-window": valid.windowId }) }),
      request(port, "/api/state?clone=1", { headers: jsonHeaders({ "x-panel-window": valid.windowId }) }),
      request(port, "/api/state?bootstrap=1&clone=1"),
    ]);

    for (const res of cases) {
      expect(res.status).toBe(400);
      expect(res.headers["content-type"]).toContain("application/json");
      expect(res.json()).toEqual(INVALID_WINDOW_ERROR);
    }
  });

  it("should enforce content-type before window validation and window validation before body parsing on actions", async () => {
    const wrongType = await request(port, "/api/actions/filter_items", {
      method: "POST",
      headers: { "content-type": "text/plain", "x-panel-window": "" },
      body: "{bad",
    });
    const invalidWindowBadBody = await request(port, "/api/actions/filter_items", {
      method: "POST",
      headers: jsonHeaders({ "x-panel-window": "" }),
      body: "{bad",
    });
    const missingWindowBadBody = await request(port, "/api/actions/filter_items", {
      method: "POST",
      headers: jsonHeaders({ "x-panel-window": "missing-window" }),
      body: "{bad",
    });

    expect(wrongType.status).toBe(415);
    expect(invalidWindowBadBody.status).toBe(400);
    expect(invalidWindowBadBody.json()).toEqual(INVALID_WINDOW_ERROR);
    expect(missingWindowBadBody.status).toBe(404);
    expect(missingWindowBadBody.json()).toEqual(WINDOW_NOT_FOUND_ERROR);
  });

  it("should return 404 window-not-found for unknown window IDs across state, actions, SSE, and clone", async () => {
    const cases = await Promise.all([
      getState(port, { windowId: "missing-window" }),
      postAction(port, "filter_items", {}, "ui", "missing-window"),
      request(port, "/api/events?window=missing-window"),
      getState(port, { bootstrap: true, clone: true, windowId: "missing-window" }),
    ]);

    for (const res of cases) {
      expect(res.status).toBe(404);
      expect(res.headers["content-type"]).toContain("application/json");
      expect(res.json()).toEqual(WINDOW_NOT_FOUND_ERROR);
    }
  });

  it("should keep unaddressed state and SSE on the legacy envelope and isolate legacy and addressed streams", async () => {
    const win = await bootstrapWindow(port);
    const legacyState = await getState(port);
    expect(legacyState.status).toBe(200);
    expect(Object.keys(legacyState.json() as Record<string, unknown>).sort()).toEqual(["config", "state"]);

    const legacyStream = openEvents(port);
    const addressedStream = openEvents(port, undefined, { windowId: win.windowId });

    try {
      const legacySnapshot = JSON.parse((await legacyStream.nextNamed("snapshot")).data) as Record<string, unknown>;
      expect(Object.keys(legacySnapshot).sort()).toEqual(["config", "state"]);
      await addressedStream.nextNamed("snapshot");

      const addressedRes = await postAction(port, "filter_items", { search: "arch-rule" }, "ui", win.windowId);
      expect(addressedRes.status).toBe(200);
      await addressedStream.nextNamed("state_changed");
      expect(await legacyStream.idle(150)).toBeUndefined();

      const legacyRes = await postAction(port, "filter_items", { search: "dirty-timeout" }, "test");
      expect(legacyRes.status).toBe(200);
      await legacyStream.nextNamed("state_changed");
      expect(await addressedStream.idle(150, ["pending"])).toBeUndefined();
    } finally {
      legacyStream.close();
      addressedStream.close();
    }
  });
});

describe("Window restart, passive reads, and envelope variants", () => {
  const profileOf = useProfile("primary");
  let server: PanelProcess | undefined;

  afterEach(async () => {
    await server?.kill();
    server = undefined;
  });

  it("should reject stale window IDs on ordinary reads and allocate a fresh window on bootstrap after restart", async () => {
    const profile = profileOf();
    server = await startPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), env: isolatedEnv() });
    const initial = await bootstrapWindow(server.port());
    await postAction(server.port(), "open_item", { id: "checks.aligned-check" }, "ui", initial.windowId);
    await server.kill();

    server = await startPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), env: isolatedEnv() });
    const staleRead = await getState(server.port(), { windowId: initial.windowId });
    const recoveredRes = await getState(server.port(), { bootstrap: true, windowId: initial.windowId });

    expect(staleRead.status).toBe(404);
    expect(staleRead.json()).toEqual(WINDOW_NOT_FOUND_ERROR);
    expect(recoveredRes.status).toBe(200);
    const recovered = recoveredRes.json() as AddressedEnvelope;
    expect(recovered.windowId).not.toBe(initial.windowId);
    expect(recovered.state.version).toBe(1);
    expect(recovered.state.selectedId).toBeNull();
  });

  it("should serve addressed GET and SSE reconnect from the adopted snapshot without spawning omhl after live mutations", async () => {
    const profile = profileOf();
    const spy = createSpy(profile.root, "passthrough");
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ OMHL_BIN: spy.bin }),
    });
    const port = server.port();
    const win = await bootstrapWindow(port);
    const callsBefore = startedCalls(spy).length;

    const checkFile = path.join(profile.projectDir, ".omhl", "checks", "aligned-check.toml");
    fs.writeFileSync(checkFile, fs.readFileSync(checkFile, "utf8").replace("timeout_secs = 30", "timeout_secs = 99"));
    const probe = runOmhl(["append"], {
      projectDir: profile.projectDir,
      dbPath: profile.dbPath,
      input: JSON.stringify({
        items: [{ body: { kind: "node", id: "checks.db-only-check", type: "check", data: { blocking: false, how: "Changed", when: { vocabulary: "closed", event: "before-commit" } } } }],
      }),
    });
    const base = (JSON.parse(probe.stderr.trim()) as { error?: { details?: Array<{ current?: string }> } }).error?.details?.[0]?.current;
    expect(base).toBeTruthy();
    const appended = runOmhl(["append"], {
      projectDir: profile.projectDir,
      dbPath: profile.dbPath,
      input: JSON.stringify({
        items: [{ base, body: { kind: "node", id: "checks.db-only-check", type: "check", data: { blocking: false, how: "Changed", when: { vocabulary: "closed", event: "before-commit" } } } }],
      }),
    });
    expect(appended.exitCode).toBe(0);

    const readAfter = (await getState(port, { windowId: win.windowId })).json() as AddressedEnvelope;
    const stream = openEvents(port, undefined, { windowId: win.windowId });
    try {
      const snapshot = JSON.parse((await stream.nextNamed("snapshot")).data) as AddressedEnvelope;
      expect(readAfter.config.items.find((item) => item.id === "checks.aligned-check")?.fileValue?.data).toMatchObject({ timeout_secs: 30 });
      expect(snapshot.config.items.find((item) => item.id === "checks.db-only-check")?.dbValue?.data).toMatchObject({ how: "DB-only check" });
      expect(startedCalls(spy).length).toBe(callsBefore);
    } finally {
      stream.close();
    }
  });

  it("should include shownSeq 0 in the addressed envelope for a valid empty tenant", async () => {
    const profile = profileOf();
    const emptyDbPath = path.join(profile.root, "empty-tenant.db");
    const dryRun = runOmhl(["load", "--dry-run"], { projectDir: profile.projectDir, dbPath: emptyDbPath });
    expect(dryRun.exitCode, dryRun.stderr).toBe(0);
    server = await startPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: emptyDbPath }), env: isolatedEnv() });

    const res = await getState(server.port(), { bootstrap: true });

    expect(res.status).toBe(200);
    const body = res.json() as AddressedEnvelope;
    expect(Object.keys(body).sort()).toEqual(["config", "shownSeq", "state", "windowId"]);
    expect(body.shownSeq).toBe(0);
  });

  it("should omit shownSeq from the addressed envelope for a diagnostic publication without sequence", async () => {
    const profile = profileOf();
    const missingDbPath = path.join(profile.root, "missing", "fixture.db");
    server = await startPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: missingDbPath }), env: isolatedEnv() });

    const res = await getState(server.port(), { bootstrap: true });

    expect(res.status).toBe(200);
    const body = res.json() as AddressedEnvelope;
    expect(Object.keys(body).sort()).toEqual(["config", "state", "windowId"]);
    expect("shownSeq" in body).toBe(false);
  });

  it("should keep adopted snapshot boundaries and refuse live-only items with exact pendingRecords across REST, MCP, and AG-UI", async () => {
    const profile = profileOf();
    const scriptPath = path.join(profile.root, "missing-item-script.json");
    fs.writeFileSync(
      scriptPath,
      JSON.stringify({
        toolCalls: [{ name: "open_item", args: { id: "checks.live-added" } }],
        text: "Checked missing item.",
      }),
    );
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ PANEL_LLM_PROVIDER: "scripted", PANEL_LLM_SCRIPT: scriptPath }),
    });
    const port = server.port();
    const win = await bootstrapWindow(port);
    const preVerify = JSON.parse(runOmhl(["verify"], { projectDir: profile.projectDir, dbPath: profile.dbPath }).stdout) as {
      total_records: number;
    };

    const stream = openEvents(port, undefined, { windowId: win.windowId });
    try {
      await stream.nextNamed("snapshot");

      const revisionProbe = runOmhl(["append"], {
        projectDir: profile.projectDir,
        dbPath: profile.dbPath,
        input: JSON.stringify({
          items: [
            {
              body: {
                kind: "node",
                id: "checks.db-only-check",
                type: "check",
                data: { blocking: false, how: "Live revised DB-only check", timeout_secs: 88, when: { vocabulary: "closed", event: "before-commit" } },
              },
            },
          ],
        }),
      });
      const base = (JSON.parse(revisionProbe.stderr.trim()) as { error?: { details?: Array<{ current?: string }> } }).error?.details?.[0]?.current;
      expect(base).toBeTruthy();
      const revised = runOmhl(["append"], {
        projectDir: profile.projectDir,
        dbPath: profile.dbPath,
        input: JSON.stringify({
          items: [
            {
              base,
              body: {
                kind: "node",
                id: "checks.db-only-check",
                type: "check",
                data: { blocking: false, how: "Live revised DB-only check", timeout_secs: 88, when: { vocabulary: "closed", event: "before-commit" } },
              },
            },
          ],
        }),
      });
      expect(revised.exitCode, revised.stderr).toBe(0);

      const added = runOmhl(["append"], {
        projectDir: profile.projectDir,
        dbPath: profile.dbPath,
        input: JSON.stringify({
          items: [
            {
              body: {
                kind: "node",
                id: "checks.live-added",
                type: "check",
                data: { blocking: false, how: "Added live", when: { vocabulary: "closed", event: "before-commit" } },
              },
            },
          ],
        }),
      });
      expect(added.exitCode, added.stderr).toBe(0);

      const postVerify = JSON.parse(runOmhl(["verify"], { projectDir: profile.projectDir, dbPath: profile.dbPath }).stdout) as {
        total_records: number;
      };
      const expectedPending = postVerify.total_records - preVerify.total_records;
      expect(expectedPending).toBe(2);

      const adoptedState = (await getState(port, { windowId: win.windowId })).json() as AddressedEnvelope;
      expect(adoptedState.config.items.find((item) => item.id === "checks.db-only-check")?.dbValue?.data).toMatchObject({ how: "DB-only check" });
      expect(adoptedState.config.items.some((item) => item.id === "checks.live-added")).toBe(false);

      for (const _attempt of [1, 2]) {
        const timelineRes = await callTool(port, "open_timeline", { id: "checks.db-only-check" });
        expect(timelineRes.status).toBe(200);
        expect(toolResult(timelineRes).isError).toBe(false);
        const timeline = JSON.parse(String(toolResult(timelineRes).text)) as {
          entries: Array<{ seq: number; data: Record<string, unknown> | null }>;
        };
        expect(timeline.entries.length).toBeGreaterThan(0);
        expect(timeline.entries.every((entry) => entry.seq <= win.shownSeq!)).toBe(true);
        expect(timeline.entries.some((entry) => entry.data?.how === "Live revised DB-only check")).toBe(false);
        await stream.nextNamed("state_changed");
      }

      const beforeRefusals = (await getState(port, { windowId: win.windowId })).json() as AddressedEnvelope;
      const expectedError = {
        error: {
          code: "not-in-snapshot",
          message: "Item not in snapshot: checks.live-added",
          details: { id: "checks.live-added", pendingRecords: expectedPending },
        },
      };

      const restOpen = await postAction(port, "open_item", { id: "checks.live-added" }, "ui", win.windowId);
      expect(restOpen.status).toBe(404);
      expect(String(restOpen.headers["content-type"])).toContain("application/json");
      expect(restOpen.json()).toEqual(expectedError);

      const restTimeline = await postAction(port, "open_timeline", { id: "checks.live-added" }, "ui", win.windowId);
      expect(restTimeline.status).toBe(404);
      expect(restTimeline.json()).toEqual(expectedError);

      const restHighlight = await postAction(
        port,
        "highlight_items",
        { ids: ["checks.aligned-check", "checks.live-added"], reason: "mixed" },
        "ui",
        win.windowId,
      );
      expect(restHighlight.status).toBe(404);
      expect(restHighlight.json()).toEqual(expectedError);

      const mcpOpen = await callTool(port, "open_item", { id: "checks.live-added" });
      expect(mcpOpen.status).toBe(200);
      expect(toolResult(mcpOpen).isError).toBe(true);
      expect(JSON.parse(String(toolResult(mcpOpen).text))).toEqual(expectedError);

      const aguiEvents = (await postAgui(port, [{ id: "m1", role: "user", content: "open live-added" }], win.windowId)).map(
        (event) => JSON.parse(event.data) as Record<string, unknown>,
      );
      expect(aguiEvents.at(-1)).toMatchObject({ type: "RUN_FINISHED" });
      const toolCallEndIndex = aguiEvents.findIndex((event) => event.type === "TOOL_CALL_END");
      expect(toolCallEndIndex).toBeGreaterThan(-1);
      const toolCallEnd = aguiEvents[toolCallEndIndex]!;
      const toolCallResult = aguiEvents.find(
        (event, index) => index > toolCallEndIndex && event.type === "TOOL_CALL_RESULT" && event.toolCallId === toolCallEnd.toolCallId,
      );
      expect(toolCallResult).toMatchObject({
        type: "TOOL_CALL_RESULT",
        toolCallId: toolCallEnd.toolCallId,
        messageId: `tool-result-${String(toolCallEnd.toolCallId)}`,
      });
      expect(JSON.parse(String(toolCallResult?.content))).toEqual(expectedError);

      expect(await stream.idle(300, ["pending"])).toBeUndefined();
      const afterRefusals = (await getState(port, { windowId: win.windowId })).json() as AddressedEnvelope;
      expect(afterRefusals.shownSeq).toBe(beforeRefusals.shownSeq);
      expect({
        version: afterRefusals.state.version,
        selectedId: afterRefusals.state.selectedId,
        highlightedIds: afterRefusals.state.highlightedIds,
        highlightReason: afterRefusals.state.highlightReason,
        activeTimeline: afterRefusals.state.activeTimeline,
        activeView: afterRefusals.state.activeView,
      }).toEqual({
        version: beforeRefusals.state.version,
        selectedId: beforeRefusals.state.selectedId,
        highlightedIds: beforeRefusals.state.highlightedIds,
        highlightReason: beforeRefusals.state.highlightReason,
        activeTimeline: beforeRefusals.state.activeTimeline,
        activeView: beforeRefusals.state.activeView,
      });
    } finally {
      stream.close();
    }
  });
});
