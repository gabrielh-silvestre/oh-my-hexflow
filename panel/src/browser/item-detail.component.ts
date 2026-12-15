import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';

import type { GroupKind } from './panel-types';

interface ItemDetailView {
  readonly visible: boolean;
  readonly title: string;
  readonly body: string;
}

@Component({
  selector: 'app-item-detail',
  templateUrl: './item-detail.component.html',
  styleUrl: './item-detail.component.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ItemDetailComponent {
  readonly group = input.required<GroupKind>();
  readonly showNothingOpen = input.required<boolean>();

  protected readonly vm = computed<ItemDetailView>(() => {
    const isChecks = this.group() === 'checks';
    return {
      visible: this.showNothingOpen(),
      title: isChecks ? 'Escolha um check' : 'Escolha uma diretiva',
      body: isChecks
        ? 'A instrução, o comando e as condições aparecem aqui.'
        : 'O texto completo e a confirmação aparecem aqui.',
    };
  });
}
