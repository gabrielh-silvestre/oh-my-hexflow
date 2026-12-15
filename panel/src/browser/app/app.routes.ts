import type { Routes } from '@angular/router';

import { PanelGroupPageComponent } from '../layout/panel-group-page/panel-group-page.component';
import { PanelShellComponent } from '../layout/panel-shell/panel-shell.component';

export const routes: Routes = [
  {
    path: '',
    component: PanelShellComponent,
    children: [
      {
        path: '',
        pathMatch: 'full',
        redirectTo: 'guidelines',
      },
      {
        path: 'guidelines',
        component: PanelGroupPageComponent,
        data: { group: 'guidelines' },
      },
      {
        path: 'guidelines/:name',
        component: PanelGroupPageComponent,
        data: { group: 'guidelines' },
      },
      {
        path: 'checks',
        component: PanelGroupPageComponent,
        data: { group: 'checks' },
      },
      {
        path: 'checks/:name',
        component: PanelGroupPageComponent,
        data: { group: 'checks' },
      },
      {
        path: '**',
        redirectTo: 'guidelines',
      },
    ],
  },
];
