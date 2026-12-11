import { useCallback, useEffect, useRef, useState } from "react";
import {
  applyEnvelope,
  resetClientVersion,
  type ClientStoreState,
} from "./state/reducer.ts";
import type { Item, PanelConfig, PanelState } from "./state/types.ts";
import { fetchState, postAction, connectEvents } from "./api.ts";
import {
  alignmentLabel,
  dbStatusBanner,
  originLabel,
} from "./labels.ts";

const initialStore: ClientStoreState = {
  lastSeenVersion: 0,
  state: null,
  config: null,
};

export function App() {
  const [store, setStore] = useState(initialStore);
  const [dbStatus, setDbStatus] = useState("ok");
  const [timeline, setTimeline] = useState<unknown>(null);
  const [agentMessages, setAgentMessages] = useState<
    Array<{ role: "user" | "assistant"; text: string }>
  >([]);
  const [agentInput, setAgentInput] = useState("");
  const aguiAbort = useRef<AbortController | null>(null);

  const apply = useCallback((envelope: { state: PanelState; config: PanelConfig }) => {
    setStore((s) => applyEnvelope(s, envelope));
  }, []);

  useEffect(() => {
    let closed = false;
    let disconnect: (() => void) | null = null;

    const boot = async () => {
      setStore((s) => resetClientVersion(s));
      aguiAbort.current?.abort();
      const health = await fetch("/health").then((r) => r.json());
      if (!closed) setDbStatus(health.dbStatus ?? "ok");
      const envelope = await fetchState();
      if (!closed) apply(envelope);
      disconnect = connectEvents(
        (env) => {
          if (!closed) apply(env);
        },
        () => {
          if (!closed) setStore((s) => resetClientVersion(s));
        },
      );
    };
    void boot();
    return () => {
      closed = true;
      disconnect?.();
    };
  }, [apply]);

  const state = store.state;
  const config = store.config;

  if (!state || !config) {
    return <div data-testid="project-header">Carregando…</div>;
  }

  const errBanner = dbStatus !== "ok" ? dbStatusBanner(dbStatus) : null;
  const highlightCount = state.highlightedIds.length;

  const onFilterChange = (patch: Record<string, unknown>) => {
    void postAction("filter_items", patch);
  };

  const onOpenItem = (id: string) => {
    void postAction("open_item", { id });
    setTimeline(null);
  };

  const onMisaligned = () => {
    void postAction("list_misaligned", {});
  };

  const onOpenTimeline = (id: string) => {
    void postAction("open_timeline", { id }).then((r) => {
      if (r && typeof r === "object" && !("error" in (r as object))) {
        setTimeline(r);
      }
    });
  };

  const selected = config.items.find((i) => i.id === state.selectedId) ??
    config.items.find((i) => i.id === state.selectedId);

  const sendAgent = async () => {
    aguiAbort.current?.abort();
    const ac = new AbortController();
    aguiAbort.current = ac;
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
        if (ev.type === "STATE_SNAPSHOT" && ev.snapshot) {
          apply(ev.snapshot as { state: PanelState; config: PanelConfig });
        }
        if (ev.type === "RUN_ERROR") {
          setAgentMessages((m) => [
            ...m,
            {
              role: "assistant",
              text: "Credenciais de LLM não configuradas para o agente embutido.",
            },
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
        <h1>OMHL Panel — {state.tenant}</h1>
      </header>

      {errBanner && (
        <div data-testid="error-banner">{errBanner}</div>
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
        <button type="button" data-testid="nav-tab-config" onClick={() => onFilterChange({})}>
          Configuração
        </button>
        <button type="button" data-testid="nav-tab-misaligned" onClick={onMisaligned}>
          Desalinhados
        </button>
        <button type="button" data-testid="nav-tab-timeline" onClick={() => state.selectedId && onOpenTimeline(state.selectedId)}>
          Linha do tempo
        </button>
        <button
          type="button"
          data-testid="nav-tab-agent"
          onClick={() => document.querySelector<HTMLInputElement>('[data-testid="agent-input"]')?.focus()}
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
          <option value="all">all</option>
          <option value="check">check</option>
          <option value="guideline">guideline</option>
          <option value="native">native</option>
          <option value="workflow">workflow</option>
        </select>
        <select
          data-testid="filter-origin"
          value={state.filter.origin}
          onChange={(e) => onFilterChange({ origin: e.target.value })}
        >
          <option value="all">all</option>
          <option value="file">file</option>
          <option value="db-only">db-only</option>
          <option value="file-only">file-only</option>
        </select>
        <select
          data-testid="filter-alignment"
          value={state.filter.alignment}
          onChange={(e) => onFilterChange({ alignment: e.target.value })}
        >
          <option value="all">all</option>
          <option value="aligned">aligned</option>
          <option value="misaligned">misaligned</option>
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
          blocking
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
          <option value="">null</option>
          <option value="business">business</option>
          <option value="architecture">architecture</option>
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

      {selected && (
        <ItemDetail item={selected} />
      )}

      {state.activeView === "timeline" && timeline && (
        <TimelineView data={timeline} />
      )}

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
  const val = item.fileValue ?? item.dbValue;
  const when = (val?.data.when as Record<string, unknown> | undefined)?.event;
  const blocking = val?.data.blocking;
  const after = val?.after ?? [];
  const kind = val?.data.kind;
  const force = val?.data.force;
  const transposition = val?.data.transposition;
  const confirmation = val?.data.transposition_confirmed_by;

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
          <span data-testid="field-after">
            {after.length ? after.join(", ") : "—"}
          </span>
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
            {typeof confirmation === "string" && confirmation
              ? confirmation
              : "—"}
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
          <pre>{JSON.stringify(item.fileValue.data, null, 2)}</pre>
        </div>
      )}
      {item.dbValue && (
        <div data-testid="db-value-panel">
          <h3>Valor no banco</h3>
          <pre>{JSON.stringify(item.dbValue.data, null, 2)}</pre>
        </div>
      )}
    </div>
  );
}

function TimelineView({ data }: { data: unknown }) {
  const d = data as {
    entries?: Array<{ seq: number }>;
    afterChanges?: unknown[];
  };
  return (
    <div data-testid="timeline-panel">
      {(d.entries ?? []).map((e) => (
        <div key={e.seq} data-testid={`timeline-entry-${e.seq}`} />
      ))}
      <div data-testid="timeline-after-changes">
        {JSON.stringify(d.afterChanges ?? [])}
      </div>
    </div>
  );
}