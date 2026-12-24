# Telemetria local

O `omhl` registra, na própria máquina, cada comando e cada hook que roda num projeto marcado. O registro serve para ver como os agentes usam o `omhl`: o que é recusado, o que se repete e o que demora. Nada é enviado a lugar nenhum e nenhum serviço é necessário.

## O que é guardado

Uma linha por execução que termina (sucesso, recusa, erro de uso, ajuda e hook), com:

- o instante de início, a duração total e as partes dela (espera pelo lock do banco, gravação em disco e processos filhos, por programa);
- o caminho do comando, os nomes das opções dadas, o formato de saída e o tamanho da saída em bytes;
- o id alvo (de um record, de um check ou do work item lido do nome da branch ou do caminho da spec), o papel, a sessão, o work item e o projeto (o tenant do marcador);
- a versão do `omhl`, quem chamou (hook do Claude Code, hook do git, agente ou não identificado) e se rodou dentro do Claude Code;
- o código e o campo da recusa;
- os códigos dos avisos de revisão de decisão e do aviso de linha do trecho que a execução mostrou, com a contagem de cada um, sem texto, caminho nem id de decisão;
- o número de records do projeto, quando a execução abriu o banco.

Um id dado como argumento ou dentro de um pedido é guardado, mesmo quando não existe: um texto digitado no lugar de um id, se tiver o formato de um id, também é guardado. Fora esses ids, nunca entram mensagem, corpo de pedido, saída, valor de opção, nome de branch nem caminho. O campo da recusa é cortado antes do primeiro nome que o `omhl` não conhece. Um erro de uso, uma ajuda ou uma versão não registra opções nem formato.

Fora de um projeto marcado nada é registrado, e uma execução com `--db` também não registra nada.

## Como ler

```sh
omhl report usage
omhl report usage --all-projects
omhl report usage --format json
```

O `omhl report usage` mostra o projeto atual; `--all-projects` soma todos os projetos da máquina. Ele responde, sem abrir o banco:

- quais comandos são mais usados e quais nunca foram (`most used`, `never used`);
- o que se repete ou se encadeia (`repeated`, `sequences`; a paginação do `list` é contada à parte);
- quais recusas pedem mais tentativas (`refusals of commands`, com o sucesso posterior do mesmo comando e alvo);
- quais comandos e hooks somam mais tempo, e em que ele é gasto.

As entradas, a saída e os erros estão na [página do comando](../plugin/skills/directives-flow/references/report-usage.md).

Os números são contagens, nunca percentuais, dos últimos 30 dias; só a comparação entre versões usa todo o histórico, inclusive os totais. Execuções sem sessão são ligadas pelo horário, quando começam no máximo 10 minutos depois do fim da anterior, e aparecem à parte, como `approximate (no session)`. `no later success` diz só que não houve sucesso depois na mesma cadeia, não que o agente desistiu.

O [`omhl report decision-reviews`](../plugin/skills/directives-flow/references/report-decision-reviews.md) mostra quantas vezes cada aviso apareceu no projeto (`shown`), contando todo o histórico, e responde `unavailable` com a telemetria desligada ou ilegível.

## Onde fica

No arquivo `telemetry.jsonl`, na mesma pasta do `omhl.db` (`$XDG_DATA_HOME/omhl`, ou `~/.local/share/omhl`), com a mesma permissão (`0600`). Ele é separado do banco.

Uma falha da telemetria não muda o resultado, a saída nem o código de saída do comando, e não imprime nada. O registro de uma execução não espera por lock nem por confirmação do disco: com o arquivo ocupado, o evento é descartado. A limpeza diária espera a confirmação do disco.

## Como desligar

No `.omhl/workflow.toml` do projeto:

```toml
[telemetry]
enabled = false
```

Vale o arquivo do checkout principal, para todas as worktrees. Sem o arquivo ou sem a chave, a telemetria fica ligada. Com o arquivo ilegível, um TOML inválido ou um valor errado, nada é registrado. Desligar não apaga o que já foi gravado.

Um `omhl` anterior à telemetria recusa um `workflow.toml` que tenha a tabela `[telemetry]`.

## Como apagar

Apague o `telemetry.jsonl` e o `telemetry.jsonl.tmp`, que sobra quando uma limpeza para no meio. Isso apaga só a telemetria: o banco não muda. Um apagamento feito durante uma limpeza pode trazer o conteúdo antigo de volta; nesse caso, apague de novo.

## Retenção

Uma vez por dia (UTC), o primeiro comando reescreve o arquivo; hooks nunca fazem essa limpeza. Os eventos que acontecem durante a limpeza se perdem.

- Execuções com mais de 30 dias viram totais sem horário, por versão, projeto, papel, comando, código e campo, sem sessão, work item nem alvo. Os totais somam também as contagens dos avisos.
- Passagens de hook (execução de `omhl hook` sem código) viram totais já na primeira limpeza; o total guarda o dia enquanto ele está dentro dos 30 dias.
- Os totais ficam para sempre.
- Uma linha que o `omhl` não entende por inteiro é copiada como está.

## Grupos das recusas

Cada código de recusa pertence a um grupo:

- **friction** (atrito): basta refazer o pedido;
- **protection** (proteção): o agente precisa mudar o trabalho ou esperar;
- **omhl-failure** (falha do `omhl`): o próprio `omhl` falhou, inclusive quando isso causa uma negação.

O `omhl report codes` lista cada código com o grupo e o motivo.

## O que não dá para observar

- erros de gravação (disco cheio, sandbox que bloqueia a pasta);
- execuções que não terminam: panic, estouro de pilha, sinal, inclusive um hook morto por timeout;
- o binário ausente;
- uma limpeza ou uma máquina que para no meio;
- um projeto cujo `workflow.toml` não pode ser lido.

## Formato

O arquivo segue o [OpenTelemetry Protocol File Exporter](https://opentelemetry.io/docs/specs/otel/protocol/file-exporter/), sinal de logs, cuja especificação ainda está em desenvolvimento: cada linha é um `LogsData` completo em OTLP JSON. Os atributos `omhl.*` e os nomes de evento são internos, não um contrato público.

O OpenTelemetry Collector lê uma cópia do arquivo com o receiver `otlp_json_file` e `start_at: beginning` (o padrão, `end`, pula o que já existe). Use uma cópia, porque o receiver relê o arquivo inteiro quando ele muda. Um total aparece no instante da última limpeza, não no das execuções que ele soma. O `omhl` não inicia nenhum Collector e não envia nada.
