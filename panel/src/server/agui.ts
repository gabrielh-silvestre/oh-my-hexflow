import type http from "node:http";
import { EventType, type BaseEvent } from "@ag-ui/core";
import { EventEncoder } from "@ag-ui/encoder";
import type { AppContext } from "./app-context.ts";
import {
  addressedSnapshotEnvelope,
  dispatchWindowAction,
  type AddressedStateEnvelope,
} from "./app-context.ts";
import type { PanelWindow } from "./window-registry.ts";
import { logEvent } from "./log.ts";
import fs from "node:fs";
import { runAnthropicAgent, runOpenaiAgent } from "./llm-providers.ts";
import type { ValidScript } from "./llm-script.ts";
import { flushActionBroadcast } from "./dispatcher.ts";
import { resolveLlmProviderModel } from "./resolve.ts";
import { CATALOG_TOOLS } from "./mcp-tools.ts";
import { validateActionParams } from "./action-validate.ts";
import { isGraphAction } from "./routes-graph.ts";

/** Graph verbs for the embedded agent only; MCP catalog stays unchanged. */
export const EMBEDDED_AGENT_GRAPH_TOOLS = [
  {
    name: "select_node",
    description: "Select a graph node and focus the projection",
    inputSchema: {
      type: "object",
      properties: { id: { type: "string" } },
      required: ["id"],
    },
  },
  {
    name: "open_trail",
    description: "Open the work-item trail lens in the graph",
    inputSchema: {
      type: "object",
      properties: { id: { type: "string" } },
      required: ["id"],
    },
  },
  {
    name: "open_revisions",
    description: "Open revision history for a graph node",
    inputSchema: {
      type: "object",
      properties: { id: { type: "string" } },
      required: ["id"],
    },
  },
  {
    name: "zoom_back",
    description: "Pop one graph zoom frame",
    inputSchema: { type: "object", properties: {} },
  },
  {
    name: "filter_graph",
    description: "Patch graph liveness/type/edge filters",
    inputSchema: {
      type: "object",
      properties: {
        liveness: { type: "array", items: { type: "string" } },
        types: { type: "array", items: { type: "string" } },
        edgeKinds: { type: "array", items: { type: "string" } },
        includeRetiredRelations: { type: "boolean" },
      },
    },
  },
  {
    name: "highlight_nodes",
    description: "Highlight nodes in the graph",
    inputSchema: {
      type: "object",
      properties: {
        ids: { type: "array", items: { type: "string" } },
        reason: { type: "string" },
      },
      required: ["ids"],
    },
  },
] as const;

const embeddedToolNames = new Set<string>([
  ...CATALOG_TOOLS.map((t) => t.name),
  ...EMBEDDED_AGENT_GRAPH_TOOLS.map((t) => t.name),
]);

function validateEmbeddedAgentScript(
  raw: unknown,
): { ok: true; script: ValidScript } | { ok: false; message: string } {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    return { ok: false, message: "Script must be a JSON object" };
  }
  const doc = raw as Record<string, unknown>;
  if (typeof doc.text !== "string") {
    return { ok: false, message: "text must be a string" };
  }
  if (!Array.isArray(doc.toolCalls)) {
    return { ok: false, message: "toolCalls must be an array" };
  }
  const toolCalls: ValidScript["toolCalls"] = [];
  for (const entry of doc.toolCalls) {
    if (!entry || typeof entry !== "object" || Array.isArray(entry)) {
      return { ok: false, message: "Each toolCalls entry must be an object" };
    }
    const row = entry as Record<string, unknown>;
    if (typeof row.name !== "string" || !embeddedToolNames.has(row.name)) {
      return {
        ok: false,
        message: `Unknown or missing tool name: ${String(row.name)}`,
      };
    }
    if (
      !row.args ||
      typeof row.args !== "object" ||
      Array.isArray(row.args)
    ) {
      return { ok: false, message: `Invalid args for ${row.name}` };
    }
    const args = row.args as Record<string, unknown>;
    if (!isGraphAction(row.name)) {
      const check = validateActionParams(row.name, args);
      if (!check.ok) {
        return { ok: false, message: `Invalid args for ${row.name}` };
      }
    }
    toolCalls.push({ name: row.name, args });
  }
  return { ok: true, script: { toolCalls, text: doc.text } };
}

export function embeddedAgentToolCatalog() {
  return [...CATALOG_TOOLS, ...EMBEDDED_AGENT_GRAPH_TOOLS];
}

type AguiRequest = {
  threadId?: string;
  runId?: string;
  messages?: Array<{ role: string; content: string }>;
};

function addressedSnapshotForRun(
  win: PanelWindow,
): AddressedStateEnvelope {
  return addressedSnapshotEnvelope(win);
}

export async function handleAgui(
  ctx: AppContext,
  win: PanelWindow,
  req: http.IncomingMessage,
  res: http.ServerResponse,
  body: unknown,
): Promise<void> {
  const encoder = new EventEncoder({
    accept: "text/event-stream, application/json",
  });
  res.writeHead(200, {
    "Content-Type": encoder.getContentType(),
    "Cache-Control": "no-cache",
    Connection: "keep-alive",
  });

  const write = (event: BaseEvent) => {
    res.write(encoder.encodeSSE(event));
  };

  const llm = resolveLlmProviderModel();
  const provider = llm.ok ? llm.provider : "scripted";
  const model = llm.ok ? llm.model : "scripted";

  const reqBody = (body ?? {}) as AguiRequest;
  const threadId = reqBody.threadId ?? "default-thread";
  const runId = reqBody.runId ?? `run-${Date.now()}`;

  write({ type: EventType.RUN_STARTED, threadId, runId });

  const finish = (ok: boolean, toolCalls: number) => {
    logEvent({
      event: "agui_run",
      provider,
      model,
      toolCalls,
      ok,
    });
  };

  try {
    if (provider === "scripted") {
      const scriptPath = process.env.PANEL_LLM_SCRIPT;
      if (!scriptPath || !fs.existsSync(scriptPath)) {
        write({
          type: EventType.RUN_ERROR,
          code: "invalid-llm-script",
          message: "Invalid or missing PANEL_LLM_SCRIPT",
        });
        finish(false, 0);
        res.end();
        return;
      }
      let parsed: unknown;
      try {
        parsed = JSON.parse(fs.readFileSync(scriptPath, "utf8"));
      } catch {
        write({
          type: EventType.RUN_ERROR,
          code: "invalid-llm-script",
          message: "Invalid JSON in PANEL_LLM_SCRIPT",
        });
        finish(false, 0);
        res.end();
        return;
      }
      const validated = validateEmbeddedAgentScript(parsed);
      if (!validated.ok) {
        write({
          type: EventType.RUN_ERROR,
          code: "invalid-llm-script",
          message: validated.message,
        });
        finish(false, 0);
        res.end();
        return;
      }
      const script = validated.script;
      let count = 0;
      for (const tc of script.toolCalls) {
        const toolCallId = `tc-${count}`;
        write({
          type: EventType.TOOL_CALL_START,
          toolCallId,
          toolCallName: tc.name,
        });
        write({
          type: EventType.TOOL_CALL_ARGS,
          toolCallId,
          delta: JSON.stringify(tc.args),
        });
        const dispatched = await dispatchWindowAction(
          ctx,
          win,
          tc.name,
          "embedded-agent",
          tc.args,
        );
        const actionResult = dispatched.result as Record<string, unknown>;
        if (!("error" in actionResult)) {
          flushActionBroadcast(dispatched.emitBroadcast);
        }
        write({ type: EventType.TOOL_CALL_END, toolCallId });
        if ("error" in actionResult) {
          write({
            type: EventType.TOOL_CALL_RESULT,
            toolCallId,
            messageId: `tool-result-${toolCallId}`,
            content: JSON.stringify(actionResult),
          });
        }
        count++;
      }
      const text = script.text;
      if (text) {
        const messageId = "m1";
        write({
          type: EventType.TEXT_MESSAGE_START,
          messageId,
          role: "assistant",
        });
        write({
          type: EventType.TEXT_MESSAGE_CONTENT,
          messageId,
          delta: text,
        });
        write({ type: EventType.TEXT_MESSAGE_END, messageId });
      }
      write({
        type: EventType.STATE_SNAPSHOT,
        snapshot: addressedSnapshotForRun(win),
      });
      write({ type: EventType.RUN_FINISHED, threadId, runId });
      finish(true, count);
      res.end();
      return;
    }

    if (provider === "anthropic" && !process.env.ANTHROPIC_API_KEY) {
      write({
        type: EventType.RUN_ERROR,
        code: "missing-llm-credentials",
        message: "ANTHROPIC_API_KEY not set",
      });
      finish(false, 0);
      res.end();
      return;
    }
    if (provider === "openai" && !process.env.OPENAI_API_KEY) {
      write({
        type: EventType.RUN_ERROR,
        code: "missing-llm-credentials",
        message: "OPENAI_API_KEY not set",
      });
      finish(false, 0);
      res.end();
      return;
    }

    let toolCount = 0;
    if (provider === "anthropic") {
      toolCount = await runAnthropicAgent(ctx, win, reqBody, model, (ev) =>
        write(ev as BaseEvent),
      );
    } else if (provider === "openai") {
      toolCount = await runOpenaiAgent(ctx, win, reqBody, model, (ev) =>
        write(ev as BaseEvent),
      );
    }

    if (toolCount < 0) {
      finish(false, 0);
      res.end();
      return;
    }

    write({ type: EventType.RUN_FINISHED, threadId, runId });
    finish(true, toolCount);
    res.end();
  } catch (e) {
    const message = String(e);
    const code = message.includes("Tool loop exceeded")
      ? "RUN_ERROR"
      : "llm-run-failed";
    write({
      type: EventType.RUN_ERROR,
      code,
      message,
    });
    finish(false, 0);
    res.end();
  }
}