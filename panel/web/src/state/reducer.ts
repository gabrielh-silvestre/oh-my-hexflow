import type { PanelConfig, PanelState } from "./types.ts";

export type { PanelConfig, PanelState, Item } from "./types.ts";

export interface ClientStoreState {
  lastSeenVersion: number;
  state: PanelState | null;
  config: PanelConfig | null;
}

export function applyEnvelope(
  current: ClientStoreState,
  envelope: { state: PanelState; config: PanelConfig },
): ClientStoreState {
  if (envelope.state.version <= current.lastSeenVersion) {
    return current;
  }
  return {
    lastSeenVersion: envelope.state.version,
    state: envelope.state,
    config: envelope.config,
  };
}

export function resetClientVersion(
  current: ClientStoreState,
): ClientStoreState {
  return { ...current, lastSeenVersion: 0 };
}