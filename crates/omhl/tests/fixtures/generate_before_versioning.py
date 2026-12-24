#!/usr/bin/env python3
"""Gera os bancos `.dbfix` desta pasta, com dado inventado. Nunca regerar sobre os já commitados.

Uso, da raiz do workspace:
    python3 -I crates/omhl/tests/fixtures/generate_before_versioning.py <omhl 0.6.0> <pasta vazia>

`before_versioning.dbfix` e `one_record.dbfix` saem do `omhl` publicado. Os registros sob regra anterior
e as definições adulteradas entram por inserção direta, com o hash da cadeia calculado aqui, porque o
programa publicado só grava as próprias regras.
"""

import hashlib
import json
import os
import shutil
import sqlite3
import subprocess
import sys

TENANT = "acme"
AT = "2026-11-07T12:00:00.000Z"
EARLIER_RULE = "1" * 64
DEFINITION_TYPE_HASH = hashlib.sha256(b"type-definition").hexdigest()
OUT = os.path.dirname(os.path.abspath(__file__))


def canonical(value):
    # Igual ao JCS para o dado daqui: chaves ASCII e nenhum número fracionário.
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def sha256(text):
    return hashlib.sha256(text.encode()).hexdigest()


def node(item_id, type_name, data):
    return {"body": {"kind": "node", "id": item_id, "type": type_name, "data": data}}


def relation(relation_type, source, target):
    body = {"kind": "relation", "relation_type": relation_type, "from": source, "to": target}
    return {"body": body}


def check(how, event="before-commit"):
    return {"when": {"vocabulary": "closed", "event": event}, "how": how, "blocking": True}


def premise(text):
    return {
        "text": text,
        "status": "assumed",
    }


def run_released(binary, scratch, name, items):
    project = os.path.join(scratch, name)
    data = os.path.join(scratch, name + "-data")
    os.makedirs(project)
    os.makedirs(data)
    with open(os.path.join(project, ".omhl.toml"), "w") as marker:
        marker.write(f'version = 1\ntenant = "{TENANT}"\n')
    subprocess.run(
        [binary, "append"],
        input=json.dumps({"items": items}),
        cwd=project,
        # Ambiente vazio: a sessão e a identidade de quem gera não vão para o banco.
        env={"XDG_DATA_HOME": data, "HOME": project},
        text=True,
        check=True,
    )
    return os.path.join(data, "omhl", "omhl.db")


def save(source, name):
    target = os.path.join(OUT, name)
    with sqlite3.connect(source) as origin:
        if os.path.exists(target):
            os.remove(target)
        origin.execute("VACUUM INTO ?", (target,))
    return target


def insert(database, item_id, type_name, data, def_hash):
    connection = sqlite3.connect(database)
    seq, prev_hash = connection.execute(
        "SELECT seq, hash FROM records WHERE tenant = ? ORDER BY seq DESC LIMIT 1", (TENANT,)
    ).fetchone()
    seq += 1
    record_id = f"{TENANT}:0192a000-0000-7000-8000-{0xf000 + seq:012x}"
    body = canonical(
        {
            "v": 1,
            "tenant": TENANT,
            "seq": seq,
            "id": record_id,
            "at": AT,
            "author": {"agent": "fixture", "client": "cli"},
            "def_hash": def_hash,
            "type": type_name,
            "lineage": {"kind": "node", "id": item_id},
            "retirement": False,
            "data": data,
        }
    )
    connection.execute(
        "INSERT INTO records (tenant, seq, id, prev_hash, hash, body, at, type, lineage_kind, "
        "lineage_key, retired, def_hash) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'node', ?, 0, ?)",
        (TENANT, seq, record_id, prev_hash, sha256(prev_hash + body), body, AT, type_name,
         item_id, def_hash),
    )
    connection.commit()
    connection.close()


def premise_document():
    source = subprocess.run(
        ["git", "show", "HEAD:crates/omhl/src/graphs/decisions/catalog.json"],
        cwd=OUT,
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    entry = next(item for item in json.loads(source)["types"] if item["name"] == "premise")
    # A política e a versão do catálogo ficam fora do documento que o motor grava.
    return {key: entry[key] for key in ("name", "schema")}


def insert_definition(database, document, stated_hash=None):
    insert(
        database,
        "type-definitions.premise",
        "type-definition",
        {
            "name": "premise",
            "kind": "node",
            "version": "1.0",
            "policy": "grows",
            "definition": document,
            "def_hash": stated_hash or sha256(canonical(document)),
        },
        DEFINITION_TYPE_HASH,
    )


def main():
    binary, scratch = (os.path.abspath(argument) for argument in sys.argv[1:3])
    work_item = node(
        "work-items.payroll", "work-item", {"title": "Payroll", "status": "open", "type": "chore"}
    )
    live = run_released(
        binary,
        scratch,
        "full",
        [
            work_item,
            node("checks.lint", "check", check("run the linter")),
            node("checks.fmt", "check", check("run the formatter")),
            node("checks.docs", "check", check("read the docs", "before-push")),
            node("premises.cents", "premise", premise("Money lives in cents")),
            node("premises.half-up", "premise", premise("Rounding is half-up")),
            relation("after", "checks.lint", "checks.fmt"),
            relation("supports", "premises.cents", "premises.half-up"),
        ],
    )
    before = save(live, "before_versioning.dbfix")
    insert(before, "checks.earlier", "check", check("run the old script"), EARLIER_RULE)
    insert(before, "premises.earlier-fits", "premise", premise("Totals are stored"), EARLIER_RULE)
    insert(
        before,
        "premises.earlier-unfit",
        "premise",
        {**premise("Totals are cached"), "earlier_note": "kept by an earlier rule"},
        EARLIER_RULE,
    )

    save(run_released(binary, scratch, "one", [work_item]), "one_record.dbfix")

    current = premise_document()
    differs = {**current, "schema": {**current["schema"], "description": "stored by another build"}}

    insert_definition(save(before, "definition_mismatch.dbfix"), current, "0" * 64)

    # A premissa posterior declara uma regra que não é a da definição gravada antes dela.
    superseded = save(before, "superseded_version.dbfix")
    insert_definition(superseded, differs)
    insert(superseded, "premises.late", "premise", premise("Cents round once"), EARLIER_RULE)

    insert_definition(save(before, "version_content_differs.dbfix"), differs)
    insert_definition(
        save(before, "version_unreadable.dbfix"), {**current, "unknown_property": True}
    )


if __name__ == "__main__":
    main()
