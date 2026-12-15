import { afterEach, describe, expect, it } from "vitest";
import { runOmhl } from "../fixtures/omhl.ts";
import type { Envelope } from "./helpers/actions.ts";
import {
  callTool,
  getState,
  isolatedEnv,
  openEvents,
  panelArgs,
  postAction,
  startPanel,
  toolResult,
  type EventStream,
  type PanelProcess,
} from "./helpers/panel.ts";
import { useProfile } from "./helpers/profile.ts";
import { createSpy, startedCalls } from "./helpers/spy.ts";

const NEW_CHECK_ID = "checks.pending-new-check";
const SEED_ITEM_ID = "checks.aligned-check";

type RefreshEnvelope = Envelope & {
  windowId: string;
  shownSeq?: number;
  liveMode?: boolean;
  refreshFailure?: { code: string };
};

type PendingPayload = {
  windowId: string;
  maxSeq: number | null;
  pendingRecords: number | null;
};

async function bootstrapWindow(port: number): Promise<RefreshEnvelope> {
  const res = await getState(port, { bootstrap: true });
  expect(res.status).toBe(200);
  return res.json() as RefreshEnvelope;
}

function appendNewCheck(projectDir: string, dbPath: string, id: string, how: string): void {
  const added = runOmhl(["append"], {
    projectDir,
    dbPath,
    input: JSON.stringify({
      items: [
        {
          body: {
            kind: "node",
            id,
            type: "check",
            data: { blocking: false, how, when: { vocabulary: "closed", event: "before-commit" } },
          },
        },
      ],
    }),
  });
  expect(added.exitCode, added.stderr).toBe(0);
}

async function waitForPending(
  stream: EventStream,
  predicate: (payload: PendingPayload) => boolean,
  timeoutMs = 10000,
): Promise<PendingPayload> {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    const remaining = deadline - Date.now();
    if (remaining <= 0) throw new Error("Timed out waiting for matching pending event");
    const event = await stream.next(remaining);
    if (event.event !== "pending") continue;
    const payload = JSON.parse(event.data) as PendingPayload;
    if (predicate(payload)) return payload;
  }
}

describe("Addressed window pending wire and owner-recency exclusions", () => {
  const profileOf = useProfile("primary");
  let server: PanelProcess | undefined;

  afterEach(async () => {
    await server?.kill();
    server = undefined;
  });

  it("should emit addressed pending counts without side effects and preserve owner recency across polls and automatic refreshes", async () => {
    const profile = profileOf();
    const spy = createSpy(profile.root, "snapshot");
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ OMHL_BIN: spy.bin }),
    });
    const port = server.port();

    const winA = await bootstrapWindow(port);
    const winB = await bootstrapWindow(port);
    const winC = await bootstrapWindow(port);
    expect(new Set([winA.windowId, winB.windowId, winC.windowId]).size).toBe(3);
    expect(typeof winA.shownSeq).toBe("number");
    const initialSeq = winA.shownSeq!;
    expect(winB.shownSeq).toBe(initialSeq);
    expect(winC.shownSeq).toBe(initialSeq);

    const liveBRes = await postAction(port, "set_live_mode", { liveMode: true }, "test", winB.windowId);
    expect(liveBRes.status).toBe(200);
    expect(liveBRes.json()).toEqual({ liveMode: true, stateVersion: winB.state.version + 1 });

    const ownerCRes = await postAction(port, "filter_items", { type: "check" }, "ui", winC.windowId);
    expect(ownerCRes.status).toBe(200);

    let streamA: EventStream | undefined;
    let streamB: EventStream | undefined;
    let streamC: EventStream | undefined;
    let streamC2: EventStream | undefined;
    let streamLegacy: EventStream | undefined;

    try {
      streamA = openEvents(port, undefined, { windowId: winA.windowId });
      streamB = openEvents(port, undefined, { windowId: winB.windowId });
      streamC = openEvents(port, undefined, { windowId: winC.windowId });
      streamLegacy = openEvents(port);

      const snapA = JSON.parse((await streamA.nextNamed("snapshot")).data) as RefreshEnvelope;
      const snapB = JSON.parse((await streamB.nextNamed("snapshot")).data) as RefreshEnvelope;
      const snapC = JSON.parse((await streamC.nextNamed("snapshot")).data) as RefreshEnvelope;
      const snapLegacy = JSON.parse((await streamLegacy.nextNamed("snapshot")).data) as Envelope;

      const zeroA = await waitForPending(streamA, (p) => p.maxSeq === initialSeq && p.pendingRecords === 0);
      const zeroB = await waitForPending(streamB, (p) => p.maxSeq === initialSeq && p.pendingRecords === 0);
      const zeroC = await waitForPending(streamC, (p) => p.maxSeq === initialSeq && p.pendingRecords === 0);
      expect(zeroA).toEqual({ windowId: winA.windowId, maxSeq: initialSeq, pendingRecords: 0 });
      expect(zeroB).toEqual({ windowId: winB.windowId, maxSeq: initialSeq, pendingRecords: 0 });
      expect(zeroC).toEqual({ windowId: winC.windowId, maxSeq: initialSeq, pendingRecords: 0 });
      expect(streamLegacy.received.some((e) => e.event === "pending")).toBe(false);

      const baselineCalls = startedCalls(spy).length;
      const baselineDumps = spy.dumps().length;
      const versionA = snapA.state.version;
      const versionB = snapB.state.version;
      const versionC = snapC.state.version;
      const versionLegacy = snapLegacy.state.version;

      const aIdxBeforeInsert = streamA.received.length;
      const bIdxBeforeInsert = streamB.received.length;
      const cIdxBeforeInsert = streamC.received.length;
      const legacyIdxBeforeInsert = streamLegacy.received.length;

      appendNewCheck(profile.projectDir, profile.dbPath, NEW_CHECK_ID, "Pending new check");

      const pendingA = await waitForPending(streamA, (p) => p.maxSeq !== null && p.maxSeq > initialSeq);
      const pendingB = await waitForPending(streamB, (p) => p.maxSeq !== null && p.maxSeq > initialSeq);
      const pendingC = await waitForPending(streamC, (p) => p.maxSeq !== null && p.maxSeq > initialSeq);

      const newMaxSeq = pendingA.maxSeq!;
      const expectedDelta = newMaxSeq - initialSeq;
      expect(newMaxSeq).toBeGreaterThan(initialSeq);
      expect(pendingA).toEqual({ windowId: winA.windowId, maxSeq: newMaxSeq, pendingRecords: expectedDelta });
      expect(pendingB).toEqual({ windowId: winB.windowId, maxSeq: newMaxSeq, pendingRecords: expectedDelta });
      expect(pendingC).toEqual({ windowId: winC.windowId, maxSeq: newMaxSeq, pendingRecords: expectedDelta });

      expect(startedCalls(spy).length).toBe(baselineCalls);
      expect(spy.dumps().length).toBe(baselineDumps);
      expect(streamA.received.slice(aIdxBeforeInsert).every((e) => e.event === "pending")).toBe(true);
      expect(streamB.received.slice(bIdxBeforeInsert).every((e) => e.event === "pending")).toBe(true);
      expect(streamC.received.slice(cIdxBeforeInsert).every((e) => e.event === "pending")).toBe(true);
      expect(streamLegacy.received.slice(legacyIdxBeforeInsert).some((e) => e.event === "pending")).toBe(false);

      const getA = (await getState(port, { windowId: winA.windowId })).json() as RefreshEnvelope;
      const getB = (await getState(port, { windowId: winB.windowId })).json() as RefreshEnvelope;
      const getC = (await getState(port, { windowId: winC.windowId })).json() as RefreshEnvelope;
      const getLegacy = (await getState(port)).json() as Envelope;
      expect(getA.shownSeq).toBe(initialSeq);
      expect(getA.state.version).toBe(versionA);
      expect(getA.config.items.some((i) => i.id === NEW_CHECK_ID)).toBe(false);
      expect(getB.shownSeq).toBe(initialSeq);
      expect(getB.state.version).toBe(versionB);
      expect(getB.config.items.some((i) => i.id === NEW_CHECK_ID)).toBe(false);
      expect(getC.shownSeq).toBe(initialSeq);
      expect(getC.state.version).toBe(versionC);
      expect(getC.config.items.some((i) => i.id === NEW_CHECK_ID)).toBe(false);
      expect(getLegacy.state.version).toBe(versionLegacy);
      expect(getLegacy.config.items.some((i) => i.id === NEW_CHECK_ID)).toBe(false);

      const autoRefreshB = await postAction(port, "refresh", { automatic: true }, "ui", winB.windowId);
      expect(autoRefreshB.status).toBe(200);
      const refreshBBody = autoRefreshB.json() as RefreshEnvelope;
      expect(refreshBBody.windowId).toBe(winB.windowId);
      expect(refreshBBody.shownSeq).toBe(newMaxSeq);
      expect(refreshBBody.liveMode).toBe(true);
      expect(refreshBBody.config.items.some((i) => i.id === NEW_CHECK_ID)).toBe(true);

      const adoptedB = JSON.parse((await streamB.nextNamed("state_changed")).data) as RefreshEnvelope;
      expect(adoptedB.shownSeq).toBe(newMaxSeq);
      expect(adoptedB.config.items.some((i) => i.id === NEW_CHECK_ID)).toBe(true);

      const afterB = await waitForPending(streamB, (p) => p.maxSeq === newMaxSeq && p.pendingRecords === 0);
      const afterA = await waitForPending(streamA, (p) => p.maxSeq === newMaxSeq && p.pendingRecords === expectedDelta);
      const afterC = await waitForPending(streamC, (p) => p.maxSeq === newMaxSeq && p.pendingRecords === expectedDelta);
      expect(afterB).toEqual({ windowId: winB.windowId, maxSeq: newMaxSeq, pendingRecords: 0 });
      expect(afterA).toEqual({ windowId: winA.windowId, maxSeq: newMaxSeq, pendingRecords: expectedDelta });
      expect(afterC).toEqual({ windowId: winC.windowId, maxSeq: newMaxSeq, pendingRecords: expectedDelta });

      const getAAfter = (await getState(port, { windowId: winA.windowId })).json() as RefreshEnvelope;
      const getCAfter = (await getState(port, { windowId: winC.windowId })).json() as RefreshEnvelope;
      expect(getAAfter.shownSeq).toBe(initialSeq);
      expect(getAAfter.config.items.some((i) => i.id === NEW_CHECK_ID)).toBe(false);
      expect(getCAfter.shownSeq).toBe(initialSeq);
      expect(getCAfter.config.items.some((i) => i.id === NEW_CHECK_ID)).toBe(false);

      streamC.close();
      streamC = undefined;

      const aIdxBeforeMcp = streamA.received.length;
      const bIdxBeforeMcp = streamB.received.length;

      const mcpRes = await callTool(port, "open_item", { id: SEED_ITEM_ID });
      expect(mcpRes.status).toBe(200);
      expect(toolResult(mcpRes).isError).toBe(false);
      expect(JSON.parse(String(toolResult(mcpRes).text))).toMatchObject({
        item: { id: SEED_ITEM_ID },
        stateVersion: versionC + 1,
      });

      const getAAfterMcp = (await getState(port, { windowId: winA.windowId })).json() as RefreshEnvelope;
      const getBAfterMcp = (await getState(port, { windowId: winB.windowId })).json() as RefreshEnvelope;
      expect(getAAfterMcp.state.version).toBe(versionA);
      expect(getAAfterMcp.state.selectedId).toBeNull();
      expect(getBAfterMcp.state.version).toBe(refreshBBody.state.version);
      expect(getBAfterMcp.state.selectedId).toBeNull();
      expect(streamA.received.slice(aIdxBeforeMcp).some((e) => e.event === "state_changed")).toBe(false);
      expect(streamB.received.slice(bIdxBeforeMcp).some((e) => e.event === "state_changed")).toBe(false);

      streamC2 = openEvents(port, undefined, { windowId: winC.windowId });
      const firstC2 = await streamC2.next(10000);
      expect(firstC2.event).toBe("snapshot");
      const snapC2 = JSON.parse(firstC2.data) as RefreshEnvelope;
      expect(snapC2.windowId).toBe(winC.windowId);
      expect(snapC2.shownSeq).toBe(initialSeq);
      expect(snapC2.state).toMatchObject({
        version: versionC + 1,
        lastActor: "mcp",
        selectedId: SEED_ITEM_ID,
      });
      expect(snapC2.config.items.some((i) => i.id === NEW_CHECK_ID)).toBe(false);

      const secondC2 = await streamC2.next(10000);
      expect(secondC2.event).toBe("pending");
      expect(JSON.parse(secondC2.data)).toEqual({
        windowId: winC.windowId,
        maxSeq: newMaxSeq,
        pendingRecords: expectedDelta,
      });
    } finally {
      streamA?.close();
      streamB?.close();
      streamC?.close();
      streamC2?.close();
      streamLegacy?.close();
    }
  });
});
