import { postAction, type JsonResponse } from "./panel.ts";

export type Value = { data: Record<string, unknown>; after: string[] } | null;

export type Item = {
  id: string;
  type: string;
  origin: string;
  alignment: string;
  historyAvailable: boolean;
  fileValue: Value;
  dbValue: Value;
  provenanceUnavailable?: { refusalCode: string; message: string; issues: Array<{ path: string; code: string; message: string }> };
};

export type Envelope = {
  state: {
    version: number;
    lastActor: string | null;
    tenant: string;
    activeView: string;
    selectedId: string | null;
    highlightedIds: string[];
    highlightReason: string | null;
    filter: Record<string, unknown>;
  };
  config: { items: Item[]; counts: Record<string, number> };
};

export type TimelineEntry = {
  seq: number;
  kind: string;
  at: string;
  author: { agent: string; model: string | null; client: string };
  data: Record<string, unknown> | null;
  lastData?: Record<string, unknown>;
  diff: Array<{ path: string; op: string; before: unknown; after: unknown }>;
};

export type Timeline = {
  id: string;
  retired: boolean;
  retirementMode: string | null;
  supersededBy: string[];
  supersedes: string[];
  entries: TimelineEntry[];
  afterChanges: Array<{ seq: number; kind: string; to: string; at: string; author: TimelineEntry["author"] }>;
  stateVersion: number;
};

export function itemOf(response: JsonResponse, id: string): Item {
  const item = (response.json() as { items?: Item[]; item?: Item }).items?.find((entry) => entry.id === id) ??
    (response.json() as { item?: Item }).item;
  if (!item || item.id !== id) throw new Error(`no item ${id} in the response: ${response.text.slice(0, 300)}`);
  return item;
}

export function itemsOf(response: JsonResponse): Item[] {
  return (response.json() as { items: Item[] }).items;
}

export async function openItem(port: number, id: string): Promise<JsonResponse> {
  return postAction(port, "open_item", { id });
}

export async function openTimeline(port: number, id: string): Promise<Timeline> {
  const response = await postAction(port, "open_timeline", { id });
  if (response.status !== 200) throw new Error(`open_timeline ${id} answered ${response.status}: ${response.text}`);
  return response.json() as Timeline;
}

export function extensionItems(items: Item[]): Item[] {
  return items.filter((item) => item.type === "check" || item.type === "guideline");
}
