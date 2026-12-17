import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';
import { RouterLink } from '@angular/router';

export interface SuccessorView {
  readonly name: string;
  readonly typeLabel: string;
  readonly shortName: string;
  readonly link: readonly string[] | null;
  readonly note: string | null;
}

@Component({
  selector: 'app-guideline-successors',
  imports: [RouterLink],
  templateUrl: './guideline-successors.component.html',
  styleUrl: './guideline-successors.component.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class GuidelineSuccessorsComponent {
  readonly statement = input.required<string | null>();
  readonly successors = input.required<readonly SuccessorView[]>();

  protected readonly vm = computed(() => ({
    statement: this.statement(),
    successors: this.successors(),
  }));
}
