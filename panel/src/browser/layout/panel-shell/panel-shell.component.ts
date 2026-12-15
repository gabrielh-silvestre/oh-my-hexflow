import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { NavigationEnd, Router, RouterLink, RouterOutlet } from '@angular/router';
import { filter, map, startWith } from 'rxjs';

import type { GroupKind } from '../../panel-types';
import { SnapshotState } from '../../snapshot/snapshot-state';

interface ShellView {
  readonly activeGroup: GroupKind;
  readonly guidelinesCount: string;
  readonly checksCount: string;
  readonly tenant: string;
  readonly statusNote: string;
  readonly isBusy: boolean;
  readonly buttonLabel: string;
  readonly showRefreshFailure: boolean;
}

@Component({
  selector: 'app-panel-shell',
  imports: [RouterLink, RouterOutlet],
  templateUrl: './panel-shell.component.html',
  styleUrl: './panel-shell.component.css',
  providers: [SnapshotState],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class PanelShellComponent {
  private readonly router = inject(Router);
  private readonly state = inject(SnapshotState);

  private readonly activeGroup = toSignal(
    this.router.events.pipe(
      filter((event): event is NavigationEnd => event instanceof NavigationEnd),
      map((event) => this.groupFromUrl(event.urlAfterRedirects)),
      startWith(this.groupFromUrl(this.router.url)),
    ),
    { initialValue: this.groupFromUrl(this.router.url) },
  );

  protected readonly vm = computed<ShellView>(() => {
    const snap = this.state.snapshot();
    const isBusy = this.state.loading();
    const err = this.state.error();
    const time = this.state.lastReadTime();
    let statusNote = '';
    if (isBusy && snap === null) {
      statusNote = 'Lendo o banco';
    } else if (time.length > 0) {
      statusNote = `Lido às ${time}`;
    }

    return {
      activeGroup: this.activeGroup(),
      guidelinesCount: snap === null ? '' : String(snap.guidelines.length),
      checksCount: snap === null ? '' : String(snap.checks.length),
      tenant: snap?.tenant ?? '',
      statusNote,
      isBusy,
      buttonLabel: isBusy ? 'Atualizando' : 'Atualizar',
      showRefreshFailure: err !== null && snap !== null,
    };
  });

  constructor() {
    this.state.load();
  }

  protected refresh(): void {
    if (this.state.loading()) {
      return;
    }
    this.state.load();
  }

  private groupFromUrl(url: string): GroupKind {
    return url === '/checks' || url.startsWith('/checks/') ? 'checks' : 'guidelines';
  }
}
