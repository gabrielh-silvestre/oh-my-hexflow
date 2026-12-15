import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';
import { takeUntilDestroyed, toObservable, toSignal } from '@angular/core/rxjs-interop';
import { Title } from '@angular/platform-browser';
import { ActivatedRoute } from '@angular/router';

import type { CheckItem, GuidelineItem, SnapshotError } from '../contract/snapshot';
import { ItemDetailComponent } from './item-detail.component';
import { ItemListComponent } from './item-list.component';
import type { GroupKind } from './panel-types';
import { itemSuffix } from './panel-types';
import { SnapshotState } from './snapshot-state';

interface GroupPageView {
  readonly group: GroupKind;
  readonly guidelines: readonly GuidelineItem[];
  readonly checks: readonly CheckItem[];
  readonly currentName: string | null;
  readonly loading: boolean;
  readonly hasSnapshot: boolean;
  readonly error: SnapshotError | null;
  readonly hasItem: boolean;
  readonly showNothingOpen: boolean;
}

@Component({
  selector: 'app-panel-group-page',
  imports: [ItemListComponent, ItemDetailComponent],
  templateUrl: './panel-group-page.component.html',
  styleUrl: './panel-group-page.component.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class PanelGroupPageComponent {
  private readonly route = inject(ActivatedRoute);
  private readonly title = inject(Title);
  private readonly state = inject(SnapshotState);

  private readonly routeData = toSignal(this.route.data);
  private readonly routeParams = toSignal(this.route.paramMap);

  protected readonly vm = computed<GroupPageView>(() => {
    const group: GroupKind = this.routeData()?.['group'] === 'checks' ? 'checks' : 'guidelines';
    const suffix = this.routeParams()?.get('name') ?? null;
    const snap = this.state.snapshot();
    const hasSnapshot = snap !== null;
    const guidelines = snap?.guidelines ?? [];
    const checks = snap?.checks ?? [];
    const loading = this.state.loading();
    const error = this.state.error();

    let currentName: string | null = null;
    if (suffix !== null) {
      const items = group === 'checks' ? checks : guidelines;
      currentName = items.find((item) => itemSuffix(group, item.name) === suffix)?.name ?? null;
    }

    const activeCount = group === 'checks' ? checks.length : guidelines.length;

    return {
      group,
      guidelines,
      checks,
      currentName,
      loading,
      hasSnapshot,
      error,
      hasItem: suffix !== null && !(loading && !hasSnapshot),
      showNothingOpen: hasSnapshot && error === null && activeCount > 0,
    };
  });

  private readonly pageTitle = computed(() => {
    const view = this.vm();
    const groupTitle = view.group === 'checks' ? 'Checks' : 'Diretivas';
    const label = view.currentName ?? groupTitle;
    return `${label} · omhl-panel`;
  });

  constructor() {
    toObservable(this.pageTitle)
      .pipe(takeUntilDestroyed())
      .subscribe((nextTitle) => {
        this.title.setTitle(nextTitle);
      });
  }

  protected retry(): void {
    this.state.load();
  }
}
