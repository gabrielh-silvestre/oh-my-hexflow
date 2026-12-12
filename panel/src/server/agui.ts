import type http from "node:http";
import { EventType, type BaseEvent } from "@ag-ui/core";
import { EventEncoder } from "@ag-ui/encoder";
import type { AppContext } from "./app-context.ts";
import { snapshotEnvelope } from "./app-context.ts";
import { dispatchAction } from "./dispatcher.ts";
import { logEvent } from "./log.ts";
import fs from "node:fs";
import { runAnthropicAgent, runOpenaiAgent } from "./llm-providers.ts";
import { validateLlmScript } from "./llm-script.ts";
import { flushActionBroadcast } from "./dispatcher.ts";
import { resolveLlmProviderModel } from "./resolve.ts";

type AguiRequest = {
  threadId?: string;
  runId?: string;
  messages?: Array<{ role: string; content: string }>;
};

export async function handleAgui(
  ctx: AppContext,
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
      const validated = validateLlmScript(parsed);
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
        const dispatched = await dispatchAction(
          ctx,
          tc.name,
          "embedded-agent",
          tc.args,
        );
        flushActionBroadcast(dispatched.emitBroadcast);
        write({ type: EventType.TOOL_CALL_END, toolCallId });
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
        snapshot: snapshotEnvelope(ctx),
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
      toolCount = await runAnthropicAgent(ctx, reqBody, model, (ev) =>
        write(ev as BaseEvent),
      );
    } else if (provider === "openai") {
      toolCount = await runOpenaiAgent(ctx, reqBody, model, (ev) =>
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