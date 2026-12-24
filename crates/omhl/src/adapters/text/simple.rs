use serde_json::Value;

use super::check_run::warning_line;

use super::base::{Entry, Profile, Region, Shape, Specialization};
use super::doc::{Closing, Line, dash, field, has_items, items, joined, one_line, opt_text, text};
use super::error;
use super::vocab::{
    HASH_PREFIX_LEN, SECRET_WARNING, State, TIMED_OUT, UNCHANGED, WARNING, counted, plural,
    seq_label, without_final_period,
};

pub static PROJECT_PROFILE: Profile = Profile {
    label: "project",
    nodes: None,
    success: &[
        Entry::new(Region::Root, "dir", Shape::Closed),
        Entry::new(Region::Root, "written", Shape::Closed).optional(),
        // Os nomes que não mudaram não ajudam a decidir nada: o texto só os conta.
        Entry::new(Region::Root, "unchanged", Shape::Noise).optional(),
        Entry::new(Region::Root, "removed", Shape::Closed).optional(),
    ],
    failure: &error::ENTRIES,
};

pub static CHECK_SWEEP_PROFILE: Profile = Profile {
    label: "check sweep",
    nodes: None,
    success: &[
        Entry::new(Region::Root, "scan_timed_out", Shape::Derived),
        Entry::new(Region::Root, "unreadable", Shape::Derived),
        Entry::new(Region::Data, "comm", Shape::Closed)
            .under("swept")
            .optional(),
        Entry::new(Region::Data, "pid", Shape::Closed)
            .under("swept")
            .optional(),
        Entry::new(Region::Data, "owner_pid", Shape::Closed)
            .under("swept")
            .optional(),
    ],
    failure: &error::ENTRIES,
};

pub static CHECK_RETIRE_PROFILE: Profile = Profile {
    label: "check retire",
    nodes: None,
    success: &[
        Entry::new(Region::Root, "retired", Shape::Literal),
        Entry::new(Region::Data, "code", Shape::Closed)
            .under("warnings")
            .optional(),
        Entry::new(Region::Data, "guideline", Shape::Literal)
            .under("warnings")
            .optional(),
        Entry::new(Region::Data, "message", Shape::Closed)
            .under("warnings")
            .optional(),
    ],
    failure: &error::ENTRIES,
};

pub static GUIDELINE_RETIRE_PROFILE: Profile = Profile {
    label: "guideline retire",
    nodes: None,
    success: &[
        Entry::new(Region::Root, "retired", Shape::Literal),
        Entry::new(Region::Root, "superseded_by", Shape::Literal).optional(),
        Entry::new(Region::Root, "reason", Shape::Literal),
        Entry::new(Region::Data, "code", Shape::Closed)
            .under("warnings")
            .optional(),
        Entry::new(Region::Data, "message", Shape::Closed)
            .under("warnings")
            .optional(),
    ],
    failure: &error::ENTRIES,
};

pub static HOOKS_INSTALL_PROFILE: Profile = Profile {
    label: "hooks install",
    nodes: None,
    success: &[
        Entry::new(Region::Root, "hooks_path", Shape::Closed),
        Entry::new(Region::Root, "omhl", Shape::Closed),
        Entry::new(Region::Root, "scripts", Shape::Closed),
        Entry::new(Region::Data, "code", Shape::Closed)
            .under("warnings")
            .optional(),
        Entry::new(Region::Data, "path", Shape::Closed)
            .under("warnings")
            .optional(),
        Entry::new(Region::Data, "hint", Shape::Closed)
            .under("warnings")
            .optional(),
    ],
    failure: &error::ENTRIES,
};

pub static SPEC_INIT_PROFILE: Profile = Profile {
    label: "spec init",
    nodes: None,
    success: &[
        Entry::new(Region::Root, "work_item", Shape::Literal),
        Entry::new(Region::Root, "slug", Shape::Literal),
        Entry::new(Region::Root, "dir", Shape::Closed),
        Entry::new(Region::Root, "path", Shape::Closed),
    ],
    failure: &error::ENTRIES,
};

pub static BYPRODUCT_PROFILE: Profile = Profile {
    label: "byproduct",
    nodes: None,
    success: &[
        Entry::new(Region::Root, "check", Shape::Literal),
        Entry::new(Region::Root, "work_item", Shape::Literal),
        Entry::new(Region::Root, "outcome", Shape::Closed),
        // O hash só endereça a saída guardada; quem lê o texto quer as linhas.
        Entry::new(Region::Root, "byproduct", Shape::Noise),
        Entry::new(Region::Root, "lines", Shape::Literal).optional(),
        Entry::new(Region::Root, "truncated_lines", Shape::Derived).optional(),
    ],
    failure: &error::ENTRIES,
};

pub static BYPRODUCT_PRUNE_PROFILE: Profile = Profile {
    label: "byproduct prune",
    nodes: None,
    success: &[
        Entry::new(Region::Root, "removed", Shape::Derived),
        Entry::new(Region::Root, "kept_live", Shape::Derived),
        Entry::new(Region::Root, "freed_bytes", Shape::Derived),
    ],
    failure: &error::ENTRIES,
};

pub static APPEND_PROFILE: Profile = Profile {
    label: "append",
    nodes: None,
    success: &[
        Entry::new(Region::Data, "id", Shape::Literal).under("records"),
        Entry::new(Region::Data, "seq", Shape::Literal).under("records"),
        Entry::new(Region::Root, "replayed", Shape::Derived),
        Entry::new(Region::Data, "code", Shape::Closed)
            .under("warnings")
            .optional(),
        Entry::new(Region::Data, "fact", Shape::Literal)
            .under("warnings")
            .optional(),
        Entry::new(Region::Data, "source", Shape::Literal)
            .under("warnings")
            .optional(),
        Entry::new(Region::Data, "line", Shape::Literal)
            .under("warnings")
            .optional(),
        Entry::new(Region::Data, "matches", Shape::Literal)
            .under("warnings")
            .optional(),
        // O cabeçalho da cadeia só serve a quem verifica a cadeia (`omhl verify`).
        Entry::new(Region::Data, "seq", Shape::Noise).under("chain_head"),
        Entry::new(Region::Data, "hash", Shape::Noise).under("chain_head"),
    ],
    failure: &error::ENTRIES,
};

pub static ATTEST_PROFILE: Profile = Profile {
    label: "attest",
    nodes: None,
    success: &[
        // O id embute o SHA inteiro do snapshot; o texto mostra só os 7 primeiros caracteres
        // (`HASH_PREFIX_LEN`), então o id completo é ruído aqui e o agente o obtém com `omhl list`.
        Entry::new(Region::Data, "id", Shape::Noise).under("attestation"),
        Entry::new(Region::Data, "check", Shape::Literal).under("attestation"),
        Entry::new(Region::Data, "work_item", Shape::Literal).under("attestation"),
        Entry::new(Region::Data, "outcome", Shape::Closed).under("attestation"),
        Entry::new(Region::Data, "ok", Shape::Derived).under("attestation"),
        Entry::new(Region::Data, "note", Shape::Literal)
            .under("attestation")
            .optional(),
        Entry::new(Region::Data, "id", Shape::Hash(HASH_PREFIX_LEN)).under("snapshot"),
        Entry::new(Region::Data, "kind", Shape::Noise).under("snapshot"),
        // O atestado é um só record, sem chave de idempotência: ids e seq repetem o que já está à vista.
        Entry::new(Region::Data, "id", Shape::Noise).under("records"),
        Entry::new(Region::Data, "seq", Shape::Noise).under("records"),
        Entry::new(Region::Root, "replayed", Shape::Noise),
        Entry::new(Region::Data, "seq", Shape::Noise).under("chain_head"),
        Entry::new(Region::Data, "hash", Shape::Noise).under("chain_head"),
    ],
    failure: &error::ENTRIES,
};

pub struct Project;

impl Specialization for Project {
    fn profile(&self) -> &'static Profile {
        &PROJECT_PROFILE
    }

    fn summary(&self, value: &Value) -> Vec<String> {
        vec![
            text(value, "dir"),
            format!("{} written", items(value, "written").count()),
            format!("{} {UNCHANGED}", items(value, "unchanged").count()),
            format!("{} removed", items(value, "removed").count()),
        ]
    }

    fn detail_lines(&self, value: &Value) -> Vec<Line> {
        ["written", "removed"]
            .into_iter()
            .filter(|key| has_items(value, key))
            .map(|key| dash(vec![key.to_owned(), joined(value, key)]))
            .collect()
    }
}

pub struct CheckSweep;

fn scan_timed_out(value: &Value) -> bool {
    value["scan_timed_out"] == true
}

impl Specialization for CheckSweep {
    fn profile(&self) -> &'static Profile {
        &CHECK_SWEEP_PROFILE
    }

    fn state(&self, value: &Value) -> State {
        match scan_timed_out(value) {
            true => State::Warning,
            false => State::Ok,
        }
    }

    /// Formato fixo (`N swept`, `pid N`, `owner N`): o runner de exemplos normaliza os números.
    fn summary(&self, value: &Value) -> Vec<String> {
        let mut parts = vec![
            format!("{} swept", items(value, "swept").count()),
            format!("{} unreadable", value["unreadable"]),
        ];
        if scan_timed_out(value) {
            parts.push(format!("scan {TIMED_OUT}"));
        }

        parts
    }

    fn detail_lines(&self, value: &Value) -> Vec<Line> {
        items(value, "swept")
            .map(|process| {
                dash(vec![
                    text(process, "comm"),
                    format!("pid {}", process["pid"]),
                    format!("owner {}", process["owner_pid"]),
                ])
            })
            .collect()
    }

    fn closing(&self, value: &Value) -> Closing {
        match scan_timed_out(value) {
            true => Closing::Next(
                "run omhl check sweep again, an empty swept proves nothing after a timeout"
                    .to_owned(),
            ),
            false => Closing::None,
        }
    }
}

fn warned_state(value: &Value) -> State {
    match has_items(value, "warnings") {
        true => State::Warning,
        false => State::Ok,
    }
}

fn warning_count(value: &Value) -> Option<String> {
    has_items(value, "warnings").then(|| counted(items(value, "warnings").count(), WARNING))
}

pub struct CheckRetire;

impl Specialization for CheckRetire {
    fn profile(&self) -> &'static Profile {
        &CHECK_RETIRE_PROFILE
    }

    fn state(&self, value: &Value) -> State {
        warned_state(value)
    }

    fn summary(&self, value: &Value) -> Vec<String> {
        let mut parts = vec![format!("retired {}", text(value, "retired"))];
        parts.extend(warning_count(value));

        parts
    }

    fn detail_lines(&self, value: &Value) -> Vec<Line> {
        items(value, "warnings")
            .map(|warning| {
                dash(vec![
                    WARNING.to_owned(),
                    text(warning, "code"),
                    text(warning, "guideline"),
                    text(warning, "message"),
                ])
            })
            .collect()
    }
}

pub struct GuidelineRetire;

impl Specialization for GuidelineRetire {
    fn profile(&self) -> &'static Profile {
        &GUIDELINE_RETIRE_PROFILE
    }

    fn state(&self, value: &Value) -> State {
        warned_state(value)
    }

    fn summary(&self, value: &Value) -> Vec<String> {
        let mut parts = vec![format!("retired {}", text(value, "retired"))];
        if let Some(successor) = opt_text(value, "superseded_by") {
            parts.push(format!("superseded by {successor}"));
        }
        parts.extend(warning_count(value));

        parts
    }

    fn detail_lines(&self, value: &Value) -> Vec<Line> {
        let warnings = items(value, "warnings").map(|warning| {
            dash(vec![
                WARNING.to_owned(),
                text(warning, "code"),
                text(warning, "message"),
            ])
        });

        [field(1, "reason", text(value, "reason"))]
            .into_iter()
            .chain(warnings)
            .collect()
    }
}

pub struct HooksInstall;

impl Specialization for HooksInstall {
    fn profile(&self) -> &'static Profile {
        &HOOKS_INSTALL_PROFILE
    }

    fn state(&self, value: &Value) -> State {
        warned_state(value)
    }

    fn summary(&self, value: &Value) -> Vec<String> {
        let mut parts = vec![counted(items(value, "scripts").count(), "script")];
        parts.extend(warning_count(value));

        parts
    }

    fn detail_lines(&self, value: &Value) -> Vec<Line> {
        let paths = [
            field(1, "hooks path", text(value, "hooks_path")),
            field(1, "omhl", text(value, "omhl")),
            field(1, "scripts", joined(value, "scripts")),
        ];
        let warnings = items(value, "warnings").map(|warning| {
            dash(vec![
                WARNING.to_owned(),
                text(warning, "code"),
                text(warning, "path"),
            ])
        });

        paths.into_iter().chain(warnings).collect()
    }

    fn closing(&self, value: &Value) -> Closing {
        match items(value, "warnings").find_map(|warning| opt_text(warning, "hint")) {
            Some(hint) => Closing::Next(without_final_period(&hint)),
            None => Closing::None,
        }
    }
}

pub struct SpecInit;

impl Specialization for SpecInit {
    fn profile(&self) -> &'static Profile {
        &SPEC_INIT_PROFILE
    }

    fn summary(&self, value: &Value) -> Vec<String> {
        vec![text(value, "work_item"), text(value, "slug")]
    }

    fn detail_lines(&self, value: &Value) -> Vec<Line> {
        vec![
            field(1, "dir", text(value, "dir")),
            field(1, "path", text(value, "path")),
        ]
    }

    fn closing(&self, value: &Value) -> Closing {
        Closing::Next(format!(
            "fill in the five sections of the part file, then run omhl spec validate {}",
            text(value, "work_item")
        ))
    }
}

pub struct Byproduct;

impl Specialization for Byproduct {
    fn profile(&self) -> &'static Profile {
        &BYPRODUCT_PROFILE
    }

    fn summary(&self, value: &Value) -> Vec<String> {
        vec![
            text(value, "check"),
            text(value, "work_item"),
            text(value, "outcome"),
            counted(items(value, "lines").count(), "line"),
        ]
    }

    fn detail_lines(&self, value: &Value) -> Vec<Line> {
        items(value, "lines")
            .filter_map(Value::as_str)
            .map(|line| Line::Output {
                depth: 1,
                text: one_line(line),
            })
            .collect()
    }

    /// O aviso de segredos vale para toda saída guardada de check, nos dois layouts, porque a saída capturada pode conter segredos.
    fn extras(&self, value: &Value) -> Vec<Line> {
        let truncated = value["truncated_lines"].as_u64().map(|cut| Line::Note {
            state: State::Warning,
            text: format!("{} cut short", counted(cut as usize, "line")),
        });

        truncated
            .into_iter()
            .chain([Line::Output {
                depth: 0,
                text: SECRET_WARNING.to_owned(),
            }])
            .collect()
    }
}

pub struct ByproductPrune;

impl Specialization for ByproductPrune {
    fn profile(&self) -> &'static Profile {
        &BYPRODUCT_PRUNE_PROFILE
    }

    /// Formato fixo (`N removed`, `N kept live`, `N bytes freed`): o runner de exemplos normaliza os números.
    fn summary(&self, value: &Value) -> Vec<String> {
        vec![
            format!("{} removed", value["removed"]),
            format!("{} kept live", value["kept_live"]),
            format!("{} bytes freed", value["freed_bytes"]),
        ]
    }
}

pub struct Append;

impl Specialization for Append {
    fn profile(&self) -> &'static Profile {
        &APPEND_PROFILE
    }

    fn state(&self, value: &Value) -> State {
        match has_items(value, "warnings") {
            true => State::Warning,
            false => State::Ok,
        }
    }

    fn summary(&self, value: &Value) -> Vec<String> {
        let mut parts = vec![plural(items(value, "records").count(), "record")];
        if value["replayed"] == true {
            parts.push("replayed".to_owned());
        }

        parts
    }

    fn detail_lines(&self, value: &Value) -> Vec<Line> {
        items(value, "records")
            .map(|record| dash(vec![text(record, "id"), seq_label(&record["seq"])]))
            .chain(items(value, "warnings").map(|warning| warning_line(warning, "")))
            .collect()
    }
}

pub struct Attest;

impl Specialization for Attest {
    fn profile(&self) -> &'static Profile {
        &ATTEST_PROFILE
    }

    fn state(&self, value: &Value) -> State {
        match value["attestation"]["outcome"] == "passed" {
            true => State::Ok,
            false => State::Warning,
        }
    }

    fn summary(&self, value: &Value) -> Vec<String> {
        let attestation = &value["attestation"];
        let snapshot = text(&attestation["snapshot"], "id");

        vec![
            text(attestation, "check"),
            text(attestation, "work_item"),
            text(attestation, "outcome"),
            format!(
                "snapshot {}",
                snapshot.chars().take(HASH_PREFIX_LEN).collect::<String>()
            ),
        ]
    }

    fn detail_lines(&self, value: &Value) -> Vec<Line> {
        opt_text(&value["attestation"], "note")
            .map(|note| field(1, "note", note))
            .into_iter()
            .collect()
    }
}

#[cfg(test)]
mod tests;
