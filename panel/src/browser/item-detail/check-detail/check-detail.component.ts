import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';
import { RouterLink } from '@angular/router';

import type { CheckEvent, CheckItem } from '../../../contract/snapshot';
import { FormattedTextComponent } from '../../formatted-text/formatted-text.component';
import { itemSuffix } from '../../utils/item-suffix';

interface CheckDepView {
  readonly name: string;
  readonly shortName: string;
  readonly inPanel: boolean;
}

interface CheckDetailView {
  readonly eventClass: string;
  readonly eventLabel: string;
  readonly shortName: string;
  readonly how: string;
  readonly command: string | null;
  readonly blockingLabel: string;
  readonly timeoutLabel: string | null;
  readonly deps: readonly CheckDepView[];
}

const EVENT_LABELS: Record<CheckEvent, string> = {
  'before-commit': 'Antes do commit',
  'before-push': 'Antes do push',
  'before-merge': 'Antes do merge',
  'before-publishing-review-comments': 'Antes de publicar comentários',
};

@Component({
  selector: 'app-check-detail',
  imports: [RouterLink, FormattedTextComponent],
  templateUrl: './check-detail.component.html',
  styleUrl: './check-detail.component.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class CheckDetailComponent {
  readonly item = input.required<CheckItem>();

  protected readonly vm = computed<CheckDetailView>(() => {
    const d = this.item();
    return {
      eventClass: d.event,
      eventLabel: EVENT_LABELS[d.event],
      shortName: itemSuffix('checks', d.name),
      how: d.how,
      command: d.run !== null && d.run.length > 0 ? d.run.join(' ') : null,
      blockingLabel: d.blocking ? 'Sim' : 'Não',
      timeoutLabel: d.timeoutSecs !== null ? `${String(d.timeoutSecs)} segundos` : null,
      deps: d.after.map((dep) => ({
        name: dep.name,
        shortName: itemSuffix('checks', dep.name),
        inPanel: dep.inPanel,
      })),
    };
  });
}
