# Regras de arquitetura

As regras abaixo são obrigatórias. Nenhum teste as confere: quem planeja desenha a mudança dentro delas, e quem revisa confere, no diff, cada regra da área tocada. O desenho das caixas e o porquê de cada fronteira estão em [architecture.md](architecture.md).

- **Violação é achado de revisão.** Cite o id da regra (`OMHL-07`, por exemplo), o arquivo e a linha.
- **Mudar uma regra é decisão do dono.** A mudança da regra entra neste arquivo, na mesma entrega do código que precisa dela. Código que viola a regra sem essa mudança não passa.
- **Os limites são exatos.** Uma lista fechada vale nos dois sentidos: item a mais é violação, e item que deixou de existir sai da lista.

## Como ler as regras

- **Fonte de produção** é todo `.rs` de `src/`, menos os arquivos `tests.rs` e a pasta `src/test_support/`. Sem indicação contrária, a regra vale só para a fonte de produção.
- **Referência a um módulo** é qualquer forma de chegar nele: `use`, grupo (`use crate::{a, b}`), caminho solto no corpo, `crate::`, `super::` ou `omhl::`.
- Comentário e texto dentro de string não contam como referência a módulo, tipo ou função.
- Regra sobre um texto literal olha as strings, como a própria regra diz. Comentário também conta em três delas: OMHL-25, OMHL-31 e OMHL-34.
- Os caminhos são relativos a `crates/omhl/src/` nas regras `OMHL`, a `crates/hexlog/src/` nas regras `HEXLOG` e a `crates/hexcore/src/` nas regras `HEXCORE`.

## Camadas do omhl

| Id | Onde | Regra |
|---|---|---|
| OMHL-01 | `src/` inteiro, inclusive testes unitários | A gravação no `hexcore` leva sempre a sessão: só `append_with_session`, nunca `Hexcore::append(` nem `.hexcore.append(`, mesmo com quebra de linha antes do ponto. As chamadas a `append_with_session` ficam só em `facade.rs`, e são exatamente 2. |
| OMHL-02 | `src/` inteiro, inclusive testes unitários | `scan_records` é chamado só em `app/report_sessions.rs` (1 vez) e em `facade.rs` (1 vez). |
| OMHL-03 | `main.rs` | Sem lógica de domínio: nenhuma referência a `hexcore::` e no máximo 30 linhas no arquivo inteiro, contando as em branco e os comentários. |
| OMHL-04 | `main.rs` | O primeiro comando de `main` lê o pid do pai, com `std::os::unix::process::parent_id()`. Nada vem antes. |
| OMHL-05 | `native/` | Não referencia `gate`, `facade`, `guard` nem `delivery_gate`, e não usa o caminho `omhl::`. |
| OMHL-06 | `gate/` | Não referencia `native`, `graphs` nem `delivery_gate`. |
| OMHL-07 | `gate/` | Não conhece o domínio: nenhuma string igual a `"check"`, `"work-item"`, `"work_item"` ou `"attestation"`. |
| OMHL-08 | `adapters/` | Não importa nem referencia `hexcore`. |
| OMHL-09 | `adapters/` | De dentro do crate, usa só `crate::app`, `crate::project::Env` e `super::`. `super::super::` é proibido. |
| OMHL-10 | `app/`, `render.rs`, `project/`, `ports/` | Não referencia `adapters`. |
| OMHL-11 | `extensions/`, `projection/`, `mechanical/`, `workflow/` | Não referencia `adapters`, `app` nem `facade`. |
| OMHL-12 | `mechanical/` | Além da OMHL-11, não referencia `ports`, `runner` nem `byproduct`. |
| OMHL-13 | `workflow/` | Além da OMHL-11, não referencia `ports`, `runner`, `byproduct`, `guard`, `render` nem `extensions`. |
| OMHL-14 | `workflow/` | Não toca o disco: sem `std::fs` e sem os métodos de `Path` que leem o disco (`exists`, `try_exists`, `is_dir`, `is_file`, `is_symlink`, `metadata`, `symlink_metadata`, `canonicalize`, `read_dir`, `read_link`). |
| OMHL-15 | `ports/` | Não referencia `extensions`. |
| OMHL-16 | `runner.rs`, `byproduct.rs` | Não referencia `adapters`, `app` nem `facade`. |
| OMHL-17 | `app/` | Não lê o ambiente do processo (`env::var`, `env::var_os`, `env::vars`): a camada recebe o `Env` montado no `main`, e uma leitura própria poderia divergir do resto. |

Os módulos que as regras OMHL-05 e OMHL-06 proíbem (`gate`, `facade`, `guard`, `delivery_gate`, `native`, `graphs`) precisam existir. Quem renomear um deles atualiza a regra na mesma entrega, senão ela passa a proibir um nome que ninguém usa.

## Efeitos e recursos do omhl

| Id | Onde | Regra |
|---|---|---|
| OMHL-18 | `src/` inteiro | Nenhum `println!`, `print!` ou `dbg!`. A saída é escrita no destino recebido (`writeln!(out, ...)`); `eprintln!` e `eprint!` são permitidos. |
| OMHL-19 | `src/` inteiro | `Command`, `Child` e `Stdio` de `std::process` só em `ports/`. `ExitCode` é livre. |
| OMHL-20 | `src/` inteiro | `nix` só em `ports/process.rs` e `ports/files.rs`, e no teste `ports/files/tests.rs`. |
| OMHL-21 | `src/` inteiro | `tempfile` só em `projection/write.rs`. |
| OMHL-22 | `src/` inteiro | Sem atomics: nem `sync::atomic`, nem tipos `Atomic*`. |
| OMHL-23 | `ports/pipes.rs`, `ports/process.rs` | As threads que leem os canos são soltas (`thread::spawn`), nunca `thread::scope`: um descendente que segura o cano não pode prender o runner. |
| OMHL-24 | `adapters/hook.rs` | Não chama `find_marker`: a busca do marcador já é feita uma vez pelo runtime. |
| OMHL-25 | `src/` inteiro | O nome `"gh"` aparece só em `ports/provider/gh.rs`, que o executa, e em `workflow/shell/git_command.rs`, que só o reconhece no texto de um comando. |
| OMHL-26 | `src/` inteiro | Nenhum `Command::new("gh")`: o adapter roda o `gh` pelo runner. `workflow/shell/git_command.rs` não tem nenhum `Command::new`. |

## Dono único de cada vocabulário do omhl

O literal fica num módulo só; os outros usam a constante dele.

| Id | Literal | Único lugar |
|---|---|---|
| OMHL-27 | `const` com valor `"attestation"`, `"after"` ou `"work-item"` | `graphs/` |
| OMHL-28 | string que começa por `wi-`, `parte-` ou `emenda-` (gramática da spec) | `workflow/names.rs` |
| OMHL-29 | em `adapters/`, string que contém `✔`, `✘`, `⚠` ou `Next:` | `adapters/text/vocab.rs` |
| OMHL-30 | string igual a `"OMHL_ROLE"` ou `"omhl:"` | `guard/role.rs` |

## Nomes do omhl

- **OMHL-31. A porta MCP não volta.** Fora de `adapters/` e de `main.rs`, os termos `mcp`, `tool_call` e `json-rpc` não aparecem, em maiúscula ou minúscula, nem em comentário ou string.
- **OMHL-32. Nomes neutros de provedor.** Comando, hook, evento, gate e código de erro não têm `pr` nem `gh` como palavra inteira, separada por `-`, `_` ou espaço: `merge-pr` é violação, `compress` não. `pull-request` não aparece em comando nem em hook; num código de erro, só como prefixo (`pull-request-not-found`).
- **OMHL-33. Nome novo na superfície é decisão consciente**, porque é contrato externo. Comando, hook, evento, gate ou código de erro que o diff cria está citado, com o nome exato, na spec ou numa premissa confirmada do work item. Nome sem essa citação é achado.
- **OMHL-34. O Worktrunk não volta.** O `wt` é o comando do Worktrunk, uma ferramenta externa de worktrees que o plugin deixou de usar em favor do `git`. Sem distinguir maiúsculas:
  - Em `crates/*/src/` e em `plugin/` não aparecem `worktrunk`, `wt switch`, `wt config` nem `wt` como palavra solta.
  - O nome antigo do hook `branch-created` (`wt-post-start`, `WtPostStart` ou `wt_post_start`) não aparece em `crates/` nem em `plugin/`. A exceção é `crates/omhl/tests/e2e/branch_created.rs`, que prova que o comando recusa o nome antigo.
  - Nenhum teste executa o comando (`Command::new("wt")`). Variável ou pasta de teste chamada `wt`, como abreviação de worktree, é permitida.
  - Em `docs/` e no `README.md`, `worktrunk`, `wt switch`, `wt config` e o nome antigo do hook só aparecem nos ADRs, nesta regra e na frase do `README.md` que diz que o plugin não depende dele.

## Código e plugin andam juntos

Quem muda o lado do código atualiza o outro lado na mesma entrega.

- **PAR-01. A matriz dos papéis é igual nos três lugares.** `MATRICES` e `ROLE_REFERENCE_COMMANDS`, em `crates/omhl/src/guard/role.rs`, definem o que cada papel roda, grava e aposenta. O `omhl-allow` do frontmatter de `plugin/agents/<papel>.md` e a tabela "A matriz por papel" de [directives-flow.md](directives-flow.md#a-matriz-por-papel) dizem o mesmo. O texto do agente não manda rodar comando fora da matriz do papel dele.
- **PAR-02. Todo comando tem uma página, e só uma.** Cada comando da CLI, menos os `omhl hook *`, tem a sua página em `references/` de uma única skill do plugin, é citado por uma skill e tem todas as suas opções na seção `Inputs`, inclusive as globais.
- **PAR-03. Todo código que o comando pode devolver está na página dele**, erro na seção `Errors` ou aviso na seção `Output`. O código que todo comando pode devolver fica só em `plugin/skills/directives-flow/references/errors.md`. Nenhuma página cita código que não existe.
- **PAR-04. Os critérios de afrouxamento cobrem toda chave de configuração.** Chave nova em check ou no `workflow.toml` entra em `plugin/skills/review/references/config-loosening-review.md`, com a direção que afrouxa ou como fora do freio.
- **PAR-05. A versão mínima acompanha a do workspace.** `plugin/hooks/min-omhl-version` tem uma linha, igual à `version` do `Cargo.toml` da raiz.

## Cortes numéricos em `app`

**OMHL-35.** Um corte numérico pode esconder dado de quem lê a saída. Por isso, em `app/`, as chamadas `.min(`, `.max(`, `.clamp(`, `.take(`, `saturating_`, `cmp::min(`, `cmp::max(`, `.truncate(` e `.skip(` só existem nos arquivos e nas quantidades da tabela. Antes de somar um corte, prefira recusar a opção ou avisar o que foi cortado. O corte que ficar entra na tabela com a razão.

| Arquivo em `app/` | Quantidade | Razão |
|---|---|---|
| `byproduct_tail.rs` | 1 | Janela da cauda: devolve menos linhas que o pedido. `--tail` acima de 500 já é recusado. |
| `check_run.rs` | 2 | Cauda da saída no resumo da falha (20 linhas de 500 caracteres); a saída inteira fica no byproduct. |
| `edge_hooks.rs` | 2 | Orçamento do aviso de push (`PUSH_WARNING_BUDGET`): o que resta do prazo e o timeout do `gh` limitado a ele. Sem sobra, o aviso diz que não leu. |
| `error.rs` | 4 | Listas de erros cortadas em `ISSUES_MAX`, sempre com `omitted`: o corte é avisado. |
| `input.rs` | 1 | Lê 1 byte além de `INPUT_MAX_BYTES` para recusar a entrada grande demais. É sentinela de recusa, não corte. |
| `load.rs` | 1 | Lotes de `BATCH_SIZE`: nada é descartado, o resto vai no lote seguinte. |
| `spec.rs` | 1 | `skip(1)` em `ancestors()` pula a própria pasta ao achar a mais próxima que existe. Não corta dado. |
| `tidy.rs` | 2 | A recusa da remoção de worktree suja mostra até `STATUS_LINES` (20) linhas do `git status --porcelain`; o resto fica na saída do `git`. O `skip(1)` pula a worktree principal da lista e não corta dado. |

## Dependências do omhl

- **OMHL-36. Lista fechada.** `[dependencies]` e toda `[target.*.dependencies]` de `crates/omhl/Cargo.toml` têm, somadas, exatamente: `clap`, `hexcore`, `hexlog`, `nix`, `opentelemetry-proto`, `regex`, `serde`, `serde-saphyr`, `serde_json`, `sha2`, `tempfile`, `toml` e `uuid`. `tempfile` é dependência de produção, não só de teste.
- **OMHL-37. `sha2` igual nos dois crates.** `crates/omhl/Cargo.toml` e `crates/hexcore/Cargo.toml` fixam a mesma versão do `sha2`.
- **OMHL-38. Pacotes proibidos no `Cargo.lock`**, mesmo como dependência indireta: `tokio`, `hyper`, `reqwest`, `ureq`, `git2`, `async-std`, `serde_yaml` e todo pacote cujo nome começa por `gix`.

## Camada do hexlog

O `hexlog` guarda o porquê de uma escolha: diretiva, premissa, decisão e lacuna, com as relações entre elas. O que diz em que pé está uma entrega fica no `omhl`.

- **HEXLOG-01. O hexlog não conhece o andamento.** Nenhum identificador ou string da fonte de produção, inclusive `catalog.json`, contém, como palavra inteira, `work`, `pull`, `check`, `attestation`, `divergence`, `harness`, `interview`, `omhl`, `hexflow` ou `claude`. As palavras são separadas como na HEXCORE-01. O nome do campo de contexto e os tipos de fora que substituem uma diretiva chegam por `CallerTerms`.
- **HEXLOG-02. Dependências: lista fechada.** `[dependencies]` de `crates/hexlog/Cargo.toml` tem só `hexcore` e `serde_json`.
- **HEXLOG-03. Regra sem efeito.** O hexlog decide com os dados que recebe: não referencia `Hexcore`, `std::fs`, `std::env` nem `std::process`. Quem lê o banco e quem escolhe o código e o texto da recusa é o `omhl`.
- **HEXLOG-04. Relação que cruza a linha é de quem está acima.** Relação que sai de um tipo do `omhl` e chega a um do hexlog é declarada no `omhl`. A exceção é `supersedes`, que também liga diretiva a diretiva: ela é do hexlog, e o `omhl` só acrescenta os seus tipos à origem.

## Camadas do hexcore

| Id | Onde | Regra |
|---|---|---|
| HEXCORE-01 | `src/` inteiro, inclusive `store/sqlite/schema.sql` | O motor não conhece o domínio de quem o usa. Nenhum identificador ou string contém, como palavra inteira, `decision`, `decisão`, `premise`, `premissa`, `guideline`, `directive`, `diretriz`, `check`, `gate`, `attestation`, `unit`, `work`, `prd`, `review`, `omc`, `omhl`, `hexflow` ou `claude`. |
| HEXCORE-02 | `src/` inteiro, inclusive `store/sqlite/schema.sql` | A palavra `git` não aparece: as regras de referência do git são do `omhl`, em `git_snapshot.rs`. |
| HEXCORE-03 | `src/` inteiro | Os identificadores `block_on` e `futures_executor` só em `store/sqlite/`. Citar o nome em comentário é permitido. |
| HEXCORE-04 | `engine/` | Não referencia `store` nem `catalog`, e não usa `use crate::*` nem `use super::*`, que os trariam escondidos. |
| HEXCORE-05 | `lib.rs` | `engine`, `catalog` e `store` são módulos privados (`mod`, sem `pub`). |
| HEXCORE-06 | `engine/mod.rs` | Os filhos são só os da lista abaixo, com a visibilidade indicada. |

Nas regras HEXCORE-01 e HEXCORE-02, o identificador é quebrado em palavras por `_`, por maiúscula e por dígito: `gateKeeper` contém `gate`, e `gateway` não. Comentário, inclusive de documentação, não conta. No SQL, as palavras-chave `CHECK (` e `CONSTRAINT` são livres.

Visibilidade dos filhos de `engine` (HEXCORE-06):

| Visibilidade | Módulos |
|---|---|
| `pub(crate)` | `ports`, `model`, `snapshot`, `limits`, `chain`, `scan` |
| `pub(in crate::engine)` | `decide`, `rules`, `verify` |

## Dependências do hexcore

- **HEXCORE-07. Pacotes proibidos**, diretos ou indiretos: `git2`, `gix`, `reqwest`, `ureq`, `hyper`, `tokio`, `async-std`, `smol`, `async-global-executor` e `sqlx-macros`. Vale a árvore de dependências normais (`cargo tree -p hexcore -e normal --target all --locked`), não o `Cargo.lock`, que cita `sqlx-macros` como opcional do `sqlx`. Vale o nome exato: `sqlx`, `smol_str` e `hyper-util` são aceitos.
- **HEXCORE-08. `serde_json` sem `arbitrary_precision` nem `preserve_order`**, inclusive quando outro pacote liga a feature.
- **HEXCORE-09. O `hexcore` não depende do `hexlog` nem do `omhl`**, nem indiretamente. A dependência vai só do `omhl` para o `hexlog` e deles para o `hexcore`.

## Memória e lints do workspace

- **MEM-01. Todo crate herda os lints.** Cada `crates/*/Cargo.toml` tem `[lints]` com `workspace = true`.
- **MEM-02. Os lints de memória não se afrouxam no código.** Em `src/` e em `tests/`, testes incluídos, nenhum `allow`, `warn` ou `forbid` (nem dentro de `cfg_attr`) sobre `disallowed_types`, `disallowed_methods`, `mem_forget`, `redundant_clone`, `implicit_clone`, `needless_pass_by_value`, `needless_pass_by_ref_mut` ou `large_types_passed_by_value`, todos do clippy.
- **MEM-03. A exceção é registrada no lugar.** Só `#[expect(...)]`, com `reason` que começa por `memory-exception:` e diz a alternativa descartada.

## Organização dos testes

As perguntas que decidem entre unitário, integração e ponta a ponta estão no [CONTRIBUTING.md](../CONTRIBUTING.md#testes-unitários-no-gate-integração-no-ci).

- **TEST-01. Pastas de `crates/omhl/tests/`:** só `integration`, `e2e`, `support` e `fixtures`. Nenhum arquivo solto.
- **TEST-02. Pastas de `crates/hexcore/tests/`:** só `integration`, `fixtures` e `proptest-regressions`. Nenhum arquivo solto.
- **TEST-07. Pastas de `crates/hexlog/tests/`:** só `integration`. Nenhum arquivo solto. A integração usa só a API pública e um campo de contexto que não é o do `omhl`.
- **TEST-03. Todo arquivo de teste é declarado.** Em `integration/` e `e2e/`, cada `.rs` e cada subpasta tem o seu `mod` no `main.rs` do grupo ou no `mod.rs` da subpasta. Sem o `mod`, o arquivo não compila e o teste não roda, sem nenhum aviso. `fixtures` guarda dado e não é módulo.
- **TEST-04. O unitário fica em `tests.rs`**, declarado no módulo pai com `#[cfg(test)] mod tests;`. Nenhum `#[test]` nem módulo `#[cfg(test)]` com corpo dentro da fonte de produção. Os helpers ficam em `src/test_support/`.
- **TEST-05. O unitário não sai do crate.** Ele não inicia processo (`process::Command`, `Command::new`, `CARGO_BIN_EXE`), não espera pelo relógio (`thread::sleep`, `recv_timeout`, `wait_timeout`, `wait_timeout_while`, `wait_timeout_ms`, `park_timeout`, `park_timeout_ms`, nem por `use` com outro nome) e não abre a fachada (`Hexcore::open`; no omhl, também `Omhl` e `App`). A única exceção é o `recv_timeout` de `crates/omhl/src/ports/files/tests.rs`, que abre um FIFO numa thread e espera o resultado.
- **TEST-06. A integração do `hexcore` usa só a API pública.** Em `crates/hexcore/tests/`, nenhuma referência a `hexcore::engine`, `hexcore::catalog` ou `hexcore::store`, nenhum `#[path]` e nenhum `include!`, `include_str!` ou `include_bytes!` de arquivo de `src/`.

## Comentários e documentos

| Regras | Onde valem |
|---|---|
| DOC-01, DOC-02 e DOC-03 | comentários `///` e `//!` de `src/` de todos os crates, menos os `tests.rs`, e os documentos `README.md`, `CONTRIBUTING.md`, `GLOSSARY.md`, `AGENTS.md` e `docs/*.md`, menos este arquivo |
| DOC-04 | comentários `///` e `//!` de `src/` de todos os crates, menos os `tests.rs` |
| DOC-05 | todo comentário da fonte de produção |

`crates/omhl/src/adapters/cli.rs` fica fora das regras DOC-01 a DOC-04, porque ali o comentário é o texto da ajuda. A DOC-05 vale nele também.

- **DOC-01. Medida só com lastro.** Número de tempo, tamanho ou paralelismo citado no texto existe com o mesmo valor no código de produção ou na configuração (`.omhl/`, `Cargo.toml` e os workflows do CI). Sem lastro, o número sai.
  - **Unidades:** milissegundo, µs, segundo, minuto, hora, dia, byte, KiB, MiB, GiB, kB, MB, GB, núcleo e thread, por extenso ou abreviadas.
  - **O que serve de lastro:** um número na mesma família da medida, numa linha que fale de tempo (`timeout`, `duration`, `secs`, `millis`, final `_s`), de tamanho (`bytes`, `size`, `max`, `limit`, `cap`) ou de paralelismo (`threads`, `cores`, `jobs`, `parallel`).
  - **Conversão vale:** "1 minuto" tem lastro em `60` ou em `60_000`; "2 KiB", em `2048` ou em `2 * 1024`.
  - **Não serve de lastro:** número em comentário, placeholder de SQL (`?1`, `$2`) e número que só um teste tem.
  - **Não conta como medida:** número em título ou em bloco de código do Markdown.
- **DOC-02. Sem contagem do que o código define.** Nada de "cinco campos" ou "3 comandos" para códigos, variantes, campos, tipos, comandos, regras, etapas, passos, erros, checks, eventos, papéis, relações, skills, versões, travas, cópias, níveis, combinações, camadas, voltas ou formas: a contagem envelhece sem ninguém notar.
- **DOC-03. Sem lista copiada do código.** O texto aponta para onde a lista é definida. É cópia a enumeração de três ou mais nomes definidos em `src/` (função, tipo, constante, módulo ou variante), entre crases, separados por vírgula, `e`, `ou`, `/` ou `|`, ou em marcadores seguidos que só têm o nome.
  - **Única exceção:** a tabela "A matriz por papel" de [directives-flow.md](directives-flow.md#a-matriz-por-papel), que a PAR-01 mantém igual ao código.
- **DOC-04. Bloco de documentação curto.** Cada bloco `///` ou `//!` tem no máximo 3 linhas seguidas; um atributo no meio não quebra o bloco.
- **DOC-05. Sem id de spec em comentário:** nenhum `CA-`, `CMP-` ou `EMD-` seguido de número. O comentário diz o porquê ali mesmo.
