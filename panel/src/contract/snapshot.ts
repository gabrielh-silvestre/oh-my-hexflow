export type GuidelineKind = 'business' | 'architecture';

export type Transposition = 'not-transposed' | 'partially-transposed' | 'transposed';

export type CheckEvent =
  'before-commit' | 'before-push' | 'before-merge' | 'before-publishing-review-comments';

export interface Confirmation {
  question: string;
  answer: string;
}

export interface CheckDependency {
  name: string;
  inPanel: boolean;
}

export interface GuidelineItem {
  name: string;
  text: string;
  kind: GuidelineKind;
  transposition: Transposition;
  confirmation: Confirmation | null;
}

export interface Successor {
  name: string;
  retired: boolean;
  inPanel: boolean;
}

export interface Retirement {
  reason: string | null;
  at: string;
  successors: Successor[];
}

export interface RetiredGuidelineItem extends GuidelineItem {
  retirement: Retirement;
}

export interface CheckItem {
  name: string;
  how: string;
  event: CheckEvent;
  blocking: boolean;
  run: string[] | null;
  timeoutSecs: number | null;
  after: CheckDependency[];
}

export interface Snapshot {
  tenant: string;
  readAt: string;
  guidelines: GuidelineItem[];
  retiredGuidelines: RetiredGuidelineItem[];
  checks: CheckItem[];
}

export interface SnapshotError {
  code: string;
  message: string;
}
