import Anthropic from "@anthropic-ai/sdk";
import OpenAI from "openai";
import type { AppContext } from "./app-context.ts";
import { dispatchAction, flushActionBroadcast } from "./dispatcher.ts";
import { CATALOG_TOOLS } from "./mcp-tools.ts";
import { snapshotEnvelope } from "./app-context.ts";

export type AguiEmit = (event: Record<string, unknown>) => void;

const catalogNames = new Set<string>(CATALOG_TOOLS.map((t) => t.name));
const MAX_TOOL_ROUNDS = 8;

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
): Promise<Record<string, unknown>> {
  if (!catalogNames.has(name)) {
    throw new Error(`Tool outside catalog: ${name}`);
  }
  const result = (await dispatchAction(
    ctx,
    name,
    "embedded-agent",
    args,
  )) as Record<string, unknown>;
  if (!("error" in result)) {
    flushActionBroadcast(ctx);
  }
  return result;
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
  let messages: Anthropic.Messages.MessageParam[] = [
    { role: "user", content: userText },
  ];

  let toolCount = 0;
  for (let round = 0; round < MAX_TOOL_ROUNDS; round++) {
    const response = await client.messages.create({
      model,
      max_tokens: 4096,
      messages,
      tools: anthropicTools(),
    });

    const toolUses = response.content.filter((b) => b.type === "tool_use");
    let sawText = false;
    for (const block of response.content) {
      if (block.type === "text" && block.text) {
        sawText = true;
        const messageId = `m${round}`;
        emit({ type: "TEXT_MESSAGE_START", messageId, role: "assistant" });
        emit({ type: "TEXT_MESSAGE_CONTENT", messageId, delta: block.text });
        emit({ type: "TEXT_MESSAGE_END", messageId });
      }
    }

    if (toolUses.length === 0) {
      break;
    }
    if (round === MAX_TOOL_ROUNDS - 1) {
      throw new Error("Tool loop exceeded maximum rounds");
    }

    messages.push({ role: "assistant", content: response.content });
    const toolResults: Anthropic.Messages.ToolResultBlockParam[] = [];

    for (const block of toolUses) {
      if (block.type !== "tool_use") continue;
      const args = (block.input as Record<string, unknown>) ?? {};
      emit({
        type: "TOOL_CALL_START",
        toolCallId: block.id,
        toolCallName: block.name,
      });
      emit({
        type: "TOOL_CALL_ARGS",
        toolCallId: block.id,
        delta: JSON.stringify(args),
      });
      const actionResult = await dispatchTool(ctx, block.name, args);
      emit({ type: "TOOL_CALL_END", toolCallId: block.id });
      toolCount++;
      toolResults.push({
        type: "tool_result",
        tool_use_id: block.id,
        content: JSON.stringify(actionResult),
      });
    }
    messages.push({ role: "user", content: toolResults });

    if (sawText && toolUses.length === 0) {
      break;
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
  const messages: OpenAI.Chat.Completions.ChatCompletionMessageParam[] = (
    body.messages ?? []
  ).map((m) => ({
    role: m.role as "user" | "assistant" | "system",
    content: m.content,
  }));

  let toolCount = 0;
  for (let round = 0; round < MAX_TOOL_ROUNDS; round++) {
    const completion = await client.chat.completions.create({
      model,
      messages,
      tools: openaiTools(),
    });

    const choice = completion.choices[0]?.message;
    if (choice?.content) {
      const messageId = `m${round}`;
      emit({ type: "TEXT_MESSAGE_START", messageId, role: "assistant" });
      emit({ type: "TEXT_MESSAGE_CONTENT", messageId, delta: choice.content });
      emit({ type: "TEXT_MESSAGE_END", messageId });
    }

    const toolCalls = choice?.tool_calls ?? [];
    if (toolCalls.length === 0) {
      break;
    }
    if (round === MAX_TOOL_ROUNDS - 1) {
      throw new Error("Tool loop exceeded maximum rounds");
    }

    messages.push(choice);

    for (const tc of toolCalls) {
      if (tc.type !== "function") continue;
      const args = JSON.parse(tc.function.arguments || "{}") as Record<
        string,
        unknown
      >;
      emit({
        type: "TOOL_CALL_START",
        toolCallId: tc.id,
        toolCallName: tc.function.name,
      });
      emit({
        type: "TOOL_CALL_ARGS",
        toolCallId: tc.id,
        delta: JSON.stringify(args),
      });
      const actionResult = await dispatchTool(ctx, tc.function.name, args);
      emit({ type: "TOOL_CALL_END", toolCallId: tc.id });
      toolCount++;
      messages.push({
        role: "tool",
        tool_call_id: tc.id,
        content: JSON.stringify(actionResult),
      });
    }
  }

  emit({ type: "STATE_SNAPSHOT", snapshot: snapshotEnvelope(ctx) });
  return toolCount;
}