import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { normalizeFilter } from "../src/server/filter.ts";
import { DEFAULT_FILTER, type PanelFilter } from "../web/src/state/types.ts";
import {
  getState,
  isolatedEnv,
  panelArgs,
  postAction,
  startPanel,
  type PanelProcess,
} from "./helpers/panel.ts";
import { useProfile } from "./helpers/profile.ts";

function applyPatch(base: PanelFilter, patch: Partial<PanelFilter>): PanelFilter {
  return normalizeFilter({ ...base, ...patch }, patch);
}

describe("normalizeFilter", () => {
  it("should clear event and blockingOnly when switching to guideline", () => {
    const base: PanelFilter = {
      ...DEFAULT_FILTER,
      type: "check",
      event: "before-push",
      blockingOnly: true,
    };

    const result = applyPatch(base, { type: "guideline" });

    expect(result).toEqual({
      ...DEFAULT_FILTER,
      type: "guideline",
      event: null,
      blockingOnly: false,
    });
  });

  it("should clear guidelineKind when switching to check", () => {
    const base: PanelFilter = {
      ...DEFAULT_FILTER,
      type: "guideline",
      guidelineKind: "business",
    };

    const result = applyPatch(base, { type: "check" });

    expect(result).toEqual({
      ...DEFAULT_FILTER,
      type: "check",
      guidelineKind: null,
    });
  });

  it("should clear event when switching to all", () => {
    const base: PanelFilter = {
      ...DEFAULT_FILTER,
      type: "check",
      event: "before-commit",
    };

    const result = applyPatch(base, { type: "all" });

    expect(result).toEqual({
      ...DEFAULT_FILTER,
      type: "all",
      event: null,
    });
  });

  it("should infer check type when patching event from all", () => {
    const base: PanelFilter = {
      ...DEFAULT_FILTER,
      type: "all",
    };

    const result = applyPatch(base, { event: "before-push" });

    expect(result).toEqual({
      ...DEFAULT_FILTER,
      type: "check",
      event: "before-push",
    });
  });

  it("should infer check type and clear guidelineKind when patching blockingOnly", () => {
    const base: PanelFilter = {
      ...DEFAULT_FILTER,
      type: "guideline",
      guidelineKind: "architecture",
    };

    const result = applyPatch(base, { blockingOnly: true });

    expect(result).toEqual({
      ...DEFAULT_FILTER,
      type: "check",
      blockingOnly: true,
      guidelineKind: null,
    });
  });

  it("should infer guideline type and clear event when patching guidelineKind", () => {
    const base: PanelFilter = {
      ...DEFAULT_FILTER,
      type: "check",
      event: "before-push",
    };

    const result = applyPatch(base, { guidelineKind: "business" });

    expect(result).toEqual({
      ...DEFAULT_FILTER,
      type: "guideline",
      guidelineKind: "business",
      event: null,
    });
  });

  it("should keep explicit type and drop inapplicable event", () => {
    const base: PanelFilter = { ...DEFAULT_FILTER };

    const result = applyPatch(base, { type: "native", event: "before-push" });

    expect(result).toEqual({
      ...DEFAULT_FILTER,
      type: "native",
      event: null,
    });
  });

  it("should preserve check type and event when patching search", () => {
    const base: PanelFilter = {
      ...DEFAULT_FILTER,
      type: "check",
      event: "before-push",
    };

    const result = applyPatch(base, { search: "lint" });

    expect(result).toEqual({
      ...DEFAULT_FILTER,
      type: "check",
      event: "before-push",
      search: "lint",
    });
  });
});

describe("Filter normalization over the REST API", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess;
  let port: number;

  beforeAll(async () => {
    const profile = fresh();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv(),
    });
    port = server.port();
  });

  afterAll(async () => {
    await server?.kill();
  });

  it("should clear event in state when switching from check to guideline", async () => {
    await postAction(port, "filter_items", { type: "check", event: "before-push" });

    await postAction(port, "filter_items", { type: "guideline" });
    const response = await getState(port);

    expect(response.status).toBe(200);
    expect(response.json()).toMatchObject({
      state: {
        filter: {
          type: "guideline",
          event: null,
        },
      },
    });
  });

  it("should reset all filter fields and restore full item count when clearing filters", async () => {
    await postAction(port, "filter_items", { ...DEFAULT_FILTER });
    const initialState = (await getState(port)).json() as { config: { items: unknown[] } };
    const fullCount = initialState.config.items.length;
    await postAction(port, "filter_items", { type: "guideline", guidelineKind: "business" });
    const filteredState = (await getState(port)).json() as { config: { items: unknown[] } };
    expect(filteredState.config.items.length).toBeLessThan(fullCount);

    const resetResponse = await postAction(port, "filter_items", { ...DEFAULT_FILTER });

    const stateResponse = await getState(port);
    const stateJson = stateResponse.json() as { state: { filter: PanelFilter }; config: { items: unknown[] } };
    expect(resetResponse.status).toBe(200);
    expect(stateResponse.status).toBe(200);
    expect(stateJson.state.filter).toEqual(DEFAULT_FILTER);
    expect(stateJson.config.items).toHaveLength(fullCount);
  });
});
