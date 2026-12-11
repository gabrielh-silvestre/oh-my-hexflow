export const CATALOG_TOOLS = [
  {
    name: "list_items",
    description: "List items with optional filters",
    inputSchema: {
      type: "object",
      properties: {
        type: { enum: ["all", "check", "guideline", "native", "workflow"] },
        origin: { enum: ["all", "file", "db-only", "file-only"] },
        alignment: { enum: ["all", "aligned", "misaligned"] },
        search: { type: "string" },
        blockingOnly: { type: "boolean" },
        event: { type: ["string", "null"] },
        guidelineKind: { enum: ["business", "architecture", null] },
      },
    },
  },
  {
    name: "filter_items",
    description: "Patch filters and list items",
    inputSchema: {
      type: "object",
      properties: {
        type: { enum: ["all", "check", "guideline", "native", "workflow"] },
        origin: { enum: ["all", "file", "db-only", "file-only"] },
        alignment: { enum: ["all", "aligned", "misaligned"] },
        search: { type: "string" },
        blockingOnly: { type: "boolean" },
        event: { type: ["string", "null"] },
        guidelineKind: { enum: ["business", "architecture", null] },
        reset: { type: "boolean" },
      },
    },
  },
  {
    name: "open_item",
    description: "Open item detail",
    inputSchema: {
      type: "object",
      properties: { id: { type: "string" } },
      required: ["id"],
    },
  },
  {
    name: "list_misaligned",
    description: "List misaligned items",
    inputSchema: { type: "object", properties: {} },
  },
  {
    name: "open_timeline",
    description: "Open item timeline",
    inputSchema: {
      type: "object",
      properties: { id: { type: "string" } },
      required: ["id"],
    },
  },
  {
    name: "highlight_items",
    description: "Highlight items in the UI",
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