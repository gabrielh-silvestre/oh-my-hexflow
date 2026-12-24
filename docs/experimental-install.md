# Instalação experimental

A experimental é o que já está na branch `develop` e ainda não virou versão. Ela tem o número da última versão com `-e` no fim, como `X.Y.Z-e`, e traz o binário `omhl` e o plugin do mesmo commit.

Você a instala num projeto por vez. Os outros projetos continuam com a estável.

> **Aviso:** a experimental pode mudar ou quebrar de um dia para o outro. O que você gravar com ela fica no mesmo grafo da estável e continua lá quando você voltar, mas a estável pode não conhecer um recurso novo usado nesses registros.

## Antes de instalar

- Instale a estável, como ensina o [README](../README.md#instalação): o `omhl` precisa estar em `~/.local/bin`.
- Tenha `git`, `curl`, `tar`, `sha256sum` e `claude` no `PATH`. O pacote é só para Linux x86_64.
- Feche as sessões do Claude Code abertas no projeto, ou reinicie-as depois: o `omhl` troca na hora, e o plugin só na sessão seguinte.

## Instalar ou atualizar

Rode dentro do projeto:

```bash
curl -fsSL https://github.com/gabrielh-silvestre/oh-my-hexflow/releases/download/experimental/omhl-experimental.sh | sh
```

Cada mudança que entra na `develop` com o CI verde publica uma experimental nova, mas nada troca sozinho no seu projeto: para atualizar, rode o mesmo comando de novo. Cada projeto fica no commit que instalou.

Para conferir, rode `omhl --version` dentro do projeto. A resposta traz o commit depois do `+`, como `omhl X.Y.Z-e+<commit>`, e o início da sessão do Claude Code mostra o mesmo.

## Voltar à estável

Rode dentro do projeto:

```bash
curl -fsSL https://github.com/gabrielh-silvestre/oh-my-hexflow/releases/download/experimental/omhl-experimental.sh | sh -s -- stable
```

## O que muda na máquina

- `~/.local/bin/omhl` vira um seletor: no projeto com a experimental, e nas worktrees dele, roda o binário experimental; em qualquer outra pasta, a estável. Quando o último projeto volta à estável, o arquivo original volta ao lugar.
- O binário experimental e a cópia da estável ficam em `~/.local/share/omhl-experimental/`.
- No projeto, mudam a chave `omhl.experimental` do `.git/config`, o `.claude/settings.local.json` e, se ele usa os hooks do git do `omhl`, o `core.hooksPath`.

## Limites

- O seletor escolhe pela pasta em que o comando roda, não pela opção `--project-dir`.
- Se você reinstalar a estável pelo comando do README com a experimental em uso, o `omhl` passa a ser a estável em todos os projetos. Instale a experimental de novo no projeto para voltar a usá-la.
- A opção `language` do plugin é guardada por plugin: se você a usa na estável, configure-a também na experimental.
