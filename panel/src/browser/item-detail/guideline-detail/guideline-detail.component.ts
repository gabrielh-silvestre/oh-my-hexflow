import { ChangeDetectionStrategy, Component, computed, input, signal } from '@angular/core';

import type { Confirmation, GuidelineItem, Transposition } from '../../../contract/snapshot';
import { FormattedTextComponent } from '../../formatted-text/formatted-text.component';
import { itemSuffix } from '../../utils/item-suffix';

interface GuidelineDetailView {
  readonly kindClass: string;
  readonly kindLabel: string;
  readonly shortName: string;
  readonly text: string;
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
  imports: [FormattedTextComponent],
  templateUrl: './guideline-detail.component.html',
  styleUrl: './guideline-detail.component.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class GuidelineDetailComponent {
  readonly item = input.required<GuidelineItem>();
  private readonly explainOpenForName = signal<string | null>(null);

  protected readonly vm = computed<GuidelineDetailView>(() => {
    const d = this.item();
    return {
      kindClass: d.kind,
      kindLabel: d.kind === 'business' ? 'Negócio' : 'Arquitetura',
      shortName: itemSuffix('guidelines', d.name),
      text: d.text,
      confirmation: d.confirmation,
      transpositionLabel: TRANSPOSITION_LABELS[d.transposition],
      explainOpen: this.explainOpenForName() === d.name,
    };
  });

  protected toggleExplain(): void {
    const name = this.item().name;
    this.explainOpenForName.update((prev) => (prev === name ? null : name));
  }
}
