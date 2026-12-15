import type { ElementRef } from '@angular/core';
import { ChangeDetectionStrategy, Component, computed, inject, viewChild } from '@angular/core';
import { takeUntilDestroyed, toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, NavigationEnd, Router } from '@angular/router';
import { filter } from 'rxjs';

import type { CheckItem, GuidelineItem, SnapshotError } from '../../../contract/snapshot';
import { ItemDetailComponent } from '../../item-detail/item-detail.component';
import { ItemListComponent } from '../../item-list/item-list.component';
import type { GroupKind } from '../../panel-types';
import { SnapshotState } from '../../snapshot/snapshot-state';
import { itemSuffix } from '../../utils/item-suffix';

interface GroupPageView {
  readonly group: GroupKind;
  readonly guidelines: readonly GuidelineItem[];
  readonly checks: readonly CheckItem[];
  readonly currentName: string | null;
  readonly selectedGuideline: GuidelineItem | null;
  readonly selectedCheck: CheckItem | null;
  readonly inactiveFullName: string | null;
  readonly isDetailEmpty: boolean;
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
  host: {
    '(document:keydown.escape)': 'onEscape()',
  },
})
export class PanelGroupPageComponent {
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly state = inject(SnapshotState);

  private readonly listPane = viewChild<ElementRef<HTMLElement>>('listPane');
  private readonly detailPane = viewChild<ElementRef<HTMLElement>>('detailPane');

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
    const ready = hasSnapshot;

    let selectedGuideline: GuidelineItem | null = null;
    let selectedCheck: CheckItem | null = null;
    if (ready && suffix !== null) {
      if (group === 'checks') {
        selectedCheck = checks.find((item) => itemSuffix('checks', item.name) === suffix) ?? null;
      } else {
        selectedGuideline =
          guidelines.find((item) => itemSuffix('guidelines', item.name) === suffix) ?? null;
      }
    }

    const currentName = selectedGuideline?.name ?? selectedCheck?.name ?? null;
    const inactiveFullName =
      ready && suffix !== null && currentName === null ? `${group}.${suffix}` : null;
    const activeCount = group === 'checks' ? checks.length : guidelines.length;

    return {
      group,
      guidelines,
      checks,
      currentName,
      selectedGuideline,
      selectedCheck,
      inactiveFullName,
      isDetailEmpty: selectedGuideline === null && selectedCheck === null,
      loading,
      hasSnapshot,
      error,
      hasItem: suffix !== null && !(loading && !hasSnapshot),
      showNothingOpen: ready && suffix === null && activeCount > 0,
    };
  });

  constructor() {
    const initialGroup: GroupKind =
      this.route.snapshot.data['group'] === 'checks' ? 'checks' : 'guidelines';
    const initialSuffix = this.route.snapshot.paramMap.get('name');
    if (initialSuffix !== null) {
      this.state.lastRoute = { group: initialGroup, suffix: initialSuffix };
    }

    this.router.events
      .pipe(
        filter((event): event is NavigationEnd => event instanceof NavigationEnd),
        takeUntilDestroyed(),
      )
      .subscribe(() => {
        const group: GroupKind =
          this.route.snapshot.data['group'] === 'checks' ? 'checks' : 'guidelines';
        const suffix = this.route.snapshot.paramMap.get('name');
        const prev = this.state.lastRoute;
        this.state.lastRoute = { group, suffix };

        requestAnimationFrame(() => {
          if (suffix !== null) {
            this.detailPane()?.nativeElement.scrollTo(0, 0);
            this.detailPane()
              ?.nativeElement.querySelector<HTMLElement>('.title')
              ?.focus({ preventScroll: true });
            this.listPane()
              ?.nativeElement.querySelector<HTMLElement>('.item.is-current')
              ?.scrollIntoView({ block: 'nearest' });
          } else if (prev.suffix !== null && prev.group === group) {
            const targetHref = `/${group}/${prev.suffix}`;
            const link = this.listPane()?.nativeElement.querySelector<HTMLAnchorElement>(
              `a.item-name[href="${CSS.escape(targetHref)}"]`,
            );
            link?.scrollIntoView({ block: 'nearest' });
            link?.focus();
          }
        });
      });
  }

  protected retry(): void {
    this.state.load();
  }

  protected closeDetail(): void {
    void this.router.navigate(['/', this.vm().group]);
  }

  protected onEscape(): void {
    if (this.vm().hasItem) {
      this.closeDetail();
    }
  }
}
