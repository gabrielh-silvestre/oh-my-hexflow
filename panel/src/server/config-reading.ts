import { createHash } from "node:crypto";
import type { Item, ValueShape } from "../../web/src/state/types.ts";
import type { AgentSummary, ConfigItem, ConfigReading } from "../../web/src/state/types-requests.ts";
import type { GraphEdge } from "../../web/src/state/types-graph.ts";
import type { PanelConfig } from "../../web/src/state/types.ts";
import type { RetainedCopy } from "./snapshot.ts";
import { renderJson } from "./omhl-cli.ts";
import { loadWorkflow } from "./scan-files.ts";
import type { SqliteContext } from "./sqlite.ts";
import { allQuery } from "./sqlite.ts";

export const MECHANICAL_LABELS: Record<string, string> = {
  "test/suite": "Executa os testes",
  "style/lint": "Verifica regras de escrita",
  "style/format": "Confere a formatação",
  "compile/validate": "Confere se compila",
  "compile/build": "Gera o build",
};

const TYPE_LABELS: Record<Item["type"], string> = {
  check: "Check",
  guideline: "Diretriz",
  native: "Check nativo",
  workflow: "Fluxo",
};

type SummaryCacheKey = string;

const summaryCache = new Map<SummaryCacheKey, AgentSummary>();

function summaryKey(id: string, sourceVersion: string): SummaryCacheKey {
  return `${id}\0${sourceVersion}`;
}

export function getCachedAgentSummary(
  id: string,
  sourceVersion: string,
): AgentSummary | null {
  return summaryCache.get(summaryKey(id, sourceVersion)) ?? null;
}

export function putCachedAgentSummary(summary: AgentSummary): void {
  summaryCache.set(summaryKey(summary.id, summary.sourceVersion), summary);
}

export function clearAgentSummaryCacheForTests(): void {
  summaryCache.clear();
}

function isMechanicalCheck(data: Record<string, unknown>): boolean {
  if (typeof data.concern === "string" && typeof data.variant === "string") {
    return true;
  }
  return data.run !== undefined && data.run !== null;
}

function mechanicalLabel(concern: unknown, variant: unknown): string | null {
  if (typeof concern !== "string" || typeof variant !== "string") return null;
  return `${concern}/${variant}`;
}

function readingFactsFromCheck(data: Record<string, unknown>, after: string[]): ConfigReading["facts"] {
  const when = data.when;
  const event =
    when && typeof when === "object" && !Array.isArray(when)
      ? (when as Record<string, unknown>).event
      : undefined;
  return {
    blocking: typeof data.blocking === "boolean" ? data.blocking : undefined,
    event: typeof event === "string" ? event : event === undefined ? undefined : null,
    timeoutSecs:
      typeof data.timeout_secs === "number" ? data.timeout_secs : undefined,
    after: after.length > 0 ? [...after] : undefined,
  };
}

function pickDisplayData(item: Item): { data: Record<string, unknown>; after: string[] } | null {
  const shape: ValueShape = item.dbValue ?? item.fileValue;
  if (!shape) return null;
  return { data: shape.data, after: shape.after ?? [] };
}

export function sourceVersionForItem(
  item: Item,
  opts: { dbSeq?: number | null; nativeBlockSha256?: string | null } = {},
): string | null {
  if (item.type === "native") {
    const block = opts.nativeBlockSha256 ?? null;
    return block;
  }
  if (opts.dbSeq !== undefined && opts.dbSeq !== null) {
    return String(opts.dbSeq);
  }
  if (opts.nativeBlockSha256) return opts.nativeBlockSha256;
  if (item.fileValue) {
    return createHash("sha256")
      .update(JSON.stringify(item.fileValue))
      .digest("hex");
  }
  return null;
}

export function buildConfigReading(
  item: Item,
  opts: {
    nativeBlockText?: string | null;
    nativeReason?: string;
  } = {},
): ConfigReading {
  const kindLabel = TYPE_LABELS[item.type];
  const display = pickDisplayData(item);

  if (item.type === "guideline" && display) {
    const text = display.data.text;
    return {
      kindLabel,
      description: typeof text === "string" ? text : "",
    };
  }

  if (item.type === "check" && display) {
    const { data, after } = display;
    const mechanical = () => {
      const key = mechanicalLabel(data.concern, data.variant);
      return {
        kindLabel,
        description:
          (key && MECHANICAL_LABELS[key]) ||
          "Check mecânico sem descrição cadastrada para este tipo.",
        facts: readingFactsFromCheck(data, after),
      };
    };
    // A typed mechanical check reads the fixed table text, never its free-form how.
    if (typeof data.concern === "string" && typeof data.variant === "string") {
      return mechanical();
    }
    const fileHow = item.fileValue?.data?.how;
    if (typeof fileHow === "string" && fileHow.trim() !== "") {
      return {
        kindLabel,
        description: fileHow,
        facts: readingFactsFromCheck(data, after),
      };
    }
    if (isMechanicalCheck(data)) return mechanical();
    const how = data.how;
    return {
      kindLabel,
      description: typeof how === "string" ? how : "",
      facts: readingFactsFromCheck(data, after),
    };
  }

  if (item.type === "native") {
    if (opts.nativeBlockText) {
      return {
        kindLabel,
        description: opts.nativeBlockText,
      };
    }
    return {
      kindLabel,
      description: "",
      nativeReason: opts.nativeReason ?? "refused",
    };
  }

  if (item.type === "workflow") {
    return {
      kindLabel,
      description: "Configuração de fluxo do projeto (workflow.toml).",
    };
  }

  return { kindLabel, description: "" };
}

export function extractNativeBlock(renderText: string, checkId: string): string | null {
  const sectionStart = renderText.indexOf("## Checks\n");
  if (sectionStart < 0) return null;
  const section = renderText.slice(sectionStart);
  const marker = `### ${checkId}`;
  const start = section.indexOf(marker);
  if (start < 0) return null;
  const from = start + marker.length;
  const next = section.indexOf("\n### ", from);
  const block =
    next >= 0 ? section.slice(start, next) : section.slice(start);
  const trimmed = block.trim();
  return trimmed.length > 0 ? trimmed : null;
}

export function sha256Hex(text: string): string {
  return createHash("sha256").update(text).digest("hex");
}

export type NativeRenderContext = {
  renderText: string | null;
  refusalCode: string | null;
  refusalMessage: string | null;
};

export async function loadNativeRenderContext(
  projectRoot: string,
  copyPath: string,
): Promise<NativeRenderContext> {
  const rendered = await renderJson(projectRoot, copyPath);
  if (!rendered.ok) {
    return {
      renderText: null,
      refusalCode: rendered.refusalCode,
      refusalMessage: rendered.message,
    };
  }
  const data = rendered.data as { text: string };
  return {
    renderText: data.text,
    refusalCode: null,
    refusalMessage: null,
  };
}

function workflowRunOverrides(
  workflowData: Record<string, unknown> | undefined,
): Set<string> {
  const run = workflowData?.run;
  if (!run || typeof run !== "object" || Array.isArray(run)) {
    return new Set();
  }
  return new Set(Object.keys(run as Record<string, unknown>));
}

export function nativeOmissionReason(
  nativeId: string,
  projectRoot: string,
  render: NativeRenderContext,
  declaredNativeIds: string[],
): string | undefined {
  const { workflowStatus } = loadWorkflow(projectRoot);
  if (workflowStatus.status === "missing" || workflowStatus.status === "invalid") {
    return "refused";
  }
  if (render.refusalCode) {
    return "refused";
  }
  if (!declaredNativeIds.includes(nativeId)) {
    return "undeclared";
  }
  const wf = loadWorkflow(projectRoot).workflowFileValue?.data;
  if (workflowRunOverrides(wf).has(nativeId)) {
    return "run-overridden";
  }
  if (!render.renderText || !extractNativeBlock(render.renderText, nativeId)) {
    return "refused";
  }
  return undefined;
}

export function enrichItemReading(
  item: Item,
  projectRoot: string,
  render: NativeRenderContext,
  declaredNativeIds: string[],
): ConfigReading {
  if (item.type !== "native") {
    return buildConfigReading(item);
  }
  const block =
    render.renderText && extractNativeBlock(render.renderText, item.id);
  const reason = block
    ? undefined
    : nativeOmissionReason(item.id, projectRoot, render, declaredNativeIds);
  return buildConfigReading(item, {
    nativeBlockText: block,
    nativeReason: reason,
  });
}

export async function enrichPanelConfigItems(
  projectRoot: string,
  config: PanelConfig,
  retainedCopy: RetainedCopy | null,
): Promise<PanelConfig> {
  const { nativeIds } = loadWorkflow(projectRoot);
  const render = retainedCopy
    ? await loadNativeRenderContext(projectRoot, retainedCopy.copyPath)
    : {
        renderText: null,
        refusalCode: null,
        refusalMessage: null,
      };
  const items: ConfigItem[] = config.items.map((item) => ({
    ...item,
    reading: enrichItemReading(item, projectRoot, render, nativeIds),
    links: [] as GraphEdge[],
  }));
  return { ...config, items };
}

export async function enrichServerSnapshotConfig(
  projectRoot: string,
  snapshot: { config: PanelConfig; retainedCopy: RetainedCopy | null },
): Promise<{ config: PanelConfig; retainedCopy: RetainedCopy | null }> {
  const config = await enrichPanelConfigItems(
    projectRoot,
    snapshot.config,
    snapshot.retainedCopy,
  );
  return { ...snapshot, config };
}

export function readLatestNodeSeq(
  ctx: SqliteContext,
  id: string,
): number | null {
  type Row = { seq: number };
  const row = allQuery<Row>(
    ctx,
    `SELECT seq FROM records
     WHERE tenant = ? AND lineage_kind = 'node' AND lineage_key = ?
     ORDER BY seq DESC LIMIT 1`,
    [ctx.tenant, id],
  )[0];
  return row?.seq ?? null;
}
