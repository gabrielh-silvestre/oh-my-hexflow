import type { DbStatus, Item, PanelState } from "./state/types.ts";

export function originLabel(origin: Item["origin"]): string {
  if (origin === "file") return "arquivo";
  if (origin === "db-only") return "só banco";
  return "só arquivo";
}

/** Origin phrasing in the detail panel (file × database view). */
export function originDetailLabel(origin: Item["origin"]): string {
  if (origin === "file") return "no arquivo";
  if (origin === "db-only") return "só no banco";
  return "só no arquivo";
}

export function blockingLabel(blocking: unknown): string {
  if (blocking === true) return "sim";
  if (blocking === false) return "não";
  return "—";
}

export function alignmentLabel(alignment: Item["alignment"]): string | null {
  const map: Partial<Record<Item["alignment"], string>> = {
    aligned: "alinhado",
    "not-loaded": "não carregado",
    "deleted-in-file": "apagado no arquivo",
    "invalid-file": "arquivo inválido",
    "skipped-retired": "ignorado (retirado)",
    "provenance-unavailable": "procedência indisponível",
  };
  return map[alignment] ?? null;
}

export function filterTypeSegmentLabel(value: string): string {
  const map: Record<string, string> = {
    all: "Todos",
    check: "Checks",
    guideline: "Diretrizes",
    native: "Nativos",
    workflow: "Workflow",
  };
  return map[value] ?? value;
}

export function filterTypeLabel(value: string): string {
  const map: Record<string, string> = {
    all: "todos",
    check: "check",
    guideline: "guideline",
    native: "nativo",
    workflow: "workflow",
  };
  return map[value] ?? value;
}

export function filterOriginLabel(value: string): string {
  const map: Record<string, string> = {
    all: "todos",
    file: "arquivo",
    "db-only": "só banco",
    "file-only": "só arquivo",
  };
  return map[value] ?? value;
}

/** Rótulos longos nas opções dos selects de filtro (valores inalterados). */
export function filterOriginOptionLabel(value: string): string {
  const map: Record<string, string> = {
    all: "Qualquer origem",
    file: "Arquivo",
    "db-only": "Só banco",
    "file-only": "Só arquivo",
  };
  return map[value] ?? value;
}

export function filterAlignmentLabel(value: string): string {
  const map: Record<string, string> = {
    all: "todos",
    aligned: "alinhados",
    misaligned: "desalinhados",
  };
  return map[value] ?? value;
}

export function filterAlignmentOptionLabel(value: string): string {
  const map: Record<string, string> = {
    all: "Qualquer alinhamento",
    aligned: "Alinhados",
    misaligned: "Desalinhados",
  };
  return map[value] ?? value;
}

export function filterGuidelineKindLabel(value: string): string {
  if (value === "") return "qualquer";
  const map: Record<string, string> = {
    business: "negócio",
    architecture: "arquitetura",
  };
  return map[value] ?? value;
}

export function filterGuidelineKindOptionLabel(value: string): string {
  if (value === "") return "Diretriz: qualquer";
  const map: Record<string, string> = {
    business: "Diretriz: negócio",
    architecture: "Diretriz: arquitetura",
  };
  return map[value] ?? value;
}

export function dbStatusBanner(status: DbStatus | string): string | null {
  const map: Record<string, string> = {
    "db-missing": "Banco de dados não encontrado.",
    "db-unsupported-version": "Versão do schema do banco incompatível.",
    "tenant-missing": "Tenant não encontrado neste banco.",
    "db-unreadable-wal": "Diretório sem permissão para sidecars WAL.",
    "db-busy": "Banco ocupado no momento; tente novamente.",
  };
  return map[status] ?? null;
}

const TIMELINE_VALUE_LABELS: Record<string, string> = {
  "in-force": "em vigor",
  retired: "retirada",
  "not-transposed": "não transposta",
  "partially-transposed": "parcialmente transposta",
  transposed: "transposta",
  tombstone: "marco de retirada",
  "force-retired": "retirada forçada",
  creation: "criação",
  revision: "revisão",
  retirement: "retirada",
  added: "adicionado",
};

const TIMELINE_DIFF_OP_LABELS: Record<string, string> = {
  add: "adicionado",
  remove: "removido",
  replace: "alterado",
};

export function timelineDiffOpLabel(op: string): string {
  return TIMELINE_DIFF_OP_LABELS[op] ?? op;
}

export function eventOptionLabel(event: string): string {
  const map: Record<string, string> = {
    "before-commit": "Antes do commit",
    "before-push": "Antes do push",
    "before-merge": "Antes do merge",
    "before-publishing-review-comments": "Antes de publicar comentários de revisão",
  };
  return map[event] ?? event;
}

export function eventLaneTitle(event: string): string {
  return eventOptionLabel(event);
}

export function detailTypeLabel(type: Item["type"]): string {
  const map: Record<Item["type"], string> = {
    check: "check",
    guideline: "diretriz",
    native: "check nativo",
    workflow: "workflow",
  };
  return map[type];
}

export function actorLabel(actor: NonNullable<PanelState["lastActor"]>): string {
  const map = {
    ui: "você",
    "embedded-agent": "agente embutido",
    mcp: "Claude Code (MCP)",
    test: "teste",
  };
  return map[actor];
}

export function guidelineKindLabel(kind: string): string {
  const map: Record<string, string> = {
    business: "negócio",
    architecture: "arquitetura",
  };
  return map[kind] ?? kind;
}

export function transpositionLabel(value: string): string {
  return timelineEnumLabel(value);
}

export function timelineEnumLabel(value: unknown): string {
  if (typeof value === "string" && TIMELINE_VALUE_LABELS[value]) {
    return TIMELINE_VALUE_LABELS[value];
  }
  return JSON.stringify(value);
}