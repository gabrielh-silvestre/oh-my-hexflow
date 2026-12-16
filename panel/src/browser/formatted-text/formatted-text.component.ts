import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';

import type { InlineSegment } from '../panel-types';
import { FormattedInlineComponent } from './formatted-inline/formatted-inline.component';

type TextBlock =
  | { readonly kind: 'paragraph'; readonly segments: readonly InlineSegment[] }
  | { readonly kind: 'list'; readonly items: readonly (readonly InlineSegment[])[] };

interface FormattedTextView {
  readonly collapsedText: string | null;
  readonly blocks: readonly TextBlock[];
}

const INLINE_CODE_PATTERN = /`([^`]+)`/g;

@Component({
  selector: 'app-formatted-text',
  imports: [FormattedInlineComponent],
  templateUrl: './formatted-text.component.html',
  styleUrl: './formatted-text.component.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class FormattedTextComponent {
  readonly text = input.required<string>();
  readonly collapsed = input<boolean>(false);

  protected readonly vm = computed<FormattedTextView>(() => {
    const raw = this.text();
    if (this.collapsed()) {
      return { collapsedText: this.firstLinePlain(raw), blocks: [] };
    }
    return { collapsedText: null, blocks: this.parseBlocks(raw) };
  });

  private parseInline(text: string): readonly InlineSegment[] {
    const segments: InlineSegment[] = [];
    let cursor = 0;

    for (const match of text.matchAll(INLINE_CODE_PATTERN)) {
      const start = match.index;
      if (start > cursor) {
        segments.push({ kind: 'text', value: text.slice(cursor, start) });
      }
      const code = match[1];
      if (code !== undefined) {
        segments.push({ kind: 'code', value: code });
      }
      cursor = start + match[0].length;
    }

    if (cursor < text.length) {
      segments.push({ kind: 'text', value: text.slice(cursor) });
    }

    return segments;
  }

  private parseBlocks(text: string): readonly TextBlock[] {
    const blocks: TextBlock[] = [];
    let pendingList: (readonly InlineSegment[])[] = [];

    const flushList = (): void => {
      if (pendingList.length > 0) {
        blocks.push({ kind: 'list', items: pendingList });
        pendingList = [];
      }
    };

    for (const rawLine of text.split('\n')) {
      const line = rawLine.trim();
      if (line.startsWith('- ')) {
        pendingList.push(this.parseInline(line.slice(2)));
      } else if (line.length > 0) {
        flushList();
        blocks.push({ kind: 'paragraph', segments: this.parseInline(line) });
      } else {
        flushList();
      }
    }

    flushList();
    return blocks;
  }

  private firstLinePlain(text: string): string {
    const first = text.split('\n')[0] ?? '';
    return first.replaceAll('`', '');
  }
}
