---
name: omhl-panel
description: Painel de leitura das diretivas e dos checks, desenhado como um mapa de metrô em grafite.
colors:
  ground: "#1b1c1e"
  surface: "#26282b"
  rail: "#323539"
  control: "#3a3d42"
  control-hover: "#42464b"
  code: "#303236"
  text: "#f1f2f3"
  text-hover: "#d9dbde"
  text-muted: "#b4b8be"
  error: "#ff9389"
  line-business: "#f0b443"
  line-architecture: "#6db3f2"
  line-before-commit: "#7fd0a0"
  line-before-push: "#a677f8"
  line-before-merge: "#da734e"
  line-before-comments: "#f1e755"
  line-retired: "#8a8f97"
typography:
  statement:
    fontFamily: "Atkinson Hyperlegible Next, system-ui, sans-serif"
    fontSize: "1.75rem"
    fontWeight: 400
    lineHeight: 1.42
  title:
    fontFamily: "Atkinson Hyperlegible Next, system-ui, sans-serif"
    fontSize: "1.375rem"
    fontWeight: 700
    lineHeight: 1.3
  reading:
    fontFamily: "Atkinson Hyperlegible Next, system-ui, sans-serif"
    fontSize: "1.125rem"
    fontWeight: 400
    lineHeight: 1.65
  interface:
    fontFamily: "Atkinson Hyperlegible Next, system-ui, sans-serif"
    fontSize: "1rem"
    fontWeight: 400
    lineHeight: 1.5
  support:
    fontFamily: "Atkinson Hyperlegible Next, system-ui, sans-serif"
    fontSize: "0.875rem"
    fontWeight: 400
    lineHeight: 1.5
  command:
    fontFamily: "Atkinson Hyperlegible Mono, ui-monospace, monospace"
    fontSize: "1rem"
    fontWeight: 400
    lineHeight: 1.6
rounded:
  code: "4px"
  control: "8px"
spacing:
  "1": "4px"
  "2": "8px"
  "3": "12px"
  "4": "16px"
  "5": "24px"
  "6": "32px"
  "7": "48px"
components:
  button-primary:
    backgroundColor: "{colors.text}"
    textColor: "{colors.ground}"
    rounded: "{rounded.control}"
    padding: "0 16px"
    height: "40px"
  button-primary-hover:
    backgroundColor: "{colors.text-hover}"
  button-secondary:
    backgroundColor: "{colors.control}"
    textColor: "{colors.text}"
    rounded: "{rounded.control}"
    padding: "0 16px"
    height: "40px"
  button-secondary-hover:
    backgroundColor: "{colors.control-hover}"
  nav-item-current:
    backgroundColor: "{colors.text}"
    textColor: "{colors.ground}"
    rounded: "{rounded.control}"
    height: "40px"
  command-block:
    backgroundColor: "{colors.control}"
    textColor: "{colors.text}"
    typography: "{typography.command}"
    rounded: "{rounded.control}"
    padding: "12px 16px"
---

<!-- SEED: established with the user before implementation; re-run /impeccable document once there's code to capture the actual tokens and components. -->

# Design System: omhl-panel

Produto: [PRODUCT.md](PRODUCT.md). Estado em 2026-12-15: direção (fase 1) e fundamentos (fase 2) aprovados pelo dono; componentes (fase 3) e telas (fase 4) aprovados pelo dono.

## Overview

**Creative North Star: "Mapa de metrô em grafite"**

Cada grupo é uma linha colorida e cada item é uma estação dela. Tudo em volta é cinza neutro. A linha do grupo desce pela lista e reaparece no detalhe, passando por cada parte dele.

A prioridade é o conforto de leitura: para o dono, o maior erro seria o painel cansar para ler. O painel fica aberto ao lado do terminal, em tema escuro. Não há imagens.

## Colors

Neutros em grafite e uma cor por grupo. Os textos seguem o contraste da WCAG 2.2 AA (4,5 ou mais).

### Linhas

- **line-business:** diretivas de negócio.
- **line-architecture:** diretivas de arquitetura.
- **line-before-commit:** checks antes do commit.
- **line-before-push:** checks antes do push.
- **line-before-merge:** checks antes do merge.
- **line-before-comments:** checks antes de publicar comentários de revisão.
- **line-retired:** diretivas aposentadas na lista, de qualquer tipo. É cinza de propósito: não é cor de grupo vigente.

### Neutros e estado

- **ground**, **surface** e **rail:** fundo do detalhe, da lista e da barra lateral.
- **control** e **control-hover:** botão secundário e bloco de comando; item sob o cursor.
- **code:** fundo do trecho de código dentro de um texto.
- **text** e **text-muted:** texto principal, foco e botão Atualizar; descrições e rótulos.
- **error:** texto e ícone da falha ao atualizar.

**The Line Rule.** Cor de linha só diz a que grupo o item pertence, e o nome do grupo sempre a acompanha. Uma cor de linha nova precisa se distinguir das outras também com daltonismo (protanopia e deuteranopia).

## Typography

Atkinson Hyperlegible Next em tudo. Atkinson Hyperlegible Mono só em comando e código.

- **statement:** texto da diretiva no detalhe, até 34em de largura.
- **title:** nome da tela e do item.
- **reading:** instrução do check, pergunta e resposta, até 65 caracteres por linha.
- **interface:** nomes na lista (peso 600), menu, botões e descrição expandida.
- **support:** descrição recolhida e notas.

**The Formatted Text Rule.** Texto longo aparece formatado: trecho entre crases vira código, linha com hífen vira item de lista, linha em branco separa parágrafos. As palavras nunca mudam. Decisão do dono em 2026-12-15.

## Layout

- Três áreas: barra lateral (200px), lista (360 a 460px) e detalhe. Lista e detalhe rolam separados.
- Até 1120px, o detalhe toma o lugar da lista e ganha o botão Fechar. Até 860px, a barra lateral vira barra no topo.
- Atualizar fica no rodapé da barra lateral, com a hora da última leitura; na barra do topo, à direita.
- Abrir um item leva o foco ao título do detalhe. Esc ou Fechar devolve o foco ao item na lista.
- Fundos diferentes separam as áreas, sem fios divisórios.
- Todo espaço sai da escala de sete medidas.

## Elevation & Depth

Plano, sem sombra. A profundidade vem dos três tons de fundo.

## Shapes

- Cantos de 8px em botões, itens e blocos de comando; 4px no trecho de código; nenhum nas áreas da tela.
- Linha de 8px. Estação de 16px; a estação aberta (na cor da linha) e as do detalhe (em `text`) são anéis de 28px.
- Ícones Lucide de 20px, traço 2.

## Components

Estilos prontos para o código, em CSS puro: [tokens.css](design/tokens.css) (variáveis e fontes), [components.css](design/components.css) (peças) e [layout.css](design/layout.css) (página). Carregue nessa ordem. As fontes vão junto em `design/fonts/`, porque o painel funciona sem internet.

Estrutura que os estilos esperam, com textos de exemplo:

```html
<body>
  <header class="rail">
    <h1 class="brand">omhl-panel</h1>
    <nav class="nav" aria-label="Grupos"><a href="/guidelines" aria-current="page">Diretivas <span class="count">2</span></a></nav>
    <div class="refresh">
      <p class="failure" role="alert"></p>
      <button class="button primary">Atualizar</button>
      <span class="note" role="status">Lido às 10:42</span>
    </div>
    <p class="project">Projeto<b>example</b></p>
  </header>
  <main class="main"><div class="panes has-item">
    <section class="list" aria-label="Lista">
      <div class="list-head"><h2 class="title">Diretivas</h2><button class="button">Expandir todas</button></div>
      <section class="group architecture">
        <h3 class="group-title">Arquitetura<span>1</span></h3>
        <ol class="line"><li class="item is-current">
          <button class="item-toggle" aria-expanded="false" aria-label="Descrição de example-item"></button>
          <a class="item-name" href="/guidelines/example-item" aria-current="true">example-item</a>
          <div class="item-text">First line of the text</div>
        </li></ol>
      </section>
    </section>
    <section class="detail" aria-label="Detalhe">
      <button class="button close">Fechar</button>
      <article class="architecture">
        <p class="kind">Arquitetura</p><h2 class="title" tabindex="-1">example-item</h2>
        <ol class="stops">
          <li class="stop"><div class="statement">Full text</div></li>
          <li class="stop"><h3 class="stop-title">Pergunta</h3><div class="prose"><p>Question</p></div></li>
        </ol>
      </article>
    </section>
  </div></main>
</body>
```

- A classe do grupo define a cor da linha: `business`, `architecture`, `before-commit`, `before-push`, `before-merge` ou `before-publishing-review-comments`.
- `has-item` em `panes` indica que há um item na rota. `is-open` é o item expandido; `loose`, a estação solta.
- Num check, `item-after` é a nota de dependência, `command` é o bloco do comando e `facts` é a lista da execução.

### Item da lista

- Dois controles: a seta expande a descrição; o nome abre o detalhe.
- Recolhido mostra uma linha da descrição. Expandido mostra o texto todo.
- No item aberto, a estação vira um anel de 28px na cor da linha e o nome passa a peso 700, sem fundo nem contorno. A cor da linha nunca passa pelo nome nem pela seta. Decisão do dono em 2026-12-15.

### Grupo das aposentadas

- Vem depois dos grupos vigentes e começa recolhido. O título é um botão com a seta, o nome "Aposentadas" e a quantidade. Decisão do dono em 2026-12-16.
- Abrir o endereço de uma aposentada abre o grupo. Se a pessoa recolher o grupo e fechar o detalhe, o foco vai para o botão dele.
- Linha cinza, estações vazadas e nome em `text-muted`. Uma nota diz o tipo e a data: "Arquitetura, aposentada em 15/12/2026".
- Da aposentadoria mais recente para a mais antiga. O menu não conta as aposentadas.
- "Expandir todas" só age no que a lista mostra: com o grupo recolhido, as aposentadas ficam de fora.

### Linha

- Nas diretivas, a linha junta os itens do mesmo tipo.
- Nos checks, ela só liga um check ao que está logo acima dele, quando depende dele. A ordem da lista sempre respeita as dependências.
- Um check aceita até 16 dependências. A que a linha não mostra aparece escrita no item: "Depois de ...", ou "Depois também de ..." quando a linha já mostra outra.
- Ordem dos checks de um momento: entre os que já têm as dependências do mesmo momento acima, vem primeiro o que depende do último colocado. Sem nenhum, vem um do qual outro depende; no empate, a ordem alfabética.
- Check que a linha não liga a nenhum outro é uma estação solta, com anel na cor do momento.

### Detalhe

- Diretiva: texto, pergunta, resposta e transposição. Sem confirmação no banco, uma parada só diz isso.
- Diretiva aposentada: "Aposentada em ..." ao lado do tipo e, depois do texto, "Motivo da aposentadoria" e "O que ficou no lugar". A linha mantém a cor do tipo.
- O que ficou no lugar é um link. Diretiva aposentada leva "(aposentada)" depois do link; check aposentado e check nativo aparecem sem link, com "(aposentado)" e "(fora do painel)".
- **The Interrupted Line Rule.** Quando há motivo e nada ficou no lugar, ou quando o que ficou também foi aposentado, a linha fica tracejada nessa parada e a frase ganha o tamanho `title`. Só esses casos usam a linha tracejada. Decisão do dono em 2026-12-16.
- Check: instrução, comando e execução (bloqueia, tempo máximo, depende de). Dependência que não está no painel, como um check nativo, aparece sem link, com "(fora do painel)". Sem comando, a parada diz que o omhl não o executa. Sem tempo máximo, a linha não aparece.
- Termo menos óbvio tem um botão de informação que abre a explicação ali mesmo.

### Nomes na tela

- Tipos de diretiva: "Negócio" e "Arquitetura".
- Momentos: "Antes do commit", "Antes do push", "Antes do merge" e "Antes de publicar comentários", nessa ordem. Grupo sem itens não aparece.
- Transposição: "Não transposta", "Parcialmente transposta" e "Transposta". Sem valor no banco, vale "Não transposta". Explicação: "Diz o quanto desta diretiva já foi levado para as instruções, os hooks e os checks do projeto."

### Botões e menu

- **Atualizar** é o único botão claro. Durante a leitura, vira "Atualizando" e não aceita clique.
- O botão de expandir alterna entre "Expandir todas" e "Recolher todas".
- O menu mostra a quantidade de itens ativos de cada grupo.

### Mensagens

- Cada mensagem diz o que aconteceu e o que dá para fazer.
- Nada aberto: "Escolha uma diretiva. O texto completo e a confirmação aparecem aqui." ou "Escolha um check. A instrução, o comando e as condições aparecem aqui."
- Nenhum registro: "Nenhuma diretiva gravada" ou "Nenhum check gravado", com "Grave a primeira (o primeiro) pelo Claude Code e depois atualize o painel."
- Item ausente ou check aposentado: "Este item não está ativo", o nome completo dele e um botão para ver todos do grupo.
- Diretiva sem confirmação: "O banco não tem pergunta e resposta para esta diretiva."
- Aposentada sem motivo no banco: "O banco não tem o motivo desta aposentadoria." Sem destino também: "O banco não registra se algo ficou no lugar."
- Aposentada com motivo e sem destino: "Nada ficou no lugar." Com o destino aposentado: "O que ficou no lugar também foi aposentado."
- Check sem comando: "Este check não tem comando. O omhl não o executa."
- Fim da lista de checks: "Os checks nativos do omhl não aparecem aqui, porque não ficam no banco."
- Primeira leitura: "Lendo o banco" no lugar da hora, linhas `skeleton` na lista e nenhuma contagem no menu.
- Falha ao atualizar mantém a última leitura na tela. "Falha ao atualizar" aparece logo acima do botão Atualizar, na cor `error`, e a hora da última leitura continua abaixo dele. O próprio botão tenta de novo.
- **The Still Layout Rule.** Nenhum aviso move o que já está na tela. Decisão do dono em 2026-12-15.

### Movimento

- A seta gira em 160ms e os fundos mudam em 150ms. Nada se move ao carregar a tela.
- Com a opção de movimento reduzido do sistema, nada se anima.
- O botão Atualizar troca de cor sem transição, para o texto nunca perder contraste.

### Estrutura para leitor de tela

- O nome `omhl-panel` é o título 1. Lista e detalhe são título 2; grupos e partes do detalhe, título 3.
- O aviso de falha fica sempre na página, vazio, com `role="alert"`. A hora da leitura usa `role="status"`.
- A seta da lista, o botão do grupo das aposentadas e o botão de explicação informam `aria-expanded`. O item aberto usa `aria-current`.

## Do's and Don'ts

### Do:

- **Do** deixar o texto do item ser o elemento mais forte da tela.
- **Do** usar controles comuns da web: menu, lista, link e botão.
- **Do** mostrar o nome do item como ele é usado no terminal.

### Don't:

- **Don't** sugerir sequência onde ela não existe.
- **Don't** dar cor de linha a um botão de ação.
- **Don't** fantasiar a tela de mapa: o metrô entra pela linha, pela estação e pela letra.
