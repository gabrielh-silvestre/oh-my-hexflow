//! Travas de camadas do crate `omhl`: o `main` sem lógica de domínio, o `native` como folha e o
//! `gate` sem conhecer o domínio. Os fontes são lidos como dado; cada regra prova o varredor
//! contra trechos que devem e que não devem ser acusados antes de varrer o código real.

use std::fs;
use std::path::{Path, PathBuf};

use crate::support;

use support::scan::prove_both_sides;

const MAIN_LINES_MAX: usize = 30;
const NATIVE_FORBIDDEN_MODULES: &[&str] = &["gate", "facade", "guard", "delivery_gate"];
const NATIVE_FORBIDDEN_PATHS: &[&str] = &["omhl::"];
const GATE_FORBIDDEN_MODULES: &[&str] = &["native", "graphs", "delivery_gate"];
const GATE_FORBIDDEN_LITERALS: &[&str] = &["check", "work-item", "work_item", "attestation"];
const HEXLOG_PATHS: &[&str] = &["hexlog::"];
const HEXLOG_IMPORTS: &[&str] = &["use hexlog", "extern crate hexlog"];
const STDOUT_MACROS: &[&str] = &["println!", "print!", "dbg!"];
const FORBIDDEN_PACKAGES: &[&str] = &[
    "tokio",
    "hyper",
    "reqwest",
    "ureq",
    "git2",
    "async-std",
    "serde_yaml",
];
const FORBIDDEN_PACKAGE_PREFIX: &str = "gix";
const PURE_LAYER_DIRS: &[&str] = &["extensions", "projection", "mechanical", "workflow"];
const PURE_LAYER_FORBIDDEN_MODULES: &[&str] = &["adapters", "app", "facade"];
const PURE_LAYER_FORBIDDEN_PATHS: &[&str] = &["adapters::", "app::", "facade::"];
const TEMPFILE_ALLOWED_FILE: &str = "projection/write.rs";
/// Tipos e relação que só o módulo `graphs` declara como `const`; o literal em perfil de texto ou de
/// projeção não é declaração e não entra.
const GRAPHS_CONST_VALUES: &[&str] = &["attestation", "after", "work-item"];
const GRAPHS_DIR: &str = "graphs";
const EXPECTED_DEPENDENCIES: &[&str] = &[
    "clap",
    "hexlog",
    "nix",
    "regex",
    "serde",
    "serde-saphyr",
    "serde_json",
    "sha2",
    "tempfile",
    "toml",
    "uuid",
];
const ATOMIC_PATHS: &[&str] = &["sync::atomic", "atomic::"];
const MECHANICAL_FORBIDDEN_MODULES: &[&str] =
    &["adapters", "app", "facade", "ports", "runner", "byproduct"];
const WORKFLOW_FORBIDDEN_MODULES: &[&str] = &[
    "ports",
    "runner",
    "byproduct",
    "guard",
    "render",
    "extensions",
];
/// Métodos de `Path` que tocam o disco; chamados sem argumento (`path.exists()`). Os com argumento, como o `facts.exists(id)` de `workflow/spec.rs`, não acusam.
const WORKFLOW_FS_METHODS: &[&str] = &[
    "exists",
    "try_exists",
    "is_dir",
    "is_file",
    "is_symlink",
    "metadata",
    "symlink_metadata",
    "canonicalize",
    "read_dir",
    "read_link",
];
const PORTS_FORBIDDEN_MODULES: &[&str] = &["extensions"];
const SERVICE_FORBIDDEN_MODULES: &[&str] = &["adapters", "app", "facade"];
const ADAPTERS_ALLOWED: &[&str] = &["crate::app", "crate::project::Env", "super::"];
const SPEC_GRAMMAR_LITERALS: &[&str] = &["wi-", "parte-", "emenda-"];
const SPEC_GRAMMAR_MODULE: &str = "workflow/names.rs";
const OUTPUT_VOCAB_LITERALS: &[&str] = &["✔", "✘", "⚠", "Next:"];
const OUTPUT_VOCAB_MODULE: &str = "adapters/text/vocab.rs";
const ROLE_LITERALS: &[&str] = &["OMHL_ROLE", "omhl:"];
const ROLE_MODULE: &str = "guard/role.rs";
const REMOVED_PORT_TERMS: &[&str] = &["mcp", "tool_call", "json-rpc"];
const NUMERIC_CUT_NEEDLES: &[&str] = &[
    ".min(",
    ".max(",
    ".clamp(",
    ".take(",
    "saturating_",
    "cmp::min(",
    "cmp::max(",
    ".truncate(",
    ".skip(",
];
/// Cortes numéricos de `src/app` por arquivo, os únicos justificados; um corte novo entra aqui com a
/// razão de uma linha em comentário junto da entrada, nunca sozinho.
const NUMERIC_CUTS_IN_APP: &[(&str, usize)] = &[
    // janela da cauda: saturating_sub(wanted) devolve menos linhas que o pedido; --tail acima de 500 já recusa (I1)
    ("byproduct_tail.rs", 1),
    // output_tail do resumo da falha (20 linhas de 500 caracteres); a saída inteira fica no byproduct
    ("check_run.rs", 2),
    // orçamento do aviso de push (PUSH_WARNING_BUDGET): o que resta do prazo e o timeout do gh limitado a ele; sem sobra, o aviso diz que não leu
    ("edge_hooks.rs", 2),
    // listas de erros cortadas em ISSUES_MAX, sempre com omitted; o corte é avisado
    ("error.rs", 4),
    // lê 1 byte além de INPUT_MAX_BYTES para recusar a entrada grande demais; sentinela de recusa, não corte
    ("input.rs", 1),
    // lotes de BATCH_SIZE; nada é descartado, o resto vai no lote seguinte
    ("load.rs", 1),
    // skip(1) em ancestors() pula a própria pasta ao achar a mais próxima que existe; não corta dado
    ("spec.rs", 1),
    // recusa da remoção de worktree suja mostra até STATUS_LINES (20) linhas do git status --porcelain; o resto fica na saída do git;
    // skip(1) pula a worktree principal da lista do git ao achar a do branch e a do branch de entrega; não corta dado
    ("tidy.rs", 3),
];
const PARENT_PID_CALL: &str = "std::os::unix::process::parent_id()";
const UNIT_TEST_FILE: &str = "tests.rs";
const UNIT_TEST_SUPPORT_DIR: &str = "test_support";
const CARGO_BIN_EXE: &str = "CARGO_BIN_EXE";
/// O unitário que abre um FIFO numa thread e espera o resultado com `recv_timeout`.
const UNIT_DEADLINE_SOURCE: &str = "ports/files/tests.rs";
/// Caminhos e identificadores que um unitário não usa: processo, espera por relógio e a fachada.
/// Casam por identificador inteiro (`App` não acusa `AppError`, `Command` solto não acusa o enum da CLI).
const UNIT_FORBIDDEN_WHOLE: &[&str] = &[
    "process::Command",
    "thread::sleep",
    "recv_timeout",
    "wait_timeout",
    "wait_timeout_while",
    "wait_timeout_ms",
    "park_timeout",
    "park_timeout_ms",
    "Hexlog::open",
    "Omhl",
    "App",
];
/// Chamada que termina em `(` e prefixo de variável de ambiente: não exigem fim de identificador.
const UNIT_FORBIDDEN_PREFIX: &[&str] = &["Command::new(", CARGO_BIN_EXE];
const TESTS_LAYOUT: &[&str] = &["integration", "e2e", "support", "fixtures"];

fn src_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// Entradas de `tests_dir` que não são uma das pastas de `TESTS_LAYOUT`.
fn layout_findings(tests_dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(tests_dir) else {
        return Vec::new();
    };
    let mut found: Vec<String> = entries
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| !TESTS_LAYOUT.contains(&name.as_str()))
        .collect();
    found.sort();
    found
}

fn read(path: &Path) -> String {
    fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

/// Todo `.rs` de `dir`, inclusive os `tests.rs` e o `test_support/` ao lado da fonte.
fn all_rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    collect_rust_files(dir, &mut files);
    files.sort();
    files
}

fn is_unit_test_source(dir: &Path, path: &Path) -> bool {
    let relative = path.strip_prefix(dir).unwrap_or(path);
    relative
        .file_name()
        .is_some_and(|name| name == UNIT_TEST_FILE)
        || relative
            .components()
            .any(|part| part.as_os_str() == UNIT_TEST_SUPPORT_DIR)
}

/// Fontes de produção de `dir`: os `.rs` sem os `tests.rs` ao lado da fonte e sem o `test_support/`.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    all_rust_files(dir)
        .into_iter()
        .filter(|path| !is_unit_test_source(dir, path))
        .collect()
}

/// Os `tests.rs` e o `test_support/` de `dir`: o que `rust_files` descarta.
fn unit_test_sources(dir: &Path) -> Vec<PathBuf> {
    all_rust_files(dir)
        .into_iter()
        .filter(|path| is_unit_test_source(dir, path))
        .collect()
}

fn collect_rust_files(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rust_files(&path, files);
        } else if path.extension().is_some_and(|found| found == "rs") {
            files.push(path);
        }
    }
}

// ------------------------------------------------------------ léxico mínimo

/// Código sem comentários e com o miolo das strings e dos chars esvaziado, mais o texto de cada
/// literal de string.
struct Lexed {
    code: String,
    literals: Vec<String>,
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn lex(source: &str) -> Result<Lexed, String> {
    let chars: Vec<char> = source.chars().collect();
    let mut code = String::new();
    let mut literals = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            i = skip_block_comment(&chars, i)?;
            code.push(' ');
        } else if let Some((prefix, hashes)) = raw_string_start(&chars, i) {
            let (text, end) = read_raw_string(&chars, i + prefix, hashes)?;
            literals.push(text);
            code.push_str("\"\"");
            i = end;
        } else if c == '"' || (c == 'b' && next == Some('"') && !prev_is_ident(&chars, i)) {
            let start = if c == 'b' { i + 2 } else { i + 1 };
            let (text, end) = read_string(&chars, start)?;
            literals.push(text);
            code.push_str("\"\"");
            i = end;
        } else if c == '\'' {
            i = skip_char_or_lifetime(&chars, i, &mut code);
        } else {
            code.push(c);
            i += 1;
        }
    }

    Ok(Lexed { code, literals })
}

fn prev_is_ident(chars: &[char], i: usize) -> bool {
    i > 0 && is_ident(chars[i - 1])
}

fn skip_block_comment(chars: &[char], start: usize) -> Result<usize, String> {
    let mut depth = 0;
    let mut i = start;
    while i < chars.len() {
        if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
            depth += 1;
            i += 2;
        } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return Ok(i);
            }
        } else {
            i += 1;
        }
    }

    Err("unterminated block comment".to_owned())
}

/// `r"`, `r#"`, `br"`...: devolve o tamanho do prefixo até a primeira aspa e o número de `#`.
fn raw_string_start(chars: &[char], i: usize) -> Option<(usize, usize)> {
    if prev_is_ident(chars, i) {
        return None;
    }
    let mut j = i;
    if chars.get(j) == Some(&'b') {
        j += 1;
    }
    if chars.get(j) != Some(&'r') {
        return None;
    }
    j += 1;
    let mut hashes = 0;
    while chars.get(j) == Some(&'#') {
        hashes += 1;
        j += 1;
    }

    (chars.get(j) == Some(&'"')).then_some((j + 1 - i, hashes))
}

fn read_raw_string(chars: &[char], start: usize, hashes: usize) -> Result<(String, usize), String> {
    let mut i = start;
    while i < chars.len() {
        let closes =
            chars[i] == '"' && (1..=hashes).all(|offset| chars.get(i + offset) == Some(&'#'));
        if closes {
            return Ok((chars[start..i].iter().collect(), i + 1 + hashes));
        }
        i += 1;
    }

    Err("unterminated raw string".to_owned())
}

fn read_string(chars: &[char], start: usize) -> Result<(String, usize), String> {
    let mut text = String::new();
    let mut i = start;
    while i < chars.len() {
        match chars[i] {
            '"' => return Ok((text, i + 1)),
            '\\' => {
                if let Some(&escaped) = chars.get(i + 1) {
                    text.push(escaped);
                }
                i += 2;
            }
            other => {
                text.push(other);
                i += 1;
            }
        }
    }

    Err("unterminated string".to_owned())
}

/// `'x'` e `'\n'` são chars (esvaziados); `'a` sem fechamento é lifetime (mantido).
fn skip_char_or_lifetime(chars: &[char], start: usize, code: &mut String) -> usize {
    let escaped = chars.get(start + 1) == Some(&'\\');
    let close = if escaped { start + 3 } else { start + 2 };
    if chars.get(close) == Some(&'\'') {
        code.push_str("''");
        return close + 1;
    }
    code.push('\'');

    start + 1
}

// -------------------------------------------------------------- varredores

/// Número de referências `crate::<módulo>`, inclusive dentro de `crate::{ ... }`.
fn module_refs(source: &str, modules: &[&str]) -> Result<usize, String> {
    let code = tighten(&lex(source)?.code);
    let mut count = 0;
    for module in modules {
        count += occurrences(&code, &format!("crate::{module}"), true);
    }
    count += grouped_refs(&code, "crate::", modules);

    Ok(count)
}

/// Tira o espaço em volta de `::`, `{`, `}` e `,` para `crate :: gate` valer como `crate::gate`.
fn tighten(code: &str) -> String {
    let mut text = code.split_whitespace().collect::<Vec<_>>().join(" ");
    for token in ["::", "{", "}", ","] {
        text = text.replace(&format!(" {token}"), token);
        text = text.replace(&format!("{token} "), token);
    }

    text
}

/// Itens de topo de cada `<prefix>{...}` que começam por um dos módulos.
fn grouped_refs(code: &str, prefix: &str, modules: &[&str]) -> usize {
    let opener = format!("{prefix}{{");
    let mut count = 0;
    let mut rest = code;
    while let Some(at) = rest.find(&opener) {
        let group = &rest[at + opener.len()..];
        count += group_items(group)
            .iter()
            .filter(|item| starts_with_module(item, modules))
            .count();
        rest = group;
    }

    count
}

/// Itens de topo de um grupo, lido a partir do texto logo depois da chave de abertura.
fn group_items(group: &str) -> Vec<&str> {
    let mut items = Vec::new();
    let mut depth = 0;
    let mut item_start = 0;
    for (index, c) in group.char_indices() {
        match c {
            '{' => depth += 1,
            '}' if depth == 0 => {
                items.push(&group[item_start..index]);
                break;
            }
            '}' => depth -= 1,
            ',' if depth == 0 => {
                items.push(&group[item_start..index]);
                item_start = index + 1;
            }
            _ => {}
        }
    }

    items
}

fn starts_with_module(item: &str, modules: &[&str]) -> bool {
    modules.iter().any(|module| {
        item.strip_prefix(module)
            .is_some_and(|after| after.chars().next().is_none_or(|c| !is_ident(c)))
    })
}

/// Número de ocorrências de um caminho (`omhl::`, `hexlog::`...) no código, fora de comentário e
/// de string, sem identificador colado antes.
fn path_refs(source: &str, paths: &[&str]) -> Result<usize, String> {
    let code = lex(source)?.code;

    Ok(paths
        .iter()
        .map(|path| occurrences(&code, path, false))
        .sum())
}

/// `ident_after`: exige que o que vem depois da ocorrência não continue um identificador.
fn occurrences(code: &str, needle: &str, ident_after: bool) -> usize {
    code.match_indices(needle)
        .filter(|(at, _)| {
            let before = code[..*at].chars().next_back();
            let after = code[at + needle.len()..].chars().next();
            before.is_none_or(|c| !is_ident(c)) && !(ident_after && after.is_some_and(is_ident))
        })
        .count()
}

/// Número de literais de string cujo conteúdo é exatamente um dos nomes.
fn literal_refs(source: &str, banned: &[&str]) -> Result<usize, String> {
    Ok(lex(source)?
        .literals
        .iter()
        .filter(|text| banned.contains(&text.as_str()))
        .count())
}

/// Número de literais de string que começam por um dos prefixos da gramática da spec.
fn spec_grammar_refs(source: &str) -> Result<usize, String> {
    Ok(lex(source)?
        .literals
        .iter()
        .filter(|text| {
            SPEC_GRAMMAR_LITERALS
                .iter()
                .any(|prefix| text.starts_with(prefix))
        })
        .count())
}

/// Número de literais de string que trazem um glifo de estado ou o `Next:` do fecho.
fn output_vocab_refs(source: &str) -> Result<usize, String> {
    Ok(lex(source)?
        .literals
        .iter()
        .filter(|text| {
            OUTPUT_VOCAB_LITERALS
                .iter()
                .any(|needle| text.contains(needle))
        })
        .count())
}

/// Cortes numéricos (`.min(`, `.max(`, `.clamp(`, `.take(`, `saturating_`) fora de comentário e de string.
fn numeric_cut_refs(source: &str) -> Result<usize, String> {
    let code = tighten(&lex(source)?.code);

    Ok(NUMERIC_CUT_NEEDLES
        .iter()
        .map(|needle| code.matches(needle).count())
        .sum())
}

/// Arquivos de `dir` cuja contagem de cortes numéricos difere da lista fechada.
fn numeric_cut_mismatches(dir: &Path, allowed: &[(&str, usize)]) -> Vec<String> {
    let mut failures = Vec::new();
    for file in rust_files(dir) {
        let relative = file
            .strip_prefix(dir)
            .unwrap_or(&file)
            .to_string_lossy()
            .into_owned();
        let found = match numeric_cut_refs(&read(&file)) {
            Ok(found) => found,
            Err(error) => {
                failures.push(format!("{relative}: {error}"));
                continue;
            }
        };
        let expected = allowed
            .iter()
            .find(|(name, _)| *name == relative)
            .map_or(0, |(_, count)| *count);
        if found > expected {
            failures.push(format!(
                "{relative}: {found} numeric cut(s), the closed list allows {expected}; refuse the option or report the cut, or record the kept case in a one-line comment beside its entry of NUMERIC_CUTS_IN_APP, before raising the list"
            ));
        } else if found < expected {
            failures.push(format!(
                "{relative}: {found} numeric cut(s), the closed list expects {expected}; lower the list"
            ));
        }
    }

    failures
}

// ------------------------------------------------------ prova dos dois lados

fn scan_dir(dir: &Path, count: impl Fn(&str) -> Result<usize, String>) -> Vec<String> {
    let files = rust_files(dir);
    let mut failures = Vec::new();
    if files.is_empty() {
        failures.push(format!("no Rust sources under {}", dir.display()));
    }
    for file in files {
        match count(&read(&file)) {
            Ok(0) => {}
            Ok(found) => failures.push(format!(
                "{}: {found} forbidden reference(s)",
                file.display()
            )),
            Err(error) => failures.push(format!("{}: {error}", file.display())),
        }
    }

    failures
}

fn scan_paths(paths: &[PathBuf], count: impl Fn(&str) -> Result<usize, String>) -> Vec<String> {
    let mut failures = Vec::new();
    for path in paths {
        if path.is_dir() {
            failures.extend(scan_dir(path, &count));
        } else if path.is_file() {
            match count(&read(path)) {
                Ok(0) => {}
                Ok(found) => failures.push(format!(
                    "{}: {found} forbidden reference(s)",
                    path.display()
                )),
                Err(error) => failures.push(format!("{}: {error}", path.display())),
            }
        } else {
            failures.push(format!("missing source path {}", path.display()));
        }
    }

    failures
}

/// Termos da porta removida em qualquer parte do fonte, comentário e string inclusos, sem diferenciar maiúsculas.
fn removed_port_refs(source: &str) -> Result<usize, String> {
    let lowered = source.to_lowercase();

    Ok(REMOVED_PORT_TERMS
        .iter()
        .map(|term| lowered.matches(term).count())
        .sum())
}

/// Referências a `hexlog` fora de comentário e de string: o caminho `hexlog::` e as formas de
/// importar a crate inteira (`use hexlog`, `extern crate hexlog`).
fn hexlog_refs(source: &str) -> Result<usize, String> {
    let code = tighten(&lex(source)?.code);
    let imports: usize = HEXLOG_IMPORTS
        .iter()
        .map(|import| occurrences(&code, import, true))
        .sum();

    Ok(path_refs(source, HEXLOG_PATHS)? + imports)
}

/// Referências a um módulo `adapters` por qualquer caminho de camada interna.
fn adapters_refs(source: &str) -> Result<usize, String> {
    let code = tighten(&lex(source)?.code);

    Ok(module_refs(source, &["adapters"])?
        + occurrences(&code, "omhl::adapters", true)
        + path_refs(source, &["adapters::"])?)
}

/// Escritas no `hexlog` sem sessão. O parêntese é parte do padrão: sem ele, `Hexlog::append` casaria com `Hexlog::append_with_session`.
fn unlabeled_append_refs(source: &str) -> Result<usize, String> {
    // O rustfmt pode levar o `.append(` para a linha de baixo.
    let code = lex(source)?
        .code
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" .", ".");

    Ok(occurrences(&code, "Hexlog::append(", false) + occurrences(&code, "hexlog.append(", false))
}

/// Escritas no `hexlog` com sessão.
fn labeled_append_refs(source: &str) -> Result<usize, String> {
    Ok(occurrences(
        &lex(source)?.code,
        "append_with_session(",
        false,
    ))
}

/// Chamadas a `scan_records`, a leitura que devolve a sessão de cada registro.
fn scan_records_refs(source: &str) -> Result<usize, String> {
    let code = lex(source)?.code;
    Ok(code.matches(".scan_records(").count() + code.matches("::scan_records(").count())
}

/// Macros que escrevem direto no stdout do processo, com ou sem espaço antes do `!`.
fn stdout_macro_refs(source: &str) -> Result<usize, String> {
    let mut code = lex(source)?.code;
    for open in ["(", "[", "{"] {
        code = code.replace(&format!(" !{open}"), &format!("!{open}"));
    }

    Ok(STDOUT_MACROS
        .iter()
        .map(|name| occurrences(&code, name, false))
        .sum())
}

/// Pacotes proibidos em um `Cargo.lock`, lidos como dado: só as linhas `name = "..."`.
fn forbidden_lock_packages(lock: &str) -> Result<usize, String> {
    Ok(lock
        .lines()
        .filter_map(|line| line.trim_end().strip_prefix("name = \"")?.strip_suffix('"'))
        .filter(|name| {
            FORBIDDEN_PACKAGES.contains(name) || name.starts_with(FORBIDDEN_PACKAGE_PREFIX)
        })
        .count())
}

fn assert_no_failures(failures: &[String]) {
    assert!(failures.is_empty(), "\n{}\n", failures.join("\n"));
}

// ------------------------------------------------------------------- testes

#[test]
fn it_should_write_to_the_hexlog_only_with_a_session_and_only_from_the_two_facade_write_points() {
    let mut failures = prove_both_sides(
        unlabeled_append_refs,
        &[
            "fn f(h: &mut Hexlog) { Hexlog::append(h, &req); }",
            "fn f(&mut self) { self.hexlog.append(req) }",
            "fn f(&mut self) { self.hexlog\n        .append(req) }",
        ],
        &[
            "fn f(&mut self) { self.hexlog.append_with_session(req, &session) }",
            "fn f(&mut self) { self.omhl.append(req) }",
            "// self.hexlog.append(req)",
            "fn f(file: OpenOptions) { file.append(true); }",
        ],
    );
    failures.extend(prove_both_sides(
        labeled_append_refs,
        &["fn f(&mut self) { self.hexlog.append_with_session(req, &s) }"],
        &["// self.hexlog.append_with_session(req, &s)"],
    ));
    let src = src_dir();
    let files = all_rust_files(&src);
    failures.extend(scan_paths(&files, unlabeled_append_refs));
    let mut labeled_calls: Vec<(String, usize)> = Vec::new();
    for file in &files {
        match labeled_append_refs(&read(file)) {
            Ok(0) => {}
            Ok(found) => labeled_calls.push((
                file.strip_prefix(&src)
                    .unwrap_or(file)
                    .to_string_lossy()
                    .into_owned(),
                found,
            )),
            Err(error) => failures.push(format!("{}: {error}", file.display())),
        }
    }

    assert_no_failures(&failures);
    assert_eq!(labeled_calls, [("facade.rs".to_owned(), 2)]);
}

#[test]
fn it_should_read_the_sessions_only_from_report_sessions_through_the_facade() {
    let mut failures = prove_both_sides(
        scan_records_refs,
        &[
            "fn f(&mut self) { self.omhl.scan_records(&t, |r| v.push(r))?; }",
            "fn f(&mut self) { self.omhl\n        .scan_records(&t, |r| v.push(r))?; }",
            "fn f(o: &mut Omhl) { Omhl::scan_records(o, &t, |r| v.push(r))?; }",
        ],
        &[
            "pub fn scan_records(&mut self, t: &TenantId) {}",
            "// self.omhl.scan_records(&t, |r| v.push(r))",
            "fn f(o: &mut Omhl) { Omhl::scan_records_page(o, &t)?; }",
        ],
    );
    let mut callers: Vec<(String, usize)> = Vec::new();
    for file in all_rust_files(&src_dir()) {
        match scan_records_refs(&read(&file)) {
            Ok(0) => {}
            Ok(found) => callers.push((relative_to_src(&file), found)),
            Err(error) => failures.push(format!("{}: {error}", file.display())),
        }
    }
    callers.sort();

    assert_no_failures(&failures);
    assert_eq!(
        callers,
        [
            ("app/report_sessions.rs".to_owned(), 1),
            ("facade.rs".to_owned(), 1)
        ]
    );
}

#[test]
fn it_should_keep_main_free_of_domain_logic_and_hexlog_paths() {
    let count = |source: &str| path_refs(source, &["hexlog::"]);
    let main = read(&src_dir().join("main.rs"));
    let mut failures = prove_both_sides(
        count,
        &[
            "use hexlog::Hexlog;",
            "fn main() { let c = hexlog::Config::default(); }",
        ],
        &[
            "// hexlog::Hexlog is only mentioned here",
            "fn main() { println!(\"hexlog::\"); }",
            "use my_hexlog::Thing;",
        ],
    );

    match count(&main) {
        Ok(0) => {}
        Ok(found) => failures.push(format!("src/main.rs: {found} `hexlog::` reference(s)")),
        Err(error) => failures.push(format!("src/main.rs: {error}")),
    }
    let lines = main.lines().count();
    if lines > MAIN_LINES_MAX {
        failures.push(format!(
            "src/main.rs has {lines} lines, above {MAIN_LINES_MAX}"
        ));
    }

    assert_no_failures(&failures);
}

#[test]
fn it_should_have_a_source_for_every_module_the_forbidden_lists_name() {
    let dir = src_dir();
    let missing: Vec<String> = NATIVE_FORBIDDEN_MODULES
        .iter()
        .chain(GATE_FORBIDDEN_MODULES)
        .filter(|module| {
            !dir.join(format!("{module}.rs")).is_file()
                && !dir.join(module).join("mod.rs").is_file()
        })
        .map(|module| format!("no source file for module {module}"))
        .collect();

    assert_no_failures(&missing);
}

#[test]
fn it_should_keep_the_native_sources_free_of_gate_facade_guard_and_delivery_gate_imports() {
    let count = |source: &str| {
        Ok(module_refs(source, NATIVE_FORBIDDEN_MODULES)?
            + path_refs(source, NATIVE_FORBIDDEN_PATHS)?)
    };
    let mut failures = prove_both_sides(
        count,
        &[
            "use crate::gate::Question;",
            "use crate::facade::Omhl;",
            "use crate::guard::attestation_id;",
            "let name = crate::delivery_gate::GATE_NAME;",
            "use crate::{error::OmhlError, facade::Omhl};",
            "use crate::{error::OmhlError, gate::{GateReport, Question}};",
            "use omhl::facade::Omhl;",
        ],
        &[
            "use crate::error::OmhlError;",
            "use crate::{error::OmhlError, probe::SnapshotProbe};",
            "// use crate::gate::Question;",
            "/* crate::facade::Omhl */ fn f() {}",
            "const PATH: &str = \"crate::guard::attestation_id\";",
            "use crate::gate_helpers::Thing;",
        ],
    );

    failures.extend(scan_dir(&src_dir().join("native"), count));

    assert_no_failures(&failures);
}

#[test]
fn it_should_keep_the_gate_sources_free_of_domain_names_and_native_imports() {
    let count = |source: &str| {
        Ok(module_refs(source, GATE_FORBIDDEN_MODULES)?
            + literal_refs(source, GATE_FORBIDDEN_LITERALS)?)
    };
    let mut failures = prove_both_sides(
        count,
        &[
            "use crate::native::NativeBase;",
            "use crate::graphs::catalog;",
            "use crate::delivery_gate::GATE_NAME;",
            "use crate::{error::OmhlError, native::NativeCheck};",
            "let kind = \"check\";",
            "let kind = \"work-item\";",
            "let kind = \"work_item\";",
            "let kind = r#\"attestation\"#;",
        ],
        &[
            "use crate::error::OmhlError;",
            "// use crate::native::NativeBase;",
            "// the \"check\" type is not named here",
            "let text = \"a check passed\";",
            "let label = \"occurred\";",
            "use crate::native_like::Thing;",
        ],
    );

    failures.extend(scan_dir(&src_dir().join("gate"), count));

    assert_no_failures(&failures);
}

#[test]
fn it_should_keep_adapters_free_of_hexlog_imports() {
    let mut failures = prove_both_sides(
        hexlog_refs,
        &[
            "use hexlog::Hexlog;",
            "use ::hexlog::Hexlog;",
            "use hexlog;",
            "use hexlog as store;",
            "extern crate hexlog;",
            "fn f() { let c = hexlog::Config::default(); }",
        ],
        &[
            "// use hexlog::Hexlog;",
            "const PATH: &str = \"hexlog::Hexlog\";",
            "use my_hexlog::Thing;",
            "use hexlogger::Thing;",
            "use crate::app::App;",
        ],
    );

    failures.extend(scan_dir(&src_dir().join("adapters"), hexlog_refs));

    assert_no_failures(&failures);
}

#[test]
fn it_should_not_import_adapters_from_the_inner_layers() {
    let mut failures = prove_both_sides(
        adapters_refs,
        &[
            "use crate::adapters::cli;",
            "use crate::adapters;",
            "use crate::{app::App, adapters::cli};",
            "use omhl::adapters::cli::run;",
        ],
        &[
            "// use crate::adapters::cli;",
            "const PATH: &str = \"crate::adapters::cli\";",
            "use crate::app::App;",
            "use crate::my_adapters::Thing;",
            "use crate::adapters_like::Thing;",
        ],
    );
    let inner = [
        src_dir().join("app"),
        src_dir().join("render.rs"),
        src_dir().join("project"),
        src_dir().join("ports"),
    ];

    failures.extend(scan_paths(&inner, adapters_refs));

    assert_no_failures(&failures);
}

#[test]
fn it_should_keep_stdout_writes_out_of_every_source_file() {
    let mut failures = prove_both_sides(
        stdout_macro_refs,
        &[
            "fn f() { println!(\"x\"); }",
            "fn f() { print!(\"x\"); }",
            "fn f() { dbg!(value); }",
            "fn f() { std::println!(\"x\"); }",
            "fn f() { println !(\"x\"); }",
        ],
        &[
            "fn f() { eprintln!(\"x\"); }",
            "fn f() { eprint!(\"x\"); }",
            "fn f() { writeln!(out, \"x\").ok(); }",
            "// println!(\"x\")",
            "const TEXT: &str = \"println!(x)\";",
            "fn f() { my_println!(\"x\"); }",
        ],
    );

    failures.extend(scan_dir(&src_dir(), stdout_macro_refs));

    assert_no_failures(&failures);
}

#[test]
fn it_should_keep_forbidden_crates_out_of_the_lockfile() {
    let lock = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
    let mut failures = prove_both_sides(
        forbidden_lock_packages,
        &[
            "[[package]]\nname = \"tokio\"\nversion = \"1.0.0\"\n",
            "name = \"hyper\"",
            "name = \"reqwest\"",
            "name = \"ureq\"",
            "name = \"git2\"",
            "name = \"async-std\"",
            "name = \"serde_yaml\"",
            "name = \"gix\"",
            "name = \"gix-hash\"",
        ],
        &[
            "name = \"hexlog\"",
            "name = \"serde\"",
            "version = \"tokio\"",
            "dependencies = [\n \"serde\",\n]",
        ],
    );

    match fs::read_to_string(&lock) {
        Ok(text) => match forbidden_lock_packages(&text) {
            Ok(0) => {}
            Ok(found) => failures.push(format!("Cargo.lock: {found} forbidden package(s)")),
            Err(error) => failures.push(format!("Cargo.lock: {error}")),
        },
        Err(error) => failures.push(format!("cannot read {}: {error}", lock.display())),
    }

    assert_no_failures(&failures);
}

// ------------------------------------------------- travas do passo 6

/// Referências a `adapters`, `app` ou `facade` por `crate::`, `super::` ou caminho solto.
fn pure_layer_refs(source: &str) -> Result<usize, String> {
    let code = tighten(&lex(source)?.code);
    let super_refs: usize = PURE_LAYER_FORBIDDEN_MODULES
        .iter()
        .map(|module| occurrences(&code, &format!("super::{module}"), true))
        .sum();

    Ok(module_refs(source, PURE_LAYER_FORBIDDEN_MODULES)?
        + path_refs(source, PURE_LAYER_FORBIDDEN_PATHS)?
        + super_refs)
}

/// Menções ao crate `tempfile` fora de comentário e de string.
fn tempfile_refs(source: &str) -> Result<usize, String> {
    Ok(occurrences(&lex(source)?.code, "tempfile", true))
}

/// Tipos atômicos (`AtomicU64`, `AtomicBool`...) e caminhos do módulo `atomic`.
fn atomic_refs(source: &str) -> Result<usize, String> {
    let code = tighten(&lex(source)?.code);
    let types = code
        .match_indices("Atomic")
        .filter(|(at, _)| {
            let before = code[..*at].chars().next_back();
            let after = code[at + "Atomic".len()..].chars().next();
            before.is_none_or(|c| !is_ident(c)) && after.is_some_and(|c| c.is_ascii_uppercase())
        })
        .count();
    let paths: usize = ATOMIC_PATHS
        .iter()
        .map(|path| occurrences(&code, path, false))
        .sum();

    Ok(types + paths)
}

/// Falhas de um `Cargo.toml` lido como dado: `[dependencies]` mais toda `[target.*.dependencies]`
/// precisam ter exatamente os pacotes esperados (`tempfile` só em dev-dependencies não conta).
fn dependency_failures(manifest: &str) -> Vec<String> {
    let table: toml::Table = match toml::from_str(manifest) {
        Ok(table) => table,
        Err(error) => return vec![format!("manifest is not valid TOML: {error}")],
    };
    let Some(dependencies) = table.get("dependencies").and_then(toml::Value::as_table) else {
        return vec!["manifest has no [dependencies] table".to_owned()];
    };
    let target_dependencies = table
        .get("target")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flat_map(toml::Table::values)
        .filter_map(|target| target.get("dependencies").and_then(toml::Value::as_table));
    let found: Vec<&str> = std::iter::once(dependencies)
        .chain(target_dependencies)
        .flat_map(|dependencies| dependencies.keys().map(String::as_str))
        .collect();
    let mut failures = Vec::new();
    for name in &found {
        if !EXPECTED_DEPENDENCIES.contains(name) {
            failures.push(format!("unexpected dependency: {name}"));
        }
    }
    for name in EXPECTED_DEPENDENCIES {
        if !found.contains(name) {
            failures.push(format!("missing dependency: {name}"));
        }
    }

    failures
}

/// `[dependencies].sha2` de um manifesto: texto da versão (string ou campo `version` da tabela inline).
fn sha2_declared_version(manifest: &str) -> Result<Option<String>, ()> {
    let table: toml::Table = toml::from_str(manifest).map_err(|_| ())?;
    let declared = table
        .get("dependencies")
        .and_then(toml::Value::as_table)
        .and_then(|dependencies| dependencies.get("sha2"));
    let version = match declared {
        Some(toml::Value::String(version)) => Some(version.clone()),
        Some(toml::Value::Table(inline)) => inline
            .get("version")
            .and_then(toml::Value::as_str)
            .map(str::to_owned),
        _ => None,
    };

    Ok(version)
}

/// Falhas do pino do `sha2`: o `omhl` e o motor declaram a mesma versão em `[dependencies]`.
fn sha2_pin_failures(omhl_manifest: &str, hexlog_manifest: &str) -> Vec<String> {
    let mut failures = Vec::new();
    let mut versions = Vec::new();
    for (name, manifest) in [("omhl", omhl_manifest), ("hexlog", hexlog_manifest)] {
        match sha2_declared_version(manifest) {
            Err(()) => failures.push(format!("manifest is not valid TOML: {name}")),
            Ok(None) => failures.push(format!("sha2 missing in manifest: {name}")),
            Ok(Some(version)) => versions.push(version),
        }
    }
    if let [omhl, hexlog] = versions.as_slice()
        && omhl != hexlog
    {
        failures.push(format!(
            "sha2 version differs: omhl {omhl}, hexlog {hexlog}"
        ));
    }

    failures
}

fn relative_to_src(file: &Path) -> String {
    file.strip_prefix(src_dir())
        .unwrap_or(file)
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

const EXACT_MANIFEST: &str = r#"[package]
name = "omhl"

[dependencies]
clap = "1"
hexlog = { path = "../hexlog" }
nix = { version = "=0.31.3", default-features = false, features = ["signal", "process"] }
regex = "=1.13.1"
serde = "1"
serde-saphyr = "=2.1.1"
serde_json = "1"
sha2 = "=0.11.1"
tempfile = "3"
toml = "1"
uuid = "1"
"#;

#[test]
fn it_should_not_import_adapters_app_or_facade_in_extensions_and_projection() {
    let mut failures = prove_both_sides(
        pure_layer_refs,
        &[
            "use crate::adapters::cli::Cli;",
            "use crate::app::engine::Engine;",
            "use crate::facade::Omhl;",
            "use crate::{error::OmhlError, app::Action};",
            "use super::app::Runtime;",
            "let run = omhl::adapters::hook::run;",
        ],
        &[
            "use crate::error::OmhlError;",
            "use crate::project::layout::OMHL_DIR;",
            "// use crate::app::engine::Engine;",
            "const PATH: &str = \"crate::facade::Omhl\";",
            "use crate::application::Thing;",
            "use my_app::Thing;",
        ],
    );

    for dir in PURE_LAYER_DIRS {
        failures.extend(scan_dir(&src_dir().join(dir), pure_layer_refs));
    }

    assert_no_failures(&failures);
}

#[test]
fn it_should_use_tempfile_only_in_projection_write() {
    let mut failures = prove_both_sides(
        tempfile_refs,
        &[
            "use tempfile::NamedTempFile;",
            "let file = tempfile::tempfile();",
            "use tempfile::{Builder, TempDir};",
        ],
        &[
            "// tempfile is used elsewhere",
            "const NAME: &str = \"tempfile\";",
            "use my_tempfile::Thing;",
            "fn tempfile_name() {}",
        ],
    );
    let files = rust_files(&src_dir());
    if files.is_empty() {
        failures.push(format!("no Rust sources under {}", src_dir().display()));
    }

    for file in &files {
        let name = relative_to_src(file);
        if name == TEMPFILE_ALLOWED_FILE {
            continue;
        }
        match tempfile_refs(&read(file)) {
            Ok(0) => {}
            Ok(found) => failures.push(format!(
                "{name}: {found} `tempfile` reference(s) outside {TEMPFILE_ALLOWED_FILE}"
            )),
            Err(error) => failures.push(format!("{name}: {error}")),
        }
    }

    assert_no_failures(&failures);
}

/// Número de declarações `const NOME: &str = "<valor>";` cujo valor é um dos `banned`.
fn const_declarations_of(source: &str, banned: &[&str]) -> Result<usize, String> {
    let lexed = lex(source)?;
    let mut next_literal = 0;
    let mut found = 0;
    for statement in lexed.code.split(';') {
        // o léxico troca cada literal por `""`, na ordem de `literals`
        let literals_here = statement.matches("\"\"").count();
        let literals = &lexed.literals[next_literal..next_literal + literals_here];
        next_literal += literals_here;
        let words: Vec<&str> = statement.split_whitespace().collect();
        let Some(at) = words.iter().position(|word| *word == "const") else {
            continue;
        };
        let is_str_const = words[at..].join(" ").ends_with(": &str = \"\"");
        let banned_value = literals
            .last()
            .is_some_and(|value| banned.contains(&value.as_str()));
        if is_str_const && banned_value {
            found += 1;
        }
    }

    Ok(found)
}

#[test]
fn it_should_declare_the_attestation_after_and_work_item_consts_only_in_graphs() {
    let count = |source: &str| const_declarations_of(source, GRAPHS_CONST_VALUES);
    let mut failures = prove_both_sides(
        count,
        &[
            "const ATTESTATION: &str = \"attestation\";",
            "pub const AFTER: &str = \"after\";",
            "pub(crate) const WORK_ITEM_TYPE: &str =\n    \"work-item\";",
            "fn f() {}\nconst ATTESTATION: &str = \"attestation\";",
        ],
        &[
            "const OTHER: &str = \"checks\";",
            "// const ATTESTATION: &str = \"attestation\";",
            "let kind = \"work-item\";",
            "const TYPES: [&str; 2] = [\"work-item\", \"pull-request\"];",
        ],
    );
    for file in rust_files(&src_dir()) {
        let name = relative_to_src(&file);
        if name.starts_with(&format!("{GRAPHS_DIR}/")) {
            continue;
        }
        match count(&read(&file)) {
            Ok(0) => {}
            Ok(found) => failures.push(format!(
                "{name}: {found} `const` declaration(s) of a graphs value outside {GRAPHS_DIR}"
            )),
            Err(error) => failures.push(format!("{name}: {error}")),
        }
    }

    assert_no_failures(&failures);
}

#[test]
fn it_should_declare_exactly_the_expected_direct_dependencies() {
    let with_extra = EXACT_MANIFEST.replace("uuid = \"1\"\n", "uuid = \"1\"\ntokio = \"1\"\n");
    let tempfile_only_in_dev = EXACT_MANIFEST.replace("tempfile = \"3\"\n", "")
        + "\n[dev-dependencies]\ntempfile = \"3\"\n";
    let mut failures = Vec::new();
    if !dependency_failures(EXACT_MANIFEST).is_empty() {
        failures.push("embedded exact manifest was flagged".to_owned());
    }
    if dependency_failures(&with_extra).is_empty() {
        failures.push("embedded manifest with an extra dependency was not flagged".to_owned());
    }
    if dependency_failures(&tempfile_only_in_dev).is_empty() {
        failures.push("embedded manifest with tempfile only in dev was not flagged".to_owned());
    }

    let manifest = read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"));
    failures.extend(dependency_failures(&manifest));

    assert_no_failures(&failures);
}

#[test]
fn it_should_not_use_atomics_anywhere_in_src() {
    let mut failures = prove_both_sides(
        atomic_refs,
        &[
            "use std::sync::atomic::AtomicU64;",
            "static COUNTER: AtomicBool = AtomicBool::new(false);",
            "use std::sync::atomic::Ordering;",
            "use core::sync::atomic;",
            "use std::sync::{atomic::Ordering, Arc};",
            "let n: AtomicUsize = make();",
        ],
        &[
            "// AtomicU64 is not used here",
            "const NAME: &str = \"AtomicBool\";",
            "fn atomically() {}",
            "struct Atomically;",
            "use crate::atomic_write::Thing;",
        ],
    );

    failures.extend(scan_dir(&src_dir(), atomic_refs));

    assert_no_failures(&failures);
}

// ------------------------------------------------- travas do passo 6: adaptador hook

const HOOK_SOURCE: &str = "adapters/hook.rs";
const MARKER_SEARCH: &str = "find_marker";

/// Chamadas ao `find_marker` fora de comentário e de string.
fn marker_search_refs(source: &str) -> Result<usize, String> {
    Ok(occurrences(&lex(source)?.code, MARKER_SEARCH, true))
}

#[test]
fn it_should_not_search_the_marker_twice_in_the_hook() {
    let mut failures = prove_both_sides(
        marker_search_refs,
        &[
            "let marker = find_marker(&cwd)?;",
            "let marker = project::marker::find_marker(&cwd)?;",
        ],
        &[
            "// find_marker is called by the runtime",
            "const NAME: &str = \"find_marker\";",
            "fn find_marker_twice() {}",
        ],
    );

    failures.extend(scan_paths(
        &[src_dir().join(HOOK_SOURCE)],
        marker_search_refs,
    ));

    assert_no_failures(&failures);
}

// ------------------------------------------------- travas dos gates mecânicos

/// Referências aos módulos por `crate::` (solto ou agrupado), por caminho solto e por `super::`.
fn forbidden_module_refs(source: &str, modules: &[&str]) -> Result<usize, String> {
    let code = tighten(&lex(source)?.code);
    let mut count = module_refs(source, modules)?;
    for module in modules {
        count += occurrences(&code, &format!("{module}::"), false)
            + occurrences(&code, &format!("super::{module}"), true);
    }

    Ok(count)
}

fn mechanical_refs(source: &str) -> Result<usize, String> {
    forbidden_module_refs(source, MECHANICAL_FORBIDDEN_MODULES)
}

/// `std::fs` solto, agrupado (`use std::{fs, ...}`) ou em caminho, mais cada método de IO de `Path` sem argumento.
fn std_fs_refs(source: &str) -> Result<usize, String> {
    let code = tighten(&lex(source)?.code);
    let methods: usize = WORKFLOW_FS_METHODS
        .iter()
        .map(|method| code.matches(&format!(".{method}()")).count())
        .sum();

    Ok(occurrences(&code, "std::fs", true) + grouped_refs(&code, "std::", &["fs"]) + methods)
}

fn workflow_refs(source: &str) -> Result<usize, String> {
    Ok(forbidden_module_refs(source, WORKFLOW_FORBIDDEN_MODULES)? + std_fs_refs(source)?)
}

fn ports_refs(source: &str) -> Result<usize, String> {
    forbidden_module_refs(source, PORTS_FORBIDDEN_MODULES)
}

fn service_refs(source: &str) -> Result<usize, String> {
    forbidden_module_refs(source, SERVICE_FORBIDDEN_MODULES)
}

/// Caminhos `nix::` e a importação da crate inteira (`use nix`).
fn nix_refs(source: &str) -> Result<usize, String> {
    let code = tighten(&lex(source)?.code);

    Ok(occurrences(&code, "nix::", false) + occurrences(&code, "use nix", true))
}

/// `Command`, `Child` e `Stdio` de `std::process`, soltos, agrupados ou pelo módulo importado.
fn process_spawn_refs(source: &str) -> Result<usize, String> {
    let code = tighten(&lex(source)?.code);
    let spawn_types = ["Command", "Child", "Stdio"];
    let module_imported = occurrences(&code, "use std::process;", false) > 0;
    let mut count = grouped_refs(&code, "std::process::", &spawn_types);
    for name in spawn_types {
        count += occurrences(&code, &format!("std::process::{name}"), true);
        if module_imported {
            count += occurrences(&code, &format!("process::{name}"), true);
        }
    }

    Ok(count)
}

fn thread_scope_refs(source: &str) -> Result<usize, String> {
    Ok(occurrences(
        &tighten(&lex(source)?.code),
        "thread::scope",
        true,
    ))
}

/// Um caminho é aceito quando começa por um prefixo de `ADAPTERS_ALLOWED` sem identificador colado.
fn adapters_allowed(path: &str) -> bool {
    ADAPTERS_ALLOWED.iter().any(|allowed| {
        path.strip_prefix(allowed).is_some_and(|after| {
            allowed.ends_with("::") || after.chars().next().is_none_or(|c| !is_ident(c))
        })
    })
}

/// Cada item de `crate::` (solto ou dentro de `crate::{...}`) fora de `ADAPTERS_ALLOWED`, mais
/// todo `super::super::`.
fn adapters_inner_refs(source: &str) -> Result<usize, String> {
    let code = tighten(&lex(source)?.code);
    let mut count = occurrences(&code, "super::super::", false);
    for (at, _) in code.match_indices("crate::") {
        if code[..at].chars().next_back().is_some_and(is_ident) {
            continue;
        }
        count += match code[at + "crate::".len()..].strip_prefix('{') {
            Some(group) => group_items(group)
                .iter()
                .filter(|item| !adapters_allowed(&format!("crate::{item}")))
                .count(),
            None => usize::from(!adapters_allowed(&code[at..])),
        };
    }

    Ok(count)
}

/// 1 se o primeiro comando do corpo de `fn main` (o primeiro trecho terminado em `;` na
/// profundidade 0) não lê o pid do pai, ou se não há `fn main`; 0 caso contrário.
fn parent_pid_not_first(source: &str) -> Result<usize, String> {
    let code = lex(source)?.code;
    let body = code
        .match_indices("fn main")
        .find(|(at, needle)| !code[at + needle.len()..].starts_with(is_ident))
        .and_then(|(at, _)| code[at..].find('{').map(|open| &code[at + open + 1..]));
    let Some(body) = body else {
        return Ok(1);
    };
    let mut depth = 0;
    for (index, c) in body.char_indices() {
        match c {
            '{' | '(' | '[' => depth += 1,
            '}' | ')' | ']' if depth == 0 => return Ok(1),
            '}' | ')' | ']' => depth -= 1,
            ';' if depth == 0 => {
                return Ok(usize::from(!body[..index].contains(PARENT_PID_CALL)));
            }
            _ => {}
        }
    }

    Ok(1)
}

#[test]
fn it_should_report_nix_as_missing_when_the_manifest_does_not_declare_it() {
    let without_nix = EXACT_MANIFEST
        .lines()
        .filter(|line| !line.starts_with("nix ="))
        .collect::<Vec<_>>()
        .join("\n");

    let failures = dependency_failures(&without_nix);

    assert_eq!(failures, ["missing dependency: nix"]);
}

#[test]
fn it_should_report_an_unexpected_dependency_declared_in_a_target_table() {
    let with_libc = format!(
        "{EXACT_MANIFEST}\n[target.x86_64-unknown-linux-gnu.dependencies]\nlibc = \"0.2\"\n"
    );

    let failures = dependency_failures(&with_libc);

    assert_eq!(failures, ["unexpected dependency: libc"]);
}

#[test]
fn it_should_pin_sha2_in_the_omhl_manifest_to_the_same_version_as_the_engine_manifest() {
    let pinned = "[dependencies]\nsha2 = \"=0.11.1\"\n";
    let older = "[dependencies]\nsha2 = \"=0.10.9\"\n";
    let without_sha2 = "[dependencies]\nserde = \"1\"\n";
    let omhl_manifest = read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"));
    let hexlog_manifest = read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../hexlog/Cargo.toml"));

    let same = sha2_pin_failures(pinned, pinned);
    let differing = sha2_pin_failures(older, pinned);
    let missing = sha2_pin_failures(without_sha2, pinned);
    let real = sha2_pin_failures(&omhl_manifest, &hexlog_manifest);

    assert_eq!(same, Vec::<String>::new());
    assert_eq!(
        differing,
        ["sha2 version differs: omhl =0.10.9, hexlog =0.11.1"]
    );
    assert_eq!(missing, ["sha2 missing in manifest: omhl"]);
    assert_eq!(real, Vec::<String>::new());
}

#[test]
fn it_should_keep_the_mechanical_module_free_of_adapters_app_facade_ports_runner_and_byproduct() {
    let mut failures = prove_both_sides(
        mechanical_refs,
        &[
            "use crate::app::App;",
            "use crate::adapters::cli::Cli;",
            "use crate::facade::Omhl;",
            "use crate::ports::git::GitProbe;",
            "use crate::runner::RunSpec;",
            "use crate::byproduct::ByproductHash;",
            "use crate::{project::Env, app::Action};",
        ],
        &[
            "use crate::project::Env;",
            "use super::spec::CheckSpec;",
            "// use crate::app::App;",
            "const P: &str = \"crate::runner::RunSpec\";",
            "use crate::application::Thing;",
        ],
    );

    failures.extend(scan_dir(&src_dir().join("mechanical"), mechanical_refs));

    assert_no_failures(&failures);
}

#[test]
fn it_should_keep_the_workflow_module_free_of_guard_render_extensions_and_std_fs() {
    let mut failures = prove_both_sides(
        workflow_refs,
        &[
            "use crate::ports::git::GitProbe;",
            "use crate::runner::RunSpec;",
            "use crate::byproduct::ByproductHash;",
            "use crate::{project::Env, ports::git::GitProbe};",
            "use super::ports::Anything;",
            "let probe = ports::git::GitProbe::new(dir);",
            "use crate::guard::attestation_id;",
            "use crate::render::sort_by_id;",
            "use crate::extensions::collect::extension_file_exists;",
            "use crate::{project::Env, guard::Guard};",
            "let id = guard::attestation_id(node);",
            "let text = render::sort_by_id(nodes);",
            "use std::fs;",
            "use std::{fs, io};",
            "use std::{io, fs::File};",
            "let text = std::fs::read_to_string(path);",
            "let found = path.exists();",
            "let found = path.try_exists();",
            "let found = path.is_dir();",
            "let found = path.is_file();",
            "let found = path.is_symlink();",
            "let meta = path.metadata();",
            "let meta = path.symlink_metadata();",
            "let real = path.canonicalize();",
            "let entries = path.read_dir();",
            "let target = path.read_link();",
        ],
        &[
            "use crate::project::layout::OMHL_DIR;",
            "use super::config::WorkflowConfig;",
            "// use crate::ports::git::GitProbe;",
            "const P: &str = \"crate::runner::RunSpec\";",
            "use crate::reports::Thing;",
            "// use crate::guard::attestation_id;",
            "const P: &str = \"crate::render::sort_by_id\";",
            "use crate::renderer::Thing;",
            "let missing = !facts.exists(id);",
            "// let found = path.exists();",
            "const P: &str = \"std::fs::read_to_string path.is_dir()\";",
            "use std::path::{Path, PathBuf};",
            "use std::{collections::HashMap, io};",
            "use std::fsx::Thing;",
            "let meta = Meta::metadata(path);",
        ],
    );

    failures.extend(scan_dir(&src_dir().join("workflow"), workflow_refs));

    assert_no_failures(&failures);
}

#[test]
fn it_should_keep_the_ports_module_free_of_extensions() {
    let mut failures = prove_both_sides(
        ports_refs,
        &[
            "use crate::extensions::files::read_regular_utf8;",
            "use crate::{project::Env, extensions::files::list_sorted_capped};",
            "use super::extensions::files::read_regular_utf8;",
            "let text = extensions::files::read_regular_utf8(path, max);",
        ],
        &[
            "use crate::ports::files::read_regular_utf8;",
            "use super::files::list_sorted_capped;",
            "// use crate::extensions::files::read_regular_utf8;",
            "const P: &str = \"crate::extensions::files\";",
            "use crate::extensions_extra::Thing;",
        ],
    );

    failures.extend(scan_dir(&src_dir().join("ports"), ports_refs));

    assert_no_failures(&failures);
}

#[test]
fn it_should_keep_runner_and_byproduct_free_of_adapters_app_and_facade() {
    let mut failures = prove_both_sides(
        service_refs,
        &[
            "use crate::adapters::cli::Cli;",
            "use crate::app::engine::Engine;",
            "use crate::facade::Omhl;",
        ],
        &[
            "use crate::mechanical::spec::CheckSpec;",
            "use std::time::Duration;",
            "// use crate::app::App;",
        ],
    );
    let services = [src_dir().join("runner.rs"), src_dir().join("byproduct.rs")];

    failures.extend(scan_paths(&services, service_refs));

    assert_no_failures(&failures);
}

#[test]
fn it_should_confine_nix_to_the_process_port() {
    let mut failures = prove_both_sides(
        nix_refs,
        &[
            "use nix::sys::signal::killpg;",
            "let pid = nix::unistd::getpid();",
            "use nix::{sys::signal, unistd::Pid};",
        ],
        &[
            "// nix::sys::signal",
            "const NAME: &str = \"nix::sys\";",
            "use my_nix::Thing;",
            "fn nixie() {}",
            "let p = std::os::unix::process::parent_id();",
        ],
    );
    failures.extend(nix_outside_its_ports(&src_dir()));
    let synthetic = tempfile::tempdir().expect("temporary directory");
    write_tree(
        synthetic.path(),
        &[
            ("ports/process.rs", "use nix::sys::signal::killpg;"),
            ("ports/files.rs", "const F: i32 = nix::libc::O_NOFOLLOW;"),
            ("ports/files/tests.rs", "use nix::unistd::mkfifo;"),
            ("ports/specs.rs", "use nix::unistd::mkfifo;"),
        ],
    );

    let flagged = nix_outside_its_ports(synthetic.path());

    assert_eq!(flagged.len(), 1, "{flagged:?}");
    assert!(flagged[0].contains("ports/specs.rs"), "{flagged:?}");
    assert_no_failures(&failures);
}

/// O `nix` vive no port de processo e no port de arquivos (`O_NOFOLLOW`, `O_NONBLOCK` e o `mkfifo` do teste).
const NIX_PORT_SOURCES: &[&str] = &["ports/process.rs", "ports/files.rs", "ports/files/tests.rs"];

fn nix_outside_its_ports(root: &Path) -> Vec<String> {
    let outside: Vec<PathBuf> = all_rust_files(root)
        .into_iter()
        .filter(|file| {
            let relative = file.strip_prefix(root).unwrap_or(file);
            !NIX_PORT_SOURCES
                .iter()
                .any(|port| relative == Path::new(port))
        })
        .collect();

    scan_paths(&outside, nix_refs)
}

#[test]
fn it_should_confine_process_spawning_types_to_the_ports_module() {
    let mut failures = prove_both_sides(
        process_spawn_refs,
        &[
            "use std::process::Command;",
            "use std::process::{Child, Stdio};",
            "let c = std::process::Command::new(\"x\");",
            "use std::process::{Command as Cmd};",
            "use std::process; fn f() { process::Command::new(\"x\"); }",
        ],
        &[
            "use std::process::ExitCode;",
            "// std::process::Command::new(\"x\")",
            "const S: &str = \"std::process::Command\";",
        ],
    );
    let outside_ports: Vec<PathBuf> = rust_files(&src_dir())
        .into_iter()
        .filter(|file| !relative_to_src(file).starts_with("ports/"))
        .collect();

    failures.extend(scan_paths(&outside_ports, process_spawn_refs));

    assert_no_failures(&failures);
}

#[test]
fn it_should_not_flag_the_exit_code_type_or_the_clap_command_enum_outside_the_ports_module() {
    let mut failures = prove_both_sides(
        process_spawn_refs,
        &[],
        &[
            "use std::process::ExitCode;",
            "pub enum Command { Hook }",
            "Command::Hook",
            "ActionCommand",
            "use clap::Command;",
        ],
    );
    let entry_points = [
        src_dir().join("main.rs"),
        src_dir().join("adapters/cli.rs"),
        src_dir().join("adapters/hook.rs"),
        src_dir().join("adapters/text/mod.rs"),
    ];

    failures.extend(scan_paths(&entry_points, process_spawn_refs));

    assert_no_failures(&failures);
}

#[test]
fn it_should_not_scope_the_threads_of_the_pipe_readers() {
    let mut failures = prove_both_sides(
        thread_scope_refs,
        &[
            "std::thread::scope(|s| { s.spawn(|| {}); });",
            "thread::scope(|s| {});",
        ],
        &[
            "thread::spawn(move || {})",
            "// thread::scope",
            "const S: &str = \"thread::scope\";",
        ],
    );
    let pipe_readers = [
        src_dir().join("ports/pipes.rs"),
        src_dir().join("ports/process.rs"),
    ];

    failures.extend(scan_paths(&pipe_readers, thread_scope_refs));

    assert_no_failures(&failures);
}

#[test]
fn it_should_keep_adapters_from_importing_the_inner_modules_other_than_app_and_the_project_env() {
    let mut failures = prove_both_sides(
        adapters_inner_refs,
        &[
            "use crate::mechanical::spec::CheckSpec;",
            "use crate::render::x;",
            "use crate::ports::git::GitProbe;",
            "use crate::{app::Action, runner::RunSpec};",
            "use crate::facade::Omhl;",
            "use crate::application::Thing;",
            "use crate::project::layout::OMHL_DIR;",
        ],
        &[
            "use crate::app::RUNNABLE_EVENTS;",
            "use crate::app::action::{Action, Caller};",
            "use crate::project::Env;",
            "use super::hook;",
            "// use crate::render::x;",
            "use crate::{app::Action, project::Env};",
        ],
    );
    let adapters = [src_dir().join("adapters")];

    failures.extend(scan_paths(&adapters, adapters_inner_refs));

    assert_no_failures(&failures);
}

#[test]
fn it_should_read_the_parent_pid_before_anything_else_in_main() {
    let mut failures = prove_both_sides(
        parent_pid_not_first,
        &[
            "fn main() -> ExitCode {\n    let home = std::env::var_os(\"HOME\");\n    let parent_pid = std::os::unix::process::parent_id();\n    ExitCode::SUCCESS\n}",
            "fn main() -> ExitCode {\n    ExitCode::SUCCESS\n}",
        ],
        &[
            "fn main() -> ExitCode {\n    let parent_pid = std::os::unix::process::parent_id();\n    let home = std::env::var_os(\"HOME\");\n    ExitCode::SUCCESS\n}",
        ],
    );

    failures.extend(scan_paths(
        &[src_dir().join("main.rs")],
        parent_pid_not_first,
    ));

    assert_no_failures(&failures);
}

#[test]
fn it_should_keep_the_spec_grammar_literals_inside_the_names_module() {
    let mut failures = prove_both_sides(
        spec_grammar_refs,
        &[
            "const PREFIX: &str = \"wi-\";",
            "let name = format!(\"wi-{id}__\");",
            "let file = \"parte-01.md\";",
            "let file = \"emenda-02.md\";",
        ],
        &[
            "use crate::workflow::names::FOLDER_PREFIX;",
            "// const PREFIX: &str = \"wi-\";",
            "let text = \"a wi- in the middle\";",
            "let text = \"parte\";",
        ],
    );
    let outside_names: Vec<PathBuf> = rust_files(&src_dir())
        .into_iter()
        .filter(|path| !path.ends_with(SPEC_GRAMMAR_MODULE))
        .collect();

    failures.extend(scan_paths(&outside_names, spec_grammar_refs));

    assert_no_failures(&failures);
}

#[test]
fn it_should_keep_the_output_vocabulary_literals_inside_the_vocab_module() {
    let mut failures = prove_both_sides(
        output_vocab_refs,
        &[
            "const OK: &str = \"✔\";",
            "let line = format!(\"✘ {id}\");",
            "let mark = \"⚠\";",
            "let closing = \"Next: go on.\";",
        ],
        &[
            "use super::vocab::SYMBOL_OK;",
            "// const OK: &str = \"✔\";",
            "/// Fecha com `Next:` e um ✔.",
            "let text = \"next step\";",
        ],
    );
    let adapters_outside_vocab: Vec<PathBuf> = rust_files(&src_dir().join("adapters"))
        .into_iter()
        .filter(|path| !path.ends_with(OUTPUT_VOCAB_MODULE))
        .collect();

    failures.extend(scan_paths(&adapters_outside_vocab, output_vocab_refs));

    assert_no_failures(&failures);
}

#[test]
fn it_should_keep_the_role_literals_inside_the_role_module() {
    let mut failures = prove_both_sides(
        |source| literal_refs(source, ROLE_LITERALS),
        &[
            "const VARIABLE: &str = \"OMHL_ROLE\";",
            "const PREFIX: &str = \"omhl:\";",
            "let role = std::env::var_os(\"OMHL_ROLE\");",
        ],
        &[
            "use crate::guard::ROLE_PREFIX;",
            "const CRITIC: &str = \"omhl:critic\";",
            "// const VARIABLE: &str = \"OMHL_ROLE\";",
            "let text = \"OMHL_ROLE is set by the plugin hook only\";",
        ],
    );
    let outside_role: Vec<PathBuf> = rust_files(&src_dir())
        .into_iter()
        .filter(|path| !path.ends_with(ROLE_MODULE))
        .collect();

    failures.extend(scan_paths(&outside_role, |source| {
        literal_refs(source, ROLE_LITERALS)
    }));

    assert_no_failures(&failures);
}

#[test]
fn it_should_keep_the_removed_mcp_port_out_of_the_src_layers() {
    let mut failures = prove_both_sides(
        removed_port_refs,
        &[
            "// serves the MCP tools",
            "fn parse_tool_call() {}",
            "const PROTOCOL: &str = \"JSON-RPC\";",
        ],
        &["fn run() {}", "// serves the CLI actions"],
    );
    let layers: Vec<PathBuf> = rust_files(&src_dir())
        .into_iter()
        .filter(|file| {
            let relative = relative_to_src(file);
            !relative.starts_with("adapters/") && relative != "main.rs"
        })
        .collect();

    failures.extend(scan_paths(&layers, removed_port_refs));
    failures.extend(prove_synthetic_dir_is_flagged());

    assert_no_failures(&failures);
}

#[test]
fn it_should_not_grow_the_numeric_cuts_in_src_app_without_an_inventory_entry() {
    let mut failures = prove_both_sides(
        numeric_cut_refs,
        &[
            "fn f(v: &[u8]) -> usize { v.len().min(3) }",
            "fn f(v: &[u8]) -> usize { v.len().saturating_sub(3) }",
            "fn f(v: Vec<u8>) { v.into_iter().take(3); }",
        ],
        &[
            "fn f() {}",
            "// v.len().min(3)",
            "const NOTE: &str = \".take(3)\";",
        ],
    );
    failures.extend(numeric_cut_mismatches(
        &src_dir().join("app"),
        NUMERIC_CUTS_IN_APP,
    ));
    failures.extend(prove_numeric_cut_list_is_enforced());
    failures.extend(prove_every_numeric_cut_needle_is_counted());

    assert_no_failures(&failures);
}

/// Um diretório sintético com um único fonte `cut.rs`.
fn synthetic_cut_dir(source: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temporary directory");
    fs::write(dir.path().join("cut.rs"), source).expect("write the synthetic source");

    dir
}

/// A lista exata passa; um corte além dela, um a menos e um em arquivo fora da lista reprovam.
fn prove_numeric_cut_list_is_enforced() -> Vec<String> {
    let two_cuts = synthetic_cut_dir("fn f() { 1u8.min(2); 3u8.max(4); }\n");
    let one_cut = synthetic_cut_dir("fn f() { 1u8.min(2); }\n");
    let mut failures = Vec::new();

    if !numeric_cut_mismatches(two_cuts.path(), &[("cut.rs", 2)]).is_empty() {
        failures.push("synthetic directory at its allowed count was flagged".to_owned());
    }
    if numeric_cut_mismatches(two_cuts.path(), &[("cut.rs", 1)]).is_empty() {
        failures.push("synthetic directory with an extra numeric cut was not flagged".to_owned());
    }
    if numeric_cut_mismatches(two_cuts.path(), &[]).is_empty() {
        failures.push("numeric cut in a file outside the closed list was not flagged".to_owned());
    }
    let below = numeric_cut_mismatches(one_cut.path(), &[("cut.rs", 2)]);
    if !below
        .iter()
        .any(|failure| failure.contains("lower the list"))
    {
        failures.push("synthetic directory below its allowed count was not flagged".to_owned());
    }

    failures
}

/// Cada agulha de `NUMERIC_CUT_NEEDLES` tem um trecho que a conta uma vez; agulha nova sem trecho reprova.
fn prove_every_numeric_cut_needle_is_counted() -> Vec<String> {
    let snippets: [(&str, &str); 9] = [
        (".min(", "fn f() { 5u8.min(2); }"),
        (".max(", "fn f() { 5u8.max(2); }"),
        (".clamp(", "fn f() { 5u8.clamp(1, 2); }"),
        (".take(", "fn f(v: Vec<u8>) { v.into_iter().take(3); }"),
        ("saturating_", "fn f() { 5u8.saturating_sub(2); }"),
        ("cmp::min(", "fn f() { std::cmp::min(5u8, 2); }"),
        ("cmp::max(", "fn f() { std::cmp::max(5u8, 2); }"),
        (".truncate(", "fn f(mut v: Vec<u8>) { v.truncate(3); }"),
        (".skip(", "fn f(v: Vec<u8>) { v.into_iter().skip(3); }"),
    ];
    let mut failures = Vec::new();

    let needles: Vec<&str> = snippets.iter().map(|(needle, _)| *needle).collect();
    if needles != NUMERIC_CUT_NEEDLES {
        failures.push(format!(
            "the needle table {needles:?} differs from NUMERIC_CUT_NEEDLES {NUMERIC_CUT_NEEDLES:?}"
        ));
    }
    for (needle, snippet) in snippets {
        if numeric_cut_refs(snippet) != Ok(1) {
            failures.push(format!("the snippet for {needle:?} was not counted once"));
        }
    }

    failures
}

/// O varredor de diretório reprova um fonte que traz o termo.
fn prove_synthetic_dir_is_flagged() -> Vec<String> {
    let dir = tempfile::tempdir().expect("temporary directory");
    fs::write(dir.path().join("leak.rs"), "// MCP stdio\n").expect("write the synthetic source");

    if scan_dir(dir.path(), removed_port_refs).is_empty() {
        return vec!["synthetic directory with a port term was not flagged".to_owned()];
    }

    Vec::new()
}

// ------------------------------------------------ fontes dos unitários em `src`

/// Número de usos proibidos a um unitário: processo, espera por relógio, fachada e o binário do cargo.
fn unit_boundary_refs(source: &str) -> Result<usize, String> {
    unit_boundary_refs_except(source, &[])
}

/// O unitário do FIFO é o único que espera com prazo (`recv_timeout`): o resto da trava vale para ele.
fn unit_boundary_refs_with_deadline(source: &str) -> Result<usize, String> {
    unit_boundary_refs_except(source, &["recv_timeout"])
}

fn unit_boundary_refs_except(source: &str, allowed: &[&str]) -> Result<usize, String> {
    let lexed = lex(source)?;
    let code = tighten(&lexed.code);
    let whole: usize = UNIT_FORBIDDEN_WHOLE
        .iter()
        .filter(|needle| !allowed.contains(needle))
        .map(|needle| occurrences(&code, needle, true))
        .sum();
    let prefix: usize = UNIT_FORBIDDEN_PREFIX
        .iter()
        .map(|needle| occurrences(&code, needle, false))
        .sum();
    let in_literals = lexed
        .literals
        .iter()
        .filter(|text| text.contains(CARGO_BIN_EXE))
        .count();

    Ok(whole + prefix + in_literals + imported_sleep_refs(&code))
}

/// Chamadas `sleep(` soltas quando `sleep` vem de `std::thread` (caminho, grupo ou glob).
fn imported_sleep_refs(code: &str) -> usize {
    let imported = occurrences(code, "std::thread::sleep", true) > 0
        || occurrences(code, "std::thread::*", false) > 0
        || grouped_refs(code, "std::thread::", &["sleep"]) > 0
        || grouped_refs(code, "std::", &["thread::sleep", "thread::*"]) > 0;
    // um apelido (`sleep as nap`) esconderia a chamada: o próprio apelido já conta
    let aliases = occurrences(code, "sleep as ", false);
    if !imported {
        return aliases;
    }

    code.match_indices("sleep(")
        .filter(|(at, _)| {
            code[..*at]
                .chars()
                .next_back()
                .is_none_or(|c| !is_ident(c) && c != ':')
        })
        .count()
        + aliases
}

/// Se `source` declara `#[cfg(test)] mod tests;` (atributo e `mod` colados, com qualquer quebra de linha).
fn declares_test_module(source: &str) -> Result<bool, String> {
    let code = tighten(&lex(source)?.code);

    Ok(occurrences(&code, "#[cfg(test)] mod tests;", false) > 0)
}

/// Corpo de teste dentro da fonte: cada `#[test]` e cada `#[cfg(test)] mod <nome> {` (corpo inline, qualquer nome).
fn inline_test_refs(source: &str) -> Result<usize, String> {
    let code = tighten(&lex(source)?.code);
    let attributes = occurrences(&code, "#[test]", false);
    let modules = code
        .match_indices("#[cfg(test)] mod ")
        .filter(|(at, needle)| {
            let rest = &code[at + needle.len()..];
            let name_end = rest.find(|c| !is_ident(c)).unwrap_or(rest.len());

            name_end > 0 && rest[name_end..].starts_with('{')
        })
        .count();

    Ok(attributes + modules)
}

/// O arquivo do módulo pai de `tests`: `dir/mod.rs` ou `dir.rs`, para `dir/tests.rs`.
fn parent_module_file(tests: &Path) -> Option<PathBuf> {
    let dir = tests.parent()?;
    [dir.join("mod.rs"), dir.with_extension("rs")]
        .into_iter()
        .find(|candidate| candidate.is_file())
}

/// Arquivos e subpastas de `dir` que `module_file` não declara como `mod <nome>;`; entra nas subpastas
/// declaradas e lê o `mod.rs` de cada uma. `fixtures` guarda dado, não módulo.
fn undeclared_modules(dir: &Path, module_file: &str) -> Vec<PathBuf> {
    let declaring = dir.join(module_file);
    let code = tighten(
        &lex(&read(&declaring))
            .unwrap_or_else(|error| panic!("{}: {error}", declaring.display()))
            .code,
    );
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("cannot list {}: {error}", dir.display()))
        .flatten()
        .map(|entry| entry.path())
        .collect();
    entries.sort();

    let mut undeclared = Vec::new();
    for entry in entries {
        let is_module_dir =
            entry.is_dir() && entry.file_name().is_some_and(|name| name != "fixtures");
        let is_module_file = entry.extension().is_some_and(|extension| extension == "rs")
            && entry.file_name().is_some_and(|name| name != module_file);
        if !is_module_dir && !is_module_file {
            continue;
        }
        let name = entry
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default();
        if occurrences(&code, &format!("mod {name};"), false) == 0 {
            undeclared.push(entry);
        } else if is_module_dir {
            undeclared.extend(undeclared_modules(&entry, "mod.rs"));
        }
    }

    undeclared
}

fn write_tree(root: &Path, files: &[(&str, &str)]) {
    for (relative, content) in files {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().expect("file below the root")).expect("create the folder");
        fs::write(path, content).expect("write the synthetic source");
    }
}

#[test]
fn it_should_leave_unit_test_sources_out_of_the_production_rules_and_under_the_memory_lint() {
    let root = tempfile::tempdir().expect("temporary directory");
    write_tree(
        root.path(),
        &[
            ("app/a.rs", "fn a() {}"),
            ("app/rules/tests.rs", "use tempfile::tempdir;"),
            ("test_support/mod.rs", "use tempfile::tempdir;"),
            ("app/tests_helper.rs", "fn b() {}"),
        ],
    );
    let names = |paths: &[PathBuf]| -> Vec<String> {
        paths
            .iter()
            .map(|path| {
                path.strip_prefix(root.path())
                    .unwrap_or(path)
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    };

    let production = rust_files(root.path());
    let linted = all_rust_files(root.path());
    let production_findings = scan_dir(root.path(), tempfile_refs);

    assert_eq!(names(&production), ["app/a.rs", "app/tests_helper.rs"]);
    assert_eq!(linted.len(), 4, "the lint of memory reads every source");
    assert_eq!(
        names(&unit_test_sources(root.path())),
        ["app/rules/tests.rs", "test_support/mod.rs"]
    );
    assert!(
        production_findings.is_empty(),
        "unit test sources reached the production rules: {production_findings:?}"
    );
}

#[test]
fn it_should_keep_unit_test_sources_inside_the_crate_boundary() {
    let mut failures = prove_both_sides(
        unit_boundary_refs,
        &[
            "use std::process::Command;",
            "fn f() { Command::new(\"x\"); }",
            "fn f() { let _ = env!(\"CARGO_BIN_EXE_omhl\"); }",
            "fn f() { std::thread::sleep(d); }",
            "fn f() { receiver.recv_timeout(d); }",
            "use std::thread::sleep; fn f() { sleep(d); }",
            "use std::thread::{self, sleep}; fn f() { sleep(d); }",
            "use std::thread::*; fn f() { sleep(d); }",
            "use std::{thread::*}; fn f() { sleep(d); }",
            "use std::thread::sleep as nap; fn f() { nap(d); }",
            "use std::thread::{sleep as nap}; fn f() { nap(d); }",
            "fn f() { condvar.wait_timeout(guard, d); }",
            "fn f() { condvar.wait_timeout_while(guard, d, g); }",
            "fn f() { condvar.wait_timeout_ms(guard, 1); }",
            "fn f() { std::thread::park_timeout(d); }",
            "fn f() { std::thread::park_timeout_ms(1); }",
            "fn f() { Hexlog::open(&config, deps); }",
            "fn f(omhl: Omhl<'_>) {}",
            "fn f(app: &App) {}",
        ],
        &[
            "pub enum Command { Run }",
            "fn f() { thread::spawn(g); }",
            "fn f() { let open = 1; Hexlog::new(); }",
            "// Command::new(\"x\") and thread::sleep in a comment",
            "fn f() { sleep_ms(1); }",
            "fn f() { let word = \"sleep\"; sleep(d); }",
            "fn f(error: AppError, deps: OmhlDeps) {}",
        ],
    );
    let sources = unit_test_sources(&src_dir());
    if sources.is_empty() {
        failures.push(format!(
            "no unit test sources under {}",
            src_dir().display()
        ));
    }

    failures.extend(prove_both_sides(
        unit_boundary_refs_with_deadline,
        &[
            "fn f() { std::thread::sleep(d); }",
            "use std::process::Command;",
        ],
        &["fn f() { receiver.recv_timeout(d); }"],
    ));
    let (deadline_sources, other_sources): (Vec<PathBuf>, Vec<PathBuf>) = sources
        .into_iter()
        .partition(|path| relative_to_src(path) == UNIT_DEADLINE_SOURCE);

    failures.extend(scan_paths(&other_sources, unit_boundary_refs));
    failures.extend(scan_paths(
        &deadline_sources,
        unit_boundary_refs_with_deadline,
    ));

    assert_no_failures(&failures);
}

#[test]
fn it_should_declare_every_tests_file_with_cfg_test_in_its_parent_module() {
    let mut failures = prove_both_sides(
        |snippet| declares_test_module(snippet).map(|declared| usize::from(!declared)),
        &[
            "mod tests;",
            "#[cfg(feature = \"x\")] mod tests;",
            "#[cfg(test)] mod other;",
            "#[cfg(test)] mod tests { fn f() {} }",
            "fn f() {}",
        ],
        &[
            "#[cfg(test)]\nmod tests;",
            "use a::b;\n\n#[cfg(test)]\nmod tests;\n",
        ],
    );
    for path in unit_test_sources(&src_dir())
        .into_iter()
        .filter(|path| path.file_name().is_some_and(|name| name == UNIT_TEST_FILE))
    {
        let Some(parent) = parent_module_file(&path) else {
            failures.push(format!("{}: has no parent module file", path.display()));
            continue;
        };
        match declares_test_module(&read(&parent)) {
            Ok(true) => {}
            Ok(false) => failures.push(format!(
                "{}: parent {} lacks `#[cfg(test)] mod tests;`",
                path.display(),
                parent.display()
            )),
            Err(error) => failures.push(format!("{}: {error}", parent.display())),
        }
    }

    assert_no_failures(&failures);
}

// Limites declarados: a parte `#[cfg(test)] mod <nome> {` não vê (a) outro atributo entre `#[cfg(test)]` e `mod`,
// (b) `pub`/`pub(crate)` antes de `mod` e (c) `#[cfg(all(test, ...))]`. Isso não abre brecha para o corpo de teste:
// um módulo com `#[test]` dentro cai na parte `#[test]`, qualquer que seja a forma do `cfg`; sobra só um módulo de
// helper de teste, sem `#[test]`, escrito numa dessas formas. Sem 6º caso sintético: um caso que aceita o furo o
// fixaria como regra. Se um dia aparecer, o caso entra na prova junto com o ajuste do detector.
#[test]
fn it_should_keep_unit_tests_out_of_inline_modules_in_production_sources() {
    let mut failures = prove_both_sides(
        inline_test_refs,
        &[
            "#[cfg(test)] mod tests { fn f() {} }",
            "#[cfg(test)]\nmod helpers {\n    #[test] fn f() {}\n}",
            "#[test] fn f() {}",
        ],
        &[
            "#[cfg(test)] mod tests;",
            "#[cfg(target_os = \"linux\")] mod platform { fn f() {} }",
        ],
    );

    failures.extend(scan_dir(&src_dir(), inline_test_refs));

    assert_no_failures(&failures);
}

#[test]
fn it_should_keep_in_tests_only_the_integration_e2e_support_and_fixtures_folders() {
    let accepted = tempfile::tempdir().expect("temporary directory");
    write_tree(
        accepted.path(),
        &[
            ("integration/main.rs", ""),
            ("e2e/main.rs", ""),
            ("support/mod.rs", ""),
            ("fixtures/a.json", ""),
        ],
    );
    let loose = tempfile::tempdir().expect("temporary directory");
    write_tree(
        loose.path(),
        &[
            ("integration/main.rs", ""),
            ("x.rs", ""),
            ("proptest-regressions/a.txt", ""),
        ],
    );

    let from_accepted = layout_findings(accepted.path());
    let from_loose = layout_findings(loose.path());
    let from_real = layout_findings(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests"));

    assert!(
        from_accepted.is_empty(),
        "accepted layout flagged: {from_accepted:?}"
    );
    assert_eq!(from_loose, ["proptest-regressions", "x.rs"]);
    assert!(
        from_real.is_empty(),
        "unexpected entries in tests/: {from_real:?}"
    );
}

#[test]
fn it_should_declare_every_test_file_in_its_group_main() {
    let complete = tempfile::tempdir().expect("temporary directory");
    write_tree(
        complete.path(),
        &[
            ("main.rs", "mod a;\n#[path = \"x.rs\"]\npub mod sub;"),
            ("a.rs", ""),
            ("sub/mod.rs", "mod b;"),
            ("sub/b.rs", ""),
            ("fixtures/data.json", ""),
        ],
    );
    let incomplete = tempfile::tempdir().expect("temporary directory");
    write_tree(
        incomplete.path(),
        &[
            ("main.rs", "mod a;\nmod sub;\n// mod c;"),
            ("a.rs", ""),
            ("c.rs", ""),
            ("plain/mod.rs", ""),
            ("sub/mod.rs", "mod b;"),
            ("sub/b.rs", ""),
            ("sub/d.rs", ""),
        ],
    );
    let tests_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");

    let from_complete = undeclared_modules(complete.path(), "main.rs");
    let from_incomplete: Vec<String> = undeclared_modules(incomplete.path(), "main.rs")
        .iter()
        .map(|path| {
            path.strip_prefix(incomplete.path())
                .unwrap_or(path)
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let from_real: Vec<PathBuf> = ["integration", "e2e"]
        .iter()
        .flat_map(|group| undeclared_modules(&tests_dir.join(group), "main.rs"))
        .collect();

    assert!(
        from_complete.is_empty(),
        "declared modules flagged: {from_complete:?}"
    );
    assert_eq!(from_incomplete, ["c.rs", "plain", "sub/d.rs"]);
    assert!(
        from_real.is_empty(),
        "test files missing a `mod` in their group main: {from_real:?}"
    );
}

/// Leituras do ambiente do processo (`env::var`, `env::var_os`, `env::vars`) fora de comentário e de string.
fn env_reads(source: &str) -> Result<usize, String> {
    Ok(occurrences(&tighten(&lex(source)?.code), "env::var", false))
}

// A camada `app` recebe o `Env` montado no `main`; ler o ambiente ali divergiria do resto (N12).
#[test]
fn it_should_not_read_the_process_environment_inside_the_app_layer() {
    let mut failures = prove_both_sides(
        env_reads,
        &[
            "let home = std::env::var_os(\"HOME\");",
            "let home = env::var(\"HOME\");",
            "let all: Vec<_> = std::env::vars().collect();",
        ],
        &[
            "let home = env.home;",
            "// let home = std::env::var_os(\"HOME\");",
            "let text = \"std::env::var is read in main only\";",
            "let dir = std::env::current_dir();",
        ],
    );

    failures.extend(scan_paths(&rust_files(&src_dir().join("app")), env_reads));

    assert_no_failures(&failures);
}
