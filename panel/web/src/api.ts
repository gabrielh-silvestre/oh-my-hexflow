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

export async function fetchHealth(): Promise<{ dbStatus?: string }> {
  const res = await fetch("/health");
  return res.json();
}

export function connectEvents(
  onEnvelope: (envelope: { state: PanelState; config: PanelConfig }) => void,
  onReconnect?: () => void,
): () => void {
  let es: EventSource | null = null;
  let generation = 0;

  const open = (): void => {
    es?.close();
    const gen = ++generation;
    es = new EventSource("/api/events");
    es.onopen = () => {
      onReconnect?.();
    };
    const handler = (ev: MessageEvent) => {
      if (gen !== generation) return;
      if (ev.type === "snapshot" || ev.type === "state_changed") {
        onEnvelope(JSON.parse(ev.data));
      }
    };
    es.addEventListener("snapshot", handler);
    es.addEventListener("state_changed", handler);
  };

  open();
  return () => {
    generation++;
    es?.close();
    es = null;
  };
}