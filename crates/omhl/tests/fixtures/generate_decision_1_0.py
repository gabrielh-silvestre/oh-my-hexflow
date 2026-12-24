#!/usr/bin/env python3
"""Gera `decision_1_0.dbfix`, com dado inventado. Nunca regerar sobre o já commitado.

Uso, da raiz do workspace:
    python3 -I crates/omhl/tests/fixtures/generate_decision_1_0.py <omhl do commit 6eadc5a> <pasta vazia>

O programa daquele commit é o último que só conhece a versão 1.0 do tipo decision.
"""

import json
import os
import sqlite3
import subprocess
import sys

OUT = os.path.dirname(os.path.abspath(__file__))


def node(item_id, type_name, data):
    return {"body": {"kind": "node", "id": item_id, "type": type_name, "data": data}}


def main(binary, scratch):
    project = os.path.join(scratch, "project")
    data = os.path.join(scratch, "data")
    os.makedirs(project)
    os.makedirs(data)
    with open(os.path.join(project, ".omhl.toml"), "w") as marker:
        marker.write('version = 1\ntenant = "acme"\n')
    items = [
        node("work-items.demo", "work-item", {"title": "Demo", "status": "open", "type": "docs"}),
        node(
            "decisions.old",
            "decision",
            {
                "text": "keep the limit",
                "evidence": [{"source": "docs/limit.md", "summary": "the limit is 10"}],
                "work_item": "work-items.demo",
            },
        ),
    ]
    # O work item entra antes: a decisão só aceita o que já está gravado.
    for item in items:
        subprocess.run(
            [binary, "append"],
            input=json.dumps({"items": [item]}),
            cwd=project,
            # Ambiente vazio: a sessão e a identidade de quem gera não vão para o banco.
            env={"XDG_DATA_HOME": data, "HOME": project},
            text=True,
            check=True,
        )
    target = os.path.join(OUT, "decision_1_0.dbfix")
    if os.path.exists(target):
        sys.exit(f"{target} already exists")
    with sqlite3.connect(os.path.join(data, "omhl", "omhl.db")) as origin:
        origin.execute("VACUUM INTO ?", (target,))


if __name__ == "__main__":
    main(os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]))
