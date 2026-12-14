import type { PanelRuntime } from "./dispatcher.ts";
import type { Item, PanelFilter, PanelState } from "../../web/src/state/types.ts";
import { DEFAULT_FILTER } from "../../web/src/state/types.ts";
import {
  alignmentLabel,
  detailTypeLabel,
  eventOptionLabel,
  filterAlignmentOptionLabel,
  filterGuidelineKindOptionLabel,
  filterOriginOptionLabel,
  filterTypeSegmentLabel,
  originLabel,
} from "../../web/src/labels.ts";

export const OMHL_PRIMER = [
  "## Sobre o oh-my-hexflow",
  "- **diretriz**: Orientação atemporal no graph de decisões sobre como agir num contexto; no painel o tipo aparece como \"diretriz\" e pode estar em vigor, retirada ou em vários estados de transposição ao harness.",
  "- **premissa**: Afirmação tomada como verdadeira para decidir, ligada a um work item enquanto ele estiver aberto; a confirmação humana grava pergunta e resposta literais em `confirmed_by`.",
  "- **work item**: Unidade de trabalho (feature, fix, PR, plano); o fluxo omhl grava o work item e as premissas confirmadas antes da spec e da worktree.",
  "- **check**: Instrução no grafo que diz o que fazer e quando; no painel o tipo é \"check\". Com campo `run` é check mecânico e dispara nos eventos git configurados.",
  "- **check nativo**: Check embutido no binário `omhl`, desligado até o projeto ligá-lo em `native.checks` no workflow.toml; no painel aparece como \"check nativo\" e no filtro \"Nativos\".",
  "- **evento**: Momento em que checks rodam (por exemplo `before-commit`, `before-push`); no painel os filtros usam rótulos como \"Antes do commit\" ou \"Antes do push\".",
  "- **bloqueante**: Check cuja falha impede commit, push ou merge; no painel o filtro \"somente bloqueantes\" limita a lista a esses checks.",
  "- **workflow**: Configuração do projeto em `.omhl/workflow.toml` (pastas de spec, checks nativos, prefixos); itens de tipo \"workflow\" no painel refletem a validação desse arquivo.",
  "- **alinhamento**: Relação entre o TOML no repositório e o que foi carregado no banco — no painel você vê \"alinhado\", \"não carregado\", \"desalinhados\" e outros estados na coluna ou filtro de alinhamento.",
  "- **linha do tempo**: Vista do painel que mostra revisões e mudanças de vigor ou transposição das diretrizes ao longo do histórico gravado.",
  "Se a pergunta for sobre algo que esta seção e os dados do painel não cobrem, diga que não sabe em vez de inventar.",
].join("\n");

const FIELD_TRUNCATE = 2000;

const SECRET_KEY = /secret|password|token|api[_-]?key|credential/i;

function truncate(text: string, max = FIELD_TRUNCATE): string {
  if (text.length <= max) return text;
  return `${text.slice(0, max)}… [truncado]`;
}

function panelViewLabel(state: PanelState): string {
  if ((state.activeView as string) === "graph") return "Grafo";
  if (state.activeView === "timeline") return "Linha do tempo";
  if (state.filter.alignment === "misaligned") return "Desalinhados";
  return "Configuração";
}

function filterDiffLines(filter: PanelFilter): string[] {
  const lines: string[] = [];
  if (filter.type !== DEFAULT_FILTER.type) {
    lines.push(`tipo: ${filterTypeSegmentLabel(filter.type)}`);
  }
  if (filter.origin !== DEFAULT_FILTER.origin) {
    lines.push(`origem: ${filterOriginOptionLabel(filter.origin)}`);
  }
  if (filter.alignment !== DEFAULT_FILTER.alignment) {
    lines.push(`alinhamento: ${filterAlignmentOptionLabel(filter.alignment)}`);
  }
  if (filter.search.trim() !== "") {
    lines.push(`busca: ${truncate(filter.search.trim())}`);
  }
  if (filter.blockingOnly) {
    lines.push("somente bloqueantes: sim");
  }
  if (filter.event !== null) {
    lines.push(`evento: ${eventOptionLabel(filter.event)}`);
  }
  if (filter.guidelineKind !== null) {
    lines.push(
      `diretriz: ${filterGuidelineKindOptionLabel(filter.guidelineKind)}`,
    );
  }
  return lines;
}

function redactSecrets(value: unknown, path = ""): unknown {
  if (value === null || typeof value !== "object") {
    return value;
  }
  if (Array.isArray(value)) {
    return value.map((v, i) => redactSecrets(v, `${path}[${i}]`));
  }
  const out: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(value as Record<string, unknown>)) {
    const p = path ? `${path}.${k}` : k;
    if (SECRET_KEY.test(k)) {
      out[k] = "[omitido]";
    } else {
      out[k] = redactSecrets(v, p);
    }
  }
  return out;
}

function serializeFieldValue(value: unknown): string {
  const safe = redactSecrets(value);
  const raw =
    typeof safe === "string" ? safe : JSON.stringify(safe, null, 2) ?? String(safe);
  return truncate(raw);
}

function primaryItemValue(item: Item): Item["fileValue"] | Item["dbValue"] {
  if (item.origin === "db-only") return item.dbValue;
  if (item.fileValue) return item.fileValue;
  return item.dbValue;
}

function itemFieldLines(item: Item): string[] {
  const lines: string[] = [];
  const primary = primaryItemValue(item);
  if (primary?.data) {
    for (const [k, v] of Object.entries(primary.data)) {
      lines.push(`${k}: ${serializeFieldValue(v)}`);
    }
    if (primary.after.length > 0) {
      lines.push(`after: ${serializeFieldValue(primary.after)}`);
    }
  }
  if (item.fileError) {
    lines.push(
      `erro no arquivo (${item.fileError.code}): ${truncate(item.fileError.message)}`,
    );
  }
  if (item.provenanceUnavailable) {
    lines.push(
      `procedência indisponível (${item.provenanceUnavailable.refusalCode}): ${truncate(item.provenanceUnavailable.message)}`,
    );
  }
  if (item.workflowStatus && item.workflowStatus.status !== "ok") {
    lines.push(
      `workflow (${item.workflowStatus.status})${item.workflowStatus.error ? `: ${truncate(item.workflowStatus.error)}` : ""}`,
    );
  }
  lines.push(
    `histórico: ${item.historyAvailable ? "disponível" : "indisponível"}`,
  );
  return lines;
}

function openItemSection(item: Item): string {
  const align = alignmentLabel(item.alignment);
  const alignText = align ? align : item.alignment;
  const fields = itemFieldLines(item);
  return [
    "## Item em foco",
    `id: ${item.id}`,
    `tipo: ${detailTypeLabel(item.type)}`,
    `origem: ${originLabel(item.origin)}`,
    `alinhamento: ${alignText}`,
    "",
    "Campos do item (use estes dados para explicar o que faz, quando roda, se bloqueia e do que depende):",
    ...fields.map((l) => `- ${l}`),
    "",
    'Referências como "esse item", "isso", "ele" ou pedidos sem alvo explícito (por exemplo "explica" ou "explica em pt-br") referem-se a este item. Responda com base nos campos acima; chame uma ferramenta só quando faltar informação neles.',
  ].join("\n");
}

function noItemSection(): string {
  return [
    "## Item em foco",
    "Nenhum item está aberto no painel.",
    'Para pedidos vagos ("explica", "o que faz?"), pergunte qual item ou use as ferramentas de lista (list_items, filter_items, list_misaligned).',
  ].join("\n");
}

export function buildEmbeddedAgentSystemPrompt(runtime: PanelRuntime): string {
  const { state } = runtime;
  const tenant = state.tenant;
  const view = panelViewLabel(state);
  const filterLines = filterDiffLines(state.filter);
  const filterBlock =
    filterLines.length > 0
      ? filterLines.map((l) => `- ${l}`).join("\n")
      : "- nenhum (filtros padrão)";

  const selected =
    state.selectedId !== null
      ? runtime.fullConfig.items.find((i) => i.id === state.selectedId)
      : undefined;

  const parts = [
    `Você é o ajudante do painel OMHL do tenant ${tenant}. Explique o contexto das diretrizes e dos itens que o usuário vê no painel e tire dúvidas sobre o oh-my-hexflow. Você só lê: não altera nada. Responda em português brasileiro, de forma breve.`,
    "Explique itens em linguagem clara: o que fazem, quando rodam, se bloqueiam o fluxo e de quais dependências precisam.",
    "Você pode usar ferramentas somente leitura (list_items, open_item, filter_items, highlight_items, list_misaligned, open_timeline, select_node, open_trail, open_revisions, zoom_back, filter_graph, highlight_nodes) quando os dados abaixo não bastarem. As seis ferramentas do grafo só afetam a janela em que você está.",
    "",
    OMHL_PRIMER,
    "",
    "## Visão atual",
    `tela: ${view}`,
    "filtros ativos (fora do padrão):",
    filterBlock,
    "",
    selected ? openItemSection(selected) : noItemSection(),
  ];

  return parts.join("\n");
}