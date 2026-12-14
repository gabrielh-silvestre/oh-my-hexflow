import fs from "node:fs";
import path from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { OMHL_BIN, runOmhl } from "../fixtures/omhl.ts";
import type { Profile } from "../fixtures/builder.ts";
import { useProfile } from "./helpers/profile.ts";
import { createSpy, startedCalls } from "./helpers/spy.ts";
import { extensionItems, type Envelope, type Item } from "./helpers/actions.ts";
import { getState, isolatedEnv, panelArgs, spawnPanel, startPanel, type PanelProcess } from "./helpers/panel.ts";

type DryRunIssue = { path: string; code: string; message: string };

type DryRunError = { code: string; details: DryRunIssue[] };

async function dryRunRefusal(profile: Profile): Promise<DryRunError> {
  const run = runOmhl(["load", "--dry-run"], { projectDir: profile.projectDir, dbPath: profile.dbPath });

  expect(run.exitCode, run.stderr).toBe(1);
  return (JSON.parse(run.stderr) as { error: DryRunError }).error;
}

function citedIds(error: DryRunError): string[] {
  return error.details
    .map((detail) => detail.path)
    .filter((file) => file !== "")
    .map((file) => file.replace(/^\.omhl\/checks\//, "checks.").replace(/^\.omhl\/guidelines\//, "guidelines.").replace(/\.toml$/, ""));
}

function refusalOf(items: Item[]): Item["provenanceUnavailable"][] {
  return items.map((item) => item.provenanceUnavailable);
}

describe("Invalid TOML, loosening refusal and CLI failures", () => {
  const freshPrimary = useProfile("primary");
  const freshInvalidToml = useProfile("invalid-toml");
  const freshLoosening = useProfile("loosening");
  let server: PanelProcess | undefined;

  afterAll(async () => {
    await server?.kill();
    server = undefined;
  });

  async function configItems(profile: Profile): Promise<Item[]> {
    const state = await getState(server!.port());
    expect(state.status).toBe(200);
    return (state.json() as Envelope).config.items;
  }

  it("should mark the file with invalid TOML as invalid-file and every other extension as provenance-unavailable", async () => {
    const profile = freshInvalidToml();
    const error = await dryRunRefusal(profile);
    expect(error.code).toBe("extensions-invalid");
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv(),
    });

    const items = await configItems(profile);

    expect(items.find((item) => item.id === "checks.broken")).toMatchObject({
      id: "checks.broken",
      type: "check",
      origin: "file",
      alignment: "invalid-file",
    });
    const others = extensionItems(items).filter((item) => !citedIds(error).includes(item.id));
    expect(others.length).toBeGreaterThan(0);
    for (const item of others) {
      expect(item.alignment).toBe("provenance-unavailable");
      expect(item.provenanceUnavailable).toMatchObject({ refusalCode: "extensions-invalid", message: expect.any(String) });
      expect(item.provenanceUnavailable!.message).not.toBe("");
      expect(item.provenanceUnavailable!.issues).toEqual(
        error.details.map(({ path: file, code, message }) => ({ path: file, code, message })),
      );
    }
    expect(items.find((item) => item.id === "workflow.toml")).toMatchObject({ origin: "file-only", alignment: "file-only" });
    expect(items.find((item) => item.id === "checks.ci-green-before-merge")).toMatchObject({ origin: "file-only", alignment: "file-only" });
  });

  it("should mark every extension as invalid-file or provenance-unavailable when a check loosening is refused", async () => {
    const profile = freshLoosening();
    const error = await dryRunRefusal(profile);
    expect(error.code).toBe("check-loosening-refused");
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv(),
    });

    const items = await configItems(profile);

    const cited = citedIds(error);
    const extensions = extensionItems(items);
    for (const item of extensions) {
      if (cited.includes(item.id)) {
        expect(item.alignment).toBe("invalid-file");
      } else {
        expect(item.alignment).toBe("provenance-unavailable");
        expect(item.provenanceUnavailable).toMatchObject({
          refusalCode: "check-loosening-refused",
          message: expect.any(String),
        });
        expect(Array.isArray(item.provenanceUnavailable!.issues)).toBe(true);
      }
    }
    expect(extensions.some((item) => !cited.includes(item.id))).toBe(true);
  });

  describe("when omhl times out", () => {
    let profile: Profile;
    let spy: ReturnType<typeof createSpy>;

    beforeAll(async () => {
      profile = freshPrimary();
      spy = createSpy(profile.root, "hang");
      server = spawnPanel({
        args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
        env: isolatedEnv({ OMHL_BIN: spy.bin }),
      });
      await server.started;
    });

    it("should mark extensions cli-timeout and retain the copy directory while running", async () => {
      const state = await getState(server!.port());

      const calls = startedCalls(spy);
      expect(calls.length).toBeGreaterThan(0);
      for (const call of calls) {
        expect(fs.existsSync(path.dirname(call.db!))).toBe(true);
      }
      const refusals = refusalOf(extensionItems((state.json() as Envelope).config.items));
      for (const refusal of refusals) {
        expect(refusal).toEqual({ refusalCode: "cli-timeout", message: expect.any(String), issues: [] });
      }
      expect(refusals.length).toBeGreaterThan(0);
    }, 120000);
  });

  it("should mark extensions cli-invalid-output when omhl prints something that is not JSON", async () => {
    const profile = freshPrimary();
    const spy = createSpy(profile.root, "garbage");
    server = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ OMHL_BIN: spy.bin }),
    });

    const state = await getState(server.port());

    const refusals = refusalOf(extensionItems((state.json() as Envelope).config.items));
    expect(refusals.length).toBeGreaterThan(0);
    for (const refusal of refusals) {
      expect(refusal).toEqual({ refusalCode: "cli-invalid-output", message: expect.any(String), issues: [] });
    }
  });

  type ListMutatorMode =
    | "malformed-element"
    | "missing-data"
    | "scalar-data"
    | "stuck-cursor"
    | "non-numeric-cursor"
    | "regressing-cursor"
    | "null-cursor";

  function createListMutator(root: string, mode: ListMutatorMode): string {
    const bin = path.join(root, `omhl-${mode}`);
    fs.writeFileSync(
      bin,
      [
        "#!/usr/bin/env node",
        'import { spawnSync } from "node:child_process";',
        `const target = ${JSON.stringify(OMHL_BIN)};`,
        `const mode = ${JSON.stringify(mode)};`,
        "const argv = process.argv.slice(2);",
        'const result = spawnSync(target, argv, { stdio: ["inherit", "pipe", "inherit"] });',
        'if (argv[0] === "list" && result.status === 0) {',
        '  const data = JSON.parse(result.stdout.toString("utf8"));',
        '  const key = Array.isArray(data.items) ? "items" : Array.isArray(data.nodes) ? "nodes" : null;',
        '  if (mode === "malformed-element" && key && data[key].length > 0) {',
        "    data[key][0] = { broken: true };",
        '  } else if (mode === "missing-data" && key && data[key].length > 0) {',
        "    delete data[key][0].data;",
        '  } else if (mode === "scalar-data" && key && data[key].length > 0) {',
        '    data[key][0].data = "scalar";',
        '  } else if (mode === "stuck-cursor") {',
        "    data.has_more = true;",
        "    data.next_after_seq = 1;",
        '  } else if (mode === "non-numeric-cursor") {',
        "    data.has_more = true;",
        '    data.next_after_seq = "abc";',
        '  } else if (mode === "regressing-cursor") {',
        "    data.has_more = true;",
        '    data.next_after_seq = argv.includes("--after-seq") ? 5 : 10;',
        '  } else if (mode === "null-cursor") {',
        "    data.next_after_seq = null;",
        "  }",
        "  process.stdout.write(JSON.stringify(data));",
        "  process.exit(0);",
        "}",
        'process.stdout.write(result.stdout ?? "");',
        "process.exit(result.status ?? 1);",
        "",
      ].join("\n"),
    );
    fs.chmodSync(bin, 0o755);
    return bin;
  }

  it.each([
    ["omhl list returns a malformed element without a string id", "malformed-element"],
    ["omhl list returns an item without data", "missing-data"],
    ["omhl list returns an item with scalar data", "scalar-data"],
    ["omhl list returns a non-advancing pagination cursor", "stuck-cursor"],
    ["omhl list returns a non-numeric pagination cursor", "non-numeric-cursor"],
    ["omhl list returns a regressing pagination cursor", "regressing-cursor"],
    ["omhl list returns a page with null next_after_seq", "null-cursor"],
  ] as const)("should leave provenance unavailable with a controlled error when %s", async (_label, mode) => {
    const profile = freshPrimary();
    const bin = createListMutator(profile.root, mode);
    const localServer = await startPanel({
      args: panelArgs({ projectDir: profile.projectDir, dbPath: profile.dbPath }),
      env: isolatedEnv({ OMHL_BIN: bin }),
    });
    try {
      const state = await getState(localServer.port());

      expect(state.status).toBe(200);
      const refusals = refusalOf(extensionItems((state.json() as Envelope).config.items));
      expect(refusals.length).toBeGreaterThan(0);
      for (const refusal of refusals) {
        expect(refusal).toEqual({ refusalCode: "cli-invalid-output", message: expect.any(String), issues: [] });
        expect(refusal!.message).not.toBe("");
      }
    } finally {
      await localServer.kill();
    }
  });
});
