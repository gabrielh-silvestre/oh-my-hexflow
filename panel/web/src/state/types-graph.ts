export type RecordType =
  | "work-item"
  | "premise"
  | "decision"
  | "gap"
  | "divergence"
  | "pull-request"
  | "harness-adjustment"
  | "guideline"
  | "check"
  | "native"
  | "workflow";

export type Liveness = "live" | "closed" | "abandoned" | "retired";

export type ColorState = "warn" | "bad" | "info";

export type GraphNode = {
  id: string;
  type: RecordType;
  workItem: string | null;
  liveness: Liveness;
  revisionCount: number | null;
  createdAt: string | null;
  updatedAt: string | null;
  lastVerification?: VerificationMark[];
  dimmed?: boolean;
  colorState: ColorState;
  title?: string;
  lastActivitySeq?: number;
};

export type EdgeKind = "field" | "relation" | "citation";

export type GraphEdge = {
  from: string;
  to: string;
  kind: EdgeKind;
  label: string;
  retired: boolean;
};

export type VerificationMark = {
  check: string;
  workItem: string;
  outcome: "passed" | "failed";
  at: string;
};

export type GraphFilter = {
  liveness: Liveness[];
  types: RecordType[];
  edgeKinds: EdgeKind[];
  period: { from: string; to: string } | null;
  includeRetiredRelations: boolean;
};

export type GraphProjection = {
  nodes: GraphNode[];
  edges: GraphEdge[];
  verificationMarks: VerificationMark[];
  defaultFilter: GraphFilter;
};

export type CitationIndex = {
  edges: GraphEdge[];
  cacheKey: { tenant: string; maxSeq: number; configIdSetHash: string } | null;
};

export type ZoomFrame = { kind: "trail" | "revisions"; id: string };

export type RetroSuggestion = {
  group: string;
  kind: "guideline" | "check" | "recurring-premise";
  text: string;
  source: "report-recurrences" | "embedded-agent";
};

export type TrailData = {
  workItem: GraphNode;
  span: { from: string; to: string };
  counts: Partial<Record<RecordType, number>>;
  retro: {
    divergences: Array<{ kind: string; resolution: string; ids: string[] }>;
    amendments: {
      approved: Array<{ divergence: string; name: string }>;
      pending: unknown[];
    };
    noCriterion: Array<{ gap: string; answeredBy: string }>;
    openGaps: string[];
  };
  suggestions: RetroSuggestion[];
  chronological: Array<{
    seq: number;
    at: string;
    id: string;
    type: RecordType;
    event: "created" | "revised";
  }>;
  verifications: VerificationMark[];
};

export type OccurredImpactEntry = {
  afterSeq: number;
  items: Array<{ id: string; type: RecordType; via: string }>;
};