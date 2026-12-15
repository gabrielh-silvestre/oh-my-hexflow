import type { GroupKind } from '../panel-types';

export function itemSuffix(group: GroupKind, fullName: string): string {
  const prefix = `${group}.`;
  return fullName.startsWith(prefix) ? fullName.slice(prefix.length) : fullName;
}
