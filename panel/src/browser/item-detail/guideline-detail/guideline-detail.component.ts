import { ChangeDetectionStrategy, Component, computed, input, signal } from '@angular/core';

import type {
  Confirmation,
  GuidelineItem,
  RetiredGuidelineItem,
  Retirement,
  Successor,
  Transposition,
} from '../../../contract/snapshot';
import { FormattedTextComponent } from '../../formatted-text/formatted-text.component';
import type { GroupKind } from '../../panel-types';
import { formatDay } from '../../utils/format-day';
import { guidelineKindLabel } from '../../utils/guideline-kind-label';
import { itemSuffix } from '../../utils/item-suffix';
import type { SuccessorView } from './guideline-successors/guideline-successors.component';
import { GuidelineSuccessorsComponent } from './guideline-successors/guideline-successors.component';

interface RetirementView {
  readonly dateLabel: string;
  readonly reason: string;
  readonly interrupted: boolean;
  readonly statement: string | null;
  readonly successors: readonly SuccessorView[];
}

interface GuidelineDetailView {
  readonly kindClass: string;
  readonly kindLabel: string;
  readonly shortName: string;
  readonly text: string;
  readonly retirement: RetirementView | null;
  readonly confirmation: Confirmation | null;
  readonly transpositionLabel: string;
  readonly explainOpen: boolean;
}

const TRANSPOSITION_LABELS: Record<Transposition, string> = {
  'not-transposed': 'Não transposta',
  'partially-transposed': 'Parcialmente transposta',
  transposed: 'Transposta',
};

@Component({
  selector: 'app-guideline-detail',
  imports: [FormattedTextComponent, GuidelineSuccessorsComponent],
  templateUrl: './guideline-detail.component.html',
  styleUrl: './guideline-detail.component.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class GuidelineDetailComponent {
  readonly item = input.required<GuidelineItem | RetiredGuidelineItem>();
  private readonly explainOpenForName = signal<string | null>(null);

  protected readonly vm = computed<GuidelineDetailView>(() => {
    const d = this.item();
    return {
      kindClass: d.kind,
      kindLabel: guidelineKindLabel(d.kind),
      shortName: itemSuffix('guidelines', d.name),
      text: d.text,
      retirement: 'retirement' in d ? this.buildRetirement(d.retirement) : null,
      confirmation: d.confirmation,
      transpositionLabel: TRANSPOSITION_LABELS[d.transposition],
      explainOpen: this.explainOpenForName() === d.name,
    };
  });

  protected toggleExplain(): void {
    const name = this.item().name;
    this.explainOpenForName.update((prev) => (prev === name ? null : name));
  }

  private buildRetirement(retirement: Retirement): RetirementView {
    const { reason, successors } = retirement;
    const allRetired = successors.length > 0 && successors.every((item) => item.retired);
    let statement: string | null = null;
    if (allRetired) {
      statement = 'O que ficou no lugar também foi aposentado.';
    } else if (successors.length === 0) {
      statement =
        reason === null ? 'O banco não registra se algo ficou no lugar.' : 'Nada ficou no lugar.';
    }
    return {
      dateLabel: `Aposentada em ${formatDay(retirement.at)}`,
      reason: reason ?? 'O banco não tem o motivo desta aposentadoria.',
      interrupted: allRetired || (successors.length === 0 && reason !== null),
      statement,
      successors: successors.map((item) => this.buildSuccessor(item)),
    };
  }

  private buildSuccessor(successor: Successor): SuccessorView {
    const group: GroupKind = successor.name.startsWith('checks.') ? 'checks' : 'guidelines';
    const shortName = itemSuffix(group, successor.name);
    let note: string | null = null;
    if (successor.retired) {
      note = group === 'checks' ? '(aposentado)' : '(aposentada)';
    } else if (!successor.inPanel) {
      note = '(fora do painel)';
    }
    return {
      name: successor.name,
      typeLabel: group === 'checks' ? 'Check' : 'Diretiva',
      shortName,
      link: successor.inPanel ? ['/', group, shortName] : null,
      note,
    };
  }
}
