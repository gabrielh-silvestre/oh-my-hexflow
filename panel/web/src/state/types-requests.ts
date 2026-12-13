export type ConfigReading = Record<string, never>;

export type AgentSummary = Record<string, never>;

export type PredictedImpact = Record<string, never>;

export type LooseningBranch =
  | "non-loosening"
  | "check-loosening"
  | "gate-loosening"
  | "gate-key-loosening"
  | "unclassifiable";

export type LooseningClassification = Record<string, never>;

export type ChangeRequestFilePreview = Record<string, never>;

export type ChangeRequestEvent = Record<string, never>;