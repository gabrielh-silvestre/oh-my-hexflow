import { ChangeDetectionStrategy, Component, computed, input, output } from '@angular/core';

export interface ListStatusView {
  readonly kind: 'loading' | 'error' | 'empty';
  readonly errorMessage: string;
  readonly emptyTitle: string;
  readonly emptyBody: string;
}

const SKELETON_CLASSES = [
  'skeleton-w-45',
  'skeleton-w-90',
  'skeleton-w-55',
  'skeleton-w-82',
  'skeleton-w-40',
  'skeleton-w-88',
];

@Component({
  selector: 'app-item-list-status',
  templateUrl: './item-list-status.component.html',
  styleUrl: './item-list-status.component.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ItemListStatusComponent {
  readonly status = input.required<ListStatusView>();
  readonly retry = output();

  protected readonly skeletonClasses = SKELETON_CLASSES;
  protected readonly vm = computed(() => this.status());
}
