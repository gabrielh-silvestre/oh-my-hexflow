import type { GuidelineKind } from '../../contract/snapshot';
import { GUIDELINE_KINDS } from '../panel-types';

export function guidelineKindLabel(kind: GuidelineKind): string {
  return GUIDELINE_KINDS.find((entry) => entry.key === kind)?.label ?? kind;
}
