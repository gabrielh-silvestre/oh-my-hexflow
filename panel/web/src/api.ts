import type { PanelConfig, PanelState } from "./state/types.ts";

export async function fetchState(): Promise<{
  state: PanelState;
  config: PanelConfig;
}> {
  const res = await fetch("/api/state");
  return res.json();
}

export async function postAction(
  name: string,
  params: Record<string, unknown> = {},
): Promise<unknown> {
  const res = await fetch(`/api/actions/${name}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ actor: "ui", params }),
  });
  return res.json();
}

export function connectEvents(
  onEnvelope: (envelope: { state: PanelState; config: PanelConfig }) => void,
  onReconnect?: () => void,
): () => void {
  const es = new EventSource("/api/events");
  es.onopen = () => {
    onReconnect?.();
  };
  const handler = (ev: MessageEvent) => {
    if (ev.type === "snapshot" || ev.type === "state_changed") {
      onEnvelope(JSON.parse(ev.data));
    }
  };
  es.addEventListener("snapshot", handler);
  es.addEventListener("state_changed", handler);
  return () => es.close();
}