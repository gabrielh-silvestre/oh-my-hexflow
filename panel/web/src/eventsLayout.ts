import type { Item } from "./state/types.ts";

const EVENT_ORDER = [
  "before-commit",
  "before-push",
  "before-merge",
  "before-publishing-review-comments",
] as const;

export function itemEvent(item: Item): string | null {
  const display = item.fileValue ?? item.dbValue;
  const when = display?.data.when as Record<string, unknown> | undefined;
  const ev = when?.event;
  return typeof ev === "string" ? ev : null;
}

export function eventItemsForView(items: Item[]): Item[] {
  return items.filter(
    (i) =>
      (i.type === "check" || i.type === "native") && itemEvent(i) !== null,
  );
}

export function orderedEvents(events: string[]): string[] {
  const known = EVENT_ORDER.filter((e) => events.includes(e));
  const rest = events.filter((e) => !EVENT_ORDER.includes(e as (typeof EVENT_ORDER)[number])).sort();
  return [...known, ...rest];
}

export function laneLevels(
  laneItems: Item[],
  event: string,
): Item[][] {
  const inLane = new Set(laneItems.map((i) => i.id));
  const level: Record<string, number> = {};
  const visit = (it: Item, seen: Set<string>): number => {
    if (level[it.id] !== undefined) return level[it.id]!;
    if (seen.has(it.id)) {
      level[it.id] = 0;
      return 0;
    }
    seen.add(it.id);
    const after = it.fileValue?.after ?? it.dbValue?.after ?? [];
    const deps = after
      .map((id) => laneItems.find((x) => x.id === id))
      .filter((x): x is Item => !!x && itemEvent(x) === event);
    const lv =
      deps.length > 0
        ? Math.max(...deps.map((d) => visit(d, new Set(seen)))) + 1
        : 0;
    level[it.id] = lv;
    return lv;
  };
  for (const it of laneItems) visit(it, new Set());
  const max = Math.max(0, ...Object.values(level));
  const cols: Item[][] = [];
  for (let c = 0; c <= max; c++) cols[c] = [];
  for (const it of laneItems) {
    cols[level[it.id]!]!.push(it);
  }
  return cols.filter((col) => col.length > 0);
}