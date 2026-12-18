# Contribuindo

Este arquivo é a casa de quem desenvolve o plugin e do que vale só para este repositório. Quem só usa o plugin encontra o que precisa no [README](README.md).

## Por onde começar

- [docs/plugin-and-project-boundary.md](docs/plugin-and-project-boundary.md): o que o plugin impõe, o que é opcional e o que é só deste repositório, e onde cada tipo de texto mora.
- [plugin/examples/README.md](plugin/examples/README.md): arquivos de check e de diretiva prontos para copiar.
- [docs/architecture.md](docs/architecture.md): o mapa dos módulos.
- [AGENTS.md](AGENTS.md): as instruções do agente que trabalha neste repositório.
- [docs/refusal-runbook.md](docs/refusal-runbook.md): como medir se as recusas do `omhl` protegem ou só atrapalham.

## Convenções

As convenções do repositório moram no [AGENTS.md](AGENTS.md), inclusive a do idioma do código, e em `.omhl/guidelines/`, como diretivas carregadas no grafo. Leia as duas fontes antes de mexer no código.

## Desenvolvimento

`cargo test` sem filtro roda a suíte inteira, que é pesada. Ao mexer em área coberta por `tests/`, rode só o módulo afetado (`cargo test -p <crate> --test integration <modulo>::`; no omhl, `--test e2e` para o e2e; `--lib <modulo>::` para o unitário). O critério que decide o grupo de cada teste está em [Testes unitários no gate, integração no CI](#testes-unitários-no-gate-integração-no-ci).

Para desenvolver o plugin, abra o Claude Code com `claude --plugin-dir plugin/`.

Depois de puxar mudanças, recompile e copie o binário de novo, como no passo de compilar do fonte da [instalação](README.md#instalação).

## Grafos do código

Este repositório usa o [GitNexus](https://github.com/abhigyanpatwari/GitNexus) e o Graphify para quem desenvolve nele. É configuração só do repositório: o plugin não depende dela. Os grafos não são versionados.

| Grafo | O que indexa | Quando usar |
| --- | --- | --- |
| GitNexus `oh-my-hexflow` | produção, testes e documentação | achar os testes que cobrem um símbolo, antes de rodar só o módulo afetado |
| GitNexus `oh-my-hexflow-prod` | o mesmo, sem os testes | impacto em produção: no grafo completo, o filtro de testes do GitNexus deixa passar testes unitários |
| Graphify (`graphify-out/`) | código e documentos versionados, sem os testes | ter uma visão geral, descobrir onde algo está e navegar entre documentos |

Ao consultar:

- Quem chama o quê, e o impacto de uma mudança, são perguntas para o GitNexus. Ele também erra: já ligou chamada da biblioteca padrão ou de dependência a uma função do projeto com o mesmo nome. Confira no código o que for decisivo.
- Não filtre o GitNexus pela confiança da ligação: na conferência feita aqui, quase todas as ligações por coincidência de nome, de confiança baixa, estavam certas.
- No Graphify, a falta de uma ligação não prova que a chamada não existe. Ele perde chamadas entre arquivos e liga por engano nomes iguais, inclusive entre crates que não dependem um do outro.
- Não conte com o Graphify para saber qual documento explica um trecho de código: ele liga pouco os documentos ao código, e muitos documentos viram um nó só.
- Quando o código muda, o `graphify update` pode trocar o nome de uma comunidade pelo de um símbolo ou arquivo. Para nomear de novo com o Claude, rode no checkout principal `flock .ignore/graph-sync/lock graphify label . --backend=claude-cli --model=sonnet`.

Instale com `npm install -g gitnexus` e `uv tool install graphifyy`. O script também usa o `jq` para ler JSON, o `rsync` para a cópia e o `flock`, do util-linux, para a trava. Na primeira vez, e quando quiser atualizar tudo, inclusive os documentos, rode no checkout principal:

```bash
bash scripts/graph-sync.sh sync --docs
```

A extração dos documentos usa o Claude pela CLI `claude` e gasta do seu limite de uso. Sem `--docs`, o comando atualiza o GitNexus e o código no Graphify sem modelo, e avisa quando há documento pendente.

O hook do [`.claude/settings.json`](.claude/settings.json) roda a sincronização em segundo plano depois que o agente executa um `omhl close` ou um `git pull` que mude a `main` ou a `develop`. Com uma tag `v*` ainda não processada no clone, a mesma rodada extrai os documentos. O resultado chega ao agente no turno seguinte.

- Um `git pull` no seu terminal não dispara o hook, nem um comando que o agente rode fora da ferramenta Bash. Rode o script à mão.
- A leitura é sempre do checkout principal como está, inclusive o que não tem commit, mesmo que o comando saia de uma worktree. Edições feitas depois da última sincronização não aparecem.
- O grafo de produção vem de uma cópia sem testes em `.ignore/graph-prod/`, que o script mantém. Não edite a cópia.
- O GitNexus não indexa pastas e arquivos que começam com ponto, como o `.omhl/`.
- O GitNexus também não lê `.gitignore` de subpasta. Pasta comum ignorada assim precisa entrar no [`.gitnexusignore`](.gitnexusignore); o script avisa quando um arquivo ignorado é indexado.
- O recorte de testes está no [`.graphifyignore`](.graphifyignore) e no `TEST_PATH` do [script](scripts/graph-sync.sh); mude os dois juntos.
- Não rode `graphify hook install`: neste clone, a pasta de hooks do git é do `omhl`.

## ADRs

O projeto não escreve mais ADRs. Os arquivos de `docs/adr/` são histórico congelado: nenhum é editado, renomeado ou movido. A decisão nova mora no grafo, como uma `decision` ancorada por `rests-on`. Onde um ADR deixou de valer, o README e o `docs/` dizem o comportamento atual, e o ADR fica como está.

## Fluxo de PR filho e agregadora

Abra um PR filho intermediário quando o mesmo work item se divide em entregas revisadas em separado; esse PR intermediário para depois de colar a tabela no corpo, e só o PR agregador do mesmo work item recebe o `gate-delivery`, o merge e o `close`. Já o PR que entrega um work item filho de uma divisão aninhada corre o próprio `gate-delivery`, o merge na branch de agregação do pai e o `close`. Na entrega do work item pai, o PR do pai é apresentado ao dono com os desenhos da skill `archify-pr` antes da aprovação para o merge.

## Gate local, CI e merge

### A `main` com proteção do GitHub

As camadas que bloqueiam o merge estão na lista "O merge é bloqueado em camadas" de [Testes unitários no gate, integração no CI](#testes-unitários-no-gate-integração-no-ci).

### O custo do `pre-push`

Uma worktree nova nasce com o `target/` vazio, então o primeiro `before-commit` e o primeiro `before-push` dela são frios. Antes do primeiro `git push` numa worktree nova, rode:

```bash
cargo clippy --workspace --all-targets --profile checks --locked -- -D warnings
cargo test --workspace --lib --profile checks --locked --no-run
```

Os dois são necessários: o `cargo clippy` aquece o commit e o `cargo test --no-run` aquece o push.

### Testes unitários no gate, integração no CI

O `checks.unit-test` (`.omhl/checks/unit-test.toml`) limita os testes simultâneos: sem o limite, o gate morno usava mais núcleos do que o pre-push comporta.

Três perguntas e um critério de módulo, de cima para baixo, decidem o grupo de um teste; a primeira resposta "sim" vale:

1. Executa o binário `omhl` compilado (`CARGO_BIN_EXE_omhl`) ou um hook git real? É e2e (`crates/omhl/tests/e2e/`).
2. Chama git, `sh` ou outro processo, ou espera o relógio (`sleep`, timeout)? É integração.
3. Passa pela fachada (`Hexlog::open`, `Omhl`, `App`)? É integração.

Se as três respostas são não e o teste não atravessa dois módulos, ele é unitário: fica num `tests.rs` ao lado da fonte (`src/<modulo>/tests.rs`) e roda no `--lib`. Um teste atravessa dois módulos quando o que o seu assert afirma depende da lógica de outro módulo: ele chama uma função de outro módulo e afirma sobre o resultado, ou afirma o comportamento combinado dos dois. Esse teste também não é unitário: vai para a integração. Módulo, aqui, é o módulo de primeiro nível de `src/` (arquivo ou pasta) e, dentro de `adapters/`, `app/` e `workflow/`, o de segundo nível (por exemplo `adapters::text` ou `workflow::gap`). O módulo do teste é o do arquivo de onde ele vem (`src/<m>/tests.rs` ou `tests/<grupo>/<m>.rs`). Não atravessa: chamar o próprio módulo (API pública ou submódulo dele), usar outro módulo só para montar a entrada ou o valor esperado (tipo, contrato, constante, tabela, catálogo embutido, hash), nem comparar entre si tabelas ou catálogos embutidos de outros módulos.

Não há teste que leia a árvore do repositório, os documentos, a configuração, o CI/CD ou o código Rust como texto: a regra está no [AGENTS.md](AGENTS.md). O `omhl-hook.sh` roda por `sh`, mas fica em ponta a ponta (`crates/omhl/tests/e2e/hook_script.rs`), porque é a entrada real dos hooks na máquina de quem usa o plugin.

O `support/` tem lugar diferente em cada crate: no `hexlog` fica dentro de `integration/`, e no `omhl` fica em `tests/support/`, porque os dois binários o usam. Os testes de integração do `hexlog` usam só a API pública.

O merge é bloqueado em camadas (decisão `perf2-bloqueio-camada-dupla`):

1. Os rulesets `main` e `develop` do GitHub exigem os statuses `style`, `compile` e `unit` do workflow `ci`, do app do GitHub Actions (`integration_id` 15368); os jobs `integration`, `e2e` e `doctest` rodam em todo PR sem bloquear o merge no GitHub, e o `omhl merge` espera todos verdes. Os rulesets também proíbem deletar a branch protegida ou reescrevê-la com force-push. O papel admin só contorna as regras no merge de um PR, marcando o bypass de forma explícita (`bypass_mode: pull_request`); um push direto na `main` ou na `develop` fica bloqueado para todos.
2. Com `[provider]` ligado, o `omhl merge` grava a attestation de `checks.ci-green-before-merge`, e o agente não a grava. A attestation manual vale só no merge feito pelo dono no GitHub ou num projeto sem `[provider]`, e cita a execução do CI do mesmo commit (os seis jobs do workflow `ci` verdes). Selecione a execução com `gh run list --workflow ci.yml --branch <branch> --event pull_request --limit 1 --json databaseId,headSha,conclusion,url`. Exija `conclusion` igual a `success` e `headSha` igual a `git rev-parse HEAD`, e grave os dois na nota: `omhl attest checks.ci-green-before-merge work-items.<id> --outcome passed --note "<url> <headSha>"`. Depois de um rebase (por exemplo, no merge de pilha do `gh stack`), o SHA muda: espere o CI novo e ateste de novo.

Se o `proptest` gravar uma semente nova em `crates/hexlog/tests/proptest-regressions/chain_properties.txt` (arquivo rastreado) numa rodada local, restaure o arquivo antes do commit.

### Reajustar o `timeout_secs` do `unit-test`

O `unit-test` é exceção à regra fria (decisão `perf2-timeout-secs-incremental`): com o build frio proibido na máquina do dono, o prazo é `max(120, 2 x parede)` de uma rodada logo depois de `touch crates/hexlog/src/lib.rs`, que recompila `hexlog` e `omhl`, o pior caso incremental.

### O programa gravado na attestation

O `docs/mechanical-gates.md` descreve o [programa gravado na attestation](docs/mechanical-gates.md#o-programa-gravado-na-attestation). Aqui o nome engana: `cargo` é um link para `rustup`, e o `rustup` decide o que roda pelo nome com que foi chamado. Gravar o destino do link e o sha256 juntos, como campo novo da attestation, é um follow-up.

## Worktrees neste repositório

Crie a worktree de um work item de dentro do Claude Code, com o comando do [AGENTS.md](AGENTS.md). O portão de criação (`[creation_gate]`) só age sobre o comando que o Claude Code roda pelo `Bash`. Num terminal comum a branch nasce sem passar por ele e só recebe a marca de nascimento depois, no hook `session-start`.

## Release

Quem instala o plugin sem fixar ref recebe a `develop`, então um hook novo chega no merge do PR na `develop`, antes do binário que o atende. Essa janela, do merge do PR até a release, é aceita pelo dono. Com o binário anterior, o `omhl-hook.sh` converte o subcomando desconhecido em saída 2 no `mcp-merge-guard` (o merge pelo MCP é negado) e em saída 1 nos outros hooks (erro de hook sem bloqueio). O wrapper não trata o subcomando desconhecido como sucesso, porque isso abriria a guarda de merge; um teste de `crates/omhl/tests/e2e/hook_script.rs` fixa essas saídas. A release segue esta ordem:

1. Antes do merge que publica uma versão nova, quem prepara a release chama o agente `oh-my-hexflow:code-reviewer` sobre a documentação e os comentários que mudaram entre a tag `vMAJOR.MINOR.PATCH` da última release publicada a partir da `main` (confira na página de releases; uma tag sem publicação ou de outro marco, como `panel-ui-stock`, não conta) e o commit da `develop` que vai para a `main`: `README.md`, `GLOSSARY.md`, `AGENTS.md`, `docs/*.md` e os `///` e `//!` de `crates/*/src`, sem `plugin/`, `docs/adr/` e `.omhl/`. O revisor não edita; ele aponta arquivo e linha do texto que:
   - repete o que o código já diz, inclusive medida, contagem e lista de nomes que o código define;
   - ficaria falso se só o código mudasse, sem que um teste acusasse;
   - narra um fato em vez da razão, do contrato que o leitor segue ou do que um teste protege;
   - repete um comportamento que um teste de integração já documenta (instrução ao leitor, como o manual de um comando, não conta).

   Corrija cada achado na `develop` antes do merge: melhore o código até o texto sobrar, ou apague o texto, sem marcador de exceção. Se a `develop` mudar depois da revisão, pelas correções ou por outro PR, o revisor confere o que mudou até o commit que vai ao merge.
2. O dono faz o merge da `develop` na `main` pela página do PR no GitHub, com merge commit. O `omhl merge` e o agente não fazem esse merge.
3. Depois do merge na `main`, o `release.yml` espera o `ci` verde nesse merge commit; se a versão do `Cargo.toml` ainda não tem tag `v<versão>` no remoto, o workflow cria a tag e publica o binário e o `.sha256`. Se essa versão já tem tag e release publicada, o workflow não faz nada. Se a publicação falhou depois da tag, reexecute a execução falha do `release.yml` no mesmo commit.
4. O dono confere a publicação em `https://github.com/gabrielh-silvestre/oh-my-hexflow/releases/download/v<versão>/`, o endereço da versão exata. Nunca use `releases/latest/download/` como prova: se o `release.yml` falhar, o `latest` responde com a release anterior e a conferência passa sem o binário novo.

Quem segue a `main` aceita a janela entre o merge e a publicação do binário, a mesma que quem segue a `develop` já aceita.

O [aviso de atualização do README](README.md#avisos-de-atualização) diz a quem atualiza que instale o binário antes de atualizar o plugin.

## Binário novo depois do merge

Depois do merge e antes de qualquer gravação no banco real, instale o binário novo em `~/.local/bin/omhl` (`cargo install --locked --path crates/omhl --root ~/.local`), o binário que os hooks de git executam; se os hooks apontam para outro caminho, rode `omhl hooks install` com o binário novo. Nunca rode o `target/debug` ou o `target/release` de uma worktree contra o banco real. O limite que explica a regra, um binário anterior sobre um banco com sessão, está em [docs/architecture.md](docs/architecture.md).
