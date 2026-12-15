import { HttpClient } from '@angular/common/http';
import { Service, inject } from '@angular/core';
import type { Observable } from 'rxjs';

import type { Snapshot } from '../../contract/snapshot';

@Service()
export class SnapshotApi {
  private readonly http = inject(HttpClient);

  getSnapshot(): Observable<Snapshot> {
    return this.http.get<Snapshot>('/api/snapshot');
  }
}
