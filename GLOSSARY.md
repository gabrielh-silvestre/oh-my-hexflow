# oh-my-hexflow

Plugin de desenvolvimento opinativo, construído sobre grafos, o motor HexCore (o crate `hexcore`) que os guarda e a camada HexLog (o crate `hexlog`) das decisões. Termo em inglês (o mesmo identificador do código), definição em pt-BR.

## Language

**Engine**:
O motor agnóstico que guarda os records append-only de cada tenant e valida cada um contra o catalog. Guarda o grafo e não o executa. Chama-se HexCore. Não confundir com o `hexcore-legacy`, um motor de execução de workflows abandonado.
_Avoid_: core, framework, runtime

**Product**:
Um conjunto de graphs, com seus gates, construído sobre o engine e ligado a um host por um plugin. O primeiro é o `omhl` (work items, checks e a entrega), apoiado na camada HexLog; cada graph de um product tem fronteira própria.
_Avoid_: app, module, extension (extension é outra coisa)

**HexLog**:
A camada, entre o engine e o `omhl`, que guarda por que algo foi escolhido: diretiva, premissa, decisão e lacuna, com as relações entre elas. Não conhece work item, PR nem check: o work item é só um contexto que ela guarda sem interpretar. É interna e nenhum projeto a usa sozinha.
_Avoid_: product, engine

**Record**:
Toda gravação imutável no histórico de um tenant: a criação ou a revision de um node ou de uma relation, ou uma retirement. Node e relation não são records: são aquilo sobre o que os records falam.
_Avoid_: link, entry, elo, registro (na conversa, use o termo em inglês)

**Definition record**:
O record que guarda na chain uma versão da regra de um node type ou de um relation type, com a política e a impressão digital. Só o programa o grava.
_Avoid_: schema record, type record

**Version**:
O número `major.minor` da regra de um tipo. Uma versão menor só acrescenta; uma maior quebra a regra anterior e entra junto com todos os records do tipo.
_Avoid_: revision (revision é de um node)

**Policy**:
Como a regra de um tipo pode mudar: só por acréscimo, também por quebra que leva os records junto, ou só por acréscimo sem que a própria política mude. Os valores são os de `Policy`.
_Avoid_: mode

**Tenant**:
O espaço isolado que guarda todo o histórico de records de um projeto.
_Avoid_: project, workspace

**Batch**:
O grupo de records enviados juntos e gravados de forma tudo-ou-nada: ou todos entram na chain, ou nenhum.
_Avoid_: transaction, commit

**Host**:
O ambiente de onde vêm os eventos e onde o agente roda: Claude Code, git, GitHub, Codex e afins. O programa que usa o motor não é um host: é o `omhl`.
_Avoid_: hospedeiro, platform, environment

**Chain**:
A sequência ordenada de records de um tenant, em que cada record carrega o hash do anterior, de modo que qualquer adulteração é detectável.
_Avoid_: ledger, log

**Node**:
Uma coisa nomeada que existe no grafo de um tenant (uma decisão, uma premissa, um check) e acumula revisões ao longo do tempo. É identificada pelo seu semantic id. Aproxima-se da `prov:Entity` geral do PROV-O, como referência e não como equivalência formal.
_Avoid_: entity, concept

**Relation**:
A ligação gravada entre dois nodes, de um relation type dado (por exemplo `after`).
_Avoid_: edge, link, aresta (na conversa, use o termo em inglês)

**Relation type**:
O nome do tipo de uma relation, definido como dado e não no código.
_Avoid_: edge type, link type, kind

**Check**:
Um node de instrução que diz ao agente o que fazer e quando.
_Avoid_: rule, hook, step

**Gate**:
Uma pergunta avaliável sobre o histórico de um tenant que responde se algo pode prosseguir. Não é uma instrução: é a consulta que confere se os checks foram cumpridos.
_Avoid_: check, validation

**Attestation**:
Um node, de um tipo do graph de checks, cuja revision grava o desfecho de um check em um snapshot específico. Refazer o check no mesmo snapshot deve dar o mesmo desfecho. Aproxima-se da attestation do in-toto.
_Avoid_: approval (no GitHub é aprovação humana), result, verdict, evidence

**Snapshot**:
O instante de algo externo ao qual um record fica amarrado. O motor confere só o formato do par de tipo e identificador; o `omhl` aceita `git-commit` (um commit, como o HEAD) e `git-tree` (a árvore do índice). Não é o estado aberto ou fechado de um work item.
_Avoid_: state, revision

**Session**:
O id da sessão do Claude Code que gravou um record, lido de `CLAUDE_CODE_SESSION_ID` na gravação. Todo record gravado pelo `omhl` desde a v0.2.0 leva a sessão ou o marcador `outside-claude-code`; um record mais antigo não tem o campo; um valor inválido recusa a gravação. O `omhl report sessions` agrupa os records por sessão.
_Avoid_: conversation, run

**`outside-claude-code`**:
O marcador gravado no lugar da sessão quando `CLAUDE_CODE_SESSION_ID` não está definida. Não prova que o record veio de fora do Claude Code: só diz que a variável faltou. Uma sessão com esse valor é recusada, para não sumir do `report sessions`.
_Avoid_: anonymous, unknown session

**Sessão real**:
Uma sessão cujo id veio de `CLAUDE_CODE_SESSION_ID`, ou seja, qualquer sessão que não seja o marcador `outside-claude-code`. Só as sessões reais aparecem no `omhl report sessions`.
_Avoid_: valid session

**Work item**:
Um node que representa uma unidade de trabalho em qualquer escopo: commit, pull request, issue, plano ou feature inteira.
_Avoid_: unit (não tem relação com unit test nem com o unit of work de Fowler), deliverable, change

**Parent**:
Um work item que divide sua entrega em work items filhos, integra o resultado deles na sua **aggregation branch** e só entrega ao seu alvo depois que todos os filhos da divisão atual são entregues. A branch desse work item só nasce com a aprovação literal do dono para a divisão corrente. Um work item pode ser **child** de outro e **parent** ao mesmo tempo.
_Avoid_: epic, umbrella, parent issue

**Child**:
Um work item declarado na **division** de um **parent**, com sua própria spec, branch, revisão e entrega direcionadas à **aggregation branch** do **parent** imediato.
_Avoid_: subtask, sub-issue, ticket filho

**Dependency**:
A relação declarada no campo `depends_on` de um **child** dentro de uma **division**, apontando para outros filhos da mesma divisão que precisam ser entregues (inclusive com warnings autorizados ou `failed-delivery`) antes de o dependente iniciar sua branch.
_Avoid_: blocker, prerequisite

**Aggregation branch**:
A branch de um **parent** onde as entregas dos seus filhos são integradas antes de o **parent** abrir seu próprio PR para a branch de integração (ou para a **aggregation branch** do seu próprio **parent**).
_Avoid_: integration branch (é a branch alvo do projeto inteiro), epic branch

**Conductor**:
O papel do agente responsável por um work item do começo ao fim, seja ele **parent** ou **child**. Por padrão cada work item tem o seu, mas um mesmo agente pode conduzir vários. É uma relação entre um agente e um work item: não é um node do grafo nem um dos agentes do plugin.
_Avoid_: orchestrator, owner (é a pessoa que decide), main agent

**Native**:
O conteúdo de fábrica embutido no binário: o catálogo de checks nativos, cada um desligado até o projeto ligá-lo. O binário não traz diretrizes.
_Avoid_: built-in, base, default

**Extension**:
Um arquivo TOML escrito à mão, que acrescenta nodes do projeto (checks e diretrizes) e é carregado no banco por `omhl load`. É versionado com o projeto e estritamente validado.
_Avoid_: overlay, manifest, override

**Projection**:
Uma vista gerada sob demanda a partir do banco por `omhl project`. Não inclui o TOML nem o Markdown de uma extension, que são escritos à mão.
_Avoid_: export, mirror

**Graph**:
Uma área do modelo, com seus próprios tipos de node e relation types (por exemplo o graph de decisões ou o de checks). Um tenant tem nodes de vários graphs.
_Avoid_: domain, module

**Premise**:
Um node do graph de decisões que afirma algo tomado como verdadeiro para poder decidir. Em pt-BR, premissa. Quando pertence a um work item (a frente de trabalho), vale enquanto ele estiver aberto.
_Avoid_: assumption

**Guideline**:
Um node do graph de decisões que orienta como agir em um contexto, de forma atemporal, sem ser uma escolha pontual. Em pt-BR, diretiva: é o mesmo node, não um conceito novo.
_Avoid_: rule, policy

**Harness**:
O conjunto de textos e configuração do host onde uma diretiva transposta passa a valer (instruções, regras, skills, agents, hooks, settings e checks do Claude Code e do projeto).
_Avoid_: environment (use Host), plugin (o harness pode incluir arquivo do projeto)

**Harness adjustment**:
O node `harness-adjustment` que descreve o trecho colocado no harness e se liga à guideline de origem por `transposes`.
_Avoid_: patch, diff

**Transposition**:
O processo de levar uma guideline para o harness com rastreio no grafo e declaração do dono.
_Avoid_: migration, copy

**Force**:
O eixo `force` de uma guideline (`in-force` ou `retired`), que indica se a diretiva está em vigor ou retirada.
_Avoid_: status (work item), enabled

**Transposition state**:
O eixo `transposition` de uma guideline (`not-transposed`, `partially-transposed`, `transposed`): diz o quanto da diretiva já vive no harness e se o dono declarou transposição completa.
_Avoid_: phase, stage

**Decision**:
Um node do graph de decisões que registra uma escolha tomada, com a evidência que a sustenta embutida nela.
_Avoid_: ADR, resolution

**Discarded option**:
A opção que uma decisão considerou e não escolheu, com o motivo: o campo `discarded` da decisão. Em pt-BR, opção descartada.
_Avoid_: alternative

**Fact**:
Um node do graph de decisões que registra o que um agente viu no código ou obteve de um comando. Quando a fonte é um arquivo, carrega o trecho que o `omhl` conferiu ao gravar. O snapshot de um fato é um campo de dado; o de um check é um campo do record. Em pt-BR, fato.
_Avoid_: technical premise, observation

**Decision review**:
Um node do graph de decisões em que alguém que não é autor de uma decisão julga se as fontes dela a sustentam. Em pt-BR, revisão de decisão.
_Avoid_: code review, approval

**Gap**:
Um node do graph de decisões que registra uma dúvida aberta de um work item (a pergunta e o seu contexto).
_Avoid_: question, doubt

**Divergence**:
Um node do graph de decisões que registra a diferença entre a spec e o que foi feito.
_Avoid_: deviation

**Confirmação**:
A aprovação humana de uma premise, de uma guideline ou da emenda de uma divergence.
_Avoid_: approval

**Supports**:
Relation type em que uma guideline ou premise serve de critério da resposta de uma premise ou decision.
_Avoid_: rests-on (são relation types distintos, em direções opostas)

**Rests-on**:
Relation type em que um node se apoia em uma guideline ou premise (direção inversa de `supports`).
_Avoid_: supports, depends-on

**Anchor gate**:
Condição do gate do pull request: toda decision do work item tem um `rests-on`, e todo alvo `rests-on` dela está confirmado.
_Avoid_: anchor check

**Catalog**:
O conjunto das definições dos graphs, isto é, os tipos de node e os relation types de cada um, definido como dado e não no código.
_Avoid_: schema, vocabulary

**Definition**:
Um tipo de node ou um relation type do catalog.
_Avoid_: schema, model, versão (sozinho)

**Lineage**:
Toda a história de um node ou de uma relation: seus records, do primeiro ao latest record, ligados por revision. No máximo um deles está vigente.
_Avoid_: subject, history, linhagem (na conversa, use o termo em inglês)

**Latest record**:
O último record da história de um node ou de uma relation, vigente ou não. É a base da próxima revision. Se for uma retirement, o node não tem current revision.
_Avoid_: tip, head

**Current revision**:
A revision que vale hoje para um node: a mais recente, ainda não substituída nem retirada. Cada node tem no máximo uma.
_Avoid_: tip, latest, head

**Chain head**:
O último record da chain de um tenant. Não é o `HEAD` do git, que aponta para um snapshot.
_Avoid_: head (sozinho), tip, tail, last record

**Retirement**:
Um record que tira um node ou uma relation de vigência, mantendo todo o histórico na chain. Nada é apagado.
_Avoid_: delete, revocation, tombstone

**Revision**:
Um record que muda o conteúdo de um node ou de uma relation, apontando para a revision anterior e mantendo-a no histórico. Aproxima-se da ligação `prov:wasRevisionOf` do PROV-O, como referência e não como equivalência formal.
_Avoid_: version, amendment, update

**Supersedes**:
Relation type da guideline nova para a antiga. Difere de uma revision (mesmo id) e de uma retirement (tira de vigência sem apontar substituta).
_Avoid_: replaces, overrides

**Origin**:
De onde vem um node: native (de fábrica, embutido no binário) ou do tenant (gravado ou carregado de uma extension).
_Avoid_: source, provenance

**Author**:
Quem gravou um record: o agente (com o modelo usado) ou uma pessoa.
_Avoid_: creator, actor

**External id**:
O id de origem externa de um node, guardado para uma futura substituição do node.
_Avoid_: original id, source id

**Semantic id**:
O nome estável que identifica um node em todas as suas revisões (por exemplo `checks.run-tests`). Escolhido por sentido, e não gerado, para que uma colisão revele um node que já existe: quem gravou decide se cabe uma revision, uma relation ou um node diferente. Aproxima-se do identificador da `prov:Entity` geral do PROV-O, à qual cada revision se liga por `prov:specializationOf`; é referência, não dependência.
_Avoid_: id (sozinho), target, name

**Record id**:
O identificador técnico de um record específico, gerado na gravação. Cada revisão de um node tem o seu.
_Avoid_: id (sozinho), uuid

**Boundary**:
A divisão do que o plugin traz a um projeto em três classes: `Method` (o que o plugin impõe), `Optional default configuration` (desligado até o projeto escolher, com exemplo para copiar) e `Exclusive to this repository` (vive aqui e não no plugin).
_Avoid_: scope, limit, escopo

**Output format**:
A forma em que um comando do `omhl` imprime o resultado, escolhida pela opção global `--format`.
_Avoid_: modo de saída, text (o antigo `--format text` virou `agent`)

**Telemetry**:
O registro local de cada execução do `omhl` num projeto marcado: tempos, comando, ids e código de recusa, sem o conteúdo do pedido. Fica ao lado do banco, não é record de nenhum tenant e não é enviado a lugar nenhum.
_Avoid_: log (sozinho), métricas, analytics

**Refusal**:
A resposta em que o `omhl` não faz o que foi pedido e diz o código do motivo: um erro de comando, um erro de uso ou a negação de um hook. Um aviso que deixa a chamada passar não é uma refusal.
_Avoid_: erro (sozinho), bloqueio

**Friction**:
O grupo das refusals que se resolvem só refazendo o pedido.
_Avoid_: erro do usuário, ruído

**Protection**:
O grupo das refusals que pedem ao agente que mude o trabalho ou espere.
_Avoid_: bloqueio, guarda

**omhl failure**:
O grupo das refusals em que o próprio `omhl` falhou, inclusive a negação causada por essa falha.
_Avoid_: crash, bug
