import type { RecordFlowNode } from "./adapter";

export type GraphSessionKeyParts = {
  windowId: string | null;
  vision: "trail" | "panorama";
  trailRoot: string | null;
  trailLens: "retro" | "chrono";
};

export type NodePosition = {
  x: number;
  y: number;
};

/** Build a stable session key for the desktop canvas lifecycle. */
export function buildGraphSessionKey(parts: GraphSessionKeyParts): string {
  const root = parts.vision === "trail" ? (parts.trailRoot ?? "") : "";
  return `${parts.windowId ?? ""}::${parts.vision}::${root}::${parts.trailLens}`;
}

/** Record a user-dragged position for a node inside the active session. */
export function recordManualPosition(
  manualPositions: Map<string, NodePosition>,
  nodeId: string,
  position: NodePosition,
): void {
  manualPositions.set(nodeId, { x: position.x, y: position.y });
}

/** Clear all recorded manual positions (used on session reset or fit). */
export function clearManualPositions(
  manualPositions: Map<string, NodePosition>,
): void {
  manualPositions.clear();
}

/** Preserve manual positions for surviving nodes while keeping automatic placement for new ones. */
export function applyManualPositions(
  layoutNodes: RecordFlowNode[],
  manualPositions: ReadonlyMap<string, NodePosition>,
): RecordFlowNode[] {
  if (manualPositions.size === 0) return layoutNodes;
  return layoutNodes.map((node) => {
    const manual = manualPositions.get(node.id);
    if (!manual) return node;
    return {
      ...node,
      position: { x: manual.x, y: manual.y },
    };
  });
}
