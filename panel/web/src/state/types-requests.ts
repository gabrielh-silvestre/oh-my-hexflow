import type { Item, TimelineEntry } from "./types.ts";
import type { GraphEdge } from "./types-graph.ts";

export type ConfigReadingFacts = {
  blocking?: boolean;
  event?: string | null;
  timeoutSecs?: number | null;
  after?: string[];
};

export type ConfigReading = {
  kindLabel: string;
  description: string;
  facts?: ConfigReadingFacts;
  nativeReason?: string;
};

export type ConfigItem = Item & {
  reading: ConfigReading;
  links: GraphEdge[];
};

export type AgentSummary = {
  id: string;
  sourceVersion: string;
  text: string;
  generatedAt: string;
};

export type ImpactEffectScope = "rule-count" | "defined-effect" | "undetermined";

export type ImpactEffect = {
  scope: ImpactEffectScope;
  path: string;
  rule?: string;
  ids?: string[];
  count?: number;
  detail?: string;
};

export type PredictedImpact = {
  effects: ImpactEffect[];
  openWorkItems: "undetermined";
};

export type LooseningBranch =
  | "non-loosening"
  | "check-loosening"
  | "gate-loosening"
  | "gate-key-loosening"
  | "unclassifiable";

export type LooseningConfirmationKind = "check-id" | "gate-key";

export type LooseningClassification = {
  branch: LooseningBranch;
  runEnabled: boolean;
  requiresOwnerOverride: boolean;
  confirmationKind?: LooseningConfirmationKind;
  expectedConfirmation?: string;
  affectedIds?: string[];
  note?: string;
};

export type ChangeRequestFilePreview = {
  file: string;
  baseHash: string;
  diff: TimelineEntry["diff"];
  newHash: string;
  newContent: string;
};

export type ChangeRequestEventKind =
  | "created"
  | "applying"
  | "applied"
  | "discarded"
  | "failed";

export type ChangeRequestRecoveryMatch = "base" | "new" | "neither";

export type ChangeRequestEvent = {
  id: string;
  seq: number;
  at: string;
  event: ChangeRequestEventKind;
  actor: string;
  targetId?: string;
  files?: ChangeRequestFilePreview[];
  impact?: PredictedImpact;
  loosening?: LooseningClassification;
  errorCode?: string;
  loadOutput?: string;
  recoveryHashes?: Array<{ file: string; match: ChangeRequestRecoveryMatch }>;
};