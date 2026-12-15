import { describe, expect, it } from "vitest";
import { createWindowRegistry, type ServerSnapshot } from "../src/server/window-registry.ts";

const DAY_MS = 86_400_000;
const TENANT = "panel-fixture";

function snapshotOf(shownSeq: number | null, items: unknown[] = []): ServerSnapshot {
  return {
    config: {
      items,
      counts: { total: items.length, aligned: 0, misaligned: 0, provenanceUnavailable: 0 },
    } as ServerSnapshot["config"],
    shownSeq,
    retainedCopy: null,
  };
}

describe("Window registry", () => {
  it("should create a fresh window with server defaults and the publication sequence", () => {
    let now = 1_700_000_000_000;
    const registry = createWindowRegistry(() => now);
    const publication = snapshotOf(7);

    const created = registry.bootstrap(publication, { tenant: TENANT });

    expect(created).toBeDefined();
    expect(created!.windowId).toMatch(/^[^\s,]+$/);
    expect(created!.adoptedSnapshot).toBe(publication);
    expect(created!.navigation).toEqual({
      version: 1,
      lastActor: null,
      updatedAt: new Date(now).toISOString(),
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
      zoomStack: [],
      graphFilter: null,
      trailLens: "retro",
      liveMode: false,
      shownSeq: 7,
      lastUsedSeq: expect.any(Number),
    });
  });

  it("should preserve null shownSeq when adopting a diagnostic publication", () => {
    const registry = createWindowRegistry(() => 1_700_000_000_000);
    const publication = snapshotOf(null);

    const created = registry.bootstrap(publication, { tenant: TENANT });

    expect(created?.navigation.shownSeq).toBeNull();
  });

  it("should allocate distinct IDs for separate fresh windows", () => {
    const registry = createWindowRegistry(() => 1_700_000_000_000);
    const publication = snapshotOf(1);

    const first = registry.bootstrap(publication, { tenant: TENANT });
    const second = registry.bootstrap(publication, { tenant: TENANT });

    expect(first?.windowId).toBeTruthy();
    expect(second?.windowId).toBeTruthy();
    expect(second?.windowId).not.toBe(first?.windowId);
  });

  it("should reuse an eligible window on reload, preserve its navigation, and adopt the new publication", () => {
    let now = 1_000;
    const registry = createWindowRegistry(() => now);
    const firstPub = snapshotOf(3);
    const secondPub = snapshotOf(8);
    const created = registry.bootstrap(firstPub, { tenant: TENANT })!;
    const initialSeq = created.navigation.lastUsedSeq;
    created.navigation.version = 4;
    created.navigation.activeView = "graph";
    created.navigation.selectedId = "checks.aligned-check";
    created.navigation.liveMode = true;
    now = 2_000;

    const reloaded = registry.bootstrap(secondPub, { tenant: TENANT, windowId: created.windowId });

    expect(reloaded).toBeDefined();
    expect(reloaded!.windowId).toBe(created.windowId);
    expect(reloaded!.adoptedSnapshot).toBe(secondPub);
    expect(reloaded!.navigation.shownSeq).toBe(8);
    expect(reloaded!.navigation.version).toBe(4);
    expect(reloaded!.navigation.activeView).toBe("graph");
    expect(reloaded!.navigation.selectedId).toBe("checks.aligned-check");
    expect(reloaded!.navigation.liveMode).toBe(true);
    expect(reloaded!.navigation.lastUsedSeq).toBeGreaterThan(initialSeq);
  });

  it("should keep the existing adopted snapshot on ordinary lookup", () => {
    const registry = createWindowRegistry(() => 1_000);
    const firstPub = snapshotOf(3);
    const created = registry.bootstrap(firstPub, { tenant: TENANT })!;

    const found = registry.get(created.windowId);

    expect(found?.adoptedSnapshot).toBe(firstPub);
  });

  it("should allocate a fresh window with a new ID when reloading an unknown window ID", () => {
    const registry = createWindowRegistry(() => 1_000);
    const publication = snapshotOf(2);

    const recovered = registry.bootstrap(publication, { tenant: TENANT, windowId: "unknown-window" });

    expect(recovered).toBeDefined();
    expect(recovered!.windowId).not.toBe("unknown-window");
    expect(recovered!.navigation.version).toBe(1);
    expect(recovered!.navigation.selectedId).toBeNull();
  });

  it("should return undefined when cloning without a source ID or from an unknown source", () => {
    const registry = createWindowRegistry(() => 1_000);
    const publication = snapshotOf(2);

    const withoutId = registry.bootstrap(publication, { tenant: TENANT, clone: true });
    const unknownId = registry.bootstrap(publication, { tenant: TENANT, windowId: "missing", clone: true });

    expect(withoutId).toBeUndefined();
    expect(unknownId).toBeUndefined();
    expect(registry.mostRecent()).toBeUndefined();
  });

  it("should clone navigation with reset metadata, fresh recency, and independent mutable state", () => {
    let now = 1_000;
    const registry = createWindowRegistry(() => now);
    const firstPub = snapshotOf(3);
    const secondPub = snapshotOf(9);
    const source = registry.bootstrap(firstPub, { tenant: TENANT })!;
    const sourceInitialSeq = source.navigation.lastUsedSeq;
    source.navigation.version = 5;
    source.navigation.lastActor = "ui";
    source.navigation.activeView = "graph";
    source.navigation.selectedId = "checks.aligned-check";
    source.navigation.highlightedIds = ["checks.dirty-timeout"];
    source.navigation.highlightReason = "agent";
    source.navigation.activeTimeline = "checks.aligned-check";
    source.navigation.filter.search = "arch";
    source.navigation.filter.blockingOnly = true;
    source.navigation.liveMode = true;
    now = 5_000;

    const cloned = registry.bootstrap(secondPub, { tenant: TENANT, windowId: source.windowId, clone: true });

    expect(cloned).toBeDefined();
    expect(cloned!.windowId).not.toBe(source.windowId);
    expect(cloned!.adoptedSnapshot).toBe(secondPub);
    expect(cloned!.navigation).toMatchObject({
      version: 1,
      lastActor: null,
      updatedAt: new Date(5_000).toISOString(),
      tenant: TENANT,
      activeView: "graph",
      selectedId: "checks.aligned-check",
      highlightedIds: ["checks.dirty-timeout"],
      highlightReason: "agent",
      activeTimeline: "checks.aligned-check",
      zoomStack: [],
      graphFilter: null,
      trailLens: "retro",
      liveMode: true,
      shownSeq: 9,
    });
    expect(cloned!.navigation.filter).toMatchObject({ search: "arch", blockingOnly: true });
    expect(cloned!.navigation.lastUsedSeq).toBeGreaterThan(sourceInitialSeq);
    expect(source.navigation.lastUsedSeq).toBe(sourceInitialSeq);
    expect(source.adoptedSnapshot).toBe(firstPub);

    cloned!.navigation.highlightedIds.push("checks.after-only");
    cloned!.navigation.filter.search = "other";

    expect(source.navigation.highlightedIds).toEqual(["checks.dirty-timeout"]);
    expect(source.navigation.filter.search).toBe("arch");
  });

  it("should remain eligible one millisecond before expiry and expire at the 24-hour boundary", () => {
    let now = 10_000;
    const registry = createWindowRegistry(() => now);
    const created = registry.bootstrap(snapshotOf(1), { tenant: TENANT })!;

    now = 10_000 + DAY_MS - 1;
    const justBefore = registry.get(created.windowId);
    const recentJustBefore = registry.mostRecent();

    expect(justBefore?.windowId).toBe(created.windowId);
    expect(recentJustBefore?.windowId).toBe(created.windowId);

    now = 10_000 + DAY_MS;
    const atBoundary = registry.get(created.windowId);
    const recentAtBoundary = registry.mostRecent();

    expect(atBoundary).toBeUndefined();
    expect(recentAtBoundary).toBeUndefined();
  });

  it("should not extend the expiry deadline on ordinary get", () => {
    let now = 0;
    const registry = createWindowRegistry(() => now);
    const created = registry.bootstrap(snapshotOf(1), { tenant: TENANT })!;
    now = DAY_MS - 10;
    expect(registry.get(created.windowId)).toBeDefined();

    now = DAY_MS;
    const expired = registry.get(created.windowId);

    expect(expired).toBeUndefined();
  });

  it("should renew the expiry deadline on markOwnerUse and ignore unavailable IDs", () => {
    let now = 0;
    const registry = createWindowRegistry(() => now);
    const created = registry.bootstrap(snapshotOf(1), { tenant: TENANT })!;

    now = 50_000_000;
    registry.markOwnerUse(created.windowId);

    now = DAY_MS;
    expect(registry.get(created.windowId)?.windowId).toBe(created.windowId);

    now = 50_000_000 + DAY_MS - 1;
    expect(registry.get(created.windowId)?.windowId).toBe(created.windowId);

    now = 50_000_000 + DAY_MS;
    expect(registry.get(created.windowId)).toBeUndefined();

    registry.markOwnerUse(created.windowId);
    registry.markOwnerUse("unknown-window");
    expect(registry.get(created.windowId)).toBeUndefined();
  });

  it("should allocate a fresh window with a new ID when reloading an expired window ID and reject cloning it", () => {
    let now = 0;
    const registry = createWindowRegistry(() => now);
    const created = registry.bootstrap(snapshotOf(1), { tenant: TENANT })!;
    now = DAY_MS;

    const cloneExpired = registry.bootstrap(snapshotOf(2), { tenant: TENANT, windowId: created.windowId, clone: true });
    const reloadExpired = registry.bootstrap(snapshotOf(2), { tenant: TENANT, windowId: created.windowId });

    expect(cloneExpired).toBeUndefined();
    expect(reloadExpired).toBeDefined();
    expect(reloadExpired!.windowId).not.toBe(created.windowId);
    expect(reloadExpired!.navigation.version).toBe(1);
  });

  it("should select the most recent eligible window by counter even when the clock does not advance", () => {
    const now = 1_000;
    const registry = createWindowRegistry(() => now);
    const first = registry.bootstrap(snapshotOf(1), { tenant: TENANT })!;
    const second = registry.bootstrap(snapshotOf(1), { tenant: TENANT })!;

    expect(registry.mostRecent()?.windowId).toBe(second.windowId);

    registry.markOwnerUse(first.windowId);

    expect(registry.mostRecent()?.windowId).toBe(first.windowId);
    expect(first.navigation.lastUsedSeq).toBeGreaterThan(second.navigation.lastUsedSeq);
  });

  it("should skip expired windows when selecting the most recent window", () => {
    let now = 0;
    const registry = createWindowRegistry(() => now);
    const first = registry.bootstrap(snapshotOf(1), { tenant: TENANT })!;
    now = 1_000;
    const second = registry.bootstrap(snapshotOf(1), { tenant: TENANT })!;
    registry.markOwnerUse(first.windowId);
    now = 5_000;
    registry.markOwnerUse(second.windowId);

    now = 1_000 + DAY_MS;
    const recent = registry.mostRecent();

    expect(recent?.windowId).toBe(second.windowId);
  });
});
