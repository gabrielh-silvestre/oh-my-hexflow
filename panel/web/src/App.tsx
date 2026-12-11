import { useCallback, useEffect, useRef, useState } from "react";
import {
  applyEnvelope,
  resetClientVersion,
  type ClientStoreState,
} from "./state/reducer.ts";
import type { AfterChange, Item, PanelConfig, PanelState, TimelineEntry } from "./state/types.ts";
import { connectEvents, fetchHealth, fetchState, postAction } from "./api.ts";
import {
  alignmentLabel,
  dbStatusBanner,
  filterAlignmentLabel,
  filterGuidelineKindLabel,
  filterOriginLabel,
  filterTypeLabel,
  originLabel,
  timelineDiffOpLabel,
  timelineEnumLabel,
} from "./labels.ts";

const initialStore: ClientStoreState = {
  lastSeenVersion: 0,
  state: null,
  config: null,
};

function formatAfter(after: string[] | undefined): string {
  return after && after.length > 0 ? after.join(", ") : "—";
}

function confirmationText(confirmation: unknown): string {
  if (typeof confirmation === "string" && confirmation) {
    return confirmation;
  }
  if (
    confirmation &&
    typeof confirmation === "object" &&
    "by" in confirmation
  ) {
    return String((confirmation as { by: unknown }).by);
  }
  return "—";
}

export function App() {
  const [store, setStore] = useState(initialStore);
  const [dbStatus, setDbStatus] = useState("ok");
  const [timeline, setTimeline] = useState<unknown>(null);
  const [agentMessages, setAgentMessages] = useState<
    Array<{ role: "user" | "assistant"; text: string }>
  >([]);
  const [agentInput, setAgentInput] = useState("");
  const aguiAbort = useRef<AbortController | null>(null);
  const aguiGeneration = useRef(0);
  const timelinePairLoadedRef = useRef<string | null>(null);
  const timelineShownVersionRef = useRef<{
    id: string;
    stateVersion: number;
  } | null>(null);
  const uiOpenTimelineIdRef = useRef<string | null>(null);
  const selectedIdRef = useRef<string | null>(null);
  const agentInputRef = useRef<HTMLInputElement>(null);
  const [uiTimelineOpen, setUiTimelineOpen] = useState(false);

  const timelinePayloadFromResult = useCallback((r: unknown): unknown => {
    if (!r || typeof r !== "object" || "error" in (r as object)) return r;
    const { stateVersion: _sv, ...rest } = r as Record<string, unknown>;
    return rest;
  }, []);

  const tryApplyTimeline = useCallback(
    (id: string, stateVersion: number, r: unknown): boolean => {
      const shown = timelineShownVersionRef.current;
      if (
        shown &&
        shown.id === id &&
        stateVersion <= shown.stateVersion
      ) {
        return false;
      }
      const payload = timelinePayloadFromResult(r);
      if (payload && typeof payload === "object" && "error" in payload) {
        setTimeline({ error: payload });
      } else if (payload && typeof payload === "object") {
        setTimeline(payload);
      }
      timelineShownVersionRef.current = { id, stateVersion };
      return true;
    },
    [timelinePayloadFromResult],
  );

  const openTimelineFromUi = useCallback(
    (id: string) => {
      setUiTimelineOpen(true);
      uiOpenTimelineIdRef.current = id;
      const item = store.config?.items.find((i) => i.id === id);
      if (item && !item.historyAvailable) {
        timelinePairLoadedRef.current = `timeline:${id}`;
        setTimeline({ historyUnavailable: true });
        void postAction("open_timeline", { id });
        return;
      }
      void postAction("open_timeline", { id }).then((r) => {
        uiOpenTimelineIdRef.current = null;
        if (selectedIdRef.current !== id) return;
        const stateVersion =
          r &&
          typeof r === "object" &&
          typeof (r as { stateVersion?: unknown }).stateVersion === "number"
            ? (r as { stateVersion: number }).stateVersion
            : null;
        if (stateVersion === null) return;
        if (!tryApplyTimeline(id, stateVersion, r)) return;
        timelinePairLoadedRef.current = `timeline:${id}@${stateVersion}`;
      });
    },
    [tryApplyTimeline, store.config?.items],
  );

  const refreshHealth = useCallback(async () => {
    const health = await fetchHealth();
    setDbStatus(health.dbStatus ?? "ok");
  }, []);

  const apply = useCallback(
    (envelope: { state: PanelState; config: PanelConfig }) => {
      setStore((s) => applyEnvelope(s, envelope));
    },
    [],
  );

  useEffect(() => {
    let closed = false;
    let disconnect: (() => void) | null = null;

    const boot = async () => {
      setStore((s) => resetClientVersion(s));
      aguiAbort.current?.abort();
      aguiGeneration.current += 1;
      disconnect = connectEvents(
        (env) => {
          if (!closed) apply(env);
        },
        (status) => {
          if (!closed) setDbStatus(status);
        },
        async () => {
          if (!closed) {
            setStore((s) => resetClientVersion(s));
            aguiAbort.current?.abort();
            aguiGeneration.current += 1;
            await refreshHealth();
          }
        },
      );
      await fetchState();
      if (!closed) await refreshHealth();
    };
    void boot();
    return () => {
      closed = true;
      disconnect?.();
    };
  }, [apply, refreshHealth]);

  const state = store.state;
  const config = store.config;

  useEffect(() => {
    selectedIdRef.current = state?.selectedId ?? null;
  }, [state?.selectedId]);

  const timelineViewActive =
    state?.activeView === "timeline" ||
    (uiTimelineOpen && !!state?.selectedId);

  useEffect(() => {
    if (!state || !config) {
      setTimeline(null);
      timelinePairLoadedRef.current = null;
      timelineShownVersionRef.current = null;
      return;
    }
    if (!timelineViewActive || !state.selectedId) {
      setTimeline(null);
      if (!timelineViewActive) {
        timelinePairLoadedRef.current = null;
        timelineShownVersionRef.current = null;
      }
      return;
    }
    const fetchKey = `timeline:${state.selectedId}@${state.version}`;
    if (
      state.activeTimeline &&
      state.activeTimeline.id === state.selectedId
    ) {
      if (timelinePairLoadedRef.current !== fetchKey) {
        if (
          tryApplyTimeline(
            state.selectedId,
            state.version,
            state.activeTimeline.data,
          )
        ) {
          timelinePairLoadedRef.current = fetchKey;
        }
      }
      return;
    }
    const item = config.items.find((i) => i.id === state.selectedId);
    if (item && !item.historyAvailable) {
      setTimeline({ historyUnavailable: true });
      timelinePairLoadedRef.current = fetchKey;
    }
  }, [
    timelineViewActive,
    state?.selectedId,
    state?.activeTimeline,
    state?.version,
    config,
    tryApplyTimeline,
    state,
  ]);

  if (!state || !config) {
    return <div data-testid="project-header">Carregando…</div>;
  }

  const errBanner = dbStatus !== "ok" ? dbStatusBanner(dbStatus) : null;
  const globalProv = config.globalRefusal;
  const highlightCount = state.highlightedIds.length;

  const onFilterChange = (patch: Record<string, unknown>) => {
    void postAction("filter_items", patch);
  };

  const onOpenItem = (id: string) => {
    void postAction("open_item", { id });
  };

  const onMisaligned = () => {
    void postAction("list_misaligned", {});
  };

  const selected =
    config.items.find((i) => i.id === state.selectedId) ?? null;

  const sendAgent = async () => {
    aguiAbort.current?.abort();
    const ac = new AbortController();
    aguiAbort.current = ac;
    const runGen = aguiGeneration.current;
    const userText = agentInput;
    if (userText.trim()) {
      setAgentMessages((m) => [...m, { role: "user", text: userText }]);
    }
    const res = await fetch("/api/agui", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        messages: [{ role: "user", content: userText }],
      }),
      signal: ac.signal,
    });
    const reader = res.body?.getReader();
    if (!reader) return;
    const dec = new TextDecoder();
    let buf = "";
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      if (runGen !== aguiGeneration.current) break;
      buf += dec.decode(value, { stream: true });
      const parts = buf.split("\n\n");
      buf = parts.pop() ?? "";
      for (const block of parts) {
        const line = block.split("\n").find((l) => l.startsWith("data: "));
        if (!line) continue;
        const ev = JSON.parse(line.slice(6)) as Record<string, unknown>;
        if (ev.type === "TEXT_MESSAGE_CONTENT" && typeof ev.delta === "string") {
          setAgentMessages((m) => [
            ...m,
            { role: "assistant", text: ev.delta },
          ]);
        }
        if (
          runGen === aguiGeneration.current &&
          ev.type === "STATE_SNAPSHOT" &&
          ev.snapshot
        ) {
          apply(ev.snapshot as { state: PanelState; config: PanelConfig });
        }
        if (ev.type === "RUN_ERROR") {
          const errText =
            ev.code === "missing-llm-credentials"
              ? "Credenciais de LLM não configuradas para o agente embutido."
              : typeof ev.message === "string"
                ? ev.message
                : "Erro ao executar o agente.";
          setAgentMessages((m) => [
            ...m,
            { role: "assistant", text: errText },
          ]);
        }
      }
    }
    setAgentInput("");
  };

  const emptyMisaligned =
    state.filter.alignment === "misaligned" &&
    config.items.length === 0;
  const emptyDefault =
    state.filter.alignment !== "misaligned" && config.items.length === 0;

  return (
    <div>
      <header data-testid="project-header">
        <h1>Painel OMHL — {state.tenant}</h1>
      </header>

      {errBanner && (
        <div data-testid="error-banner">{errBanner}</div>
      )}

      {globalProv && (
        <div data-testid="provenance-banner">{globalProv.message}</div>
      )}

      {highlightCount > 0 && (
        <div data-testid="highlight-banner">
          Destacado pelo agente (
          <span data-testid="highlight-count">{highlightCount}</span>
          ){" "}
          <span data-testid="highlight-reason">{state.highlightReason ?? ""}</span>
        </div>
      )}

      <nav>
        <button
          type="button"
          data-testid="nav-tab-config"
          onClick={() => {
            setUiTimelineOpen(false);
            onFilterChange({});
          }}
        >
          Configuração
        </button>
        <button
          type="button"
          data-testid="nav-tab-misaligned"
          onClick={() => {
            setUiTimelineOpen(false);
            onMisaligned();
          }}
        >
          Desalinhados
        </button>
        <button
          type="button"
          data-testid="nav-tab-timeline"
          onClick={() => state.selectedId && openTimelineFromUi(state.selectedId)}
        >
          Linha do tempo
        </button>
        <button
          type="button"
          data-testid="nav-tab-agent"
          onClick={() => agentInputRef.current?.focus()}
        >
          Agente
        </button>
      </nav>

      <div className="filters">
        <select
          data-testid="filter-type"
          value={state.filter.type}
          onChange={(e) => onFilterChange({ type: e.target.value })}
        >
          {["all", "check", "guideline", "native", "workflow"].map((v) => (
            <option key={v} value={v}>
              {filterTypeLabel(v)}
            </option>
          ))}
        </select>
        <select
          data-testid="filter-origin"
          value={state.filter.origin}
          onChange={(e) => onFilterChange({ origin: e.target.value })}
        >
          {["all", "file", "db-only", "file-only"].map((v) => (
            <option key={v} value={v}>
              {filterOriginLabel(v)}
            </option>
          ))}
        </select>
        <select
          data-testid="filter-alignment"
          value={state.filter.alignment}
          onChange={(e) => onFilterChange({ alignment: e.target.value })}
        >
          {["all", "aligned", "misaligned"].map((v) => (
            <option key={v} value={v}>
              {filterAlignmentLabel(v)}
            </option>
          ))}
        </select>
        <input
          data-testid="filter-search"
          type="text"
          value={state.filter.search}
          onChange={(e) => onFilterChange({ search: e.target.value })}
        />
        <label>
          <input
            data-testid="filter-blocking-only"
            type="checkbox"
            checked={state.filter.blockingOnly}
            onChange={(e) => onFilterChange({ blockingOnly: e.target.checked })}
          />
          bloqueante
        </label>
        <select
          data-testid="filter-guideline-kind"
          value={state.filter.guidelineKind ?? ""}
          onChange={(e) =>
            onFilterChange({
              guidelineKind: e.target.value === "" ? null : e.target.value,
            })
          }
        >
          <option value="">{filterGuidelineKindLabel("")}</option>
          <option value="business">{filterGuidelineKindLabel("business")}</option>
          <option value="architecture">{filterGuidelineKindLabel("architecture")}</option>
        </select>
      </div>

      {emptyMisaligned && (
        <div data-testid="empty-state">Nenhum item desalinhado neste tenant.</div>
      )}
      {emptyDefault && (
        <div data-testid="empty-state">Nenhum item encontrado para o filtro atual.</div>
      )}

      <ul data-testid="item-list">
        {config.items.map((item) => (
          <ItemRow
            key={item.id}
            item={item}
            highlighted={state.highlightedIds.includes(item.id)}
            onOpen={() => onOpenItem(item.id)}
          />
        ))}
      </ul>

      {selected && <ItemDetail item={selected} />}

      {timelineViewActive && <TimelineView data={timeline} />}

      <aside data-testid="agent-sidebar">
        <div data-testid="agent-messages">
          {agentMessages.map((m, i) => (
            <div
              key={i}
              data-testid={
                m.role === "user"
                  ? "agent-message-user"
                  : "agent-message-assistant"
              }
            >
              {m.text}
            </div>
          ))}
        </div>
        <input
          ref={agentInputRef}
          data-testid="agent-input"
          value={agentInput}
          onChange={(e) => setAgentInput(e.target.value)}
        />
        <button type="button" data-testid="agent-send" onClick={() => void sendAgent()}>
          Enviar
        </button>
      </aside>
    </div>
  );
}

function ItemRow({
  item,
  highlighted,
  onOpen,
}: {
  item: Item;
  highlighted: boolean;
  onOpen: () => void;
}) {
  const align = alignmentLabel(item.alignment);
  const display = item.fileValue ?? item.dbValue;
  const when = (display?.data.when as Record<string, unknown> | undefined)?.event;
  const blocking = display?.data.blocking;
  const after = display?.after ?? [];
  const kind = display?.data.kind;
  const force = display?.data.force;
  const transposition = display?.data.transposition;
  const confirmation =
    item.fileValue?.data.transposition_confirmed_by ??
    item.dbValue?.data.transposition_confirmed_by;

  return (
    <li
      data-testid={`item-row-${item.id}`}
      onClick={onOpen}
      onKeyDown={(e) => e.key === "Enter" && onOpen()}
      role="button"
      tabIndex={0}
    >
      <span data-testid="origin-badge">{originLabel(item.origin)}</span>
      {align && <span data-testid="alignment-badge">{align}</span>}
      {highlighted && (
        <span data-testid="highlight-badge">Destacado pelo agente</span>
      )}
      <span>{item.id}</span>
      {item.type === "check" && (
        <>
          {when !== undefined && (
            <span data-testid="field-event">{String(when)}</span>
          )}
          {blocking !== undefined && (
            <span data-testid="field-blocking">{String(blocking)}</span>
          )}
          <span data-testid="field-after">{formatAfter(after)}</span>
        </>
      )}
      {item.type === "guideline" && (
        <>
          {kind !== undefined && (
            <span data-testid="field-kind">{String(kind)}</span>
          )}
          {force !== undefined && (
            <span data-testid="field-force">{String(force)}</span>
          )}
          {transposition !== undefined && (
            <span data-testid="field-transposition">{String(transposition)}</span>
          )}
          <span data-testid="field-confirmation">
            {confirmationText(confirmation)}
          </span>
        </>
      )}
    </li>
  );
}

function ItemDetail({ item }: { item: Item }) {
  return (
    <div data-testid="item-detail">
      <h2>{item.id}</h2>
      {item.fileValue && (
        <div data-testid="file-value-panel">
          <h3>Valor no arquivo</h3>
          <p data-testid="file-value-after">
            depois: {formatAfter(item.fileValue.after)}
          </p>
          <pre>{JSON.stringify(item.fileValue.data, null, 2)}</pre>
        </div>
      )}
      {item.dbValue && (
        <div data-testid="db-value-panel">
          <h3>Valor no banco</h3>
          <p data-testid="db-value-after">
            depois: {formatAfter(item.dbValue.after)}
          </p>
          <pre>{JSON.stringify(item.dbValue.data, null, 2)}</pre>
        </div>
      )}
    </div>
  );
}

function TimelineView({ data }: { data: unknown }) {
  if (!data) {
    return null;
  }
  if (
    data &&
    typeof data === "object" &&
    "historyUnavailable" in data &&
    (data as { historyUnavailable: boolean }).historyUnavailable
  ) {
    return (
      <div data-testid="timeline-panel">
        Histórico indisponível para itens só arquivo.
      </div>
    );
  }
  const d = data as {
    retired?: boolean;
    retirementMode?: string | null;
    supersededBy?: string[];
    entries?: TimelineEntry[];
    afterChanges?: AfterChange[];
  };
  return (
    <div data-testid="timeline-panel">
      {d.retired && (
        <TimelineRetirementMeta
          retirementMode={d.retirementMode}
          supersededBy={d.supersededBy ?? []}
        />
      )}
      {(d.entries ?? []).map((e) => (
        <div key={e.seq} data-testid={`timeline-entry-${e.seq}`}>
          <div>
            {e.at} — {e.author.agent} ({timelineEnumLabel(e.kind)})
          </div>
          <ul>
            {e.diff.map((diff) => (
              <li key={`${e.seq}-${diff.path}`}>
                {diff.path}: {timelineDiffOpLabel(diff.op)}{" "}
                {timelineEnumLabel(diff.before)} →{" "}
                {timelineEnumLabel(diff.after)}
              </li>
            ))}
          </ul>
        </div>
      ))}
      <div data-testid="timeline-after-changes">
        {JSON.stringify(
          (d.afterChanges ?? []).map((c) => ({
            ...c,
            kind: timelineEnumLabel(c.kind),
          })),
        )}
      </div>
    </div>
  );
}

function TimelineRetirementMeta({
  retirementMode,
  supersededBy,
}: {
  retirementMode?: string | null;
  supersededBy: string[];
}) {
  return (
    <div data-testid="timeline-retirement-meta">
      {retirementMode && <span>{timelineEnumLabel(retirementMode)}</span>}
      {supersededBy.length > 0 && (
        <span> Substituída por: {supersededBy.join(", ")}</span>
      )}
    </div>
  );
}