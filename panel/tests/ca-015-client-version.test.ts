import { beforeAll, afterAll, describe, expect, it } from "vitest";
import {
  applyEnvelope,
  resetClientVersion,
  type ClientStoreState,
  type PanelConfig,
  type PanelState,
} from "../web/src/state/reducer.ts";
import { useProfile } from "./helpers/profile.ts";
import { isolatedEnv, jsonHeaders, openEvents, panelArgs, postAction, request, startPanel, type PanelProcess } from "./helpers/panel.ts";
import type { Envelope } from "./helpers/actions.ts";

function stateAt(version: number): PanelState {
  return {
    version,
    lastActor: null,
    updatedAt: "",
    tenant: "panel-fixture",
    activeView: "config",
    selectedId: null,
    highlightedIds: [],
    highlightReason: null,
    filter: { type: "all", origin: "all", alignment: "all", search: "", blockingOnly: false, event: null, guidelineKind: null },
  };
}

function configOf(ids: string[]): PanelConfig {
  return { items: ids.map((id) => ({ id } as PanelConfig["items"][number])), counts: { total: ids.length, aligned: 0, misaligned: 0, provenanceUnavailable: 0 } };
}

function storeAt(version: number, state: PanelState, config: PanelConfig): ClientStoreState {
  return { lastSeenVersion: version, state, config };
}

describe("Client state versioning and stale updates", () => {
  describe("reducer", () => {
    it("should ignore an envelope whose version is not newer than the last one seen", () => {
      const current = storeAt(3, stateAt(3), configOf(["a"]));

      const next = applyEnvelope(current, { state: stateAt(3), config: configOf(["b"]) });

      expect(next).toBe(current);
    });

    it("should replace the state and the config and advance the last seen version for a newer envelope", () => {
      const current = storeAt(3, stateAt(3), configOf(["a"]));
      const incoming = { state: stateAt(4), config: configOf(["b"]) };

      const next = applyEnvelope(current, incoming);

      expect(next).toEqual({ lastSeenVersion: 4, state: incoming.state, config: incoming.config });
      expect(current).toEqual({ lastSeenVersion: 3, state: stateAt(3), config: configOf(["a"]) });
    });

    it("should apply a version 1 snapshot after a reset, as after a server restart", () => {
      const current = storeAt(7, stateAt(7), configOf(["a"]));
      const incoming = { state: stateAt(1), config: configOf(["b"]) };

      const next = applyEnvelope(resetClientVersion(current), incoming);

      expect(next).toEqual({ lastSeenVersion: 1, state: incoming.state, config: incoming.config });
    });

    it("should ignore a stale snapshot with a version below the last one seen", () => {
      const current = storeAt(5, stateAt(5), configOf(["a"]));

      const next = applyEnvelope(current, { state: stateAt(2), config: configOf(["b"]) });

      expect(next).toBe(current);
    });
  });

  describe("over the transports", () => {
    const fresh = useProfile("primary");
    let server: PanelProcess;
    let port: number;

    beforeAll(async () => {
      const profile = fresh();
      server = await startPanel({ args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }), env: isolatedEnv() });
      port = server.port();
    });

    afterAll(async () => {
      await server?.kill();
    });

    it("should still deliver the SSE state_changed of the version a REST response already carried, with the new config", async () => {
      const events = openEvents(port);
      try {
        const before = JSON.parse((await events.nextNamed("snapshot")).data) as Envelope;

        const response = await postAction(port, "list_items", { search: "arch-rule" });
        const changed = JSON.parse((await events.nextNamed("state_changed")).data) as Envelope;

        expect(response.status).toBe(200);
        const action = response.json() as { items: unknown[]; counts: unknown; stateVersion: number };
        expect(action.stateVersion).toBe(before.state.version + 1);
        expect(changed.state.version).toBe(action.stateVersion);
        expect(changed.config).toEqual({ items: action.items, counts: action.counts });
        expect(changed.config).not.toEqual(before.config);
      } finally {
        events.close();
      }
    });

    // Instável (~1 em 10): o servidor envia a resposta REST e o SSE no mesmo tick, por conexões distintas; a correção ficou fora do POC por decisão do dono.
    it.skip("should deliver the REST response of a version before the SSE state_changed of that version", async () => {
      const arrivals: string[] = [];
      const events = openEvents(port, (event) => {
        if (event.event === "state_changed") arrivals.push(`sse:v${(JSON.parse(event.data) as Envelope).state.version}`);
      });
      try {
        const base = (JSON.parse((await events.nextNamed("snapshot")).data) as Envelope).state.version;
        const actions = [
          ["open_item", { id: "checks.aligned-check" }],
          ["filter_items", { search: "arch-rule" }],
          ["highlight_items", { ids: ["checks.dirty-timeout"] }],
        ] as const;

        for (const [step, [name, params]] of actions.entries()) {
          const version = `v${base + step + 1}`;
          const response = await request(port, `/api/actions/${name}`, {
            method: "POST",
            headers: jsonHeaders(),
            body: JSON.stringify({ actor: "test", params }),
            onHeaders: () => arrivals.push(`rest:${version}`),
          });

          expect((response.json() as { stateVersion: number }).stateVersion).toBe(base + step + 1);
          await events.nextNamed("state_changed");
        }

        expect(arrivals).toEqual([1, 2, 3].map((step) => [`rest:v${base + step}`, `sse:v${base + step}`]).flat());
      } finally {
        events.close();
      }
    });
  });
});
