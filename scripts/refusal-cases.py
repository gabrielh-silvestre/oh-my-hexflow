#!/usr/bin/env python3
"""Reads the omhl refusals out of the Claude Code transcripts of this project.

  refusal-cases.py count [--since YYYY-MM-DD] [--until YYYY-MM-DD]
  refusal-cases.py cases CODE [--limit N] [--since ...] [--until ...]
"""
import argparse
import collections
import json
import pathlib
import re
import statistics
import subprocess
import sys

# Só o cabeçalho da recusa conta: um código citado num documento lido não é recusa.
REFUSAL = re.compile(r"(?:✘ |hook error: (?:\[[^\]]*\]: )?)([A-Za-z][A-Za-z_-]+)(?= ·|:)")
OMHL = re.compile(
    r"(?:^|[\s;&|(/])omhl\s+(?:--(?:format|db|project-dir)[ =]\S+\s+)*((?:(?:spec|check|hooks|report|guideline|byproduct)\s+)?[a-z][a-z-]*)"
)
GIT = re.compile(r"(?:^|[\s;&|(])(git|gh)\s+(?:-C\s+\S+\s+)?((?:worktree|pr)\s+[a-z]+|[a-z][a-z-]*)")
BRANCH_BIRTH = re.compile(r"\bgit\b[^\n;&|]*(?:worktree add[^\n;&|]*\s-b|switch\s+(?:-c|--create)|checkout\s+-b)\s")
HEREDOC = re.compile(r"<<-?\s*'?(\w+)'?\n(.*?)\n\1\b", re.S)
WORK_ITEM = re.compile(r"work-items\.([a-z0-9-]+)|\bwi-([a-z0-9-]+?)__")
START_BARRIER = {"worktree-gate-refused"}
MERGE_BARRIER = {"ci-not-green", "close-refused", "close-warnings", "merge-through-omhl"}
FOLLOWING = 6


def known_codes():
    out = subprocess.run(
        ["omhl", "report", "codes", "--format", "json"], capture_output=True, text=True, check=True
    ).stdout
    return {c["code"]: g["group"] for g in json.loads(out)["groups"] for c in g["codes"]}


def transcripts():
    common = subprocess.run(
        ["git", "rev-parse", "--path-format=absolute", "--git-common-dir"],
        capture_output=True, text=True, check=True,
    ).stdout.strip()
    slug = re.sub(r"[^A-Za-z0-9]", "-", str(pathlib.Path(common).parent))
    root = pathlib.Path.home() / ".claude" / "projects"
    # As worktrees do projeto têm pasta própria, com o mesmo começo.
    return sorted(f for d in root.glob(slug + "*") for f in d.rglob("*.jsonl"))


def text_of(content):
    if isinstance(content, str):
        return content
    return "\n".join(b.get("text", "") for b in content or [] if isinstance(b, dict))


def calls_of(path, seen):
    """The tool calls of one transcript, in order, each with its result."""
    pending, calls = {}, []
    try:
        lines = path.read_text(errors="ignore").splitlines()
    except FileNotFoundError:
        return calls
    for line in lines:
        if '"tool_' not in line:
            continue
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            continue
        message = event.get("message")
        content = message.get("content") if isinstance(message, dict) else None
        for block in content if isinstance(content, list) else []:
            if not isinstance(block, dict):
                continue
            if block.get("type") == "tool_use":
                given = block.get("input") or {}
                pending[block["id"]] = (block.get("name"), given.get("command") or json.dumps(given, ensure_ascii=False))
            elif block.get("type") == "tool_result" and block.get("tool_use_id") in pending:
                key = block["tool_use_id"]
                # Uma sessão retomada copia as chamadas da anterior.
                if key in seen:
                    continue
                seen.add(key)
                tool, command = pending[key]
                calls.append({
                    "tool": tool, "command": command, "result": text_of(block.get("content")),
                    "error": bool(block.get("is_error")), "at": event.get("timestamp", ""), "file": path,
                })
    return calls


def verb_of(command):
    found = OMHL.search(HEREDOC.sub("", command))
    return found and re.sub(r"\s+", " ", found.group(1))


def action_of(call):
    """What the call tries to do; a refused git or gh command has no omhl verb."""
    if call["tool"] != "Bash":
        return call["tool"]
    if call["verb"]:
        return "omhl " + call["verb"]
    found = GIT.search(HEREDOC.sub("", call["command"]))
    return found and f"{found.group(1)} {found.group(2)}"


def payload_values(command):
    """The values of an append request, without key names, base or key."""
    body = HEREDOC.search(command)
    try:
        request = json.loads(body.group(2)) if body else None
    except json.JSONDecodeError:
        return None
    if not isinstance(request, dict):
        return None
    values = []

    def walk(node):
        if isinstance(node, dict):
            for name, value in node.items():
                if name not in ("base", "key"):
                    walk(value)
        elif isinstance(node, list):
            for value in node:
                walk(value)
        else:
            values.append(str(node))

    walk(request)
    return sorted(values)


def refusal_of(call, codes):
    if call["tool"] != "Bash" and "hook error" not in call["result"][:200]:
        return None
    # Ler um arquivo ou transcript que cita uma recusa não é ser recusado.
    if not (verb_of(call["command"]) or "hook error" in call["result"][:200] or call["error"]):
        return None
    for found in REFUSAL.finditer(call["result"][:1500]):
        if found.group(1) in codes:
            return found.group(1)
    return None


def refusals(args):
    codes, seen, found = known_codes(), set(), []
    tries = collections.Counter()
    for path in transcripts():
        calls = calls_of(path, seen)
        for call in calls:
            call["verb"] = verb_of(call["command"]) if call["tool"] == "Bash" else None
            call["action"] = action_of(call)
            call["code"] = refusal_of(call, codes)
        for at, call in enumerate(calls):
            if not args.since <= call["at"][:10] <= args.until:
                continue
            tries["omhl"] += bool(call["verb"])
            tries["start"] += call["tool"] == "Bash" and bool(BRANCH_BIRTH.search(call["command"]))
            tries["merge"] += call["verb"] in ("merge", "close") or call["action"] == "gh pr merge"
            if not call["code"]:
                continue
            after = calls[at + 1:]
            again = next((c for c in after if call["action"] and c["action"] == call["action"]), None)
            # Sem nova tentativa que passe, a recusa custou só a própria chamada: contar
            # apenas as que voltaram deixaria um caso solto definir a mediana do código.
            cost = next((n for n, c in enumerate(after, 1)
                           if call["action"] and c["action"] == call["action"] and not c["code"]), 1)
            found.append({**call, "cost": cost, "group": codes[call["code"]], "after": after[:FOLLOWING], "again": again})
    return sorted(found, key=lambda c: c["at"]), tries


def outcome(case):
    if case["again"] is None:
        return "no retry"
    return "refused again" if case["again"]["code"] else "passed next"


def same_values(case):
    if case["again"] is None or case["verb"] != "append":
        return None
    first, second = payload_values(case["command"]), payload_values(case["again"]["command"])
    return None if first is None or second is None else first == second


def count(args):
    found, tries = refusals(args)
    print(f"omhl calls: {tries['omhl']} · refusals: {len(found)}\n")
    groups = collections.Counter(c["group"] for c in found)
    print("| Group | Refusals |\n|---|---|")
    for group, total in groups.most_common():
        print(f"| {group} | {total} |")
    print("\n| Code | Group | Refusals | Transcripts | passed next | refused again | no retry | Median cost (calls) |\n|---|---|---|---|---|---|---|---|")
    by_code = collections.defaultdict(list)
    for case in found:
        by_code[case["code"]].append(case)
    for code, cases in sorted(by_code.items(), key=lambda i: -len(i[1])):
        ends = collections.Counter(map(outcome, cases))
        cost = statistics.median_low(c["cost"] for c in cases)
        print(f"| {code} | {cases[0]['group']} | {len(cases)} | {len({c['file'] for c in cases})} "
              f"| {ends['passed next']} | {ends['refused again']} | {ends['no retry']} | {cost} |")
    print(f"\nattempts: start {tries['start']} · merge {tries['merge']}")
    print("\n| Barrier | Work item | Refusals |\n|---|---|---|")
    for name, barrier in (("start", START_BARRIER), ("merge", MERGE_BARRIER)):
        items = collections.Counter()
        for case in found:
            if case["code"] in barrier:
                hit = WORK_ITEM.search(case["command"]) or WORK_ITEM.search(case["result"])
                items[next(filter(None, hit.groups())) if hit else "(unknown)"] += 1
        for item, total in items.most_common():
            print(f"| {name} | {item} | {total} |")


def clip(text, size):
    text = text.strip()
    return text if len(text) <= size else text[:size] + " […]"


def cases(args):
    chosen = [c for c in refusals(args)[0] if c["code"] == args.code]
    total = len(chosen)
    if total > args.limit:
        # Casos espaçados no período, e sempre os mesmos, para a rodada ser repetível.
        chosen = [chosen[i * total // args.limit] for i in range(args.limit)]
    print(f"# {args.code}: {len(chosen)} of {total}")
    for number, case in enumerate(chosen, 1):
        print(f"\n## {number} · {case['at'][:16]} · {outcome(case)} · same values: {same_values(case)}")
        print(f"transcript: {case['file']}")
        print(f"--- refused\n{clip(case['command'], 1500)}\n--- answer\n{clip(case['result'], 700)}")
        for step, call in enumerate(case["after"], 1):
            state = call["code"] or ("error" if call["error"] else "ok")
            print(f"--- then {step} · {call['tool']} · {state}\n{clip(call['command'], 600)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(required=True)
    for name, run in (("count", count), ("cases", cases)):
        command = commands.add_parser(name)
        command.set_defaults(run=run)
        command.add_argument("--since", default="0000-00-00")
        command.add_argument("--until", default="9999-99-99")
        if name == "cases":
            command.add_argument("code")
            command.add_argument("--limit", type=int, default=10)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    sys.exit(main())
