import { CATALOG_TOOLS } from "./mcp-tools.ts";

/** Graph verbs for the embedded agent only; MCP catalog stays unchanged. */
export const EMBEDDED_AGENT_GRAPH_TOOLS = [
  {
    name: "select_node",
    description: "Select a graph node and focus the projection",
    inputSchema: {
      type: "object",
      properties: { id: { type: "string" } },
      required: ["id"],
    },
  },
  {
    name: "open_trail",
    description: "Open the work-item trail lens in the graph",
    inputSchema: {
      type: "object",
      properties: { id: { type: "string" } },
      required: ["id"],
    },
  },
  {
    name: "open_revisions",
    description: "Open revision history for a graph node",
    inputSchema: {
      type: "object",
      properties: { id: { type: "string" } },
      required: ["id"],
    },
  },
  {
    name: "zoom_back",
    description: "Pop one graph zoom frame",
    inputSchema: { type: "object", properties: {} },
  },
  {
    name: "filter_graph",
    description: "Patch graph liveness/type/edge filters",
    inputSchema: {
      type: "object",
      properties: {
        liveness: { type: "array", items: { type: "string" } },
        types: { type: "array", items: { type: "string" } },
        edgeKinds: { type: "array", items: { type: "string" } },
        includeRetiredRelations: { type: "boolean" },
      },
    },
  },
  {
    name: "highlight_nodes",
    description: "Highlight nodes in the graph",
    inputSchema: {
      type: "object",
      properties: {
        ids: { type: "array", items: { type: "string" } },
        reason: { type: "string" },
      },
      required: ["ids"],
    },
  },
] as const;

export function embeddedAgentToolCatalog() {
  return [...CATALOG_TOOLS, ...EMBEDDED_AGENT_GRAPH_TOOLS];
}

export const embeddedAgentToolNames = new Set<string>(
  embeddedAgentToolCatalog().map((t) => t.name),
);