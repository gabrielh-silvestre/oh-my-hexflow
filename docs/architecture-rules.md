# Regras de arquitetura

As regras abaixo são obrigatórias. Nenhum teste as confere: quem planeja desenha a mudança dentro delas, e quem revisa confere, no diff, cada regra da área tocada. O desenho das caixas e o porquê de cada fronteira estão em [architecture.md](architecture.md).

- **Violação é achado de revisão.** Cite o id da regra (`OMHL-07`, por exemplo), o arquivo e a linha.
- **Mudar uma regra é decisão do dono.** A mudança da regra entra neste arquivo, na mesma entrega do código que precisa dela. Código que viola a regra sem essa mudança não passa.
- **Os limites são exatos.** Uma lista fechada vale nos dois sentidos: item a mais é violação, e item que deixou de existir sai da lista.

## Como ler as regras

- **Fonte de produção** é todo `.rs` de `src/`, menos os arquivos `tests.rs` e a pasta `src/test_support/`. Sem indicação contrária, a regra vale só para a fonte de produção.
- **Referência a um módulo** é qualquer forma de chegar nele: `use`, grupo (`use crate::{a, b}`), caminho solto no corpo, `crate::`, `super::` ou `omhl::`.
- Comentário e texto dentro de string não contam como referência. As exceções estão escritas na própria regra.
- Os caminhos são relativos a `crates/omhl/src/` nas regras `OMHL` e a `crates/hexlog/src/` nas regras `HEXLOG`.

## Camadas do omhl

| Id | Onde | Regra |
|---|---|---|
| OMHL-01 | `src/` inteiro, inclusive testes unitários | A gravação no `hexlog` leva sempre a sessão: só `append_with_session`, nunca `Hexlog::append` nem `self.hexlog.append`. As chamadas a `append_with_session` ficam só em `facade.rs`, e são exatamente 2. |
| OMHL-02 | `src/` inteiro, inclusive testes unitários | `scan_records` é chamado só em `app/report_sessions.rs` (1 vez) e em `facade.rs` (1 vez). |
| OMHL-03 | `main.rs` | Sem lógica de domínio: nenhuma referência a `hexlog::` e no máximo 30 linhas. |
| OMHL-04 | `main.rs` | O primeiro comando de `main` lê o pid do pai, com `std::os::unix::process::parent_id()`. Nada vem antes. |
| OMHL-05 | `native/` | Não referencia `gate`, `facade`, `guard` nem `delivery_gate`, e não usa o caminho `omhl::`. |
| OMHL-06 | `gate/` | Não referencia `native`, `graphs` nem `delivery_gate`. |
| OMHL-07 | `gate/` | Não conhece o domínio: nenhuma string igual a `"check"`, `"work-item"`, `"work_item"` ou `"attestation"`. |
| OMHL-08 | `adapters/` | Não importa nem referencia `hexlog`. |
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
- **OMHL-32. Nomes neutros de provedor.** Comando, hook, evento, gate e código de erro não levam as palavras `pr` nem `gh`. Num código de erro, `pull-request` só aparece como prefixo (`pull-request-not-found`).
- **OMHL-33. Nome novo na superfície é decisão consciente.** Comando, hook, evento, gate ou código de erro novo aparece no plano e é conferido na revisão, porque é contrato externo.
- **OMHL-34. Nomes aposentados não voltam.** `worktrunk`, `wt switch`, `wt config`, `wt` como palavra solta e `wt-post-start` (também `WtPostStart` e `wt_post_start`) ficam fora de `crates/` e de `plugin/`. Nos documentos, `worktrunk`, `wt switch`, `wt config` e `wt-post-start` aparecem só nos ADRs, nesta regra e na frase do `README.md` que diz que o plugin não depende dele. Nenhum teste inicia o `wt`.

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

- **OMHL-36. Lista fechada.** `[dependencies]` e toda `[target.*.dependencies]` de `crates/omhl/Cargo.toml` têm, somadas, exatamente: `clap`, `hexlog`, `nix`, `regex`, `serde`, `serde-saphyr`, `serde_json`, `sha2`, `tempfile`, `toml` e `uuid`. `tempfile` é dependência de produção, não só de teste.
- **OMHL-37. `sha2` igual nos dois crates.** `crates/omhl/Cargo.toml` e `crates/hexlog/Cargo.toml` fixam a mesma versão do `sha2`.
- **OMHL-38. Pacotes proibidos no `Cargo.lock`**, mesmo como dependência indireta: `tokio`, `hyper`, `reqwest`, `ureq`, `git2`, `async-std`, `serde_yaml` e todo pacote cujo nome começa por `gix`.

## Camadas do hexlog

| Id | Onde | Regra |
|---|---|---|
| HEXLOG-01 | `src/` inteiro, inclusive `store/sqlite/schema.sql` | O motor não conhece o domínio de quem o usa. Nenhum identificador ou string contém, como palavra inteira, `decision`, `decisão`, `premise`, `premissa`, `guideline`, `directive`, `diretriz`, `check`, `gate`, `attestation`, `unit`, `work`, `prd`, `review`, `omc`, `omhl`, `hexflow` ou `claude`. |
| HEXLOG-02 | `src/` inteiro, inclusive `store/sqlite/schema.sql` | A palavra `git` só aparece em `engine/snapshot.rs`. |
| HEXLOG-03 | `src/` inteiro | `block_on` e `futures_executor` só em `store/sqlite/`. |
| HEXLOG-04 | `engine/` | Não referencia `store` nem `catalog`, e não usa `use crate::*` nem `use super::*`, que os trariam escondidos. |
| HEXLOG-05 | `lib.rs` | `engine`, `catalog` e `store` são módulos privados (`mod`, sem `pub`). |
| HEXLOG-06 | `engine/mod.rs` | Os filhos são só os da lista abaixo, com a visibilidade indicada. |

Nas regras HEXLOG-01 e HEXLOG-02, o identificador é quebrado em palavras por `_`, por maiúscula e por dígito: `gateKeeper` contém `gate`, e `gateway` não. Comentário, inclusive de documentação, não conta. No SQL, as palavras-chave `CHECK (` e `CONSTRAINT` são livres.

Visibilidade dos filhos de `engine` (HEXLOG-06):

| Visibilidade | Módulos |
|---|---|
| `pub(crate)` | `ports`, `model`, `snapshot`, `limits`, `chain`, `scan` |
| `pub(in crate::engine)` | `decide`, `rules`, `verify` |

## Dependências do hexlog

- **HEXLOG-07. Pacotes proibidos**, diretos ou indiretos: `git2`, `gix`, `reqwest`, `ureq`, `hyper`, `tokio`, `async-std`, `smol`, `async-global-executor` e `sqlx-macros`. Vale o nome exato: `smol_str` e `hyper-util` são aceitos.
- **HEXLOG-08. `serde_json` sem `arbitrary_precision` nem `preserve_order`**, inclusive quando outro pacote liga a feature.
- **HEXLOG-09. O `hexlog` não depende do `omhl`**, nem indiretamente. A dependência é só no outro sentido.

## Memória e lints do workspace

- **MEM-01. Todo crate herda os lints.** Cada `crates/*/Cargo.toml` tem `[lints]` com `workspace = true`.
- **MEM-02. Os lints de memória não se afrouxam no código.** Em `src/` e em `tests/`, testes incluídos, nenhum `allow`, `warn` ou `forbid` (nem dentro de `cfg_attr`) sobre `disallowed_types`, `disallowed_methods`, `mem_forget`, `redundant_clone`, `implicit_clone`, `needless_pass_by_value`, `needless_pass_by_ref_mut` ou `large_types_passed_by_value`, todos do clippy.
- **MEM-03. A exceção é registrada no lugar.** Só `#[expect(...)]`, com `reason` que começa por `memory-exception:` e diz a alternativa descartada.

## Organização dos testes

As perguntas que decidem entre unitário, integração e ponta a ponta estão no [CONTRIBUTING.md](../CONTRIBUTING.md#testes-unitários-no-gate-integração-no-ci).

- **TEST-01. Pastas de `crates/omhl/tests/`:** só `integration`, `e2e`, `support` e `fixtures`. Nenhum arquivo solto.
- **TEST-02. Pastas de `crates/hexlog/tests/`:** só `integration`, `fixtures` e `proptest-regressions`. Nenhum arquivo solto.
- **TEST-03. Todo arquivo de teste é declarado.** Em `integration/` e `e2e/`, cada `.rs` e cada subpasta tem o seu `mod` no `main.rs` do grupo ou no `mod.rs` da subpasta. Sem o `mod`, o arquivo não compila e o teste não roda, sem nenhum aviso. `fixtures` guarda dado e não é módulo.
- **TEST-04. O unitário fica em `tests.rs`**, declarado no módulo pai com `#[cfg(test)] mod tests;`. Nenhum `#[test]` nem módulo `#[cfg(test)]` com corpo dentro da fonte de produção. Os helpers ficam em `src/test_support/`.
- **TEST-05. O unitário não sai do crate.** Ele não inicia processo (`process::Command`, `Command::new`, `CARGO_BIN_EXE`), não espera pelo relógio (`thread::sleep`, `recv_timeout`, `wait_timeout`, `wait_timeout_while`, `wait_timeout_ms`, `park_timeout`, `park_timeout_ms`, nem por `use` com outro nome) e não abre a fachada (`Hexlog::open`; no omhl, também `Omhl` e `App`). A única exceção é o `recv_timeout` de `crates/omhl/src/ports/files/tests.rs`, que abre um FIFO numa thread e espera o resultado.
- **TEST-06. A integração do `hexlog` usa só a API pública.** Em `crates/hexlog/tests/`, nenhuma referência a `hexlog::engine`, `hexlog::catalog` ou `hexlog::store`, nenhum `#[path]` e nenhum `include!`, `include_str!` ou `include_bytes!` de arquivo de `src/`.

## Comentários e documentos

| Regras | Onde valem |
|---|---|
| DOC-01, DOC-02 e DOC-03 | comentários `///` e `//!` de `src/` dos dois crates, e os documentos `README.md`, `CONTRIBUTING.md`, `GLOSSARY.md`, `AGENTS.md` e `docs/*.md`, menos este arquivo |
| DOC-04 | comentários `///` e `//!` de `src/` dos dois crates |
| DOC-05 | todo comentário da fonte de produção |

`crates/omhl/src/adapters/cli.rs` fica fora das regras DOC-01 a DOC-04, porque ali o comentário é o texto da ajuda. A DOC-05 vale nele também.

- **DOC-01. Medida só com lastro.** Tempo, tamanho ou número de threads citado no texto existe com o mesmo valor no código de produção ou na configuração (`.omhl/`, `Cargo.toml` e os workflows do CI). Número que só um teste tem não serve de lastro. Sem lastro, o número sai.
- **DOC-02. Sem contagem do que o código define.** Nada de "cinco campos" ou "3 comandos" para códigos, variantes, campos, tipos, comandos, regras, etapas, passos, erros, checks, eventos, papéis, relações, skills, versões, travas, cópias, níveis, combinações, camadas, voltas ou formas: a contagem envelhece sem ninguém notar.
- **DOC-03. Sem lista copiada do código.** Três ou mais identificadores do código enumerados em sequência são uma cópia; o texto aponta para onde a lista é definida.
- **DOC-04. Bloco de documentação curto.** Cada bloco `///` ou `//!` tem no máximo 3 linhas seguidas; um atributo no meio não quebra o bloco.
- **DOC-05. Sem id de spec em comentário:** nenhum `CA-`, `CMP-` ou `EMD-` seguido de número. O comentário diz o porquê ali mesmo.
