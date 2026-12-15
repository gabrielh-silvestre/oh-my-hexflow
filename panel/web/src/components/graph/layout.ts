import dagre from "@dagrejs/dagre";
import type { Edge } from "@xyflow/react";
import type { RecordFlowNode } from "./adapter.ts";

export function layoutGraph(
  nodes: RecordFlowNode[],
  edges: Edge[],
): RecordFlowNode[] {
  if (nodes.length === 0) return [];

  const g = new dagre.graphlib.Graph({ multigraph: true });
  g.setGraph({
    rankdir: "LR",
    nodesep: 36,
    ranksep: 64,
    marginx: 24,
    marginy: 24,
  });
  g.setDefaultEdgeLabel(() => ({}));

  for (const node of nodes) {
    const w = node.width ?? node.data.box.w ?? 24;
    const h = node.height ?? node.data.box.h ?? 24;
    g.setNode(node.id, { width: w, height: h });
  }

  for (const edge of edges) {
    g.setEdge(edge.source, edge.target, {}, edge.id);
  }

  dagre.layout(g);

  return nodes.map((node) => {
    const pos = g.node(node.id);
    const w = node.width ?? node.data.box.w ?? 24;
    const h = node.height ?? node.data.box.h ?? 24;
    return {
      ...node,
      position: {
        x: pos ? pos.x - w / 2 : 0,
        y: pos ? pos.y - h / 2 : 0,
      },
    };
  });
}
