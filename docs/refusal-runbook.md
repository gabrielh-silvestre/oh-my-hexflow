# Runbook: o `omhl` está barrando trabalho honesto?

Este runbook mede as recusas do `omhl` neste repositório e diz, trava por trava, se ela protege o trabalho ou só atrapalha. Ele vale só para este repositório. Rode-o quando quiser decidir sobre uma trava, e de novo depois de mudar uma trava ou uma instrução.

## O que conta como recusa injusta

- **Injusta:** a recusa não mudou o trabalho. O agente só refez o pedido em outra forma, desistiu ou contornou.
- **Justa:** o agente corrigiu algo real antes de seguir, ou a recusa preservou um registro que ele ia alterar.

| O que aconteceu | Veredito |
|---|---|
| `cd <pasta>; omhl get X` é recusado; `omhl get X` passa | Injusta |
| Para o commit passar, o agente esconde um arquivo e o devolve depois | Injusta: contornou |
| Falta a confirmação do dono; o agente pergunta e grava a resposta | Justa |
| O papel ia reescrever o texto de um registro de outro autor; repete com o texto original | Justa |

O [grupo do código](telemetry.md#grupos-das-recusas) não decide o veredito. Ele é fixo por código, e o runbook existe para conferir se ele corresponde ao uso.

## De onde vêm os dados

| Fonte | O que responde | Limite |
|---|---|---|
| Telemetria (`omhl report usage`) | Contagem por comando, código e versão | Recusa de hook é só contada; veja [o que não dá para observar](telemetry.md#o-que-não-dá-para-observar) |
| Transcripts do Claude Code | O pedido, a recusa e o que o agente fez em seguida | Só sessões do Claude, e só enquanto o Claude Code guarda os arquivos |

O [scripts/refusal-cases.py](../scripts/refusal-cases.py) lê os transcripts deste projeto e das worktrees dele. Ele não altera o repositório nem o banco e não envia nada; só soma à telemetria a própria chamada ao `omhl report codes`.

## Passo a passo

### 1. Escolha o período

Use `--since` e `--until` (`AAAA-MM-DD`) em todos os comandos da rodada. Para comparar duas versões, corte o período na data em que a versão nova foi instalada. O fim no dia anterior evita que as sessões abertas mudem a contagem no meio da rodada.

### 2. Conte

```sh
omhl report usage
scripts/refusal-cases.py count --since 2026-12-01 --until 2026-12-17
```

O `count` mostra, por código, quantas recusas houve, o que veio depois e o custo mediano: quantas chamadas até a mesma ação passar, ou 1 quando ela não passou mais. O fim da saída traz as barreiras do início do código e do merge.

### 3. Escolha as recusas frequentes

Leia os códigos com 5 recusas ou mais no período. Os outros entram no relatório só com a contagem: com menos casos, a proporção não diz nada.

### 4. Leia os casos

```sh
scripts/refusal-cases.py cases compound-command --since 2026-12-01 --until 2026-12-17
```

O comando separa até 10 casos, espaçados no período e sempre os mesmos para o mesmo período. Cada um traz o pedido, a resposta e as chamadas seguintes. Dê um veredito a cada caso, com uma frase de prova:

1. **Compare o pedido recusado com o que passou.** Mudou só a forma: injusta.
2. **Sem novo pedido,** veja o que o agente fez no lugar. Desistiu ou chegou ao mesmo dado por outro caminho: injusta.
3. **Na dúvida,** abra o transcript indicado no caso. Se a dúvida continuar, marque como indefinido e deixe fora da proporção.

O `same values` compara os valores dos pedidos de `omhl append`, sem os nomes das chaves. Anote se ele concorda com o seu veredito: isso mostra se vale a pena o `omhl` registrar essa comparação sozinho.

### 5. Dê o veredito por trava

- **Candidata:** mais da metade dos casos julgados foi injusta. A trava pode sair ou virar instrução.
- **Fica:** metade ou menos foi injusta.

Ordene as candidatas por custo contra ganho:

- **Custo:** número de recusas × proporção de injustas × custo mediano do `count`.
- **Ganho:** o erro real que a trava evitou nos casos lidos. Descreva-o; não invente um número. Sem nenhum caso, escreva que não houve.

Uma candidata só muda por decisão do dono.

### 6. Mostre as barreiras, sem recomendar

Mostre quantas vezes a barreira do início do código e a do merge dispararam, em quantas tentativas e em quais work items. Descreva o que cada recusa encontrou. O runbook não recomenda nada sobre elas: o dono decide.

### 7. Salve o relatório

Salve em `.ignore/reports/`, no checkout principal. O relatório cita as conversas do dono e nunca entra no git. Ele traz o período, a versão do `omhl`, a tabela por trava, as barreiras e os limites da rodada. Não copie credencial nem texto pessoal de um transcript.

## Limites

- A contagem reconhece a recusa pelo cabeçalho que o `omhl` imprime. Uma recusa cuja saída o agente filtrou ou jogou fora, ou pedida com `--format json`, não aparece.
- Uma recusa lida depois, na saída de um comando em segundo plano, conta no momento da leitura.
- "Passou" quer dizer que a próxima ação do mesmo tipo passou, mesmo com outro alvo.
- O custo indireto das travas, como rodadas de revisão e emendas de spec, fica de fora.
