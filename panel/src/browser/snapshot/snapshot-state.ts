import { HttpErrorResponse } from '@angular/common/http';
import { DestroyRef, Service, computed, inject, signal } from '@angular/core';
import type { Subscription } from 'rxjs';

import type { Snapshot, SnapshotError } from '../../contract/snapshot';
import type { GroupKind } from '../panel-types';
import { SnapshotApi } from './snapshot-api';

@Service()
export class SnapshotState {
  private readonly api = inject(SnapshotApi);
  private readonly destroyRef = inject(DestroyRef);
  private readonly expandedKeys = signal<ReadonlySet<string>>(new Set());
  private activeSubscription: Subscription | null = null;

  readonly snapshot = signal<Snapshot | null>(null);
  readonly loading = signal<boolean>(true);
  readonly error = signal<SnapshotError | null>(null);
  readonly expanded = this.expandedKeys.asReadonly();
  readonly retiredGroupOpen = signal<boolean>(false);
  lastRoute: { group: GroupKind; suffix: string | null } = {
    group: 'guidelines',
    suffix: null,
  };
  readonly lastReadTime = computed(() => {
    const current = this.snapshot();
    return current === null ? '' : this.formatReadTime(current.readAt);
  });

  constructor() {
    this.destroyRef.onDestroy(() => {
      this.activeSubscription?.unsubscribe();
    });
  }

  load(): void {
    this.activeSubscription?.unsubscribe();
    this.loading.set(true);
    this.error.set(null);

    this.activeSubscription = this.api.getSnapshot().subscribe({
      next: (data) => {
        this.snapshot.set(data);
        this.loading.set(false);
        this.error.set(null);
      },
      error: (err: unknown) => {
        this.loading.set(false);
        this.error.set(this.toSnapshotError(err));
      },
    });
  }

  toggleExpanded(name: string): void {
    this.expandedKeys.update((prev) => {
      const next = new Set(prev);
      if (next.has(name)) {
        next.delete(name);
      } else {
        next.add(name);
      }
      return next;
    });
  }

  setExpandedAll(names: readonly string[], open: boolean): void {
    this.expandedKeys.update((prev) => {
      const next = new Set(prev);
      for (const name of names) {
        if (open) {
          next.add(name);
        } else {
          next.delete(name);
        }
      }
      return next;
    });
  }

  private isSnapshotErrorBody(value: unknown): value is SnapshotError {
    if (typeof value !== 'object' || value === null) {
      return false;
    }
    const record = value as Record<string, unknown>;
    return typeof record['code'] === 'string' && typeof record['message'] === 'string';
  }

  private toSnapshotError(error: unknown): SnapshotError {
    if (error instanceof HttpErrorResponse && this.isSnapshotErrorBody(error.error)) {
      return { code: error.error.code, message: error.error.message };
    }
    if (error instanceof Error) {
      return { code: 'request-failed', message: error.message };
    }
    return { code: 'request-failed', message: 'Erro desconhecido ao ler o banco.' };
  }

  private formatReadTime(isoTimestamp: string): string {
    const date = new Date(isoTimestamp);
    if (Number.isNaN(date.getTime())) {
      return '';
    }
    return date.toLocaleTimeString('pt-BR', { hour: '2-digit', minute: '2-digit' });
  }
}
