# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack

Angular em TypeScript, num projeto só: a interface e um servidor Node pequeno, que lê o banco em modo só leitura e entrega os dados. O resultado é um executável único, `omhl-panel`, que roda na máquina da pessoa sem Node instalado e abre no navegador. O painel não usa código do `omhl` nem do `hexlog`. Escolha confirmada pelo dono.

Sem biblioteca de componentes nesta entrega: a tela usa HTML e o CSS do design system, sem Tailwind. O Angular Aria é a escolha para quando um componente precisar dele.

## Users

Quem já usa o omhl no dia a dia e tem diretivas e checks gravados num projeto. O dono do omhl é o primeiro usuário.

A situação: a pessoa organiza as configurações conversando com o Claude Code no terminal e olha o painel ao lado para enxergar o conjunto, achar um item e ler o detalhe dele.

Quem está conhecendo o omhl não é o público principal. Os termos menos óbvios, como "transposição", levam uma explicação curta sob demanda, sem ocupar a tela.

## Product Purpose

Dar apoio visual a quem organiza as diretivas e os checks de um projeto pelo Claude Code CLI. Pelo terminal é difícil ter a visão ampla do que está valendo; o painel mostra tudo em grupos e deixa entrar no detalhe de cada item.

A primeira entrega funciona quando a pessoa roda o executável na pasta do projeto e vê exatamente as diretivas e os checks ativos no banco, com o detalhe de cada um. As diretivas aposentadas ficam à parte, para a pessoa saber por que uma regra deixou de valer.

## Positioning

Lê o mesmo banco que o omhl usa para decidir o que vale, sem depender do plugin nem do comando `omhl` instalados. Precisa só do SQLite e do `.omhl.toml` que marca o projeto.

## Operating Context

- Aberto ao lado do terminal, muitas vezes em meia tela.
- Toda mudança de configuração acontece no Claude Code CLI; depois dela, a pessoa clica em "Atualizar" no painel.
- O nome do item na tela e no endereço é o mesmo usado no terminal: `guidelines.commit-policy` fica em `/guidelines/commit-policy`.

## Capabilities and Constraints

**Primeira entrega**

- Dois grupos: diretivas, separadas em negócio e arquitetura, e checks, separados pelo momento em que rodam. Abre em diretivas; não há tela de visão geral.
- Lista com a descrição de cada item, que expande e recolhe, um por vez ou todos.
- Detalhe ao lado da lista; em janela estreita, no lugar dela.
- Detalhe da diretiva: texto, tipo, transposição, pergunta e resposta da confirmação.
- Grupo das diretivas aposentadas, recolhido no fim da lista. O detalhe diz quando a diretiva foi aposentada, por que e o que ficou no lugar dela.
- Detalhe do check: instrução, comando, tempo máximo, momento, se bloqueia e de qual check depende.
- Botão "Atualizar", sem atualização automática.

**Limites**

- Só leitura: nada no painel grava no banco.
- Mostra só o que está no banco, sem comparar com os arquivos.
- Um projeto por vez.
- Checks nativos do omhl não aparecem, porque não estão no banco; a tela avisa.
- Checks aposentados não aparecem. As diretivas aposentadas têm um grupo próprio.

**Rotas**

- `/` leva a `/guidelines`. As demais são `/guidelines`, `/guidelines/:name`, `/checks` e `/checks/:name`.
- O caminho diz o que está na tela; a query string fica reservada para como se vê (filtro, busca, ordenação).

**Fora da primeira entrega:** configuração de fluxo, busca, filtros, tema claro, destaque do que mudou, histórico, grafo e agente embutido. O painel será expandido em entregas pequenas, e a base precisa aceitar grupos novos.

**Termos:** diretiva (`guideline`), check, transposição, tenant. As definições estão em [GLOSSARY.md](../GLOSSARY.md).

## Brand Commitments

- Nome do executável: `omhl-panel`.
- Rótulos e botões em português. Os textos das diretivas e dos checks aparecem como foram gravados, hoje em inglês.

## Evidence on Hand

- Dados reais deste projeto, lidos do banco em 2026-12-15: 41 diretivas (8 de negócio, 33 de arquitetura) e 6 checks.
- Conteúdo difícil para testar o layout: o texto de `checks.doc-review` tem 1.442 caracteres; a diretiva típica tem 153 e a maior, 372.
- Rascunho da estrutura, aprovado quanto à organização da tela e em aberto quanto à aparência: https://claude.ai/artifact/9ttjHYF3JNh6hCYN5NRDsr
- Não há pesquisa com outros usuários, depoimentos nem métricas de uso.

## Product Principles

1. O painel mostra; o terminal muda.
2. O que está na tela é o que está no banco, e o que deixou de valer aparece separado do que vale.
3. O nome na tela é o nome que se usa no terminal.
4. O painel é opcional: funciona sozinho e nunca é requisito do omhl.
5. Cada entrega é pequena, e a base já nasce pronta para crescer.

## Accessibility & Inclusion

Confirmado para a etapa de design: contraste mínimo de texto, uso completo pelo teclado e tamanho adequado das áreas de clique. O padrão exato ainda não foi definido.
