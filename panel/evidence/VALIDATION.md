# Validation evidence

Evidence for the premise `premises.panel-poc-agent-validation`: three validation layers, production and tests written by different agents, and a layer 2 validator of another model family than the production writer. Contract: [CONTRACT.md](../CONTRACT.md), rounds [ROUND-1.md](../ROUND-1.md) to [ROUND-5.md](../ROUND-5.md).

## Who wrote and who validated

| Part | Agent | Model family |
|---|---|---|
| Production code (`src/server/`, `web/`) | Grok, `composer-2.5` | Grok |
| Tests, rounds 1 to 3 (`tests/`, `fixtures/`, `src/validation/`, `scenarios/`) | GLM 5.4 (`zclaude`) | GLM |
| Tests, end of round 3, rounds 4 and 5 | Antigravity, `gemini-4-hydrogen-medium` | Gemini |
| Layer 2 validator | Antigravity, `gemini-4-hydrogen-medium` | Gemini |
| Code review, verifier | Codex, `gpt-6.2-sol` | GPT |
| Security review | GLM 5.4 | GLM |
| Anti-slop review | Antigravity, `gemini-4-hydrogen-medium` | Gemini |

Each production brief forbade reading or editing the test paths; each test brief forbade reading production files. The briefs are kept outside the repository, in the owner's `.ignore/tmp/panel-poc/`.

## Results at commit 9d2bf78

| Layer | Command | Result |
|---|---|---|
| 1, Vitest | `npx vitest run` | 20 files, 151 of 151 tests |
| 2, agent scenarios | `npm run test:scenarios` | 9 of 9 PASS, report in [scenarios-report.json](scenarios-report.json) |
| 3, browser | `npm run test:browser` | 12 of 12 flows |
