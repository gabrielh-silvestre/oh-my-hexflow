import { afterEach, describe, expect, it } from "vitest";
import { toAnthropicMessages } from "../src/server/llm-providers.ts";
import {
  getState,
  isolatedEnv,
  panelArgs,
  postAgui,
  startPanel,
  type PanelProcess,
  type SseEvent,
} from "./helpers/panel.ts";
import { useProfile } from "./helpers/profile.ts";

function typed(events: SseEvent[]): Array<Record<string, unknown>> {
  return events.map((event) => JSON.parse(event.data) as Record<string, unknown>);
}

describe("toAnthropicMessages", () => {
  it("should drop system and empty messages", () => {
    const messages = [
      { role: "system", content: "You are helpful." },
      { role: "user", content: "   " },
      { role: "user", content: "Olá" },
      { role: "assistant", content: "" },
      { role: "assistant", content: "Oi!" },
    ];

    const result = toAnthropicMessages(messages);

    expect(result).toEqual([
      { role: "user", content: "Olá" },
      { role: "assistant", content: "Oi!" },
    ]);
  });

  it("should drop leading assistant messages until the first user message", () => {
    const messages = [
      { role: "assistant", content: "Como posso ajudar?" },
      { role: "assistant", content: "Escolha uma pergunta." },
      { role: "user", content: "Quais checks falharam?" },
      { role: "assistant", content: "Nenhum." },
    ];

    const result = toAnthropicMessages(messages);

    expect(result).toEqual([
      { role: "user", content: "Quais checks falharam?" },
      { role: "assistant", content: "Nenhum." },
    ]);
  });

  it("should merge consecutive messages of the same role with double newlines", () => {
    const messages = [
      { role: "user", content: "Primeira linha" },
      { role: "user", content: "Segunda linha" },
      { role: "assistant", content: "Parte A" },
      { role: "assistant", content: "Parte B" },
    ];

    const result = toAnthropicMessages(messages);

    expect(result).toEqual([
      { role: "user", content: "Primeira linha\n\nSegunda linha" },
      { role: "assistant", content: "Parte A\n\nParte B" },
    ]);
  });

  it("should return an empty array when no valid user messages remain", () => {
    const messages = [
      { role: "system", content: "System" },
      { role: "assistant", content: "Oi" },
      { role: "user", content: "   \n  " },
    ];

    const result = toAnthropicMessages(messages);

    expect(result).toEqual([]);
  });
});

describe("Empty-message refusal for Anthropic requests", () => {
  const fresh = useProfile("primary");
  let server: PanelProcess | undefined;

  afterEach(async () => {
    await server?.kill();
    server = undefined;
  });

  it("should emit RUN_ERROR empty-message without calling the model when all messages are empty", async () => {
    const profile = fresh();
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({
        PANEL_LLM_PROVIDER: "anthropic",
        ANTHROPIC_API_KEY: "sk-ant-fake-test-key",
      }),
    });

    const win = ((await getState(server.port(), { bootstrap: true })).json() as { windowId: string }).windowId;
    const events = typed(
      await postAgui(
        server.port(),
        [
          { role: "user", content: "   " },
          { role: "assistant", content: "" },
        ],
        win,
      ),
    );

    expect(events[0]).toMatchObject({ type: "RUN_STARTED" });
    expect(events.at(-1)).toEqual({
      type: "RUN_ERROR",
      code: "empty-message",
      message: "Mensagem vazia.",
    });
  });
});
