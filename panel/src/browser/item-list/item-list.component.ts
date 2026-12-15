import { ChangeDetectionStrategy, Component, computed, inject, input, output } from '@angular/core';

import type { CheckItem, GuidelineItem, SnapshotError } from '../../contract/snapshot';
import type { GroupKind, ListRowView, ListSectionView } from '../panel-types';
import { CHECK_EVENTS, GUIDELINE_KINDS } from '../panel-types';
import { SnapshotState } from '../snapshot/snapshot-state';
import { itemSuffix } from '../utils/item-suffix';
import { ItemListGroupsComponent } from './item-list-groups/item-list-groups.component';
import type { ListStatusView } from './item-list-status/item-list-status.component';
import { ItemListStatusComponent } from './item-list-status/item-list-status.component';

interface ItemListView {
  readonly groupTitle: string;
  readonly showToggleAll: boolean;
  readonly toggleLabel: string;
  readonly status: ListStatusView | null;
  readonly sections: readonly ListSectionView[];
  readonly showNativeNote: boolean;
}

const LIST_FORMATTER = new Intl.ListFormat('pt-BR');

@Component({
  selector: 'app-item-list',
  imports: [ItemListGroupsComponent, ItemListStatusComponent],
  templateUrl: './item-list.component.html',
  styleUrl: './item-list.component.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ItemListComponent {
  private readonly state = inject(SnapshotState);

  readonly group = input.required<GroupKind>();
  readonly guidelines = input.required<readonly GuidelineItem[]>();
  readonly checks = input.required<readonly CheckItem[]>();
  readonly currentName = input<string | null>(null);
  readonly loading = input<boolean>(false);
  readonly hasSnapshot = input<boolean>(false);
  readonly error = input<SnapshotError | null>(null);
  readonly retry = output();

  private readonly activeNames = computed<readonly string[]>(() =>
    this.group() === 'checks'
      ? this.checks().map((item) => item.name)
      : this.guidelines().map((item) => item.name),
  );

  protected readonly vm = computed<ItemListView>(() => {
    const group = this.group();
    const isInitialLoading = this.loading() && !this.hasSnapshot();
    const err = this.error();
    const names = this.activeNames();
    const opened = this.state.expanded();
    const allOpen = names.length > 0 && names.every((name) => opened.has(name));

    const sections =
      group === 'checks'
        ? this.buildCheckSections(this.checks(), opened, this.currentName())
        : this.buildGuidelineSections(this.guidelines(), opened, this.currentName());

    let status: ListStatusView | null = null;
    if (isInitialLoading) {
      status = { kind: 'loading', errorMessage: '', emptyTitle: '', emptyBody: '' };
    } else if (err !== null && !this.hasSnapshot()) {
      status = { kind: 'error', errorMessage: err.message, emptyTitle: '', emptyBody: '' };
    } else if (sections.length === 0) {
      status = {
        kind: 'empty',
        errorMessage: '',
        emptyTitle: group === 'checks' ? 'Nenhum check gravado' : 'Nenhuma diretiva gravada',
        emptyBody:
          group === 'checks'
            ? 'Grave o primeiro pelo Claude Code e depois atualize o painel.'
            : 'Grave a primeira pelo Claude Code e depois atualize o painel.',
      };
    }

    return {
      groupTitle: group === 'checks' ? 'Checks' : 'Diretivas',
      showToggleAll: status === null && names.length > 0,
      toggleLabel: allOpen ? 'Recolher todas' : 'Expandir todas',
      status,
      sections,
      showNativeNote:
        group === 'checks' && !isInitialLoading && !(err !== null && !this.hasSnapshot()),
    };
  });

  protected toggleItem(name: string): void {
    this.state.toggleExpanded(name);
  }

  protected toggleAll(): void {
    const names = this.activeNames();
    const opened = this.state.expanded();
    const shouldClose = names.length > 0 && names.every((name) => opened.has(name));
    this.state.setExpandedAll(names, !shouldClose);
  }

  private splitCheckChains(items: readonly CheckItem[]): readonly (readonly CheckItem[])[] {
    const chains: CheckItem[][] = [];
    for (const item of items) {
      const currentChain = chains.at(-1);
      const previous = currentChain?.at(-1);
      if (
        currentChain !== undefined &&
        previous !== undefined &&
        item.after.some((dep) => dep.name === previous.name)
      ) {
        currentChain.push(item);
      } else {
        chains.push([item]);
      }
    }
    return chains;
  }

  private formatAfterNote(item: CheckItem, aboveName: string | undefined): string | null {
    const others = item.after
      .filter((dep) => dep.name !== aboveName)
      .map((dep) => itemSuffix('checks', dep.name));
    if (others.length === 0) {
      return null;
    }
    const connector = others.length < item.after.length ? 'também ' : '';
    return `Depois ${connector}de ${LIST_FORMATTER.format(others)}`;
  }

  private buildGuidelineSections(
    items: readonly GuidelineItem[],
    opened: ReadonlySet<string>,
    current: string | null,
  ): readonly ListSectionView[] {
    return GUIDELINE_KINDS.map((sec) => {
      const filtered = items.filter((item) => item.kind === sec.key);
      const rows: ListRowView[] = filtered.map((item) => ({
        group: 'guidelines',
        name: item.name,
        shortName: itemSuffix('guidelines', item.name),
        text: item.text,
        isOpen: opened.has(item.name),
        isCurrent: item.name === current,
        loose: false,
        afterNote: null,
      }));
      return {
        key: sec.key,
        title: sec.label,
        count: filtered.length,
        chains: [rows],
      };
    }).filter((sec) => sec.count > 0);
  }

  private buildCheckSections(
    items: readonly CheckItem[],
    opened: ReadonlySet<string>,
    current: string | null,
  ): readonly ListSectionView[] {
    return CHECK_EVENTS.map((sec) => {
      const filtered = items.filter((item) => item.event === sec.key);
      const chains = this.splitCheckChains(filtered).map((chainItems) => {
        const loose = chainItems.length === 1;
        return chainItems.map((item, index): ListRowView => ({
          group: 'checks',
          name: item.name,
          shortName: itemSuffix('checks', item.name),
          text: item.how,
          isOpen: opened.has(item.name),
          isCurrent: item.name === current,
          loose,
          afterNote: this.formatAfterNote(
            item,
            index > 0 ? chainItems[index - 1]?.name : undefined,
          ),
        }));
      });
      return {
        key: sec.key,
        title: sec.label,
        count: filtered.length,
        chains,
      };
    }).filter((sec) => sec.count > 0);
  }
}
