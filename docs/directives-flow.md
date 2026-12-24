# Fluxo por diretivas e premissas

Vocabulário em [GLOSSARY.md](../GLOSSARY.md). Visão geral e primeiros passos no [README](../README.md). A branch, a marca de commit e os checks mecânicos estão em [mechanical-gates.md](mechanical-gates.md).

O humano define diretivas e premissas. O agente escolhe os comportamentos e escreve a spec a partir delas. Este fluxo roda no binário `omhl`.

**Estado de ativação.** A ordem da ativação e o que o dono faz a cada mudança estão na seção 10.

## 1. O ciclo

| # | Etapa | Quem | O que acontece |
|---|---|---|---|
| 1 | Premissa | Agente | Grava o work item e sugere premissas (`append`). |
| 2 | Confirmação humana | Humano | Confirma dentro da sessão. O agente grava a premissa com `confirmed_by`, copiando a pergunta e a resposta literais |
| 3 | Gap e divergência | Agente | Dúvida técnica vira `gap`, respondido por uma premissa. Desvio da spec vira `divergence` com `resolution` `open` |
| 4 | Emenda | Agente e humano | Se a spec estava errada, o agente cria a próxima emenda (`amendment-NN.md`) e o humano a aprova. A parte original não muda |
| 5 | Retro | `omhl close` | O agente propõe melhorias, cada uma só vale com a confirmação do humano |
| 6 | Promoção | Agente e humano | O humano confirma |

Ordem do protocolo, antes do código: em `feat` e `fix`, fazer a entrevista de negócio (skill `interview`, seção 12); escolher prefixo, id e slug; gravar o work item (`work-items.<id>`); sugerir as premissas; confirmar com o humano; criar e validar a spec; só então `git worktree add -b` (ou `git switch -c`).

A tabela descreve o protocolo sem dizer quem o cumpre. Com os agentes do plugin, cada etapa tem um papel `oh-my-hexflow:<papel>` e há uma volta de consenso entre o architect e o critic antes da conferência final da spec: o ciclo passo a passo está na seção 12. No fluxo autocontido (`flow: "solo"` no work item), a sessão principal executa sozinha as etapas do prefixo sem chamar subagentes e passa pela revisão única do `oh-my-hexflow:verifier`; o passo a passo está em [cycle.md](../plugin/skills/directives-flow/references/cycle.md#self-contained-flow).

O work item nasce pelo `append` que já existia, sem comando novo.

### A matriz de prefixos

Edição direta numa branch declarada em `[[branch.exception]]` nunca passa pelo gate.

## 2. Comandos

| Comando | O que faz |
|---|---|
| `omhl hook session-start` | `SessionStart`: injeta o contexto da sessão |
| `version-check` no `omhl-hook.sh` | `SessionStart`: avisa quando o binário `omhl` falta no `PATH` ou está abaixo do mínimo de `plugin/hooks/min-omhl-version` |
| `omhl hook subagent-start` | `SubagentStart`: imprime o idioma da conversa e, nos papéis de teste, as regras de `[tests]`; nunca bloqueia |
| `omhl hook spec-lock` | `PreToolUse`: nega a edição com os códigos da tabela da seção 7 |
| `omhl hook agent-role` | `PreToolUse`: impõe a matriz de papéis no `Bash` e no `Monitor` dos agentes do plugin e nega uma chamada `Agent` ou `Task` de agente do plugin com `name` |
| `omhl hook command-guard` | `PreToolUse`: roda o portão de criação numa branch nova, nega `gh pr merge` deste projeto com `[provider]` e avisa num push que alcança `main` ou a branch padrão |
| `omhl hook mcp-merge-guard` | `PreToolUse`: nega o merge deste projeto por ferramenta MCP com `[provider]`; falha fechada |
| `omhl hook mcp-write-warning` | `PreToolUse`: avisa quando a escrita MCP aponta para `main` ou a branch padrão, ou não nomeia branch |
| `omhl hook branch-birth` | `PostToolUse` e `PostToolUseFailure`: grava a marca de congelamento depois de um comando que criou branch |
| `omhl list --where <campo>=<valor>` | As regras de recusa estão no [ADR 0007](adr/0007-opcoes-da-cli-sao-respeitadas-ou-recusadas.md) |

O evento e o matcher de cada hook estão em [plugin/hooks/hooks.json](../plugin/hooks/hooks.json).

A interface do agente é a CLI.

Para consultar divergências de um work item:

```bash
omhl list --type divergence --where work_item=work-items.w1 --where resolution=open
```

**Autoria.** Grave tudo pela CLI: `omhl append` (JSON no stdin) e `omhl attest`. Todo registro leva o id da sessão do Claude Code, lido do `CLAUDE_CODE_SESSION_ID`, ou o marcador `outside-claude-code` quando a variável falta; um valor inválido na variável recusa a gravação. O erro seguro é o falso positivo: um humano que roda o `omhl` dentro de uma sessão do Claude Code, ou no terminal integrado de uma IDE, sai registrado como agente.

**Skills do plugin.** A skill [`directives-flow`](../plugin/skills/directives-flow/SKILL.md) leva este fluxo ao agente e cobre também os comandos de consulta ao banco. Os checks mecânicos e o fechamento do work item ficam na skill [`review`](../plugin/skills/review/SKILL.md).

Os checks se ligam a um dos eventos abaixo; o momento de cada um está em [events.md](../plugin/skills/review/references/events.md).

| Evento | Disparo |
| --- | --- |
| `before-commit` | hooks `pre-commit` e `pre-merge-commit` do git |
| `before-push` | hook `pre-push` do git |
| `before-merge` | `omhl merge`, com a integração ligada; chamada manual, com ela desligada |
| `before-publishing-review-comments` | instrução ao agente |

## 3. Confirmação humana (`confirmed_by`)

A confirmação é a aprovação do humano dentro da sessão.

A confirmação é um rastro, não uma prova.

## 4. O arquivo `.omhl/workflow.toml`

Um exemplo para copiar está em [plugin/examples/README.md](../plugin/examples/README.md). O [plugin/examples/workflow.toml](../plugin/examples/workflow.toml) é um exemplo comentado e não traz todas as chaves; a tabela abaixo lista só as chaves da spec e dos checks.

| Chave | Efeito |
|---|---|
| `specs.dir` | Pasta das specs, relativa ao diretório principal (e lida do `workflow.toml` dele). O padrão `.omhl/specs` e pastas como `docs/specs` valem |
| `specs.max_lines` | Máximo de linhas de cada parte e de cada emenda. Mínimo `1`. |
| `native.checks` | Lista, pelo id, dos checks nativos ligados. Id desconhecido torna o arquivo inválido. Detalhes na [referência dos checks nativos](../plugin/skills/directives-flow/references/native-checks.md). |
| `prefix.<nome>.require` | Átomos somados aos padrões do prefixo; a lista não os tira. |

## 5. O gate de criação da worktree

O agente roda `omhl gate-worktree --branch <nome>` para conferir antes de criar a branch com `git worktree add -b` ou `git switch -c`.

| Código | O que tentar |
|---|---|
| `worktree-gate-refused` | Registre e confirme o que `missing` lista, ou escreva e valide a spec. Repita o gate |
| `work-item-not-found`, `work-item-closed` | Grave o work item ou use outra branch. Para reabrir uma fatia antiga, veja os bypasses na seção 10 |
| `prefix-not-allowed` | Corrija o nome. Para uma branch de terceiros, veja os bypasses na seção 10 |
| `main-dir-unknown` | Rode num checkout comum |
| `spec-store-unusable` | Corrija a pasta de spec no diretório principal |
| `invalid-workflow-config` | Corrija o arquivo |

Rode `omhl spec validate` para ver a violação da spec.

### A criação da branch com o `git`

O plugin ensina a criar a branch de um work item só com o `git`, de preferência numa worktree:

```bash
git worktree add -b feat/wi-x__login .worktrees/feat-wi-x__login <start>
```

- `<start>` é a branch de partida: a `branch.integration` do `.omhl/workflow.toml`, quando declarada, ou a branch padrão do repositório.

- O caminho é `<worktree.dir>/<branch com "/" trocado por "-">`; o `worktree.dir` vem do `.omhl/workflow.toml` e o padrão é `.worktrees`, dentro do repositório. O plugin garante a linha da pasta no `info/exclude`, então a worktree não aparece no `git status` do checkout principal.
- Sem worktree, `git switch -c <branch>` cria a branch no checkout atual.
- O portão de criação (quando o projeto o liga), a marca de nascimento e o aviso de push agem sobre esses comandos rodados pelo `Bash` do Claude Code, e sobre nenhum outro. Uma branch criada no terminal recebe a marca pela rede do `session-start`.
- `omhl hook branch-created --branch <branch>` grava a marca de congelamento em cada pasta `wi-<id>__*` do work item da branch (seção 7) e garante a linha do `info/exclude`. Numa branch que não é de work item ele não grava nada e sai 0; sem `.omhl.toml` acima, sai 0 em silêncio. Quem cria a branch fora do Claude Code pode chamá-lo de uma configuração própria; a deste repositório está no [CONTRIBUTING.md](../CONTRIBUTING.md).
- Instale o `omhl` fora de qualquer worktree (veja `binary-in-worktree` na seção 5 de [mechanical-gates.md](mechanical-gates.md)), senão um `git worktree remove` o apaga.

## 6. A spec

### `omhl spec init`

```bash
omhl spec init work-items.w1 export-reports
```

### O formato

Spec nova nasce em inglês: o `omhl spec init` cria `part-01.md`, e a emenda nova se chama `amendment-NN.md`. Os nomes `parte-NN.md` e `emenda-NN.md` e os títulos em português seguem aceitos, e as specs antigas continuam válidas sem mudar uma linha. O validador escolhe o vocabulário de cada arquivo pelo primeiro título `## `, então um arquivo é todo de um vocabulário. Numa pasta antiga, só em português, o arquivo novo leva o nome `parte-` ou `emenda-` e os títulos em inglês.

Se uma parte passar do limite de tamanho, divida o trabalho em mais partes completas, todas no mesmo work item.

### `omhl spec validate`

```bash
omhl spec validate work-items.w1 --format json
```

## 7. O congelamento

A correção entra como emenda (seção 9).

| Código | O que fazer |
|---|---|
| `spec-frozen` | Registre uma `divergence` e crie a emenda (seção 9). Em `.omhl.toml` ou `.omhl/` dentro da pasta congelada, o arquivo de marcador não se cria nem se edita ali |
| `spec-lock-unavailable` | O hook não conseguiu ler o git ou a pasta de spec depois de reconhecer a spec: corrija a causa que a mensagem diz; com `git timed out`, tente de novo |
| `spec-dir-frozen` | A edição do `.omhl/workflow.toml` principal mudaria o `specs.dir` enquanto algum work item tem spec congelada: não mude a chave por nenhuma ferramenta; peça ao dono, que a muda fora do Claude Code |
| `branch-format-unmarked` | A edição do `.omhl/workflow.toml` principal trocaria o `branch.format` enquanto a pasta de spec de um work item não tem a marca `.frozen`, o que soltaria a trava: grave a marca com o `omhl hook branch-created --branch <branch>` que a mensagem mostra e repita a edição |
| `git-dir-protected` | O caminho está sob um `.git` de um projeto omhl: não mude arquivo do `.git` por nenhuma ferramenta; peça ao dono, que o muda fora do Claude Code |
| `marker-protected` | A edição deixaria o `.omhl.toml` do projeto sem ser um marcador válido: mantenha-o válido ou peça ao dono, e não o mude por nenhuma ferramenta |
| `spec-in-linked-worktree` | Escreva no caminho do diretório principal que a mensagem informa |
| `spec-folder-unknown` | Escreva a emenda na pasta de spec que o work item já tem |

## 8. Gap, divergência e retro

### Gap e a cadeira do dono

```bash
omhl report answers --work-item work-items.w1 --format json
```

### A matriz por papel

| Papel | `commands` | `append.nodes` | `append.relations` | `append.retire` |
|---|---|---|---|---|
| `omhl:analyst` | `append`, `list`, `get`, `tree`, `render`, `verify`, `byproduct`, `report answers`, `report recurrences`, `report retro`, `report decision-reviews`, `help` | `premise`, `gap`, `fact` | | |
| `omhl:planner` | `spec init`, `spec validate`, `list`, `get`, `tree`, `render`, `verify`, `byproduct`, `report answers`, `report recurrences`, `report retro`, `report decision-reviews`, `help` | | | |
| `omhl:architect` | `append`, `list`, `get`, `tree`, `render`, `verify`, `byproduct`, `report answers`, `report recurrences`, `report retro`, `report decision-reviews`, `help` | `decision`, `fact` | `rests-on` | |
| `omhl:critic` | `append`, `spec validate`, `list`, `get`, `tree`, `render`, `verify`, `byproduct`, `report answers`, `report recurrences`, `report retro`, `report decision-reviews`, `help` | `decision`, `premise`, `fact` | `supports`, `contradicts`, `answers`, `rests-on` | |
| `omhl:code-reviewer` | `append`, `list`, `get`, `tree`, `render`, `verify`, `byproduct`, `report answers`, `report recurrences`, `report retro`, `report decision-reviews`, `help` | `divergence`, `decision`, `fact` | `contradicts`, `rests-on` | |
| `omhl:security-reviewer` | `append`, `list`, `get`, `tree`, `render`, `verify`, `byproduct`, `report answers`, `report recurrences`, `report retro`, `report decision-reviews`, `help` | `divergence`, `decision`, `fact` | `contradicts`, `rests-on` | |
| `omhl:verifier` | `append`, `spec validate`, `list`, `get`, `tree`, `render`, `verify`, `byproduct`, `report answers`, `report recurrences`, `report retro`, `report decision-reviews`, `help` | `divergence`, `decision-review` | | `contradicts` |
| `omhl:solo` | | `premise`, `gap`, `decision`, `divergence`, `fact` | `rests-on`, `answers` | |

A revisão mantém esta tabela igual à matriz compilada no `omhl` (regra `PAR-01` em [architecture-rules.md](architecture-rules.md)). O papel `omhl:solo` não tem lista própria de comandos nem é selecionável por `OMHL_ROLE`: os comandos normais da sessão principal continuam disponíveis, e o `omhl append` resolve o autor para `omhl:solo` nos registros de planejamento de um work item com `flow: "solo"`.

**Como o papel chega.** O dono retira um `contradicts` (abaixo) só num terminal fora do Claude Code: `! omhl ...` dentro dele grava `claude`.

**Condições finas.** A tabela diz quais tipos; estas regras dizem em que condição:

- Os valores `spec-stale` e `accepted` de `resolution` são respostas do humano.
- `claude` não retira um node que é ponta de um `contradicts` vigente contra uma `decision`: isso fecharia o gate sem tocar na contradição.
- Mudar o `work_item` de um node em `contradicts` vigente é recusado a qualquer autor, porque esconderia a contradição do gate daquele work item.

### Divergência

Quando o agente foge da spec congelada, ele grava uma `divergence`:

| Campo | Valor |
|---|---|
| `source_ref` | O item da spec (`CMP-###` ou `CA-###`) ou o id da diretiva ou premissa |
| `text` | O previsto, o feito e o motivo |
| `work_item` | O work item da divergência |

### A retro

Depois do `close`, o agente propõe uma melhoria por item da retro. Cada proposta é de uma destas categorias, e só vira registro com a confirmação do humano:

- uma diretiva (`guideline`);
- uma premissa (`premise`);
- um ajuste de seção da spec (`spec-section`);
- um novo check, quando o padrão é mecânico. O check vira um arquivo em `.omhl/checks/`, num work item próprio, e o `omhl load` roda antes de qualquer `check run` ([AGENTS.md](../AGENTS.md)).

### A promoção na 3ª ocorrência

```bash
omhl report recurrences --format json
```

O agente sugere a promoção; o humano confirma; só então a `guideline` é gravada, com `confirmed_by`. As premissas de origem ficam como histórico. Antes de registrar uma premissa, o agente roda `omhl report recurrences --min 2` e reaproveita o texto exato de uma premissa anterior que significa a mesma coisa.

## 9. A emenda

Para corrigir um erro da spec depois da aprovação, siga a seção **Correcting the spec after approval** da skill [directives-flow](../plugin/skills/directives-flow/SKILL.md) do plugin — ela é o único dono do passo a passo.

Nunca tente editar a spec nem procure como descongelá-la.

A parte original (`part-NN.md` ou `parte-NN.md`) fica intacta. O valor vigente de um item é o da emenda aprovada de maior `NN` que o cita.

## 10. Ativação, bypasses e limites

### Ativação

A ativação seguiu esta ordem:

1. Compile e reinstale o `omhl` fora de qualquer worktree, num único binário no `PATH`, por exemplo em `~/.local/bin` ([README](../README.md), "Instalação").
2. Rode `omhl hooks install`.
3. Só então versione as entradas `PreToolUse` em `plugin/hooks/hooks.json`: `Edit|Write|MultiEdit` para o `spec-lock` e `Bash|Monitor|Agent|Task` para o `agent-role`.

Depois de puxar mudanças, recompile e reinstale o `omhl` do `PATH` antes de usar o plugin. Com um `omhl` velho, o congelamento fica sem efeito até a reinstalação. O mesmo vale para o binário ausente (saída `127`).

### Bypasses do gate

O gate é um freio, não uma parede. Estes caminhos o contornam:

- Uma branch criada fora do `Bash` do Claude Code (terminal, editor, outra ferramenta). O portão não a vê; a rede do `session-start` grava a marca depois.

O dono aceitou estes bypasses nesta entrega. Nenhum reforço entra agora.

### Limites

- Uma `divergence` aberta não bloqueia o `omhl gate-delivery` nem o `omhl close`: o gate não pergunta por divergência. Aceito para a v1; revisar com os dados do piloto.
- Uma violação de diretiva não bloqueia o PR. A tabela do PR a lista quando o code-reviewer ou o security-reviewer a gravam como `decision` com `contradicts` vigente (skill `review`, passo 7), com o autor marcado; a violação que nenhum revisor grava só a leitura do PR pelo dono cobre. Aceito para a v1; reavaliar no piloto.
- A razão de uma retirada de `contradicts` pelo verifier não fica no grafo. A razão fica na mensagem dele e na coluna de evidência da tabela do PR.
- O hook `agent-role` protege contra o erro do agente, não contra a má-fé. Limites conhecidos, um por linha:
  - Formas montadas de propósito mudam o `OMHL_ROLE` sem negação: o nome montado por expansão (`declare "$N"=x`), o laço `for OMHL_ROLE in ...` e a expansão `${OMHL_ROLE:=valor}`.
  - Uma substituição ou grupo dentro de outro (`echo $(echo $(export OMHL_ROLE=x))`) não é relido para o papel, e as grafias que só o zsh aceita também não.
  - A crase aninhada e escapada (`` `echo \`...\`` ``) não é relida (N8).
  - A substituição sem fechamento (`$(` sem `)`) não é relida (M15).
  - As formas raras de gravar numa variável não são verificadas: `read`, `printf -v`, `mapfile`, `readarray`, `getopts`, `wait -p` e `declare -n <nome>=OMHL_ROLE`.
  - As grafias indexadas do nome do papel (`OMHL_ROLE[0]=x`, `unset 'OMHL_ROLE[0]'`) não são negadas.
  - As formas aritméticas e compostas atribuem o papel sem negação: `let OMHL_ROLE=...`, `(( OMHL_ROLE=... ))`, `select OMHL_ROLE in ...` e `coproc OMHL_ROLE { ...; }`.
  - O `eval` e o `env -S` mudam o papel sem negação: o texto que eles montam não é relido.
  - Com o `GH_REPO` da sessão já apontando para outro repositório, um comando que troca o `GH_REPO` na mesma linha (`export GH_REPO=<este projeto>; gh pr merge 12`) passa pelo guarda do merge, que lê o valor da sessão; é uma forma montada de propósito, fora do escopo do agente honesto (decisão do dono, 2026-12-04). O guarda lê o `GH_REPO` do processo do hook, então um `GH_REPO` exportado pelo perfil do shell com outro valor, ou um `env -u GH_REPO`, também fica fora do que ele vê.
  - Os leitores aprovados junto do `omhl` não têm limite de arquivo: `omhl list; head ~/.netrc` é aprovado sem prompt. As regras `deny` do usuário continuam valendo (decisão do dono, 2026-12-24).
  - A anotação do `role-lost` guarda o comando inteiro em texto puro, na pasta privada do usuário, e a da sessão principal inclui qualquer comando que cite `append` enquanto há anotação de papel viva. A anotação vencida só é apagada quando a próxima é gravada (decisão do dono, 2026-12-24).
  - Dois hooks `PreToolUse` que devolvem `updatedInput` para o mesmo comando: só uma das reescritas vale (N4). Quando a que vence não é a do `agent-role`, o papel some, e o `omhl append` recusa com `role-lost`. A recusa não vê o caso em que o outro hook troca palavras do comando e o pedido vem de um arquivo (`cat p.json | omhl append` virando `rtk read p.json | omhl append`): o registro sai como `claude` (decisão do dono, 2026-12-24). Sem `/proc`, só o pedido escrito no próprio comando é conferido. Um comando `omhl` chamado de dentro de um script que a linha não cita (`. ./s.sh`), de outra linguagem (`python3 -c`) ou de um programa que o hook não lê como embrulho (`find -exec`, `flock`, `sudo`) não recebe o papel nem é conferido. O hook reconhece o `omhl` pelo nome do arquivo, então outro programa chamado `omhl` por caminho absoluto é aprovado. A aritmética sobre o argumento do comando anterior (`omhl get 'y[$(cmd)]'; omhl get $((_))`) também é aprovada e roda o comando. Se a sessão principal pede uma gravação que não chega a rodar e depois um papel perde o papel com o mesmo pedido, o registro sai como `claude`.
- O guarda do merge (`command-guard` e `mcp-merge-guard`) só nega o merge deste projeto, com a integração ligada:
  - Sem marcador de projeto, sem a tabela `[provider]` no `workflow.toml` ou fora de um repositório git, ele libera `gh pr merge` e o merge por MCP.
  - Um merge cujo alvo (`-R`, `--repo`, URL ou `GH_REPO`) é outro repositório passa.
  - As formas de ajuda (`gh pr merge --help`, `gh pr merge -h`) passam.
  - Com um `workflow.toml` inválido, ele nega `gh pr merge` e o merge por MCP com o erro de configuração; os demais comandos do `command-guard` não são negados.
- A spec vive no diretório principal, fora do git. Ela não vai com um clone e some com o diretório.
- Uma branch `wi-` criada fora do Claude Code não passa pelo `branch-birth`. Se uma branch criada fora dele for apagada antes do próximo `session-start` e sem nenhum evento de spec no meio, também não deixa marca: é o residual do congelamento. Dentro do Claude Code, o hook roda também quando a linha do `Bash` falha depois de criar a branch.
- O hook decide no instante da checagem. Se o alvo de um link simbólico mudar depois dela e antes da escrita (TOCTOU), o hook não detecta a troca.
- Depois de reconhecer a spec (marcador válido achado e `specs.dir` casando), uma falha de git ou de leitura (binário `git` ausente, `.git/config` com erro, pasta de spec ilegível ou com mais de 10 000 entradas) nega com `spec-lock-unavailable` em vez de liberar. As chamadas de git de uma execução dividem um orçamento de 6 segundos, menor que o `timeout` de 10 segundos do `hooks.json`; estourado, a razão diz `git timed out` e pede para tentar de novo. Antes do reconhecimento nada muda: sem marcador, sem pasta `wi-<id>__<slug>`, outra ferramenta ou stdin que não é JSON seguem liberando. Também libera o payload do hook acima de 1 MiB: o hook imprime `input-too-large` no stderr e a edição passa, sem avaliar nenhuma regra; é um limite conhecido (a trava é freio, não cofre), pois ninguém grava 1 MiB numa parte de spec por deslize.
- O marcador inválido (conteúdo inválido, link, FIFO ou arquivo ilegível) é pulado, e a subida continua até o primeiro marcador válido; um marcador válido sob `.omhl/` também é pulado, porque não é raiz de projeto. Só libera, com a linha de erro do primeiro marcador pulado no stderr, quando nenhum marcador válido existe acima, inclusive o quebrado pelo dono fora do Claude Code (terminal, editor, `git checkout`). Um subprojeto aninhado com o marcador quebrado é julgado pelo projeto de cima. O hook não apaga nem corrige marcador; a limpeza dos já plantados é uma faxina manual única.
- O `.omhl/workflow.toml` principal (o de `<pasta principal do git>/.omhl/`, de onde a política é lida) também é avaliado: as ferramentas do `matcher` do `spec-lock` (`plugin/hooks/hooks.json`) que mudariam o `specs.dir` efetivo enquanto algum work item tem spec congelada (branch local `wi-<id>__*` ou marca `.frozen` em qualquer pasta `wi-*` do `specs.dir` antigo, mesmo com a branch apagada) são negadas com `spec-dir-frozen`, para mover a pasta de specs não soltar a trava. O dono muda a chave num terminal, fora do Claude Code; outras chaves (`specs.max_lines`, por exemplo) seguem editáveis. O `specs.dir` antigo e o novo valem o padrão quando o arquivo está ausente, ilegível, é link, passa de 64 KiB, não é UTF-8 ou é inválido, então gravar lixo sobre um arquivo com `dir` customizado nega, e sobre um arquivo padrão libera. Se o hook não consegue calcular o conteúdo novo (campo ausente no payload, arquivo que falta, `old_string` que não casa), nega com `spec-lock-unavailable` e o passo `reading the new content of workflow.toml`. Como a ferramenta pode normalizar CRLF para LF, as trocas de `Edit` e `MultiEdit` são testadas nas versões do texto com e sem a normalização, e a negação vale se qualquer uma muda o `specs.dir`; outra normalização, como a das aspas curvas, falha para o lado seguro. Depois do primeiro work item, o `specs.dir` fica fixo pelo Claude Code. O `workflow.toml` de uma worktree ligada não é avaliado: a mudança de `specs.dir` feita nela vale quando o PR é mergeado na `main`, e a barreira ali é o review do diff.
- Num projeto omhl (marcador válido acima do caminho; o marcador sob `.omhl/` não conta), as ferramentas do `matcher` do `spec-lock` (`plugin/hooks/hooks.json`) em qualquer caminho com um componente `.git` abaixo da raiz do marcador são negadas com `git-dir-protected`, para o agente não redirecionar nem quebrar o git por ferramenta de arquivo e furar as travas da spec e do `specs.dir` (`.git/commondir`, `.git/config`, um `.omhl/.git/` falso). A regra é lexical: não chama git, não gasta o orçamento de 6 segundos e vale com o git quebrado; `.gitignore`, `.github` e `foo.git` não casam, e fora de um projeto omhl o caminho com `.git` é liberado. O dono muda o `.git` num terminal, fora do Claude Code. O agente também deixa de criar `.git/hooks/*` e de editar `.git/info/exclude` por ferramenta de arquivo.
- As ferramentas do `matcher` do `spec-lock` (`plugin/hooks/hooks.json`) sobre um `.omhl.toml` que hoje é marcador válido (o mesmo critério de `find_marker`: até 4096 bytes, UTF-8, versão e tenant) são negadas com `marker-protected` quando o resultado deixaria de ser marcador válido, porque esse marcador ancora as travas da spec, do `specs.dir` e do `.git`. Entra também o marcador de um subprojeto, mas não o `.omhl.toml` novo nem o inválido (trocar um inválido por um válido libera) nem um sob `.omhl/`. A regra roda por último (onde as outras já negam, o código delas vale), não chama git e usa as mesmas versões de CRLF do `workflow.toml`; o conteúdo novo que não se calcula nega com `spec-lock-unavailable` e o passo `reading the new content of .omhl.toml`. O marcador quebrado pelo dono fora do Claude Code segue soltando as travas (specs, `specs.dir` e `.git`) enquanto estiver quebrado.
- As regras do `workflow.toml`, do `.git` e do marcador não alcançam um projeto cujo marcador fica numa subpasta do repositório (o `workflow.toml` dele não é o de `<pasta principal do git>/.omhl/`, e o `.git` da pasta principal fica acima do marcador) nem um sistema de arquivos sem distinção de caixa (macOS; pasta do Windows no WSL), em que `.OMHL/workflow.toml`, `.GIT` e `.OMHL.TOML` são os mesmos arquivos e os filtros não os reconhecem.
- As travas protegem contra deslize, não contra agente hostil: o `Bash` fica fora do `spec-lock`, então mudar o `.git` ou o `.omhl.toml` por ele segue possível. Limites conhecidos, um por linha: um `Write` em `.claude/settings*.json` com `"disableAllHooks": true` desliga o hook se o Claude Code recarregar o arquivo na sessão sem pedir permissão (não verificado); um `git` falso num executável gravável antes de `/usr/bin` no `PATH` (baixa probabilidade, não verificado); um repositório bare com worktrees ligadas (`repo.git`), em que o `main_dir` vira o pai de `repo.git` e o layout parece não ser suportado hoje.
- Com `specs.dir` customizado, um marcador válido plantado na pasta de specs (fora de `.omhl/`) solta a trava só com `Write`: um repositório bare falso (`HEAD`, `objects/`, `refs/`) na pasta de specs ou numa pasta entre ela e a raiz, que o git aceita sem nenhum componente `.git`, e o git quebrado por `[core` em `~/.gitconfig` ou `$XDG_CONFIG_HOME/git/config`, fora do projeto. É o resíduo documentado, com um teste `residual` para cada forma.
- Os hooks do plugin passam pelo `plugin/hooks/omhl-hook.sh`, que decide por hook o que fazer quando falta o binário. Sem o binário `omhl` no `PATH`, o `spec-lock` bloqueia só num projeto marcado com `.omhl.toml`, e o `agent-role`, o `session-start` e o `subagent-start` saem com `exit 0` em silêncio. O `|| exit 2` do `spec-lock` e o `|| exit 1` do `agent-role`, dentro do script, valem só para o binário presente que falha: pânico ou saída `1` no `spec-lock` bloqueia toda escrita por ferramenta de arquivo, e o `agent-role` segue liberando (a negação normal sai por JSON com saída `0`). O hook encerrado pelo prazo do Claude Code ainda libera (só a saída `2` bloqueia). Duas aproximações conhecidas do ramo sem binário: o `PATH` do hook pode não ter o `omhl` enquanto o do `Bash` tem (a pasta `bin/` do plugin e o `CLAUDE_ENV_FILE` chegam só ao `Bash`); e o marcador é procurado a partir do diretório da sessão, não do arquivo editado, e só por existência (o binário valida tamanho, UTF-8, versão e tenant), então uma edição fora do projeto numa sessão marcada é bloqueada a mais e um projeto marcado vizinho passa a menos.
- O `spec-lock` acha o checkout pela raiz do `.omhl.toml`, não pela pasta do arquivo. Numa worktree ligada aninhada dentro do diretório principal e sem `.omhl.toml` próprio (branch anterior ao marcador), o marcador achado é o do principal, `linked_worktree` sai falso e o `spec-in-linked-worktree` não dispara. O caminho padrão `.worktrees/` fica dentro do diretório principal: a worktree recebe o `.omhl.toml` versionado da branch, e só uma branch anterior ao marcador cai neste caso.

## 11. Diretivas: `kind`, âncora e retirada

### O `kind` da diretiva

**Migração.** Se um arquivo de `.omhl/guidelines/` não tem `kind`, acrescente `kind = "business"` ou `kind = "architecture"` ao arquivo e rode o `omhl load` de novo.

### A relação `rests-on`

`rests-on` diz em que um node se apoia.

Uma diretriz declara as diretrizes em que se apoia na chave opcional `rests_on` do TOML (ids `guidelines.<slug>`), e `omhl load` grava a relação. Remover um item do TOML não retira a relação, só a lista como relação órfã.

`rests-on` e `supports` são relações distintas, em direções opostas.

### `omhl guideline retire`

**Antes de retirar:** a retirada é definitiva e vale para todos os clones e branches, porque o banco é do usuário e é append-only. O arquivo da diretiva não precisa ter sido apagado: retire quando o dono concordar.

**Motivo e destino.** O `--reason` é obrigatório: pergunte ao dono por que a diretiva sai e passe a resposta. O `--by` diz o que ocupou o lugar dela, uma diretiva em vigor ou um check gravado; sem ele, a retirada é aceita com o aviso `retired-without-destination`. Os dois aparecem no `omhl get` da diretiva retirada. Se o check que ocupou o lugar for retirado depois, o `omhl check retire` avisa com `retired-check-was-destination` que nada mais cobre a regra.

Retirar uma diretiva em que decisões se apoiam é aceito, e as decisões que só tinham esse apoio passam a reprovar `decisions-anchored` até ganharem outro.

## 12. O ciclo com os agentes

O ciclo desta seção é o da seção 1 com os papéis nomeados e a volta de consenso. A sessão principal chama um agente por vez, como `oh-my-hexflow:<papel>`.

**Antes do passo 1.** Em `feat` e `fix`, a sessão principal conduz a entrevista de negócio com o dono (skill [`interview`](../plugin/skills/interview/SKILL.md)): rodadas de perguntas até a ambiguidade chegar a 20% por padrão, e só então o passo 1 grava o work item e as premissas de negócio confirmadas. Nos outros prefixos a entrevista só roda a pedido do dono. O estado das rodadas fica em `.omhl/notes/`, fora do banco e fora da spec.

**Caminho leve (`chore` e `docs`).** Não há spec: o consenso fica nos passos 2 e 3 (o critic só no modo do passo 3), sem planner nem voltas e sem os passos 4 a 7, e o passo 8 se reduz ao `omhl gate-worktree`.

**O ciclo como dado e a vista por papel.** O [`cycle.md`](../plugin/skills/directives-flow/references/cycle.md) traz, além da prosa dos passos, um bloco `omhl-cycle` com o número, o nome e os papéis de cada passo; a revisão confere que o bloco e a prosa concordam. Cada agente pré-carrega a skill `role-<papel>` pelo campo `skills:`, que lista os comandos `omhl` do papel por passo, e as páginas de comando de `directives-flow/references/` e `review/references/` abrem com a tabela de quem roda o comando e em qual passo. As skills de CLI antigas (consulta, checks e fechamento) foram dissolvidas nessas skills. A decisão, as medições do canal `skills:` e os limites estão no [ADR 0011](adr/0011-skills-por-papel-e-entrevista-antes-do-work-item.md).

### Os passos do ciclo

Os passos, o bloco `omhl-cycle`, o caminho leve e o fluxo autocontido têm um só dono: o [`cycle.md`](../plugin/skills/directives-flow/references/cycle.md). Esta página não os repete, para que uma mudança no ciclo se faça num lugar só. Os limites de voltas estão nas skills [`plan-consensus`](../plugin/skills/plan-consensus/SKILL.md) e [`review`](../plugin/skills/review/SKILL.md).

### O que cada passo grava

- A sessão principal grava o que couber a ela, por exemplo um gap para cada pergunta em aberto.

### O idioma dos agentes

O texto que o agente lê (agentes, skills, spec e registros) é inglês; o idioma da pessoa vale só no texto dirigido a ela. Os agentes do plugin recebem esse idioma pelo hook `SubagentStart` (`omhl hook subagent-start`, com `matcher` `^oh-my-hexflow:`). O valor vem da opção `language` do plugin, que o Claude Code pergunta na instalação e mostra em `/config`; sem ela, da chave `language` dos settings, na precedência do próprio Claude Code. Um repositório que versiona `language` define o idioma dos agentes de quem trabalha nele, e só a opção do plugin o sobrepõe. A sessão principal segue só o `language` do Claude Code: uma segunda ordem de idioma brigaria com a que o próprio Claude Code injeta. O pedido de delegação nomeia o idioma da conversa como reserva do hook.

### O hook `agent-role`

- **A chamada com `name` a um agente do plugin.** Com `name` na chamada da tool `Agent`, o Claude Code não pré-carrega a skill declarada em `skills:` do agente, e ele começaria sem a vista do seu papel; por isso o hook nega essa chamada.
- **Como o papel chega ao `omhl`.** O hook reescreve a linha como `export OMHL_ROLE=omhl:<papel>; <comando>`, então pipe, `cd`, várias chamadas e várias linhas levam o mesmo papel. Ele anota o comando que grava; um `omhl append` sem papel que case com a anotação é recusado com `role-lost`, salvo se o hook viu a sessão principal pedir a mesma gravação enquanto a anotação estava viva. A anotação sai quando o `append` chega com o papel, gravando ou não.
- **O que o hook aprova sozinho.** A linha em que há `omhl` dentro da matriz e, fora ele, só `cd`, `head`, `tail`, `grep` e `wc`, sem nada aninhado, sem atribuição dentro de `${...}` e sem saída para arquivo. A chamada por caminho relativo ou com `PATH=` ou `LD_*=` na frente não é aprovada. As demais linhas são reescritas sem decisão de permissão e seguem o fluxo normal do Claude Code.
- **O que o agente portado roda.** O arquivo `plugin/agents/<papel>.md` traz no frontmatter o `omhl-allow` com os comandos do papel. Com o `allow`, o Claude Code pula o prompt de permissão da linha nos modos `default` e `auto`, salvo regra `deny` ou `ask` das configurações do dono e as ações que nenhum modo aprova ([doc de hooks do Claude Code, "PreToolUse decision control"](https://code.claude.com/docs/en/hooks)).
- **A matriz tem cópias que um teste mantém iguais:** a matriz compilada no `omhl` (`nodes`, `relations`, `retire`, com as condições finas do `append`), o `omhl-allow` de cada agente (`commands` e as listas do `append`) e a tabela única de `docs/directives-flow.md` (seção 8). A decisão e o limite estão no [ADR 0008](adr/0008-papel-do-agente-imposto-por-hook-e-matriz.md).
