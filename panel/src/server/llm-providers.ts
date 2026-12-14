import Anthropic from "@anthropic-ai/sdk";
import OpenAI from "openai";
import type { AppContext } from "./app-context.ts";
import {
  addressedSnapshotEnvelope,
  dispatchWindowAction,
  windowRuntime,
} from "./app-context.ts";
import { flushActionBroadcast } from "./dispatcher.ts";
import { embeddedAgentToolCatalog } from "./embedded-agent-tools.ts";
import type { PanelWindow } from "./window-registry.ts";
import { buildEmbeddedAgentSystemPrompt } from "./embedded-agent-prompt.ts";
import fs from "node:fs";
import { validateLlmScript } from "./llm-script.ts";

export type AguiEmit = (event: Record<string, unknown>) => void;

export function toAnthropicMessages(
  messages: { role: string; content: string }[],
): { role: "user" | "assistant"; content: string }[] {
  const filtered = messages
    .filter(
      (m) =>
        (m.role === "user" || m.role === "assistant") &&
        m.content.trim() !== "",
    )
    .map((m) => ({
      role: m.role as "user" | "assistant",
      content: m.content,
    }));

  let start = 0;
  while (start < filtered.length && filtered[start].role === "assistant") {
    start++;
  }
  const slice = filtered.slice(start);
  if (slice.length === 0) return [];

  const merged: { role: "user" | "assistant"; content: string }[] = [];
  for (const entry of slice) {
    const last = merged[merged.length - 1];
    if (last && last.role === entry.role) {
      last.content = `${last.content}\n\n${entry.content}`;
    } else {
      merged.push({ ...entry });
    }
  }
  return merged;
}

const catalogNames = new Set<string>(
  embeddedAgentToolCatalog().map((t) => t.name),
);
const MAX_TOOL_ROUNDS = 8;

type AguiRequest = {
  threadId?: string;
  runId?: string;
  messages?: Array<{ role: string; content: string }>;
};

function anthropicTools(): Anthropic.Messages.Tool[] {
  return embeddedAgentToolCatalog().map((t) => ({
    name: t.name,
    description: t.description,
    input_schema: {
      ...(t.inputSchema as object),
      type: "object",
    } as Anthropic.Messages.Tool.InputSchema,
  }));
}

function openaiTools(): OpenAI.Chat.Completions.ChatCompletionTool[] {
  return embeddedAgentToolCatalog().map((t) => ({
    type: "function" as const,
    function: {
      name: t.name,
      description: t.description,
      parameters: t.inputSchema as Record<string, unknown>,
    },
  }));
}

function emitTextMessage(emit: AguiEmit, round: number, text: string): void {
  const messageId = `m${round}`;
  emit({ type: "TEXT_MESSAGE_START", messageId, role: "assistant" });
  emit({ type: "TEXT_MESSAGE_CONTENT", messageId, delta: text });
  emit({ type: "TEXT_MESSAGE_END", messageId });
}

async function executeToolCall(
  ctx: AppContext,
  win: PanelWindow,
  emit: AguiEmit,
  toolCallId: string,
  name: string,
  args: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  emit({
    type: "TOOL_CALL_START",
    toolCallId,
    toolCallName: name,
  });
  emit({
    type: "TOOL_CALL_ARGS",
    toolCallId,
    delta: JSON.stringify(args),
  });
  const actionResult = await dispatchTool(ctx, win, name, args);
  emit({ type: "TOOL_CALL_END", toolCallId });
  if ("error" in actionResult) {
    emit({
      type: "TOOL_CALL_RESULT",
      toolCallId,
      messageId: `tool-result-${toolCallId}`,
      content: JSON.stringify(actionResult),
    });
  }
  return actionResult;
}

async function dispatchTool(
  ctx: AppContext,
  win: PanelWindow,
  name: string,
  args: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  if (!catalogNames.has(name)) {
    throw new Error(`Tool outside catalog: ${name}`);
  }
  const dispatched = await dispatchWindowAction(
    ctx,
    win,
    name,
    "embedded-agent",
    args,
  );
  const result = dispatched.result as Record<string, unknown>;
  if (!("error" in result)) {
    flushActionBroadcast(dispatched.emitBroadcast);
  }
  return result;
}

export async function runAnthropicAgent(
  ctx: AppContext,
  win: PanelWindow,
  body: AguiRequest,
  model: string,
  emit: AguiEmit,
): Promise<number> {
  const client = new Anthropic({ apiKey: process.env.ANTHROPIC_API_KEY });
  const system = buildEmbeddedAgentSystemPrompt(windowRuntime(ctx, win));
  const converted = toAnthropicMessages(body.messages ?? []);
  if (converted.length === 0) {
    emit({
      type: "RUN_ERROR",
      code: "empty-message",
      message: "Mensagem vazia.",
    });
    return -1;
  }
  let messages: Anthropic.Messages.MessageParam[] = converted.map((m) => ({
    role: m.role,
    content: m.content,
  }));

  let toolCount = 0;
  for (let round = 0; round < MAX_TOOL_ROUNDS; round++) {
    const response = await client.messages.create({
      model,
      max_tokens: 4096,
      system,
      messages,
      tools: anthropicTools(),
    });

    const toolUses = response.content.filter((b) => b.type === "tool_use");
    for (const block of response.content) {
      if (block.type === "text" && block.text) {
        emitTextMessage(emit, round, block.text);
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
      const actionResult = await executeToolCall(
        ctx,
        win,
        emit,
        block.id,
        block.name,
        args,
      );
      toolCount++;
      toolResults.push({
        type: "tool_result",
        tool_use_id: block.id,
        content: JSON.stringify(actionResult),
      });
    }
    messages.push({ role: "user", content: toolResults });
  }

  emit({
    type: "STATE_SNAPSHOT",
    snapshot: addressedSnapshotEnvelope(win),
  });
  return toolCount;
}

export function summaryLlmModel(): string {
  return (
    process.env.PANEL_SUMMARY_MODEL?.trim() ||
    process.env.PANEL_LLM_MODEL?.trim() ||
    "claude-haiku-5-5"
  );
}

export function runLlmModel(): string {
  return process.env.PANEL_RUN_MODEL?.trim() || "claude-sonnet-4-5";
}

export async function generateItemSummaryText(
  sourceText: string,
  itemLabel: string,
): Promise<string> {
  const model = summaryLlmModel();
  const provider = process.env.PANEL_LLM_PROVIDER ?? "anthropic";
  const prompt = [
    "Resuma e traduza para pt-BR o texto de configuração abaixo.",
    "Use linguagem clara para o dono do projeto; não invente regras novas.",
    `Item: ${itemLabel}`,
    "",
    sourceText,
  ].join("\n");

  if (provider === "scripted") {
    const scriptPath = process.env.PANEL_LLM_SCRIPT;
    if (!scriptPath || !fs.existsSync(scriptPath)) {
      throw new Error("Invalid or missing PANEL_LLM_SCRIPT");
    }
    const parsed = JSON.parse(fs.readFileSync(scriptPath, "utf8")) as unknown;
    const validated = validateLlmScript(parsed);
    if (!validated.ok) {
      throw new Error(validated.message);
    }
    return validated.script.text.trim();
  }

  if (provider === "openai") {
    const client = new OpenAI({ apiKey: process.env.OPENAI_API_KEY });
    const completion = await client.chat.completions.create({
      model,
      messages: [{ role: "user", content: prompt }],
    });
    return completion.choices[0]?.message?.content?.trim() ?? "";
  }

  const client = new Anthropic({ apiKey: process.env.ANTHROPIC_API_KEY });
  const response = await client.messages.create({
    model,
    max_tokens: 1024,
    messages: [{ role: "user", content: prompt }],
  });
  const block = response.content.find((b) => b.type === "text");
  return block && block.type === "text" ? block.text.trim() : "";
}

function stripCodeFence(text: string): string {
  const trimmed = text.trim();
  const match = trimmed.match(/^```[a-zA-Z0-9_-]*\n([\s\S]*?)\n```$/);
  return match ? match[1]!.trimEnd() : trimmed;
}

// Returns only the files the draft names; plain text belongs to the first target alone.
function parseDraftedFilesResponse(
  raw: string,
  targets: Array<{ file: string; currentContent: string }>,
): Record<string, string> {
  const cleaned = stripCodeFence(raw);
  try {
    const parsed = JSON.parse(cleaned) as unknown;
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
      const obj = parsed as Record<string, unknown>;
      const filesObj =
        obj.files && typeof obj.files === "object" && !Array.isArray(obj.files)
          ? (obj.files as Record<string, unknown>)
          : obj;
      const out: Record<string, string> = {};
      for (const t of targets) {
        if (typeof filesObj[t.file] === "string") {
          out[t.file] = filesObj[t.file] as string;
        }
      }
      if (Object.keys(out).length > 0) return out;
    }
  } catch {
    /* Not JSON; the text is the first target's content */
  }
  const first = targets[0];
  // Without a code fence the text is kept byte for byte, trailing newline included.
  const content = cleaned === raw.trim() && !raw.trim().startsWith("```") ? raw : cleaned;
  return first ? { [first.file]: content } : {};
}

export async function draftChangeRequestFiles(input: {
  targetId: string;
  prompt: string;
  targets: Array<{ file: string; currentContent: string }>;
}): Promise<Record<string, string>> {
  const model = summaryLlmModel();
  const provider = process.env.PANEL_LLM_PROVIDER ?? "anthropic";

  if (provider === "scripted") {
    const scriptPath = process.env.PANEL_LLM_SCRIPT;
    if (!scriptPath || !fs.existsSync(scriptPath)) {
      throw new Error("Invalid or missing PANEL_LLM_SCRIPT");
    }
    const parsed = JSON.parse(fs.readFileSync(scriptPath, "utf8")) as unknown;
    const validated = validateLlmScript(parsed);
    if (!validated.ok) {
      throw new Error(validated.message);
    }
    return parseDraftedFilesResponse(validated.script.text, input.targets);
  }

  const targetSection = input.targets
    .map((t) =>
      t.currentContent
        ? `File: ${t.file}\nCurrent content:\n${t.currentContent}`
        : `File: ${t.file}\n(New file, currently absent)`,
    )
    .join("\n\n");

  const llmPrompt = [
    "Draft the full new content of each target configuration file below.",
    input.targets.length > 1
      ? "Return a JSON object mapping each file path to its full string content."
      : "Return the full file content (or a JSON object mapping the file path to its content).",
    `Target id: ${input.targetId}`,
    `Owner request: ${input.prompt}`,
    "",
    targetSection,
  ].join("\n");

  if (provider === "openai") {
    const client = new OpenAI({ apiKey: process.env.OPENAI_API_KEY });
    const completion = await client.chat.completions.create({
      model,
      messages: [{ role: "user", content: llmPrompt }],
    });
    const raw = completion.choices[0]?.message?.content?.trim() ?? "";
    return parseDraftedFilesResponse(raw, input.targets);
  }

  const client = new Anthropic({ apiKey: process.env.ANTHROPIC_API_KEY });
  const response = await client.messages.create({
    model,
    max_tokens: 2048,
    messages: [{ role: "user", content: llmPrompt }],
  });
  const block = response.content.find((b) => b.type === "text");
  const raw = block && block.type === "text" ? block.text.trim() : "";
  return parseDraftedFilesResponse(raw, input.targets);
}

export async function runOpenaiAgent(
  ctx: AppContext,
  win: PanelWindow,
  body: AguiRequest,
  model: string,
  emit: AguiEmit,
): Promise<number> {
  const client = new OpenAI({ apiKey: process.env.OPENAI_API_KEY });
  const system = buildEmbeddedAgentSystemPrompt(windowRuntime(ctx, win));
  const history = (body.messages ?? []).filter((m) => m.role !== "system");
  const messages: OpenAI.Chat.Completions.ChatCompletionMessageParam[] = [
    { role: "system", content: system },
    ...history.map((m) => ({
      role: m.role as "user" | "assistant",
      content: m.content,
    })),
  ];

  let toolCount = 0;
  for (let round = 0; round < MAX_TOOL_ROUNDS; round++) {
    const completion = await client.chat.completions.create({
      model,
      messages,
      tools: openaiTools(),
    });

    const choice = completion.choices[0]?.message;
    if (choice?.content) {
      emitTextMessage(emit, round, choice.content);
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
      const actionResult = await executeToolCall(
        ctx,
        win,
        emit,
        tc.id,
        tc.function.name,
        args,
      );
      toolCount++;
      messages.push({
        role: "tool",
        tool_call_id: tc.id,
        content: JSON.stringify(actionResult),
      });
    }
  }

  emit({
    type: "STATE_SNAPSHOT",
    snapshot: addressedSnapshotEnvelope(win),
  });
  return toolCount;
}