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
  readonly afterNote: string | null;
}

export interface ListSectionView {
  readonly key: string;
  readonly title: string;
  readonly count: number;
  readonly chains: readonly (readonly ListRowView[])[];
}

export function itemSuffix(group: GroupKind, fullName: string): string {
  const prefix = `${group}.`;
  return fullName.startsWith(prefix) ? fullName.slice(prefix.length) : fullName;
}
