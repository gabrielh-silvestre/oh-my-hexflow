import {
  useCallback,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { createPortal } from "react-dom";
import type { Item } from "../state/types.ts";
import type {
  ChangeRequestFilePreview,
  LooseningClassification,
  PredictedImpact,
} from "../state/types-requests.ts";
import {
  configRelPathForId,
  getChangeRequestQueueSnapshot,
  getWindowPreviewsSnapshot,
  type WindowPreview,
  markStalledFailed,
  refreshChangeRequestQueue,
  subscribeChangeRequestQueue,
  noteChangeRequest,
  preparePreviewFromPrompt,
  runChangeRequest,
  summarizeItem,
  type ChangeRequestQueueRow,
  type PreviewChangeRequestResult,
} from "../requestsApi.ts";

export type RetroIntent = Record<string, unknown> | null;

export type ChangeRequestPanelProps = {
  windowId: string | null;
  selectedItem: Item | null;
  existingIds?: string[];
  retroIntent: RetroIntent;
  onClearIntent: () => void;
  detailMount: HTMLElement | null;
};

type PreviewState = PreviewChangeRequestResult & { targetId: string };

const draftByTarget = new Map<string, string>();

function retroPromptText(intent: RetroIntent): string {
  if (!intent || typeof intent.text !== "string") return "";
  return intent.text;
}

function truncateSlug(slug: string, maxLen: number): string {
  if (slug.length <= maxLen) return slug;
  const slice = slug.slice(0, maxLen);
  const lastDash = slice.lastIndexOf("-");
  const cut = lastDash > 0 ? slice.slice(0, lastDash) : slice;
  return cut.replace(/-+$/g, "") || slice;
}

function slugifyRetroName(text: string): string {
  const raw = text
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return truncateSlug(raw, 60) || "item";
}

function retroTargetId(
  intent: RetroIntent,
  existingIds: string[],
): string | null {
  if (!intent || typeof intent.text !== "string" || !intent.text.trim()) {
    return null;
  }
  const kind = typeof intent.kind === "string" ? intent.kind : "";
  const prefix =
    kind === "guideline" || kind === "recurring-premise"
      ? "guidelines."
      : kind === "check"
        ? "checks."
        : null;
  if (!prefix) return "workflow.toml";

  const base = slugifyRetroName(intent.text);
  const taken = new Set(existingIds);
  let candidate = base;
  let suffix = 2;
  while (taken.has(`${prefix}${candidate}`)) {
    const tag = `-${suffix}`;
    candidate = `${truncateSlug(base, 60 - tag.length)}${tag}`;
    suffix++;
  }
  return `${prefix}${candidate}`;
}

function configTarget(item: Item | null): string | null {
  if (!item) return null;
  if (
    item.type === "check" ||
    item.type === "guideline" ||
    item.type === "native" ||
    item.type === "workflow"
  ) {
    return item.id;
  }
  return null;
}

function looseningTarget(classification: LooseningClassification): string {
  return (
    classification.expectedConfirmation ??
    classification.affectedIds?.[0] ??
    "configuração"
  );
}

function confirmationPrompt(classification: LooseningClassification): string {
  if (classification.confirmationKind === "gate-key") {
    return "Não há check aqui. Para liberar, digite a chave alterada:";
  }
  return "Para liberar, digite o id do check:";
}

function formatImpactLines(impact: PredictedImpact): string[] {
  const lines: string[] = [];
  for (const effect of impact.effects) {
    if (effect.scope === "rule-count" && effect.rule) {
      const ids = effect.ids?.join(", ") ?? "";
      lines.push(
        `Regra ${effect.rule}${ids ? ` (${ids})` : ""}${effect.count != null ? `: ${effect.count} alteração(ões)` : ""}.`,
      );
      continue;
    }
    if (effect.scope === "defined-effect") {
      lines.push(effect.detail ?? effect.path);
      continue;
    }
    lines.push(`Efeito indeterminado em ${effect.path}.`);
  }
  lines.push(
    "Work items abertos: não determinado (falta o comando do classificador, issue #174).",
  );
  return lines;
}

function diffPreviewLines(file: ChangeRequestFilePreview | undefined): {
  context: string;
  removals: string[];
  additions: string[];
} {
  if (!file?.diff?.length) {
    return { context: "", removals: [], additions: [] };
  }
  const entry = file.diff[0];
  const before = entry?.before ?? "";
  const after = entry?.after ?? "";
  const beforeLines = before.split("\n");
  const afterLines = after.split("\n");
  const removals: string[] = [];
  const additions: string[] = [];
  for (const line of beforeLines) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    if (!afterLines.some((a) => a.trim() === trimmed)) removals.push(line);
  }
  for (const line of afterLines) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    if (!beforeLines.some((b) => b.trim() === trimmed)) additions.push(line);
  }
  return {
    context: file.file,
    removals: removals.slice(0, 6),
    additions: additions.slice(0, 6),
  };
}

function previewFromQueue(
  rows: ChangeRequestQueueRow[],
  targetId: string,
): PreviewState | null {
  for (let i = rows.length - 1; i >= 0; i--) {
    const row = rows[i];
    if (row.status !== "created") continue;
    if (row.latestEvent.targetId !== targetId) continue;
    const files = row.latestEvent.files;
    if (!files?.length || !row.latestEvent.impact || !row.latestEvent.loosening) {
      continue;
    }
    return {
      requestId: row.id,
      files,
      impact: row.latestEvent.impact,
      loosening: row.latestEvent.loosening,
      targetId,
      stateVersion: 0,
    };
  }
  return null;
}

function previewFromWindow(
  previews: WindowPreview[],
  targetId: string,
): PreviewState | null {
  for (let i = previews.length - 1; i >= 0; i--) {
    const p = previews[i];
    if (p.targetId !== targetId) continue;
    return {
      requestId: p.requestId,
      files: p.files,
      impact: p.impact,
      loosening: p.loosening,
      targetId,
      stateVersion: 0,
    };
  }
  return null;
}

function queueStatusLabel(row: ChangeRequestQueueRow): string {
  if (row.stalled) return "aplicando (travado)";
  switch (row.status) {
    case "created":
      return "aguardando você";
    case "applying":
      return "aplicando";
    case "applied":
      return "aplicado";
    case "failed":
      return "falhou";
    case "discarded":
      return "descartado";
    default:
      return row.status;
  }
}

export function ChangeRequestPanel(props: ChangeRequestPanelProps) {
  const retroSeed = retroPromptText(props.retroIntent);
  const targetId =
    configTarget(props.selectedItem) ??
    retroTargetId(props.retroIntent, props.existingIds ?? []);
  return (
    <ChangeRequestPanelBody
      key={`${targetId ?? "none"}:${retroSeed}`}
      targetId={targetId}
      initialPrompt={retroSeed}
      detailMount={props.detailMount}
      onClearIntent={props.retroIntent ? props.onClearIntent : undefined}
    />
  );
}

function ChangeRequestPanelBody({
  targetId,
  initialPrompt,
  detailMount,
  onClearIntent,
}: {
  targetId: string | null;
  initialPrompt: string;
  detailMount: HTMLElement | null;
  onClearIntent?: () => void;
}) {
  const draftKey = targetId ?? "__none__";
  const queueBootstrapped = useRef(false);
  const [prompt, setPromptState] = useState(
    () => initialPrompt || draftByTarget.get(draftKey) || "",
  );
  const setPrompt = useCallback(
    (next: string) => {
      draftByTarget.set(draftKey, next);
      setPromptState(next);
    },
    [draftKey],
  );
  const [localPreview, setLocalPreview] = useState<PreviewState | null>(null);
  const [summaryText, setSummaryText] = useState<string | null>(null);
  const [summaryBusy, setSummaryBusy] = useState(false);
  const [previewBusy, setPreviewBusy] = useState(false);
  const queue = useSyncExternalStore(
    subscribeChangeRequestQueue,
    getChangeRequestQueueSnapshot,
    getChangeRequestQueueSnapshot,
  );
  const [actionError, setActionError] = useState<string | null>(null);
  const [applySuccess, setApplySuccess] = useState(false);
  const [modalOpen, setModalOpen] = useState(false);
  const [confirmDraft, setConfirmDraft] = useState("");
  const [runBusy, setRunBusy] = useState(false);

  const windowPreviews = useSyncExternalStore(
    subscribeChangeRequestQueue,
    getWindowPreviewsSnapshot,
    getWindowPreviewsSnapshot,
  );
  const queuedPreview = useMemo(
    () =>
      targetId
        ? previewFromWindow(windowPreviews, targetId) ??
          previewFromQueue(queue, targetId)
        : null,
    [windowPreviews, queue, targetId],
  );
  const preview = localPreview ?? queuedPreview;

  const refreshQueue = useCallback(async () => {
    await refreshChangeRequestQueue();
  }, []);

  const bindPanelRef = (node: HTMLElement | null) => {
    if (!node || queueBootstrapped.current) return;
    queueBootstrapped.current = true;
    void refreshQueue();
  };

  const loosening = preview?.loosening;
  const runDisabled =
    !preview ||
    runBusy ||
    loosening?.branch === "unclassifiable" ||
    loosening?.runEnabled === false;

  const confirmUnlocked =
    !loosening?.expectedConfirmation ||
    confirmDraft.trim() === loosening.expectedConfirmation;

  const targetFilePath = targetId ? configRelPathForId(targetId) : null;
  const primaryFile = preview?.files[0];
  const diffLines = diffPreviewLines(primaryFile);
  const impactLines = preview ? formatImpactLines(preview.impact) : [];

  const appliedInQueue =
    preview !== null &&
    queue.some(
      (row) => row.id === preview.requestId && row.status === "applied",
    );
  const showAppliedBanner = applySuccess || appliedInQueue;

  const onSummarize = async () => {
    if (!targetId) return;
    setSummaryBusy(true);
    setActionError(null);
    try {
      const result = await summarizeItem(targetId);
      if ("error" in result) {
        setActionError(result.error.message);
        return;
      }
      setSummaryText(result.summary.text);
    } finally {
      setSummaryBusy(false);
    }
  };

  const onGeneratePreview = async () => {
    if (!targetId || !prompt.trim()) return;
    setPreviewBusy(true);
    setActionError(null);
    setApplySuccess(false);
    let generated = false;
    try {
      const result = await preparePreviewFromPrompt(targetId, prompt.trim());
      if ("error" in result) {
        setActionError(result.error.message);
        return;
      }
      setLocalPreview({ ...result, targetId });
      generated = true;
    } finally {
      setPreviewBusy(false);
    }
    if (generated) {
      void refreshQueue();
    }
  };

  const onNoteQueue = async () => {
    if (!preview) return;
    setActionError(null);
    const result = await noteChangeRequest(preview.requestId);
    if ("error" in result) {
      setActionError(result.error.message);
      return;
    }
    await refreshQueue();
  };

  const executeRun = async (confirmText?: string) => {
    if (!preview) return;
    setRunBusy(true);
    setActionError(null);
    try {
      const result = await runChangeRequest({
        requestId: preview.requestId,
        confirmText,
      });
      if ("error" in result) {
        setActionError(result.error.message);
        return;
      }
      if (result.status === "applied") {
        setApplySuccess(true);
      }
      await refreshQueue();
    } finally {
      setRunBusy(false);
      setModalOpen(false);
      setConfirmDraft("");
    }
  };

  const needsLooseningModal =
    loosening &&
    loosening.branch !== "non-loosening" &&
    loosening.branch !== "unclassifiable" &&
    Boolean(loosening.expectedConfirmation);

  const onRunNow = () => {
    if (!preview || runDisabled) return;
    if (needsLooseningModal) {
      setConfirmDraft("");
      setModalOpen(true);
      return;
    }
    void executeRun();
  };

  const onMarkStalled = async (requestId: string) => {
    setActionError(null);
    const result = await markStalledFailed(requestId);
    if ("error" in result) {
      setActionError(result.error.message);
      return;
    }
    await refreshQueue();
  };

  return (
    <section
      ref={bindPanelRef}
      className="change-request-panel detail col"
      data-testid="change-request-panel-slot"
      aria-label="Pedido de mudança"
    >
      <div className="requests-layout">
        {!targetId ? (
          <div className="requests-empty" data-testid="request-empty">
            Selecione um item na lista ou peça uma alteração a partir do grafo.
          </div>
        ) : (
        <div className="requests-main">
          <div className="requests-card">
            <div className="requests-card-head">
              <span className="requests-kicker">Seu pedido</span>
              {targetFilePath && (
                <span className="requests-file">{targetFilePath}</span>
              )}
            </div>
            <label className="requests-prompt-label">
              <span className="visually-hidden">Descreva o pedido ao agente</span>
              <textarea
                className="requests-prompt"
                data-testid="request-input"
                value={prompt}
                onChange={(e) => setPrompt(e.target.value)}
                rows={3}
                placeholder="Descreva a mudança que você quer na configuração…"
              />
            </label>
            <p className="requests-hint">
              O agente (modelo mais forte) prepara a prévia abaixo. Nada é gravado
              no disco até você executar ou anotar.
            </p>
            <div className="requests-inline-actions">
              <button
                type="button"
                className="btn"
                data-testid="summarize-item"
                disabled={summaryBusy}
                onClick={() => void onSummarize()}
              >
                Resumir e traduzir
              </button>
              <button
                type="button"
                className="btn accent"
                data-testid="request-generate-preview"
                disabled={previewBusy || !prompt.trim()}
                onClick={() => void onGeneratePreview()}
              >
                {previewBusy ? "Gerando prévia…" : "Gerar prévia"}
              </button>
            </div>
            {summaryText && (
              <p className="requests-summary">{summaryText}</p>
            )}
          </div>

          <div className="requests-card" data-testid="request-preview">
            <div className="requests-card-head">
              <span className="requests-card-title">Prévia da mudança</span>
              {primaryFile && (
                <span className="requests-file">{primaryFile.file}</span>
              )}
            </div>
            {preview ? (
              <pre className="requests-diff">
                {diffLines.context && (
                  <span className="requests-diff-ctx">{diffLines.context}</span>
                )}
                {diffLines.removals.map((line) => (
                  <span key={`r-${line}`} className="requests-diff-del">
                    - {line}
                  </span>
                ))}
                {diffLines.additions.map((line) => (
                  <span key={`a-${line}`} className="requests-diff-add">
                    + {line}
                  </span>
                ))}
              </pre>
            ) : (
              <p className="requests-empty">
                Gere uma prévia para ver o diff proposto.
              </p>
            )}
          </div>

          <div className="requests-card" data-testid="request-impact">
            <span className="requests-card-title">Impacto previsto</span>
            {preview ? (
              <>
                <ul className="requests-impact-list">
                  {impactLines.map((line) => (
                    <li key={line}>{line}</li>
                  ))}
                </ul>
                {loosening?.note && loosening.branch !== "non-loosening" && (
                  <div className="requests-loosening-banner">
                    ⚠ {loosening.note}
                  </div>
                )}
              </>
            ) : (
              <p className="requests-empty">O impacto aparece após a prévia.</p>
            )}
          </div>
        </div>
        )}

        <aside className="requests-aside">
          <div className="requests-card">
            <span className="requests-card-title">Como seguir</span>
            <button
              type="button"
              className="requests-cta primary"
              data-testid="request-run-now"
              disabled={runDisabled}
              onClick={onRunNow}
            >
              Executar agora
            </button>
            <p className="requests-cta-hint">
              {loosening?.requiresOwnerOverride
                ? "Pede a sua confirmação, porque afrouxa"
                : "Aplica e carrega no banco"}
            </p>
            <button
              type="button"
              className="requests-cta secondary"
              data-testid="request-note-queue"
              disabled={!preview || previewBusy}
              onClick={() => void onNoteQueue()}
            >
              Anotar na fila
            </button>
            <p className="requests-cta-hint">
              Um agente de fora lê e aplica depois
            </p>
          </div>

          <div className="requests-card" data-testid="request-queue">
            <span className="requests-card-title">Fila do painel</span>
            <ul className="requests-queue-list">
              {queue.length === 0 && (
                <li className="requests-queue-empty">Nenhum pedido ainda.</li>
              )}
              {queue.map((row) => (
                <li key={row.id} className="requests-queue-row">
                  <span className="requests-queue-label">
                    {row.latestEvent.targetId ?? row.id.slice(0, 8)}
                  </span>
                  <span
                    className={`requests-queue-status status-${row.status}${row.stalled ? " stalled" : ""}`}
                  >
                    {queueStatusLabel(row)}
                  </span>
                  {row.stalled && (
                    <button
                      type="button"
                      className="requests-stalled-btn"
                      onClick={() => void onMarkStalled(row.id)}
                    >
                      Marcar falha e comparar hashes
                    </button>
                  )}
                </li>
              ))}
            </ul>
            {showAppliedBanner && (
              <div className="requests-applied-banner">
                Aplicado e carregado no banco
              </div>
            )}
          </div>
        </aside>
      </div>

      {actionError && (
        <div className="requests-error" role="alert">
          {actionError}
        </div>
      )}

      {summaryText && detailMount
        ? createPortal(
            <p className="requests-summary-portal" data-testid="summarize-result">
              {summaryText}
            </p>,
            detailMount,
          )
        : null}

      {modalOpen && loosening && (
        <div className="requests-modal-backdrop" data-testid="loosening-modal">
          <div
            className="requests-modal"
            role="dialog"
            aria-modal="true"
            aria-labelledby="loosening-modal-title"
          >
            <h2 id="loosening-modal-title" className="requests-modal-title">
              Isto afrouxa {looseningTarget(loosening)}
            </h2>
            {loosening.note && <p>{loosening.note}</p>}
            <pre className="requests-modal-diff">
              {diffLines.removals.map((line) => (
                <span key={`mr-${line}`} className="requests-diff-del">
                  - {line}
                </span>
              ))}
              {diffLines.additions.map((line) => (
                <span key={`ma-${line}`} className="requests-diff-add">
                  + {line}
                </span>
              ))}
            </pre>
            <label className="requests-confirm-label">
              <span>
                {confirmationPrompt(loosening)}{" "}
                <strong className="requests-mono">
                  {loosening.expectedConfirmation}
                </strong>
              </span>
              <input
                data-testid="loosening-confirm-input"
                className="requests-confirm-input"
                value={confirmDraft}
                onChange={(e) => setConfirmDraft(e.target.value)}
                autoComplete="off"
                spellCheck={false}
              />
            </label>
            <p className="requests-owner-note">
              Só você confirma isto. O agente do painel e o MCP não podem.
            </p>
            <div className="requests-modal-actions">
              <button
                type="button"
                className="btn"
                data-testid="loosening-confirm-cancel"
                onClick={() => {
                  setModalOpen(false);
                  setConfirmDraft("");
                }}
              >
                Cancelar
              </button>
              <button
                type="button"
                className="btn accent"
                data-testid="loosening-confirm-submit"
                disabled={!confirmUnlocked || runBusy}
                onClick={() => void executeRun(confirmDraft.trim())}
              >
                Confirmar e executar
              </button>
            </div>
          </div>
        </div>
      )}
    </section>
  );
}