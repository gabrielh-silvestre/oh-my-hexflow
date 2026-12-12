import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { AppContext } from "../src/server/app-context.ts";
import {
  buildEmbeddedAgentSystemPrompt,
  OMHL_PRIMER,
} from "../src/server/embedded-agent-prompt.ts";
import { resolveLlmProviderModel } from "../src/server/resolve.ts";
import { DEFAULT_FILTER } from "../web/src/state/types.ts";

function buildMinimalContext(tenant = "acme"): AppContext {
  return {
    state: {
      tenant,
      activeView: "config",
      filter: { ...DEFAULT_FILTER },
      selectedId: null,
    },
    fullConfig: { items: [] },
  } as unknown as AppContext;
}

describe("default LLM model resolution", () => {
  let savedProvider: string | undefined;
  let savedModel: string | undefined;

  beforeEach(() => {
    savedProvider = process.env.PANEL_LLM_PROVIDER;
    savedModel = process.env.PANEL_LLM_MODEL;
  });

  afterEach(() => {
    if (savedProvider === undefined) {
      delete process.env.PANEL_LLM_PROVIDER;
    } else {
      process.env.PANEL_LLM_PROVIDER = savedProvider;
    }
    if (savedModel === undefined) {
      delete process.env.PANEL_LLM_MODEL;
    } else {
      process.env.PANEL_LLM_MODEL = savedModel;
    }
  });

  it("should default to Anthropic Claude Haiku when no LLM env vars are set", () => {
    delete process.env.PANEL_LLM_PROVIDER;
    delete process.env.PANEL_LLM_MODEL;

    const result = resolveLlmProviderModel();

    expect(result).toEqual({
      ok: true,
      provider: "anthropic",
      model: "claude-haiku-5-5",
    });
  });

  it("should default to Claude Haiku when Anthropic provider is set with a blank model", () => {
    process.env.PANEL_LLM_PROVIDER = "anthropic";
    process.env.PANEL_LLM_MODEL = "   ";

    const result = resolveLlmProviderModel();

    expect(result).toEqual({
      ok: true,
      provider: "anthropic",
      model: "claude-haiku-5-5",
    });
  });

  it("should use the trimmed explicit model when PANEL_LLM_MODEL is set", () => {
    delete process.env.PANEL_LLM_PROVIDER;
    process.env.PANEL_LLM_MODEL = " claude-opus-5-5 ";

    const result = resolveLlmProviderModel();

    expect(result).toEqual({
      ok: true,
      provider: "anthropic",
      model: "claude-opus-5-5",
    });
  });
});

describe("embedded agent helper system prompt", () => {
  it("should start with the helper persona line for the active tenant", () => {
    const ctx = buildMinimalContext("acme");

    const prompt = buildEmbeddedAgentSystemPrompt(ctx);

    const [firstLine] = prompt.split("\n");
    expect(firstLine).toBe(
      "Você é o ajudante do painel OMHL do tenant acme. Explique o contexto das diretrizes e dos itens que o usuário vê no painel e tire dúvidas sobre o oh-my-hexflow. Você só lê: não altera nada. Responda em português brasileiro, de forma breve.",
    );
  });

  it("should include the oh-my-hexflow primer in the prompt", () => {
    const ctx = buildMinimalContext();

    const prompt = buildEmbeddedAgentSystemPrompt(ctx);

    expect(prompt).toContain(OMHL_PRIMER);
  });

  it("should place the oh-my-hexflow primer before the current view section", () => {
    const ctx = buildMinimalContext();

    const prompt = buildEmbeddedAgentSystemPrompt(ctx);

    const primerIndex = prompt.indexOf("## Sobre o oh-my-hexflow");
    const viewIndex = prompt.indexOf("## Visão atual");
    expect(primerIndex).toBeGreaterThan(-1);
    expect(viewIndex).toBeGreaterThan(primerIndex);
  });

  it("should list all ten domain glossary bullets in the specified order", () => {
    const expectedPrefixes = [
      "- **diretriz**: ",
      "- **premissa**: ",
      "- **work item**: ",
      "- **check**: ",
      "- **check nativo**: ",
      "- **evento**: ",
      "- **bloqueante**: ",
      "- **workflow**: ",
      "- **alinhamento**: ",
      "- **linha do tempo**: ",
    ];

    const bulletLines = OMHL_PRIMER.split("\n").filter((line) =>
      line.startsWith("- **"),
    );

    const actualPrefixes = bulletLines.map((line) => {
      const match = /^(- \*\*[^*]+\*\*: )/.exec(line);
      return match ? match[1] : line;
    });
    expect(actualPrefixes).toEqual(expectedPrefixes);
  });

  it("should end the primer with the uncertainty instruction", () => {
    const expectedLastLine =
      "Se a pergunta for sobre algo que esta seção e os dados do painel não cobrem, diga que não sabe em vez de inventar.";

    const lines = OMHL_PRIMER.split("\n");

    expect(lines.at(-1)).toBe(expectedLastLine);
  });

  it("should keep the primer within 4000 characters", () => {
    const maxLength = 4000;

    const length = OMHL_PRIMER.length;

    expect(length).toBeLessThanOrEqual(maxLength);
  });
});
