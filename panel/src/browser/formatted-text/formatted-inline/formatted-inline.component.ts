import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';

import type { InlineSegment } from '../../panel-types';

@Component({
  selector: 'app-formatted-inline',
  templateUrl: './formatted-inline.component.html',
  styleUrl: './formatted-inline.component.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class FormattedInlineComponent {
  readonly segments = input.required<readonly InlineSegment[]>();
  protected readonly vm = computed(() => this.segments());
}
