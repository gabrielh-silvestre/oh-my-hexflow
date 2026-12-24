# oh-my-hexflow

oh-my-hexflow é um fluxo opinativo de desenvolvimento agentic multiagente construído sobre grafos.

O que diferencia o oh-my-hexflow é registrar decisões, planos e execuções num grafo, para manter as entregas alinhadas — tecnicamente e com o negócio — no longuíssimo prazo.

O vocabulário (record, tenant, node, gate, extension, projection) está em
[GLOSSARY.md](GLOSSARY.md). Quem desenvolve o plugin encontra o que precisa em
[CONTRIBUTING.md](CONTRIBUTING.md).

## Requisitos

### Obrigatório

- `git` 2.31 ou mais novo no `PATH`, porque `attest`, `gate-delivery` e `close` leem o commit atual. O `omhl` usa `git rev-parse --path-format=absolute`, que nasceu no 2.31.
- Um `sh` POSIX, que roda o script dos hooks do plugin.
- `HOME` ou `XDG_DATA_HOME` definido, para o `omhl` achar o banco.
- Claude Code 2.1.295 ou mais novo, para o plugin, porque o guarda do merge pelo MCP usa `onFailure: "block"`. Numa versão anterior o campo é ignorado, e uma falha ou um timeout desse hook deixa o merge passar.
  - O `command-guard` e o `branch-birth`, de matcher `Bash`, só veem os comandos da tool `Monitor` a partir do Claude Code 2.1.314. Numa versão anterior esses comandos passam por eles sem guarda; o `agent-role` cobre o `Monitor` em qualquer versão.
  - O `CLAUDE_CODE_SESSION_ID` só chega ao `Bash` a partir do Claude Code 2.1.132. Numa versão anterior, o `omhl` grava o marcador `outside-claude-code` no lugar do id da sessão.
- Só Linux; o WSL conta como Linux, e o macOS e o Windows não são suportados. O binário pronto é só para Linux x86_64.

### Só para compilar do fonte

- Um compilador C.
- A toolchain Rust fixada no `rust-toolchain.toml`.

### Opcional

- Worktrunk e GitHub: o `omhl` não depende de nenhum dos dois para rodar.
- `gh` 2.48.0 ou mais novo, autenticado: só para o `omhl merge`, num projeto que declara `[provider]`.

O plugin foi testado só no Linux e no WSL.

## Instalação

1. Instale o binário pronto (Linux x86_64) em `~/.local/bin`:

   ```bash
   [ "$(uname -sm)" = "Linux x86_64" ] && mkdir -p ~/.local/bin && (cd "$(mktemp -d)" && curl -fsSLO https://github.com/gabrielh-silvestre/oh-my-hexflow/releases/latest/download/omhl-x86_64-unknown-linux-musl.tar.gz && curl -fsSLO https://github.com/gabrielh-silvestre/oh-my-hexflow/releases/latest/download/omhl-x86_64-unknown-linux-musl.tar.gz.sha256 && sha256sum -c omhl-x86_64-unknown-linux-musl.tar.gz.sha256 && tar -xzf omhl-x86_64-unknown-linux-musl.tar.gz -C ~/.local/bin omhl)
   ```

   O `.sha256` prova que o arquivo chegou inteiro, não quem o gerou: ele vem do mesmo release.

   Em outro ambiente Linux, compile do fonte e copie o binário, fora de qualquer worktree:

   ```bash
   cargo build --release
   cp target/release/omhl ~/.local/bin/omhl
   ```

   Para atualizar, rode o mesmo comando de novo.
   O `~/.local/bin` precisa estar no `PATH` do processo do Claude Code; reinicie a sessão depois de instalar.

2. Instale o plugin pelo marketplace do GitHub, numa sessão do Claude Code:

   ```text
   /plugin marketplace add gabrielh-silvestre/oh-my-hexflow
   /plugin install oh-my-hexflow@oh-my-hexflow
   ```

   O marketplace instala só o plugin, não o `omhl`: o plugin lê o `omhl` do `PATH` (passo 1).

3. Opcional: instale o `omhl-panel`, que mostra no navegador as diretivas e os checks gravados de um projeto, só para leitura (Linux x86_64 com glibc 2.28 ou mais nova e kernel 4.18 ou mais novo):

   ```bash
   [ "$(uname -sm)" = "Linux x86_64" ] && mkdir -p ~/.local/bin && (cd "$(mktemp -d)" && curl -fsSLO https://github.com/gabrielh-silvestre/oh-my-hexflow/releases/latest/download/omhl-panel-x86_64-unknown-linux-gnu.tar.gz && curl -fsSLO https://github.com/gabrielh-silvestre/oh-my-hexflow/releases/latest/download/omhl-panel-x86_64-unknown-linux-gnu.tar.gz.sha256 && sha256sum -c omhl-panel-x86_64-unknown-linux-gnu.tar.gz.sha256 && tar -xzf omhl-panel-x86_64-unknown-linux-gnu.tar.gz -C ~/.local/bin omhl-panel)
   ```

   Com o `~/.local/bin` no `PATH` do terminal, rode dentro de um projeto com `.omhl.toml`, depois que o `omhl` já gravou algo nesta máquina:

   ```bash
   omhl-panel
   ```

   Ele imprime o endereço e tenta abrir o navegador; se não abrir, use o endereço do terminal. `Ctrl+C` encerra. Para atualizar, rode o comando de instalação de novo.

Para usar num projeto o que já está na `develop` e ainda não virou versão, veja [Instalação experimental](docs/experimental-install.md).

### Avisos de início de sessão

O plugin avisa no início da sessão, com o comando para corrigir, nos casos abaixo:

- O `omhl` não está no `PATH`: os hooks ficam inativos. Num projeto marcado com `.omhl.toml`, a edição de arquivos é bloqueada até você instalar o binário.
- O `omhl` é mais velho que a versão em `plugin/hooks/min-omhl-version`: atualize com o mesmo comando.
- Num projeto marcado com `.omhl.toml`, o `git` não está instalado: instale o `git` 2.31 ou mais novo.
- Num projeto marcado com `.omhl.toml`, o `git` é anterior ao 2.31: atualize o `git`.

Skills de orquestração dos agentes, em `plugin/skills/`:

| Skill | O que cobre |
|---|---|
| `project-setup` | O setup guiado de um projeto novo: descobre a pasta, entrevista o dono, mostra um resumo com os textos exatos, pede uma aprovação e entrega tudo ao [`omhl setup`](plugin/skills/project-setup/references/setup.md). |
| `interview` | A entrevista de negócio com o dono, antes do work item: placar de ambiguidade, rodadas de perguntas e a gravação do work item e das premissas confirmadas. |
| `plan-consensus` | O consenso do plano: chama o analyst, o planner, o architect e o critic em sequência, limita as voltas, escala o impasse ao dono e retira os `contradicts` resolvidos antes do `spec validate`. |
| `review` | A revisão da entrega: chama o code-reviewer, o security-reviewer e o verifier, grava os achados, monta a tabela do PR e confere o `gate-delivery`. Traz também a referência dos checks mecânicos e do fechamento do work item. |

As skills `role-*` não são chamadas pela sessão: são as vistas por papel, pré-carregadas pelos agentes do plugin.

O ciclo passo a passo, com os dois fluxos (fluxo com papéis e fluxo autocontido) e o diagrama, está em
[docs/directives-flow.md](docs/directives-flow.md), seção 12, e em
[cycle.md](plugin/skills/directives-flow/references/cycle.md).

## Marcar um projeto

Num projeto novo, ainda sem código, peça numa sessão do Claude Code para configurar um projeto novo com o
omhl: a skill [project-setup](plugin/skills/project-setup/SKILL.md) cria o marcador e o resto. Para marcar à
mão, crie o marcador `.omhl.toml` na raiz do repositório.

A opção `--db` troca o caminho do banco, mas o
`omhl` recusa (`db-inside-project`) um banco dentro da raiz do projeto: a pasta
`blobs/` ao lado dele sujaria a árvore que o `check run` atesta.

## Primeiros passos

1. Grave uma guideline:

   ```bash
   echo '{"items":[{"body":{"kind":"node","id":"guidelines.tone","type":"guideline","data":{"kind":"architecture","text":"Write short commit subjects.","confirmed_by":{"by":"person:me","question":"Adopt short commit subjects?","answer":"yes"}}}}]}' \
     | omhl append
   ```

2. Leia o node de volta:

   ```bash
   omhl get guidelines.tone
   ```

3. Veja o contexto que a próxima sessão recebe:

   ```bash
   omhl render
   ```

4. Verifique a cadeia de hash do tenant:

   ```bash
   omhl verify
   ```

## Comandos

| Comando | O que faz |
|---|---|
| [`setup <pasta>`](plugin/skills/project-setup/references/setup.md) | Configura um projeto novo a partir do pedido aprovado, lido do stdin, e retoma sozinho um setup parado. Com `--check <tenant>`, só diz o que a pasta, a máquina e o nome permitem |
| `check retire <check-id>` | É definitivo e vale para todos os clones e branches: o id não volta. Se a branch ou a worktree é anterior ao check, faça rebase sobre a `main` (ou restaure o arquivo) em vez de aposentar |
| `guideline retire <id> --reason "<motivo>" [--by <id-novo>]` | Grava por que a diretiva sai. Com `--by`, grava também a diretiva ou o check que ocupa o lugar dela; sem ele, avisa que nada ocupou. O `omhl get` mostra os dois. É definitivo e vale para todos os clones e branches |

A interface do agente é a CLI.

## Extensions e projeção

O formato dos arquivos e as regras estão em
[docs/extensions-and-projection.md](docs/extensions-and-projection.md).
Arquivos prontos para copiar para o `.omhl/` do projeto estão em
[plugin/examples/README.md](plugin/examples/README.md); o que o plugin impõe, o
que é opcional e o que é só deste repositório está em
[docs/plugin-and-project-boundary.md](docs/plugin-and-project-boundary.md).

## Telemetria local

O `omhl` registra, só nesta máquina, os comandos e hooks que rodam num projeto
marcado; nada é enviado. O `omhl report usage` mostra como os agentes o usam:
o que é recusado, o que se repete e o que demora. O que é guardado, onde, como desligar e como apagar
estão em [docs/telemetry.md](docs/telemetry.md).

## Fluxo por diretivas e premissas

O humano define diretivas e premissas; o agente escreve a spec a partir delas.
O ciclo vai da premissa confirmada ao gate de criação da worktree, à spec
congelada, à emenda e à retro do `close`. Os comandos, o `workflow.toml`, os
códigos de erro e os limites estão em
[docs/directives-flow.md](docs/directives-flow.md).

## Checks mecânicos

Um check com o campo `run` é mecânico. A tabela de falhas, o escopo
dos hooks, a interrupção por sinal e o ajuste de timeouts estão em
[docs/mechanical-gates.md](docs/mechanical-gates.md).

### Escrever um check

- Um comando por check. Não junte comandos num `run` (`sh -c "a && b"`, `;`,
  `2>&1`): crie um check por comando e ordene com `after`.

### Instalar os hooks

```bash
omhl hooks install
```

Rode-o uma vez em cada clone: ele aponta o `core.hooksPath` do clone para a pasta de hooks do usuário. Os scripts ficam nessa pasta, que todo clone usa; por isso, numa atualização que reescreve os scripts, uma rodada conserta todos os clones.

- Rode `omhl hooks install` com um binário fora de
  qualquer worktree e fora de `target/` (`cargo install` ou uma cópia em
  `~/.local/bin`).

### Branches

- A `main` nunca recebe alteração direta.

### O que faz um hook falhar

- **Escopo do `pre-push`.** Não se empurra outra branch sem trocar de
  checkout.
- **Arquivo fora do stage.** Faça
  o stage, o commit, ponha no `.gitignore` ou apague.
- **Arquivo rastreado alterado pelo hook.** Restaure o arquivo com `git checkout -- <arquivo>` e repita,
  ou faça commit da mudança, se quiser mantê-la.

### Recuperar uma attestation

Com a árvore
limpa, rode o evento à mão na branch do work item:

```bash
omhl check run --event before-commit
```

### Autoria

O hook é um freio, não uma parede: um agente que escapa dele
continua indistinguível da sessão principal. O hook protege contra o erro do agente, não contra a má-fé: o
[ADR 0008](docs/adr/0008-papel-do-agente-imposto-por-hook-e-matriz.md) tem os
limites.

Se o TOML do disco diverge do banco ou ficou inválido, corrija o arquivo e
rode `omhl load`. Detalhes em
[docs/mechanical-gates.md](docs/mechanical-gates.md).

## Avisos de atualização

Uma entrada por mudança que exige ação de quem atualiza, a mais nova primeiro.

### v0.7.0: setup guiado de projeto novo

A skill [project-setup](plugin/skills/project-setup/SKILL.md) e o comando
[`omhl setup`](plugin/skills/project-setup/references/setup.md) configuram um projeto novo. O que muda para quem atualiza:

1. Atualize o binário junto com o plugin: a versão mínima do `omhl` passa a ser a 0.7.0.
2. O contexto do início da sessão e o `omhl render` passam a listar só os ids das diretivas e os work items, sem textos, decisões, premissas nem checks. Leia cada um com `omhl get <id>`. Quem lia o texto ou o `omitted` por script precisa ajustar ([render](plugin/skills/directives-flow/references/render.md)).
3. Os exemplos de diretiva `commit-policy`, `measure-before-performance-ceiling` e `one-decision-per-turn` saem do plugin. A cópia que o projeto já tem em `.omhl/guidelines/` continua valendo.
4. Os agentes do plugin passam a poder encadear o `omhl` com outros comandos. Uma linha só com o `omhl` do papel e `cd`, `head`, `tail`, `grep` ou `wc`, sem saída para arquivo, é aprovada sem pedir permissão, mesmo lendo arquivo fora do projeto: proteja com regra `deny` o que não pode ser lido.
5. Se outro hook `PreToolUse` do Bash reescreve comandos, o `omhl append` de um agente pode ser recusado com `role-lost`, e nada é gravado. Configure esse hook para não tocar em comandos que citam `omhl`.

### v0.6.0: work items aninhados, fluxo autocontido e telemetria local

Um work item pode ser dividido em filhos, cada um com spec, branch e PR próprios, entregues na branch do pai; o passo a passo está em [nested-work-items.md](plugin/skills/directives-flow/references/nested-work-items.md). O work item também passa a aceitar o campo opcional `flow` (`"solo"` ou `"roles"`), e o `omhl` passa a registrar telemetria na máquina. O que muda para quem atualiza:

1. Instale o binário v0.6.0 antes de atualizar o plugin. Um binário anterior recusa o que o plugin novo grava e chama: o campo `flow`, a `division` de um work item, o desfecho `no-amendment-needed` de uma divergência, o `basis` de uma premissa técnica e o `omhl tree`.
2. Só depois dele declare as chaves novas: a tabela `[nesting]` ou `[telemetry]` no `.omhl/workflow.toml` e `rests_on` no TOML de uma diretriz. Um binário anterior recusa cada uma.
3. Use o binário novo em tudo o que abre o mesmo banco: um binário anterior não lê um registro com campo que não conhece e falha com `invalid-body` ([architecture.md](docs/architecture.md)).
4. A telemetria local vem ligada em todo projeto marcado e nada é enviado. Para desligar, declare `enabled = false` em `[telemetry]`; o que é guardado está em [telemetry.md](docs/telemetry.md).
5. O `omhl guideline retire` passa a exigir `--reason "<motivo>"`: ajuste os scripts que o chamam.
6. O `git` que o `omhl` chama recebe um ambiente reduzido; no `fetch` seguem o agente SSH, os proxies e o token do GitHub. Um credential helper ou uma configuração de rede que dependa de outra variável precisa passar para o gitconfig.

### v0.5.0: correção automática no commit e checks fora do contexto

Checks mecânicos de `before-commit` passam a aceitar o campo opcional `fix`, e o hook `pre-commit` passa `--pre-commit`. Os checks mecânicos saem do contexto da sessão e do `omhl render`. O que muda para quem atualiza:

1. Instale o binário v0.5.0 antes de reinstalar os hooks ou de declarar `fix` nos checks.
2. Rode `omhl hooks install` para regenerar os scripts `pre-commit` e `pre-merge-commit` (veja [Instalar os hooks](#instalar-os-hooks)).
3. Se você declarar `fix` num check, rode `omhl load` no checkout que tem o arquivo alterado, antes do próximo `check run`.
4. Para ver os checks do projeto, use `omhl list --type check`; os nativos ligados estão em `[native]` do `.omhl/workflow.toml`.

### Integrações opcionais: hooks do git declarados e GitHub pelo `gh`

O plugin ganha hooks novos e o `.omhl/workflow.toml` aceita as tabelas `[git]`, `[creation_gate]`, `[provider]` e `[worktree]`, todas opcionais. O que muda para quem atualiza:

1. Instale o binário novo antes de atualizar o plugin. Com o binário anterior, os hooks novos dão erro de hook em todo `Bash` e o merge pelo MCP é negado até a troca do binário; o binário anterior também recusa um `workflow.toml` com as tabelas novas.
2. Rode `omhl hooks install` de novo em cada clone: o conjunto ganha o script `post-merge`.
3. Para usar `omhl merge`, declare `[provider]` e tenha o `gh` 2.48.0 ou mais novo, autenticado no host do projeto.

### A `develop` sai do binário: cada projeto declara as suas branches

O binário não trata mais a `develop` como branch embutida. Cada projeto declara a integração e as exceções em `[branch]` do `.omhl/workflow.toml` do diretório principal. O que muda para quem atualiza:

1. Declare `[branch]` para manter o comportamento de hoje: sem a declaração, um commit na `develop` é recusado com `branch-name-invalid`. No exemplo, `poc/*` não roda checks e a `develop` pede a marca:

   ```toml
   version = 1

   [branch]
   integration = "develop"

   [[branch.exception]]
   pattern = "poc/*"
   mode = "skip"

   [[branch.exception]]
   pattern = "develop"
   mode = "dry-run-with-mark"
   ```

2. A marca e os códigos têm nomes novos, sem alias: a primeira linha da marca é `omhl-commit-mark v1`, no arquivo `omhl-commit-mark` da pasta git da worktree, e os códigos são `commit-mark-missing` e `commit-mark-unavailable`. A marca antiga `omhl-develop-mark` é ignorada.
3. O formato do nome da branch pode ser declarado em `branch.format`; trocar um formato já declarado é só do dono.
4. A base da revisão do `gate-delivery` e do `close` vem de `branch.integration`.
5. Um binário anterior recusa o `workflow.toml` com `[branch]`: instale o binário novo antes de o `[branch]` chegar ao diretório principal.

### Os checks viram a interface do projeto

O evento, o comando e o gate agora se chamam `before-push`, `gate-delivery` e `delivery`. O que muda para quem atualiza:

1. Rode `omhl hooks install` uma vez por usuário: o `pre-push` instalado precisa ser reescrito (veja [Instalar os hooks](#instalar-os-hooks)).
2. Rode `omhl load` depois de atualizar, para os checks guardados tomarem os nomes novos de evento.
3. As 2 guidelines `one-decision-per-turn` e `commit-policy` saem do plugin. Quem as cita as declara em `.omhl/guidelines/`.
4. As 5 variáveis de toolchain do Rust (`RUSTFLAGS`, `RUSTC_WRAPPER`, `RUSTC_WORKSPACE_WRAPPER`, `CARGO_ENCODED_RUSTFLAGS`, `CARGO_BUILD_RUSTFLAGS`) ficam no ambiente do check. Um check `cargo` que dependia de elas serem removidas põe `env -u` no seu `run`.
5. O limiar e os pesos da entrevista vivem em `[interview]`.
6. O comando do nativo `checks.run-tests` vive em `[native.run]`. Depois do merge de uma mudança desse comando, ou de uma ativação com comando, as outras worktrees abertas falham no `spec-digest-match` do nativo até o próximo commit ali rodar `check run`.
7. O binário anterior recusa `[interview]`, `[native.run]` e `before-push`.
8. Plugin e binário se atualizam juntos: o `plugin/hooks/min-omhl-version` acompanha a versão do workspace.

### O `close` recusa mais e o `require` acrescenta

O que cada comando recusa e com qual código está na página do comando, em `plugin/skills/directives-flow/references/` e, para os comandos dos checks, do `load` e do fechamento, em `plugin/skills/review/references/`. O que muda para quem atualiza:

1. `close` agora recusa onde fechava: um work item que falha na checagem do gate não fecha mais, e o mesmo vale nos caminhos `--force --note` e `--failed-delivery`.
2. `require` agora acrescenta, em `[prefix.<tipo>]`, aos padrões do binário em vez de substituí-los. Quem repetia os padrões ali pode tirá-los.
3. O check `checks.config-loosening-review` pede, antes do PR, a revisão do diff de `.omhl/workflow.toml` e de `.omhl/checks/`. Ele continua desligado até o id entrar em `[native] checks`.
4. As opções novas são `--base`, para escolher a base do diff, e `--owner-override` em `append`, `load` e `check retire`, para o dono liberar uma recusa de afrouxamento.
5. Um `workflow.toml` inválido na `main` continua recusando todo PR que não seja o PR de reparo contra a `main`; o `--abandon` passa, porque não avalia o gate.
6. Plugin e binário se atualizam juntos.

### Os checks nativos vêm desligados

O que cada check nativo pede e como ligá-lo está em [native-checks.md](plugin/skills/directives-flow/references/native-checks.md). O que muda para quem atualiza:

1. Um projeto sem `[native]` no `.omhl/workflow.toml` passa a ter os checks nativos desligados: o `render` não os imprime e o `gate-delivery` e o `close` não perguntam por eles.
2. Quem quiser manter algum declara o id em `[native] checks`.
3. `checks.run-tests` e `checks.ci-green-before-merge` declarados são cobrados mesmo com um check próprio no mesmo momento: o check do projeto deixa de substituir o nativo.
4. Um projeto com `.omhl.toml` e sem repositório git mostra a linha `main-dir-unknown` a cada início de sessão, e `gate-delivery` e `close` recusam ali com `probe-failed`. O `git init` tira a linha da sessão, mas `gate-delivery` e `close` precisam também de um primeiro commit com a árvore limpa, porque a sonda recusa um repositório sem commits.
5. O binário anterior recusa um `workflow.toml` com `[native]`. Com o binário novo, um arquivo que ele não aceita faz `gate-delivery` e `close` recusarem com `invalid-workflow-config`, salvo o `--abandon` e o PR de reparo.
6. Plugin e binário se atualizam juntos.

### A pasta `.omhl/notes/` nasce com um `.gitignore` próprio

O hook cria a pasta `.omhl/notes/` na primeira nota escrita por uma ferramenta de edição de arquivo do Claude Code (uma nota escrita pelo `Bash` passa sem o hook), agora com um `.gitignore` próprio que ignora tudo (`*`). O `omhl` nunca recria o arquivo se a pasta já existe. Para versionar as notas, edite ou apague esse `.gitignore`.

Se a `.omhl/notes/` do seu projeto nasceu sem o arquivo, porque é anterior a esta mudança, porque um binário velho criou a pasta ou porque a criação falhou no meio, crie o `.omhl/notes/.gitignore` à mão com a linha `*`, se quiser. Não há migração, e o `omhl` não o recria.

## Créditos

Os agentes de `plugin/agents/` derivam do oh-my-claudecode 5.7.19, de Yeachan Heo, distribuído sob a licença MIT. O copyright, o texto da licença e a lista do que deriva dele estão em [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
