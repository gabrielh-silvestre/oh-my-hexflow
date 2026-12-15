import type { Edge, Node } from "@xyflow/react";
import type { GraphEdge, GraphNode, RecordType } from "../../state/types-graph.ts";

export type RecordNodeData = {
  record: GraphNode;
  selected: boolean;
  highlighted: boolean;
  isCenter: boolean;
  centerLabel?: string;
  box: { w: number; h: number };
  onSelect: (id: string) => void;
};

export type RecordFlowNode = Node<RecordNodeData, "record">;

export function typeColorToken(type: RecordType): string {
  return `var(--graph-node-${type})`;
}

export function shapeClass(type: RecordType): string {
  return `graph-shape graph-shape-${type}`;
}

export function nodeBox(type: RecordType, isCenter: boolean): { w: number; h: number } {
  if (isCenter) return { w: 40, h: 40 };
  if (type === "work-item") return { w: 28, h: 28 };
  if (type === "pull-request" || type === "harness-adjustment") {
    return { w: 26, h: 18 };
  }
  return { w: 24, h: 24 };
}

export function edgeIdentity(edge: GraphEdge, occurrence: number): string {
  return `${edge.from}->${edge.to}::${edge.kind}::${edge.label}::${edge.retired ? "1" : "0"}::${occurrence}`;
}

export function toReactFlowElements(params: {
  nodes: GraphNode[];
  edges: GraphEdge[];
  selectedId: string | null;
  highlightedIds: string[];
  centerId: string | null;
  centerLabel?: string;
  onSelectNode: (id: string) => void;
}): { nodes: RecordFlowNode[]; edges: Edge[] } {
  const { nodes, edges, selectedId, highlightedIds, centerId, centerLabel, onSelectNode } = params;
  const nodeIds = new Set(nodes.map((n) => n.id));
  const highlightedSet = new Set(highlightedIds);

  const rfNodes: RecordFlowNode[] = nodes.map((node) => {
    const isCenter = centerId === node.id;
    const box = nodeBox(node.type, isCenter);
    return {
      id: node.id,
      type: "record",
      position: { x: 0, y: 0 },
      width: box.w,
      height: box.h,
      data: {
        record: node,
        selected: selectedId === node.id,
        highlighted: highlightedSet.has(node.id),
        isCenter,
        centerLabel: isCenter ? centerLabel : undefined,
        box,
        onSelect: onSelectNode,
      },
    };
  });

  const occMap = new Map<string, number>();
  const pairOccMap = new Map<string, number>();
  const rfEdges: Edge[] = [];
  for (const edge of edges) {
    if (!nodeIds.has(edge.from) || !nodeIds.has(edge.to)) continue;
    const baseKey = `${edge.from}|${edge.to}|${edge.kind}|${edge.label}|${edge.retired ? "1" : "0"}`;
    const occ = occMap.get(baseKey) ?? 0;
    occMap.set(baseKey, occ + 1);
    // Offset routes per ordered endpoint pair so differing kind/label parallel edges do not overlap.
    const pairKey = `${edge.from}->${edge.to}`;
    const pairOcc = pairOccMap.get(pairKey) ?? 0;
    pairOccMap.set(pairKey, pairOcc + 1);
    const id = edgeIdentity(edge, occ);
    const routeProps =
      pairOcc === 0
        ? { type: "default" as const }
        : {
            type: "smoothstep" as const,
            pathOptions: { offset: 20 + (pairOcc - 1) * 16 },
          };
    rfEdges.push({
      id,
      source: edge.from,
      target: edge.to,
      ...routeProps,
      className: edge.retired ? "graph-rf-edge retired" : "graph-rf-edge",
      style: {
        stroke: "var(--graph-edge)",
        strokeWidth: 1.5,
        strokeDasharray: edge.kind === "citation" ? "5 4" : undefined,
      },
      data: {
        kind: edge.kind,
        label: edge.label,
        retired: edge.retired,
        occurrence: occ,
      },
    });
  }

  return { nodes: rfNodes, edges: rfEdges };
}
