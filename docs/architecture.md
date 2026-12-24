# Arquitetura: caixas cinzas do oh-my-hexflow

Segue a decisão de projeto sobre caixas cinzas: caixa cinza é um módulo profundo, de interface pequena e interior delegável ao agente, aninhável. Os limites abaixo saíram do código e dos testes de arquitetura, não de um desenho prévio. Vocabulário: **module**, **interface**, **depth**, **seam**, **adapter** como na skill `codebase-design`; termos de domínio como em `GLOSSARY.md`. "Interface" inclui invariantes e ordem de chamada, não só a assinatura.

## 3. Caixas cinzas

### 3.1 Núcleo: `hexcore` (facade `Hexcore`)

**Profundidade.** Funda.

**Regras dos tipos no banco.** A regra de cada tipo, com versão e política, é um record de definição na própria chain: a primeira gravação de um programa num projeto guarda o que falta, na mesma transação. Gatilhos do banco recusam um record escrito numa regra que já não está em vigor, o que detém também um programa anterior às versões. O motor lê do envelope do record se o programa é mais antigo que o banco.

### 3.2 Aninhada: `hexcore::engine`

**Profundidade.** O seam se paga porque mantém o engine sem SQL.

### 3.3 Camada das decisões: `hexlog`

**Papel.** Responde por que algo foi escolhido: declara diretiva, premissa, decisão, lacuna, fato e revisão de decisão, as relações entre elas e as regras que decidem só com os dados do registro. O `omhl` responde em que pé está a entrega. É uma camada interna: nenhum projeto a usa sozinha.

**Interface.** Quem usa informa os seus termos (`CallerTerms`): o nome do campo de contexto, que o hexlog guarda sem interpretar, e os tipos que também substituem uma diretiva. A regra devolve o motivo e o campo; o código e o texto da recusa são de quem usa, porque citam comandos dele. O disco, o `HEAD` e os papéis ficam com quem usa: a regra de um fato recebe o texto do arquivo já lido.

**Mover mais um tipo.** A entrada do tipo e as relações dele passam de um `catalog.json` para o outro, junto com o namespace e a regra pura. O fingerprint não muda enquanto a definição montada for a mesma, com as listas na mesma ordem. Um módulo movido inteiro continua no caminho antigo por uma reexportação, e os comandos não são tocados.

### 3.5 Núcleo do domínio: `omhl::facade` (`Omhl`)

**Profundidade.** Média. Pelo teste da exclusão, sumir com a facade espalharia a guarda e o gate por todos os chamadores; é por isso que ela existe, mas ela é mais larga do que funda.

### 3.6 Aninhada: `omhl::gate`

**Profundidade.** Funda.

### 3.7 Aninhada: `omhl::guard`

**Profundidade.** É o maior consumidor do vocabulário de tipos (seção 5, item 1).

### 3.8 Aninhada: `omhl::delivery_gate`

**Profundidade.** Média: política em forma de função. Interface e interior têm tamanho parecido; é aceitável porque é a tabela de política do plugin e muda por motivo próprio.

### 3.9 Aninhada: `omhl::graphs`

**Papel.** Junta os tipos do `hexlog` aos do andamento da entrega e entrega o catálogo completo ao motor.

**Profundidade.** Funda como função.

### 3.10 Aninhada (folha): `omhl::native` e `omhl::probe`

- `native`: Não é módulo profundo: é dado versionado com o plugin (decisão 16).
- `probe`: Seam real.
- `git_snapshot`: folha com os tipos de referência que o `omhl` aceita e a conferência do hash. O motor confere só o formato do par de tipo e identificador; o que é git fica aqui.

### 3.11 Gateway de consumo: `omhl::app`

**Interface.** Só `Busy` é repetido (nada foi gravado nesse caso).

**Catálogo de erros.** Todo código estável ganha construtor nomeado, mesmo com 1 uso (os códigos são contrato externo: JSON da CLI e do hook; o texto `agent` e `human` do erro mostra o mesmo `code` literal).

### 3.12 Gateway de consumo: `omhl::adapters`

**Papel.** Traduz um protocolo externo (linha de comando, evento de hook) em `Action` e imprime o resultado; não conhece o domínio.

**Profundidade.** Funda por adapter: uma função cada.

### 3.13 Aninhada: `omhl::extensions`

**Papel.** Lê as extensions TOML de `.omhl/`, valida e calcula o que mudaria no tenant, sem gravar nada.

### 3.14 Aninhada: `omhl::projection`

**Profundidade.** Funda.

### 3.16 Suporte: `omhl::ports` e `omhl::project`

- `ports`: adapters de produção. Adapters finos de seam real. Os adapters dos gates mecânicos estão na seção 3.22.
- `project`: descoberta do projeto. Rasa: metade é lista de constantes e helpers compartilhados por `extensions` e `projection` (item 7 da seção 5).

### 3.19 Aninhada: `omhl::mechanical::sweep`

**Profundidade.** Funda e pura.

### 3.20 Seam: `omhl::runner`

**Profundidade.** É só o seam.

### 3.21 Seam: `omhl::byproduct`

**Profundidade.** É só o seam.

### 3.22 Adapters novos de `omhl::ports`

- `ports/pipes`: São `thread::spawn` soltas; assim um descendente fugido que segura o cano não prende o runner.
- `ports/provider`: o adapter do `gh` para a porta `omhl::provider`. Cada chamada tem limite de tempo; quem usa o provedor fala só pela porta, nunca com o programa do provedor.

### 3.23 Mudanças nas caixas existentes

- **`SnapshotProbe` e `CommitMark`** (`probe.rs`). A trait tinha um método, `probe`. A marca de commit das branches de exceção `dry-run-with-mark` ganhou a trait própria `CommitMark`, porque a sonda de leitura não escreve.
- **`TidyGit`** (`probe.rs`). Trait própria do `git` da arrumação depois do `omhl merge`: roda um argv num diretório dado e devolve a saída crua. Ela escreve (remove worktree e branch), e quem decide pela recusa do `git` é `app/tidy`.
#### Caixas novas do int1

- **`omhl::provider`**. A porta do provedor de hospedagem: o `omhl merge` e os hooks de borda chamam o provedor só pelo trait.
- **`app/edge_hooks`**. Os hooks de borda do Claude Code: marca de nascimento, portão de criação, avisos de push, guardas de merge e aviso de escrita pelo MCP.
- **`app/tidy`**. A arrumação do clone depois de o `omhl merge` fechar o work item: nada é forçado, o que o `git` recusa vira um aviso.
- **`app/merge`**. O `omhl merge`: do PR achado pela branch até o fechamento do work item com o nó do PR, sempre pelo provedor da porta.
- **`app/worktree_exclude`**. Garante que a pasta das worktrees ligadas não apareça como não rastreada no diretório principal.

### 3.24 Fluxo de diretivas e premissas: `omhl::workflow` e as ports novas

O comportamento está em [directives-flow.md](directives-flow.md). Aqui fica só onde cada parte mora.

#### O hook `agent-role`

- `app/agent_role.rs`: Não abre o banco.

## 4. Regras de dependência

As regras exatas, com id, alcance e limite, estão em [architecture-rules.md](architecture-rules.md). Nenhum teste as confere: o lint do workspace (`clippy.toml` e `[workspace.lints]` do `Cargo.toml`) cobre só a memória e parte do estilo, e o resto é conferido no planejamento e na revisão do código, pelo id da regra.

## 5. Pontos rasos ou com vazamento

"Corte" é o que recomendo fazer; "dívida" é o que aceito até haver motivo. "Dívida consciente", "dívida aceita" e "limite aceito" são dívidas: as duas primeiras foram aceitas numa entrega, e o limite aceito é uma dívida sem corte previsto. A ordem dos itens não indica prioridade.

1. **Vocabulário de tipos espalhado (corte).** Trade-off: `graphs` ganha interface; em troca vira o único dono do vocabulário, que o `gate` já prova que dá para isolar.

2. **`app` entra no domínio por mais de uma porta (corte barato, decisão sua no segundo passo).** Corte barato: fixar o conjunto permitido de `app` como regra em [architecture-rules.md](architecture-rules.md). Corte maior, só se valer: mover a montagem do atestado para dentro de `Omhl`, o que acrescenta uma operação à facade e tira o conhecimento de `guard` de `app`.

3. **Paginação e constantes duplicadas (corte).** Corte: `Omhl` expõe uma leitura de todos os nodes de um tipo reaproveitando `HexcoreSource`. Trade-off: uma operação a mais na facade, em troca de um só laço.

4. **A sonda do git vive em mais de uma camada (dívida).** Aceitável porque `evaluate_delivery_gate(tenant, work_item, &snapshot)` recebe o snapshot explícito. Vira corte se aparecer um caso em que as duas leituras discordem.

5. **Nome e formato de porta dentro de `app` (corte).** Corte: o adapter traduz o payload para um struct neutro e passa o `Caller` pronto; `app` deixa de nomear a porta. Trade-off: não medido além de mover os nomes de `Caller` e o parse do payload.

6. **Contrato de saída sem tipo (dívida).** O gatilho do corte disparou com o renderizador de `load` (`adapters/text/load.rs`), o segundo leitor do relatório de `app/load.rs`, e a dívida foi aceita nesta entrega: o `LoadReport` tipado fica como follow-up. O teste de folhas é de `tests/`: o gate local `--lib` não o cobre, e depois do PR só o CI o roda. O corte (um `LoadReport` tipado em `app`) vale quando o teste de folhas reprovar por chave renomeada do `load` uma vez, ou quando aparecer um terceiro leitor.

7. **Helpers no lugar errado (corte pequeno, em parte feito).** Corte: `render::sort_by_id` vai para `project` (que já hospeda `text.rs`).

8. **Superfície pública do `hexcore` maior que o consumo (dívida consciente).** A causa é a regra de que os testes de integração usem só a API pública: o que os testes de adulteração precisam vira público. Cortar exige uma feature de cargo para test support.

9. **Helpers de teste copiados entre `src/test_support` e `tests/support` (dívida aceita).** O teste unitário de `src/**/tests.rs` não alcança `tests/support`, então os helpers existem nas duas pastas. Feature de cargo e `#[path]` foram descartados no plano da `perf3` (D4; decisão `perf3-test-support-copiado`). Custo: mudar um helper vale em dois arquivos, e nenhum teste confere que as cópias não derivam. Gatilho do corte: a primeira deriva de corpo achada, ou o fluxo de entrevista de fluxos que o plano reserva para deduplicar. Corte: um arquivo único de helper, junto com o corte do item 8.

10. **Binário anterior sobre banco com sessão não é suportado (limite aceito).** O corpo do registro recusa campo desconhecido: um `omhl` que não conhece `session` falha `get` e `list` nesses registros com o detalhe `invalid-body`, e `verify` acusa cada um (`it_should_read_a_body_with_an_unknown_top_level_field_as_invalid_body`). Reverter a mudança não devolve a leitura: o caminho de volta é instalar um binário que conhece o campo, nunca apagar nem reescrever registros. O procedimento de instalar o binário novo depois do merge está no [CONTRIBUTING.md](../CONTRIBUTING.md#binário-novo-depois-do-merge).
