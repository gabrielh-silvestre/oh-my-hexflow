import Anthropic from "@anthropic-ai/sdk";
import OpenAI from "openai";
import type { AppContext } from "./app-context.ts";
import { dispatchAction } from "./dispatcher.ts";
import { CATALOG_TOOLS } from "./mcp-tools.ts";
import { snapshotEnvelope } from "./app-context.ts";

export type AguiEmit = (event: Record<string, unknown>) => void;

const catalogNames = new Set(CATALOG_TOOLS.map((t) => t.name));

type AguiRequest = {
  threadId?: string;
  runId?: string;
  messages?: Array<{ role: string; content: string }>;
};

function anthropicTools(): Anthropic.Messages.Tool[] {
  return CATALOG_TOOLS.map((t) => ({
    name: t.name,
    description: t.description,
    input_schema: {
      ...(t.inputSchema as object),
      type: "object",
    } as Anthropic.Messages.Tool.InputSchema,
  }));
}

function openaiTools(): OpenAI.Chat.Completions.ChatCompletionTool[] {
  return CATALOG_TOOLS.map((t) => ({
    type: "function" as const,
    function: {
      name: t.name,
      description: t.description,
      parameters: t.inputSchema as Record<string, unknown>,
    },
  }));
}

async function dispatchTool(
  ctx: AppContext,
  name: string,
  args: Record<string, unknown>,
): Promise<number> {
  if (!(catalogNames as Set<string>).has(name)) {
    throw new Error(`Tool outside catalog: ${name}`);
  }
  await dispatchAction(ctx, name, "embedded-agent", args);
  return 1;
}

export async function runAnthropicAgent(
  ctx: AppContext,
  body: AguiRequest,
  model: string,
  emit: AguiEmit,
): Promise<number> {
  const client = new Anthropic({ apiKey: process.env.ANTHROPIC_API_KEY });
  const userText =
    body.messages?.filter((m) => m.role === "user").at(-1)?.content ?? "";
  const response = await client.messages.create({
    model,
    max_tokens: 4096,
    messages: [{ role: "user", content: userText }],
    tools: anthropicTools(),
  });

  let toolCount = 0;
  for (const block of response.content) {
    if (block.type === "text" && block.text) {
      const messageId = "m1";
      emit({ type: "TEXT_MESSAGE_START", messageId, role: "assistant" });
      emit({ type: "TEXT_MESSAGE_CONTENT", messageId, delta: block.text });
      emit({ type: "TEXT_MESSAGE_END", messageId });
    }
    if (block.type === "tool_use") {
      const toolCallId = block.id;
      const args = (block.input as Record<string, unknown>) ?? {};
      emit({
        type: "TOOL_CALL_START",
        toolCallId,
        toolCallName: block.name,
      });
      emit({
        type: "TOOL_CALL_ARGS",
        toolCallId,
        delta: JSON.stringify(args),
      });
      toolCount += await dispatchTool(ctx, block.name, args);
      emit({ type: "TOOL_CALL_END", toolCallId });
    }
  }
  emit({ type: "STATE_SNAPSHOT", snapshot: snapshotEnvelope(ctx) });
  return toolCount;
}

export async function runOpenaiAgent(
  ctx: AppContext,
  body: AguiRequest,
  model: string,
  emit: AguiEmit,
): Promise<number> {
  const client = new OpenAI({ apiKey: process.env.OPENAI_API_KEY });
  const messages: OpenAI.Chat.Completions.ChatCompletionMessageParam[] =
    (body.messages ?? []).map((m) => ({
      role: m.role as "user" | "assistant" | "system",
      content: m.content,
    }));
  const completion = await client.chat.completions.create({
    model,
    messages,
    tools: openaiTools(),
  });

  let toolCount = 0;
  const choice = completion.choices[0]?.message;
  if (choice?.content) {
    const messageId = "m1";
    emit({ type: "TEXT_MESSAGE_START", messageId, role: "assistant" });
    emit({ type: "TEXT_MESSAGE_CONTENT", messageId, delta: choice.content });
    emit({ type: "TEXT_MESSAGE_END", messageId });
  }
  for (const tc of choice?.tool_calls ?? []) {
    if (tc.type !== "function") continue;
    const toolCallId = tc.id;
    const args = JSON.parse(tc.function.arguments || "{}") as Record<
      string,
      unknown
    >;
    emit({
      type: "TOOL_CALL_START",
      toolCallId,
      toolCallName: tc.function.name,
    });
    emit({
      type: "TOOL_CALL_ARGS",
      toolCallId,
      delta: JSON.stringify(args),
    });
    toolCount += await dispatchTool(ctx, tc.function.name, args);
    emit({ type: "TOOL_CALL_END", toolCallId });
  }
  emit({ type: "STATE_SNAPSHOT", snapshot: snapshotEnvelope(ctx) });
  return toolCount;
}