import { ChangeDetectionStrategy, Component, computed, input, output } from '@angular/core';

import type { CheckItem, GuidelineItem, RetiredGuidelineItem } from '../../contract/snapshot';
import type { GroupKind } from '../panel-types';
import { CheckDetailComponent } from './check-detail/check-detail.component';
import { GuidelineDetailComponent } from './guideline-detail/guideline-detail.component';

interface ItemDetailView {
  readonly guideline: GuidelineItem | RetiredGuidelineItem | null;
  readonly check: CheckItem | null;
  readonly inactiveFullName: string | null;
  readonly inactiveReason: string;
  readonly backLabel: string;
  readonly showNothingOpen: boolean;
  readonly emptyTitle: string;
  readonly emptyBody: string;
}

@Component({
  selector: 'app-item-detail',
  imports: [GuidelineDetailComponent, CheckDetailComponent],
  templateUrl: './item-detail.component.html',
  styleUrl: './item-detail.component.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ItemDetailComponent {
  readonly group = input.required<GroupKind>();
  readonly guideline = input<GuidelineItem | RetiredGuidelineItem | null>(null);
  readonly check = input<CheckItem | null>(null);
  readonly inactiveFullName = input<string | null>(null);
  readonly showNothingOpen = input.required<boolean>();
  readonly closeDetail = output();

  protected readonly vm = computed<ItemDetailView>(() => {
    const isChecks = this.group() === 'checks';
    return {
      guideline: this.guideline(),
      check: this.check(),
      inactiveFullName: this.inactiveFullName(),
      inactiveReason: isChecks ? 'não existe no banco ou foi aposentado.' : 'não existe no banco.',
      backLabel: isChecks ? 'Ver todos os checks' : 'Ver todas as diretivas',
      showNothingOpen: this.showNothingOpen(),
      emptyTitle: isChecks ? 'Escolha um check' : 'Escolha uma diretiva',
      emptyBody: isChecks
        ? 'A instrução, o comando e as condições aparecem aqui.'
        : 'O texto completo e a confirmação aparecem aqui.',
    };
  });
}
