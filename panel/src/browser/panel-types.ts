import type { CheckEvent, GuidelineKind } from '../contract/snapshot';

export type GroupKind = 'guidelines' | 'checks';

export interface InlineSegment {
  readonly kind: 'text' | 'code';
  readonly value: string;
}

export interface ListRowView {
  readonly group: GroupKind;
  readonly name: string;
  readonly shortName: string;
  readonly text: string;
  readonly isOpen: boolean;
  readonly isCurrent: boolean;
  readonly loose: boolean;
  readonly retired: boolean;
  readonly note: string | null;
}

export interface ListSectionView {
  readonly key: string;
  readonly title: string;
  readonly count: number;
  readonly collapsible: boolean;
  readonly isOpen: boolean;
  readonly chains: readonly (readonly ListRowView[])[];
}

export const GUIDELINE_KINDS: readonly { readonly key: GuidelineKind; readonly label: string }[] = [
  { key: 'business', label: 'Negócio' },
  { key: 'architecture', label: 'Arquitetura' },
];

export const CHECK_EVENTS: readonly { readonly key: CheckEvent; readonly label: string }[] = [
  { key: 'before-commit', label: 'Antes do commit' },
  { key: 'before-push', label: 'Antes do push' },
  { key: 'before-merge', label: 'Antes do merge' },
  { key: 'before-publishing-review-comments', label: 'Antes de publicar comentários' },
];
