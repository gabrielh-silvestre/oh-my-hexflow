import type { ElementRef } from '@angular/core';
import { ChangeDetectionStrategy, Component, computed, inject, viewChild } from '@angular/core';
import { takeUntilDestroyed, toObservable, toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, NavigationEnd, Router } from '@angular/router';
import { distinctUntilChanged, filter } from 'rxjs';

import type {
  CheckItem,
  GuidelineItem,
  RetiredGuidelineItem,
  SnapshotError,
} from '../../../contract/snapshot';
import { ItemDetailComponent } from '../../item-detail/item-detail.component';
import { ItemListComponent } from '../../item-list/item-list.component';
import type { GroupKind } from '../../panel-types';
import { SnapshotState } from '../../snapshot/snapshot-state';
import { itemSuffix } from '../../utils/item-suffix';

interface GroupPageView {
  readonly group: GroupKind;
  readonly guidelines: readonly GuidelineItem[];
  readonly retiredGuidelines: readonly RetiredGuidelineItem[];
  readonly checks: readonly CheckItem[];
  readonly currentName: string | null;
  readonly selectedGuideline: GuidelineItem | RetiredGuidelineItem | null;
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

  private readonly focusTarget = computed<string | null>(() => {
    const view = this.vm();
    if (!view.hasSnapshot) {
      return null;
    }
    const suffix = this.routeParams()?.get('name') ?? null;
    return suffix === null ? null : `${view.group}/${suffix}`;
  });

  protected readonly vm = computed<GroupPageView>(() => {
    const group: GroupKind = this.routeData()?.['group'] === 'checks' ? 'checks' : 'guidelines';
    const suffix = this.routeParams()?.get('name') ?? null;
    const snap = this.state.snapshot();
    const hasSnapshot = snap !== null;
    const guidelines = snap?.guidelines ?? [];
    const retiredGuidelines = snap?.retiredGuidelines ?? [];
    const checks = snap?.checks ?? [];
    const loading = this.state.loading();
    const error = this.state.error();

    let selectedGuideline: GuidelineItem | RetiredGuidelineItem | null = null;
    let selectedCheck: CheckItem | null = null;
    if (hasSnapshot && suffix !== null) {
      if (group === 'checks') {
        selectedCheck = checks.find((item) => itemSuffix('checks', item.name) === suffix) ?? null;
      } else {
        selectedGuideline =
          [...guidelines, ...retiredGuidelines].find(
            (item) => itemSuffix('guidelines', item.name) === suffix,
          ) ?? null;
      }
    }

    const currentName = selectedGuideline?.name ?? selectedCheck?.name ?? null;
    const inactiveFullName =
      hasSnapshot && suffix !== null && currentName === null ? `${group}.${suffix}` : null;
    const itemCount =
      group === 'checks' ? checks.length : guidelines.length + retiredGuidelines.length;

    return {
      group,
      guidelines,
      retiredGuidelines,
      checks,
      currentName,
      selectedGuideline,
      selectedCheck,
      inactiveFullName,
      isDetailEmpty: selectedGuideline === null && selectedCheck === null,
      loading,
      hasSnapshot,
      error,
      hasItem: hasSnapshot && suffix !== null,
      showNothingOpen: hasSnapshot && suffix === null && itemCount > 0,
    };
  });

  constructor() {
    const initialGroup: GroupKind =
      this.route.snapshot.data['group'] === 'checks' ? 'checks' : 'guidelines';
    const initialSuffix = this.route.snapshot.paramMap.get('name');
    if (initialSuffix !== null) {
      this.state.lastRoute = { group: initialGroup, suffix: initialSuffix };
    }

    // Focus the detail title once the snapshot and detail heading are rendered; refresh leaves focus untouched.
    toObservable(this.focusTarget)
      .pipe(distinctUntilChanged(), takeUntilDestroyed())
      .subscribe((target) => {
        if (target === null) {
          return;
        }
        const { currentName, retiredGuidelines } = this.vm();
        if (retiredGuidelines.some((item) => item.name === currentName)) {
          this.state.retiredGroupOpen.set(true);
        }
        requestAnimationFrame(() => {
          this.detailPane()?.nativeElement.scrollTo(0, 0);
          this.detailPane()
            ?.nativeElement.querySelector<HTMLElement>('.title')
            ?.focus({ preventScroll: true });
          this.listPane()
            ?.nativeElement.querySelector<HTMLElement>('.item.is-current')
            ?.scrollIntoView({ block: 'nearest' });
        });
      });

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

        if (suffix === null && prev.suffix !== null && prev.group === group) {
          const targetHref = `/${group}/${prev.suffix}`;
          requestAnimationFrame(() => {
            const list = this.listPane()?.nativeElement;
            // An item of the collapsed group has no link; its group button takes the focus.
            const target =
              list?.querySelector<HTMLElement>(`a.item-name[href="${CSS.escape(targetHref)}"]`) ??
              list?.querySelector<HTMLElement>('.group-toggle');
            target?.scrollIntoView({ block: 'nearest' });
            target?.focus();
          });
        }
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
