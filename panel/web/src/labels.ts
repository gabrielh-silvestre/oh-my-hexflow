import type { Item } from "./state/types.ts";
import type { DbStatus } from "./state/types.ts";

export function originLabel(origin: Item["origin"]): string {
  if (origin === "file") return "arquivo";
  if (origin === "db-only") return "só banco";
  return "só arquivo";
}

export function alignmentLabel(alignment: Item["alignment"]): string | null {
  const map: Partial<Record<Item["alignment"], string>> = {
    "not-loaded": "não carregado",
    "deleted-in-file": "apagado no arquivo",
    "invalid-file": "arquivo inválido",
    "skipped-retired": "ignorado (retirado)",
    "provenance-unavailable": "procedência indisponível",
  };
  return map[alignment] ?? null;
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

export function filterAlignmentLabel(value: string): string {
  const map: Record<string, string> = {
    all: "todos",
    aligned: "alinhados",
    misaligned: "desalinhados",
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

export function timelineEnumLabel(value: unknown): string {
  if (typeof value === "string" && TIMELINE_VALUE_LABELS[value]) {
    return TIMELINE_VALUE_LABELS[value];
  }
  return JSON.stringify(value);
}