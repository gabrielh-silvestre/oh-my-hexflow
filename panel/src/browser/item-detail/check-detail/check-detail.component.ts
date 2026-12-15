import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';
import { RouterLink } from '@angular/router';

import type { CheckItem } from '../../../contract/snapshot';
import { FormattedTextComponent } from '../../formatted-text/formatted-text.component';
import { CHECK_EVENTS } from '../../panel-types';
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

const SAFE_SHELL_ARG = /^[A-Za-z0-9_./:=,@%+-]+$/;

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
    const eventLabel = CHECK_EVENTS.find((entry) => entry.key === d.event)?.label ?? d.event;
    return {
      eventClass: d.event,
      eventLabel,
      shortName: itemSuffix('checks', d.name),
      how: d.how,
      command: d.run !== null && d.run.length > 0 ? this.formatCommand(d.run) : null,
      blockingLabel: d.blocking ? 'Sim' : 'Não',
      timeoutLabel: d.timeoutSecs !== null ? `${String(d.timeoutSecs)} segundos` : null,
      deps: d.after.map((dep) => ({
        name: dep.name,
        shortName: itemSuffix('checks', dep.name),
        inPanel: dep.inPanel,
      })),
    };
  });

  private formatCommand(args: readonly string[]): string {
    return args
      .map((arg) => (SAFE_SHELL_ARG.test(arg) ? arg : `'${arg.replaceAll("'", "'\\''")}'`))
      .join(' ');
  }
}
