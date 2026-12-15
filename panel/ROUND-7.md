# Round 7 contract: the panel visual

Base: [CONTRACT.md](CONTRACT.md) (frozen) and [ROUND-1.md](ROUND-1.md) to [ROUND-6.md](ROUND-6.md). Visual reference approved by the owner: [design/prototype.html](design/prototype.html) (a standalone page with made-up data; open it in a browser). This round changes only the SPA under `web/`. The server, the actions, the payloads and the shared state stay as they are.

Everything a current test reads stays as it is: each `data-testid` below, the element it sits on, and the exact text it shows. A new `data-testid` is unique in the page, except where this file says it is scoped to a parent.

## Production

### R7-P1 Layout and look

- The look follows the prototype: tokens, cards, badges, stripes, light and dark themes. The CSS lives in `web/src/styles.css`, imported by `web/src/main.tsx`; no CSS framework and no external font.
- Desktop (wider than 1100 px): header, banners, KPI strip, then three columns: the list (`main`), the detail (about 420 px) and the agent (about 340 px). At 1280×720, the default Playwright page, all three columns are visible and `agent-input` can be filled.
- From 1100 px down: the agent column is hidden. A floating button `agent-fab` ("Agente") opens it as an overlay, and `nav-tab-agent` does the same. `agent-close` closes it.
- From 760 px down: one column. Tapping a row opens the detail as a full-screen overlay with the button `detail-close` ("← Voltar à lista"). The rest of the layout stacks as in the prototype.
- Theme: the default follows `prefers-color-scheme`. The button `theme-toggle` switches it by setting `data-theme` on `<html>`. Local only, not saved.
- The logic of `App.tsx` stays the same: state, effects, refs, the timeline version guard, the AG-UI loop and the SSE connection. Components may move to their own files under `web/src/`. `web/src/state/`, `web/src/api.ts` and `src/server/` are not touched.

### R7-P2 Elements kept (same `data-testid`, same element type, same text)

| `data-testid` | Kept as |
|---|---|
| `project-header` | header; contains `Painel OMHL`; shows `Carregando…` before the first envelope |
| `nav-tab-config`, `nav-tab-misaligned`, `nav-tab-timeline`, `nav-tab-agent` | buttons in the header; their text is exactly `Configuração`, `Desalinhados`, `Linha do tempo`, `Agente`, with no counter inside; same click behavior as today, except `nav-tab-agent` also opens the agent overlay from 1100 px down |
| `error-banner`, `provenance-banner` | same conditions and messages; `provenance-banner` may also list each `globalRefusal.issues` entry as `<path> · <message>` |
| `highlight-banner` with `highlight-count`, `highlight-reason` | same text: `Destacado pelo agente (<count>) <reason>` |
| `filter-alignment`, `filter-origin`, `filter-guideline-kind` | `<select>` with the same option values |
| `filter-search` | text input; placeholder `Buscar por id` |
| `filter-blocking-only` | checkbox, inside a label that reads `Só bloqueantes` |
| `item-list`, `item-row-<id>` | list and rows; a row opens the item on click and on Enter |
| `origin-badge`, `alignment-badge`, `highlight-badge` | inside the row; `highlight-badge` reads exactly `Destacado pelo agente` |
| `field-event`, `field-blocking`, `field-after`, `field-kind`, `field-force`, `field-transposition`, `field-confirmation` | inside the row, with the same render conditions and the same raw values as today (`before-commit`, `true`, `—`, `architecture`, `in-force`, `not-transposed`); a pt-BR caption may sit next to a value, outside the element |
| `empty-state` | same texts |
| `item-detail` | the detail pane |
| `file-value-panel`, `db-value-panel` with `file-value-after`, `db-value-after` | same headings (`Valor no arquivo`, `Valor no banco`), same `depois: …` line, same pretty JSON (`JSON.stringify(data, null, 2)`) in a visible `<pre>`; a panel without a value is not rendered |
| `timeline-panel`, `timeline-entry-<seq>`, `timeline-after-changes`, `timeline-retirement-meta` | same content rules: pt-BR operation and enum labels, no raw `add`, `remove`, `replace` or enum value, `Substituída por`, `Histórico indisponível para itens só arquivo.` |
| `agent-sidebar`, `agent-messages`, `agent-message-user`, `agent-message-assistant`, `agent-input`, `agent-send` | same behavior; `agent-send` reads `Enviar` |

- `filter-type` becomes a group of buttons (the segmented control of the prototype), each `filter-type-<value>` with `aria-pressed`, labels `Todos`, `Checks`, `Diretrizes`, `Nativos`, `Workflow`. A click sends `filter_items` with `{ type: <value> }`.
- New `filter-event`: a `<select>` with `""` (`Qualquer evento`), `before-commit` (`Antes do commit`), `before-push` (`Antes do push`), `before-merge` (`Antes do merge`) and `before-publishing-review-comments` (`Antes de publicar comentários de revisão`). A change sends `filter_items` with `{ event: <value or null> }`.
- New `filter-reset` (`Limpar filtros`): shown only when the filter differs from `DEFAULT_FILTER`; a click sends `filter_items` with every field of `DEFAULT_FILTER`.
- `alignment-badge` also shows for `aligned`, reading `alinhado`. For `file-only` and `db-only` it is still not rendered, because the origin badge already says it.
- The header gets `sync-status`: `banco ok · v<version>` when `dbStatus` is `ok`, else `banco com problema · v<version>`. When `lastActor` is not null, it appends ` · mudou por <actor>`, with `ui` → `você`, `embedded-agent` → `agente embutido`, `mcp` → `Claude Code (MCP)` and `test` → `teste`.
- Agent suggestions: three buttons `agent-suggestion` (the only test id that repeats), reading `O que está desalinhado?`, `Quais checks bloqueiam o push?` and `Mostre a linha do tempo do item aberto`. A click puts its text in `agent-input` and sends nothing. Enter in `agent-input` sends, like `agent-send`.

### R7-P3 KPI strip, with the action and expected split

`kpi-strip` sits under the banners and counts the current list (`config.counts` and `config.items`, which the server already filters):

| Card | Label | Value (`kpi-value` inside the card) | Line under the value |
|---|---|---|---|
| `kpi-total` | `Itens na lista` | `counts.total` | `com o filtro atual` |
| `kpi-aligned` | `Alinhados` | `counts.aligned` | `<kpi-aligned-exact> iguais · <kpi-aligned-expected> esperados` |
| `kpi-misaligned` | `Desalinhados` | `counts.misaligned` | `pedem ação: omhl load ou correção` when above 0, else `nada a fazer` |
| `kpi-provenance` | `Procedência indisponível` | `counts.provenanceUnavailable` | `o omhl recusou a leitura` when above 0, else `o omhl leu todos os arquivos` |
| `kpi-mix` | `Composição da lista` | a bar with one segment per type | legend `Checks <n>`, `Nativos <n>`, `Diretrizes <n>`, `Workflow <n>`, only for types with n above 0 |

- `kpi-aligned-expected` counts the items of `config.items` whose alignment is `file-only`, `db-only` or `skipped-retired`. `kpi-aligned-exact` is `counts.aligned` minus that number.
- A click on `kpi-misaligned` does what `nav-tab-misaligned` does.

### R7-P4 Detail pane: tabs and the Resumo tab

- `item-detail` renders whenever `state.selectedId` is set. Its header shows the type (`check`, `check nativo`, `diretriz`, `workflow`), the id and the alignment, origin and history badges (`com histórico` or `sem histórico`).
- When the selected item is not in `config.items`, the pane shows `detail-not-in-list` (`Item fora da lista atual.`) in place of the values and the summary. The timeline still renders when it is active.
- Tabs: `detail-tab-values` (`Arquivo × banco`, the default), `detail-tab-summary` (`Resumo`) and `detail-tab-timeline` (`Linha do tempo`, the same action as `nav-tab-timeline`). While the timeline view is active, the timeline tab is the one shown. A click on values or summary leaves it the way `nav-tab-config` leaves it today: it closes the local timeline, and when `state.activeView` is `timeline` it sends `open_item` for the selected id. Then it shows the chosen tab.
- Values tab, in order:
  1. `alignment-callout`, for every alignment except `aligned`. Its title and text, exactly:
     - `not-loaded`: `Não carregado` / `O arquivo mudou e o banco ainda tem a versão anterior. Rode omhl load para levar o arquivo ao banco.`
     - `deleted-in-file`: `Apagado no arquivo` / `O arquivo foi apagado, mas o item continua no banco. O próximo omhl load retira o item; para mantê-lo, restaure o arquivo.`
     - `invalid-file`: `Arquivo inválido` / `O omhl não consegue ler o arquivo. Corrija o arquivo; até lá vale o valor do banco.`
     - `skipped-retired`: `Ignorado (retirado)` / `O item está retirado no banco e o omhl ignora o arquivo.`
     - `provenance-unavailable`: `Procedência indisponível` / `O omhl recusou a leitura dos arquivos; a tela mostra os valores sem dizer de onde vêm.`
     - `file-only`: `Só arquivo` / `O item vem só do arquivo e não tem registro no banco.`
     - `db-only`: `Só banco` / `Nenhum arquivo declara este item; ele vive só no banco.`
  2. When `item.fileError` exists, a callout with `fileError.code` and `fileError.message`.
  3. `value-diff`, only when both values exist. Its heading reads `Diferenças (<n>)`, or `Sem diferenças` when n is 0. One row `value-diff-row` per differing path:
     - the paths come from flattening `data` into dotted keys (arrays and scalars are leaves), plus `after`;
     - a path differs when `JSON.stringify` of the two sides differs;
     - the cells are the path, the file value and the database value; a value is `JSON.stringify(value)`, or `—` when absent;
     - rows are sorted by path, with `after` last.
  4. `file-value-panel` and `db-value-panel` side by side (stacked from 760 px down).
- Summary tab, `item-summary`, one row per fact. Each value sits in its own element; a dash `—` means the value is absent:
  - check and native:
    - `summary-event` (`Quando`): the event label above, or the raw event, or `—`.
    - `summary-blocking` (`Bloqueia`): `sim`, `não` or `—`.
    - `summary-run` (`Como roda`): the `run` array joined by spaces. Without `run`: `definido pelo omhl` for a native check, and `check de texto: o agente executa e o humano atesta` for a check.
    - `summary-timeout` (`Tempo máximo`): `<timeout_secs> s`, only when it is a number.
    - `summary-after` (`Roda depois de`): the `after` ids as buttons that send `open_item`, or `—`.
    - `summary-before` (`Roda antes de`): the ids of `config.items` whose `after` contains this id, sorted, as the same buttons, or `—`.
  - guideline:
    - `summary-kind` (`Tipo`): `negócio`, `arquitetura` or `—`.
    - `summary-force` (`Vigência`): `em vigor`, `retirada` or `—`.
    - `summary-transposition` (`Transposição`): `não transposta` for `not-transposed`, `parcialmente transposta` for `partially-transposed`, `transposta` for `transposed`, or `—`.
    - `summary-confirmation` (`Confirmada por`): the same text as `field-confirmation`.
  - workflow: `summary-workflow-status` (`Situação`): `válido`, `ausente`, or `inválido: <error>`.
  - any type: `summary-text`, holding `data.how` or else `data.text`, when one is a string.
  - The values come from `fileValue` or else `dbValue`, as in the row.

### R7-P5 Por evento view

- `nav-tab-events` (`Por evento`) is a header button next to the other tabs. It switches the main column to `events-view`, which is local state and not shared. While `events-view` shows, `item-list` is not rendered. `nav-tab-config` and `nav-tab-misaligned` bring the list back, after their current behavior.
- The view takes the `check` and `native` items of `config.items` that have `when.event` (from `fileValue` or else `dbValue`).
  - One lane `event-lane-<event>` per event, in this order: `before-commit`, `before-push`, `before-merge`, `before-publishing-review-comments`, then any other event alphabetically.
  - Lane title `event-lane-title`: `Antes do commit`, `Antes do push`, `Antes do merge`, `Antes de publicar comentários de revisão`, or the raw event. The raw event also shows as a pill outside the title.
  - Lane line `event-lane-summary`: `<n> check` or `<n> checks`, then ` · `, then `<b> bloqueante` or `<b> bloqueantes`. `b` counts `blocking === true`.
  - Columns `event-column` (scoped to the lane), left to right by level. The level of an item is 0 when none of its `after` ids is in the same lane, else 1 + the highest level among those. An id already on the current path counts as level 0, so a cycle ends.
  - Node `event-node-<id>`: a button with the full id and, under it, the origin label, `bloqueante` when `blocking === true`, and the alignment label when it is misaligned. A click sends `open_item`. A node is marked when it is selected, highlighted or misaligned.
  - No such item: `events-empty` (`Nenhum check com evento na lista atual.`).
- Selected tab state (`aria-selected="true"`), evaluated in this order:
  1. `nav-tab-events` while `events-view` shows.
  2. Otherwise `nav-tab-timeline` while the timeline view is active.
  3. Otherwise `nav-tab-misaligned` when `filter.alignment` is `misaligned`.
  4. Otherwise `nav-tab-config`.

## Tests

Test level: browser flows in `src/validation/run-browser.ts`, against the fixture profile it already uses. Write no unit tests: this round has no logic that the browser does not reach cheaply. The 12 existing flows stay as they are, and all must pass.

- **R7-T1** Por evento: `nav-tab-events` shows `events-view` and hides `item-list`. The lane of an event in the fixture has the exact title and summary. An item whose `after` points to an item in the same lane sits in a later `event-column` than that item. A click on a node opens `item-detail` for its id. `nav-tab-config` brings `item-list` back.
- **R7-T2** Resumo: for `checks.dirty-timeout` and for `guidelines.arch-rule`, `detail-tab-summary` shows the exact values of each `summary-*` element that applies, derived from the fixture.
- **R7-T3** KPI: with the default filter and with `filter-alignment` on `misaligned`, each `kpi-value` equals the count of the current list. `kpi-aligned-exact` plus `kpi-aligned-expected` equals the `kpi-aligned` value, and `kpi-aligned-expected` counts exactly the `file-only`, `db-only` and `skipped-retired` items of the list.
- **R7-T4** Values tab: for `checks.dirty-timeout`, `alignment-callout` has the exact `not-loaded` title and text, and `value-diff` has a `value-diff-row` for `timeout_secs` with `120` and `60`. For `checks.deleted-orphan`, the callout reads `Apagado no arquivo` and `value-diff` is not rendered.
- **R7-T5** `sync-status`: after an MCP `filter_items` it ends in `mudou por Claude Code (MCP)`; after a click on `nav-tab-config` it ends in `mudou por você`.
- **R7-T6** Narrow screen, on a page of 390×844: a click on a row shows `detail-close` and `item-detail`; `detail-close` returns to the list. `agent-fab` shows `agent-input`, and `agent-close` hides it.
