export type DbStatus =
  | "ok"
  | "db-missing"
  | "db-unsupported-version"
  | "tenant-missing"
  | "db-unreadable-wal"
  | "db-busy";

export type PanelFilter = {
  type: "all" | "check" | "guideline" | "native" | "workflow";
  origin: "all" | "file" | "db-only" | "file-only";
  alignment: "all" | "aligned" | "misaligned";
  search: string;
  blockingOnly: boolean;
  event: string | null;
  guidelineKind: "business" | "architecture" | null;
};

export type PanelState = {
  version: number;
  lastActor: "ui" | "embedded-agent" | "mcp" | "test" | null;
  updatedAt: string;
  tenant: string;
  activeView: "config" | "timeline";
  selectedId: string | null;
  highlightedIds: string[];
  highlightReason: string | null;
  filter: PanelFilter;
  activeTimeline: { id: string; data: unknown } | null;
};

export type ValueShape = {
  data: Record<string, unknown>;
  after: string[];
} | null;

export type Item = {
  id: string;
  type: "check" | "guideline" | "native" | "workflow";
  origin: "file" | "db-only" | "file-only";
  alignment:
    | "aligned"
    | "not-loaded"
    | "deleted-in-file"
    | "invalid-file"
    | "skipped-retired"
    | "provenance-unavailable"
    | "file-only"
    | "db-only";
  historyAvailable: boolean;
  fileValue: ValueShape;
  dbValue: ValueShape;
  fileError?: { code: string; message: string };
  provenanceUnavailable?: {
    refusalCode: string;
    message: string;
    issues: Array<{ path: string; code: string; message: string }>;
  };
  workflowStatus?: { status: "ok" | "missing" | "invalid"; error?: string };
};

export type Counts = {
  total: number;
  aligned: number;
  misaligned: number;
  provenanceUnavailable: number;
};

export type GlobalRefusal = {
  refusalCode: string;
  message: string;
  issues: Array<{ path: string; code: string; message: string }>;
};

export type PanelConfig = {
  items: Item[];
  counts: Counts;
  globalRefusal?: GlobalRefusal;
};

export type TimelineEntry = {
  seq: number;
  kind: "creation" | "revision" | "retirement";
  at: string;
  author: { agent: string; model: string | null; client: string };
  data: Record<string, unknown> | null;
  lastData?: Record<string, unknown>;
  diff: Array<{
    path: string;
    op: "add" | "remove" | "replace";
    before: unknown;
    after: unknown;
  }>;
};

export type AfterChange = {
  seq: number;
  at: string;
  author: { agent: string; model: string | null; client: string };
  kind: "added" | "retired";
  to: string;
};

export const DEFAULT_FILTER: PanelFilter = {
  type: "all",
  origin: "all",
  alignment: "all",
  search: "",
  blockingOnly: false,
  event: null,
  guidelineKind: null,
};

export type {
  GraphNode,
  GraphEdge,
  VerificationMark,
  GraphProjection,
  CitationIndex,
  GraphFilter,
  ZoomFrame,
  TrailData,
  RetroSuggestion,
  OccurredImpactEntry,
  Liveness,
  RecordType,
  EdgeKind,
  ColorState,
} from "./types-graph.ts";

export type {
  ConfigReading,
  AgentSummary,
  PredictedImpact,
  LooseningBranch,
  LooseningClassification,
  ChangeRequestFilePreview,
  ChangeRequestEvent,
} from "./types-requests.ts";