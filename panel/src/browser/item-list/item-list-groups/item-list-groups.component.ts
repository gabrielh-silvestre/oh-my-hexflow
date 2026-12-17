import { ChangeDetectionStrategy, Component, computed, input, output } from '@angular/core';
import { RouterLink } from '@angular/router';

import { FormattedTextComponent } from '../../formatted-text/formatted-text.component';
import type { ListSectionView } from '../../panel-types';

@Component({
  selector: 'app-item-list-groups',
  imports: [RouterLink, FormattedTextComponent],
  templateUrl: './item-list-groups.component.html',
  styleUrl: './item-list-groups.component.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ItemListGroupsComponent {
  readonly sections = input.required<readonly ListSectionView[]>();
  readonly toggleItem = output<string>();
  readonly toggleSection = output();

  protected readonly vm = computed(() => this.sections());
}
