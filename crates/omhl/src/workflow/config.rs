use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;
use toml::Spanned;

use serde_json::{Value, json};

use crate::mechanical::spec::{CheckSpec, spec_digest};
use crate::native::{NativeBase, RUN_TESTS_ID};
use crate::project::ProjectError;
use crate::project::layout::{
    CHECKS_DIR, DOT_GIT_DIR, GUIDELINES_DIR, OMHL_DIR, PROJECTION_DIR, SPECS_DIR, WORKFLOW_FILE,
};
use crate::project::text::{position_at, toml_error_position};
use crate::workflow::branch_policy::{
    BranchConfig, BranchFormat, ExceptionMode, ExceptionRule, is_valid_branch_name,
};
pub use crate::workflow::nesting::NestingConfig;

const SUPPORTED_VERSION: u32 = 1;
pub const INVALID_WORKFLOW_CONFIG: &str = "invalid-workflow-config";

#[derive(Debug, Clone, PartialEq)]
pub struct WorkflowConfig {
    pub specs: SpecsConfig,
    pub promotion: PromotionConfig,
    pub native: NativeConfig,
    pub interview: InterviewConfig,
    pub prefixes: BTreeMap<String, Vec<RequireAtom>>,
    pub branch: BranchConfig,
    pub git: GitConfig,
    pub creation_gate: CreationGateConfig,
    /// `None` é a integração desligada.
    pub provider: Option<ProviderConfig>,
    pub worktree: WorktreeConfig,
    pub tests: TestsConfig,
    pub nesting: NestingConfig,
}

/// `Project` guarda o caminho como escrito no TOML, relativo ao repositório.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum TestRule {
    #[default]
    Native,
    Off,
    Project(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TestsConfig {
    pub unit: TestRule,
    pub integration: TestRule,
    pub e2e: TestRule,
    pub writing: TestRule,
}

impl TestsConfig {
    pub fn rules(&self) -> [(&'static str, &TestRule); 4] {
        let [unit, integration, e2e, writing] = TEST_KEYS;
        [
            (unit, &self.unit),
            (integration, &self.integration),
            (e2e, &self.e2e),
            (writing, &self.writing),
        ]
    }
}

pub const DEFAULT_PROVIDER_HOST: &str = "github.com";
pub const DEFAULT_WORKTREE_DIR: &str = ".worktrees";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitConfig {
    pub hooks: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CreationGateConfig {
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderConfig {
    pub name: ProviderName,
    pub host: String,
    pub require_ci: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderName {
    Github,
}

impl ProviderName {
    pub fn as_str(self) -> &'static str {
        match self {
            ProviderName::Github => "github",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeConfig {
    pub dir: PathBuf,
}

impl Default for WorktreeConfig {
    fn default() -> Self {
        WorktreeConfig {
            dir: PathBuf::from(DEFAULT_WORKTREE_DIR),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct InterviewConfig {
    pub threshold: f64,
    pub weights: InterviewWeights,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InterviewWeights {
    pub objective: f64,
    pub constraints: f64,
    pub success: f64,
    pub context: f64,
}

impl Default for InterviewConfig {
    fn default() -> Self {
        InterviewConfig {
            threshold: 0.20,
            weights: InterviewWeights {
                objective: 0.35,
                constraints: 0.25,
                success: 0.25,
                context: 0.15,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecsConfig {
    pub dir: String,
    pub max_lines: u32,
    pub placeholders: Vec<String>,
    pub cite_business_premise: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromotionConfig {
    pub min_work_items: u32,
}

/// Resultado da resolução do diretório principal: a ativação dos nativos e a tabela efetiva de tipos.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NativeConfig {
    pub checks: BTreeSet<&'static str>,
    pub run: BTreeMap<String, NativeRun>,
    pub invalid_run: BTreeMap<String, String>,
    pub prefixes: BTreeMap<String, Vec<RequireAtom>>,
    /// Só vale na saída do `NativeResolver` e do `repaired_native`; a cópia avaliada fica no padrão.
    pub branch: BranchConfig,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeRun {
    pub run: Vec<String>,
    pub timeout_secs: u32,
    pub expect: Value,
}

fn default_expect() -> Value {
    json!([{ "exit": 0, "outcome": "passed" }])
}

pub fn native_run_digest(entry: &NativeRun) -> String {
    spec_digest(&json!({
        "run": entry.run,
        "timeout_secs": entry.timeout_secs,
        "expect": entry.expect,
    }))
}

/// Digest da tabela como escrita, sem padrão preenchido: é o que o gate pergunta de uma entrada inválida.
pub fn raw_native_run_digest(table: &toml::Table) -> String {
    spec_digest(&serde_json::to_value(table).unwrap_or(Value::Null))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RequireAtom {
    BusinessPremise,
    TechnicalPremiseConfirmed,
    AgentPremise,
    Spec,
}

impl RequireAtom {
    pub fn as_str(self) -> &'static str {
        match self {
            RequireAtom::BusinessPremise => "business-premise",
            RequireAtom::TechnicalPremiseConfirmed => "technical-premise-confirmed",
            RequireAtom::AgentPremise => "agent-premise",
            RequireAtom::Spec => "spec",
        }
    }
}

impl Default for WorkflowConfig {
    fn default() -> Self {
        use RequireAtom::{AgentPremise, BusinessPremise, Spec, TechnicalPremiseConfirmed};

        let prefixes = [
            ("feat", vec![BusinessPremise, Spec]),
            ("fix", vec![BusinessPremise, Spec]),
            ("refactor", vec![TechnicalPremiseConfirmed]),
            ("tests", vec![TechnicalPremiseConfirmed]),
            ("bugfix", vec![AgentPremise]),
            ("chore", vec![]),
            ("docs", vec![]),
        ];

        WorkflowConfig {
            specs: SpecsConfig {
                dir: format!("{OMHL_DIR}/{SPECS_DIR}"),
                max_lines: 300,
                placeholders: ["TODO", "TBD", "FIXME", "???"].map(str::to_owned).to_vec(),
                cite_business_premise: true,
            },
            promotion: PromotionConfig { min_work_items: 3 },
            native: NativeConfig::default(),
            interview: InterviewConfig::default(),
            prefixes: prefixes
                .into_iter()
                .map(|(prefix, atoms)| (prefix.to_owned(), atoms))
                .collect(),
            branch: BranchConfig::default(),
            git: GitConfig::default(),
            creation_gate: CreationGateConfig::default(),
            provider: None,
            worktree: WorktreeConfig::default(),
            tests: TestsConfig::default(),
            nesting: NestingConfig::default(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWorkflow {
    version: Spanned<u32>,
    specs: Option<RawSpecs>,
    promotion: Option<RawPromotion>,
    native: Option<RawNative>,
    interview: Option<RawInterview>,
    prefix: Option<BTreeMap<String, RawPrefix>>,
    branch: Option<RawBranch>,
    git: Option<RawGit>,
    creation_gate: Option<RawCreationGate>,
    provider: Option<RawProvider>,
    worktree: Option<RawWorktree>,
    tests: Option<toml::Table>,
    nesting: Option<BTreeMap<String, Spanned<toml::Value>>>,
    // Lida à parte por `telemetry_enabled`; aqui só para o carregamento recusar o que não conhece.
    #[expect(dead_code, reason = "parsed only to be validated")]
    telemetry: Option<RawTelemetry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTelemetry {
    enabled: Option<bool>,
}

/// Looks at the `telemetry` key only, so an error elsewhere in the file does not matter. Anything
/// that cannot be read as a yes is a no.
pub(crate) fn telemetry_enabled(text: &str) -> bool {
    let Ok(table) = text.parse::<toml::Table>() else {
        return false;
    };
    table.get("telemetry").is_none_or(|value| {
        value
            .clone()
            .try_into::<RawTelemetry>()
            .is_ok_and(|raw| raw.enabled.unwrap_or(true))
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTests {
    unit: Option<toml::Value>,
    integration: Option<toml::Value>,
    e2e: Option<toml::Value>,
    writing: Option<toml::Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGit {
    hooks: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCreationGate {
    enabled: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProvider {
    name: Option<Spanned<String>>,
    host: Option<Spanned<String>>,
    require_ci: Option<Spanned<bool>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWorktree {
    dir: Option<Spanned<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBranch {
    format: Option<Spanned<String>>,
    integration: Option<Spanned<String>>,
    exception: Option<Vec<RawException>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawException {
    pattern: Spanned<String>,
    mode: Spanned<String>,
}

/// Um ref maior não seria gravado: a recusa vem no parse, não só no `close --failed-delivery`.
const INTEGRATION_MAX_CHARS: usize = 200;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSpecs {
    dir: Option<Spanned<String>>,
    max_lines: Option<Spanned<u32>>,
    placeholders: Option<Vec<String>>,
    cite_business_premise: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPromotion {
    min_work_items: Option<Spanned<u32>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNative {
    checks: Option<Vec<Spanned<String>>>,
    run: Option<BTreeMap<String, RawNativeRun>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNativeRun {
    run: Value,
    timeout_secs: Option<Value>,
    expect: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawInterview {
    threshold: Option<f64>,
    weights: Option<RawInterviewWeights>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawInterviewWeights {
    objective: Option<f64>,
    constraints: Option<f64>,
    success: Option<f64>,
    context: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPrefix {
    require: Vec<RequireAtom>,
}

fn invalid(path: &Path, reason: impl std::fmt::Display) -> ProjectError {
    ProjectError {
        code: INVALID_WORKFLOW_CONFIG,
        message: format!("{}: {reason}", path.display()),
    }
}

/// O texto de erro do TOML repete trechos do arquivo: só a posição sai.
fn invalid_at(path: &Path, text: &str, span: Range<usize>, reason: &str) -> ProjectError {
    let (line, column) = position_at(text, span.start);
    invalid(path, format!("{reason} at line {line}, column {column}"))
}

/// Subárvores de `.omhl/` com dono próprio: `specs.dir` dentro delas misturaria as specs com outro conteúdo.
const RESERVED_OMHL_SUBTREES: [&str; 4] =
    [CHECKS_DIR, GUIDELINES_DIR, PROJECTION_DIR, WORKFLOW_FILE];

/// `specs.dir` é relativo ao diretório principal: absoluto ou com `..` escaparia dele.
fn is_usable_specs_dir(dir: &str) -> bool {
    let dir = Path::new(dir);
    if dir.has_root() || dir.components().any(|c| c == Component::ParentDir) {
        return false;
    }
    let mut names = dir.components().filter_map(|c| match c {
        Component::Normal(name) => name.to_str(),
        _ => None,
    });
    match (names.next(), names.next()) {
        (None, _) | (Some(DOT_GIT_DIR), _) | (Some(OMHL_DIR), None) => false,
        (Some(OMHL_DIR), Some(child)) => !RESERVED_OMHL_SUBTREES.contains(&child),
        _ => true,
    }
}

fn parse_nesting(
    path: &Path,
    text: &str,
    table: BTreeMap<String, Spanned<toml::Value>>,
) -> Result<NestingConfig, ProjectError> {
    let mut config = NestingConfig::default();
    for (key, spanned) in table {
        match key.as_str() {
            "min_owner_answers" => {
                config.min_owner_answers = parse_nesting_limit(path, text, &key, &spanned)?;
            }
            "max_gaps" => {
                config.max_gaps = parse_nesting_limit(path, text, &key, &spanned)?;
            }
            _ => {
                return Err(invalid_at(
                    path,
                    text,
                    spanned.span(),
                    &format!("nesting.{key} is not a known key; use min_owner_answers or max_gaps"),
                ));
            }
        }
    }
    Ok(config)
}

fn parse_nesting_limit(
    path: &Path,
    text: &str,
    key: &str,
    spanned: &Spanned<toml::Value>,
) -> Result<u32, ProjectError> {
    if let toml::Value::Integer(raw) = *spanned.as_ref()
        && let Ok(limit) = u32::try_from(raw)
    {
        return Ok(limit);
    }
    Err(invalid_at(
        path,
        text,
        spanned.span(),
        &format!(
            "nesting.{key} must be a nonnegative integer no greater than 4294967295 (0 disables that limit)"
        ),
    ))
}

pub const TEST_KEYS: [&str; 4] = ["unit", "integration", "e2e", "writing"];

// A tabela chega crua para que a chave desconhecida apareça no erro como `tests.<chave>`.
fn parse_tests(table: toml::Table) -> Result<TestsConfig, String> {
    if let Some(key) = table.keys().find(|key| !TEST_KEYS.contains(&key.as_str())) {
        return Err(format!(
            "tests.{key} is not a known key; use unit, integration, e2e or writing"
        ));
    }
    let raw: RawTests = table
        .try_into()
        .map_err(|error| format!("tests: {error}"))?;
    let rule = |key: &str, value: Option<toml::Value>| {
        value.map_or(Ok(TestRule::Native), |value| parse_test_rule(key, &value))
    };

    Ok(TestsConfig {
        unit: rule("unit", raw.unit)?,
        integration: rule("integration", raw.integration)?,
        e2e: rule("e2e", raw.e2e)?,
        writing: rule("writing", raw.writing)?,
    })
}

/// Só a forma: a existência do arquivo é checada no lado de I/O (`ports::workflow`).
fn parse_test_rule(key: &str, value: &toml::Value) -> Result<TestRule, String> {
    let Some(text) = value.as_str() else {
        return Err(format!(
            "tests.{key} must be \"native\", \"off\" or a path to a file inside the repository"
        ));
    };
    match text {
        "native" => return Ok(TestRule::Native),
        "off" => return Ok(TestRule::Off),
        _ => {}
    }
    if text.is_empty() {
        return Err(format!(
            "tests.{key}: the path is empty; use \"native\", \"off\" or a file inside the repository"
        ));
    }
    let file = Path::new(text);
    if file.has_root() || file.components().any(|c| c == Component::ParentDir) {
        return Err(format!(
            "tests.{key}: {text} must be a relative path inside the repository, without .."
        ));
    }
    if has_git_component(file) {
        return Err(format!(
            "tests.{key}: {text} must not point inside a .git folder"
        ));
    }

    Ok(TestRule::Project(text.to_owned()))
}

/// Sem distinguir caixa: um sistema de arquivos insensível abre `.GIT/config` como o mesmo arquivo.
pub(crate) fn has_git_component(path: &Path) -> bool {
    path.components().any(|c| match c {
        Component::Normal(name) => name
            .to_str()
            .is_some_and(|name| name.eq_ignore_ascii_case(DOT_GIT_DIR)),
        _ => false,
    })
}

/// Só o `checks.run-tests` aceita comando; a régua é a do `CheckSpec`.
fn parse_native_run(id: &str, entry: RawNativeRun) -> Result<NativeRun, String> {
    if id != RUN_TESTS_ID {
        return Err(format!(
            "native.run.{id}: only {RUN_TESTS_ID} takes a command"
        ));
    }
    let expect = entry.expect.unwrap_or_else(default_expect);
    let mut data = json!({
        "when": { "event": "before-commit" },
        "run": entry.run,
        "expect": expect,
    });
    if let Some(timeout) = entry.timeout_secs {
        data["timeout_secs"] = timeout;
    }
    let spec = CheckSpec::from_data(&data)
        .map_err(|error| format!("native.run.{id}: {} at {}", error.code, error.path))?
        .ok_or_else(|| format!("native.run.{id}: run is required"))?;

    Ok(NativeRun {
        run: spec.run,
        timeout_secs: spec.timeout_secs,
        expect,
    })
}

fn parse_interview(raw: RawInterview) -> Result<InterviewConfig, String> {
    let mut interview = InterviewConfig::default();
    if let Some(threshold) = raw.threshold {
        if !(threshold > 0.0 && threshold <= 1.0) {
            return Err("interview.threshold must be in (0, 1]".to_owned());
        }
        interview.threshold = threshold;
    }
    if let Some(raw) = raw.weights {
        let w = &mut interview.weights;
        w.objective = raw.objective.unwrap_or(w.objective);
        w.constraints = raw.constraints.unwrap_or(w.constraints);
        w.success = raw.success.unwrap_or(w.success);
        w.context = raw.context.unwrap_or(w.context);
        let all = [w.objective, w.constraints, w.success, w.context];
        if !all.iter().all(|weight| (0.0..=1.0).contains(weight)) {
            return Err("interview.weights must each be in [0, 1]".to_owned());
        }
        if (all.iter().sum::<f64>() - 1.0).abs() > 1e-9 {
            return Err("interview.weights must sum to 1".to_owned());
        }
    }
    Ok(interview)
}

fn parse_branch(path: &Path, text: &str, raw: RawBranch) -> Result<BranchConfig, ProjectError> {
    let mut branch = BranchConfig::default();
    if let Some(format) = raw.format {
        branch.format = BranchFormat::parse(format.as_ref())
            .map_err(|error| invalid_at(path, text, format.span(), error.reason()))?;
    }
    if let Some(integration) = raw.integration {
        let name = integration.as_ref();
        if !is_valid_branch_name(name) || name.chars().count() > INTEGRATION_MAX_CHARS {
            return Err(invalid_at(
                path,
                text,
                integration.span(),
                "branch.integration must be a valid git branch name of at most 200 characters",
            ));
        }
        branch.integration = Some(integration.into_inner());
    }
    for entry in raw.exception.unwrap_or_default() {
        let mode = ExceptionMode::parse(entry.mode.as_ref()).ok_or_else(|| {
            invalid_at(
                path,
                text,
                entry.mode.span(),
                "branch.exception.mode must be dry-run-with-mark, dry-run or skip",
            )
        })?;
        let pattern = entry.pattern.as_ref();
        if !is_valid_pattern(pattern) {
            return Err(invalid_at(
                path,
                text,
                entry.pattern.span(),
                "branch.exception.pattern must be a branch name or prefix/*, other than main",
            ));
        }
        if branch
            .exceptions
            .iter()
            .any(|rule| rule.pattern == *pattern)
        {
            return Err(invalid_at(
                path,
                text,
                entry.pattern.span(),
                "branch.exception.pattern repeats another entry",
            ));
        }
        branch.exceptions.push(ExceptionRule {
            pattern: entry.pattern.into_inner(),
            mode,
        });
    }
    Ok(branch)
}

fn parse_provider(
    path: &Path,
    text: &str,
    raw: RawProvider,
) -> Result<ProviderConfig, ProjectError> {
    let Some(name) = raw.name else {
        let span = raw
            .host
            .as_ref()
            .map(Spanned::span)
            .or_else(|| raw.require_ci.as_ref().map(Spanned::span))
            .unwrap_or(0..0);
        return Err(invalid_at(
            path,
            text,
            span,
            "provider.host and provider.require_ci need provider.name",
        ));
    };
    if name.as_ref() != ProviderName::Github.as_str() {
        return Err(invalid_at(
            path,
            text,
            name.span(),
            "provider.name must be one of: github",
        ));
    }
    let host = match raw.host {
        Some(host) => {
            let value = host.as_ref();
            if value.is_empty()
                || value.contains(['/', ':'])
                || value.chars().any(char::is_whitespace)
            {
                return Err(invalid_at(
                    path,
                    text,
                    host.span(),
                    "provider.host must be a host name without scheme, port or path",
                ));
            }
            host.into_inner()
        }
        None => DEFAULT_PROVIDER_HOST.to_owned(),
    };
    Ok(ProviderConfig {
        name: ProviderName::Github,
        host,
        require_ci: raw.require_ci.is_some_and(Spanned::into_inner),
    })
}

fn is_usable_worktree_dir(dir: &str) -> bool {
    !dir.is_empty()
        && !Path::new(dir)
            .components()
            .any(|c| c == Component::ParentDir || c == Component::Normal(DOT_GIT_DIR.as_ref()))
}

/// O `*` só vale no fim de `prefixo/*`.
fn is_valid_pattern(pattern: &str) -> bool {
    let name = match pattern.strip_suffix("/*") {
        Some(prefix) if !prefix.is_empty() => format!("{prefix}/x"),
        Some(_) => return false,
        None => pattern.to_owned(),
    };
    pattern != "main" && is_valid_branch_name(&name)
}

pub fn parse_workflow(path: &Path, bytes: &[u8]) -> Result<WorkflowConfig, ProjectError> {
    parse_with(path, bytes, false)
}

pub fn parse_evaluated_workflow(path: &Path, bytes: &[u8]) -> Result<WorkflowConfig, ProjectError> {
    parse_with(path, bytes, true)
}

fn raw_run_table(text: &str, id: &str) -> toml::Table {
    let table = text.parse::<toml::Table>().unwrap_or_default();
    table
        .get("native")
        .and_then(|native| native.get("run"))
        .and_then(|run| run.get(id))
        .and_then(|entry| entry.as_table().cloned())
        .unwrap_or_default()
}

fn parse_with(path: &Path, bytes: &[u8], lenient: bool) -> Result<WorkflowConfig, ProjectError> {
    let text = std::str::from_utf8(bytes).map_err(|_| invalid(path, "not valid UTF-8"))?;
    let raw: RawWorkflow = toml::from_str(text).map_err(|error| {
        let (line, column) = toml_error_position(text, &error);
        invalid(
            path,
            format!("not a valid workflow file at line {line}, column {column}"),
        )
    })?;
    if *raw.version.as_ref() != SUPPORTED_VERSION {
        return Err(invalid_at(
            path,
            text,
            raw.version.span(),
            "unsupported version",
        ));
    }

    let mut config = WorkflowConfig::default();
    if let Some(specs) = raw.specs {
        if let Some(dir) = specs.dir {
            if !is_usable_specs_dir(dir.as_ref()) {
                return Err(invalid_at(
                    path,
                    text,
                    dir.span(),
                    "specs.dir must be a relative folder inside the main directory, outside .git and the reserved .omhl subtrees",
                ));
            }
            config.specs.dir = dir.into_inner();
        }
        if let Some(max_lines) = specs.max_lines {
            if *max_lines.as_ref() == 0 {
                return Err(invalid_at(
                    path,
                    text,
                    max_lines.span(),
                    "specs.max_lines must be at least 1",
                ));
            }
            config.specs.max_lines = max_lines.into_inner();
        }
        if let Some(placeholders) = specs.placeholders {
            config.specs.placeholders = placeholders;
        }
        if let Some(cite) = specs.cite_business_premise {
            config.specs.cite_business_premise = cite;
        }
    }
    if let Some(min_work_items) = raw.promotion.and_then(|promotion| promotion.min_work_items) {
        if *min_work_items.as_ref() == 0 {
            return Err(invalid_at(
                path,
                text,
                min_work_items.span(),
                "promotion.min_work_items must be at least 1",
            ));
        }
        config.promotion.min_work_items = min_work_items.into_inner();
    }
    if let Some(interview) = raw.interview {
        config.interview = parse_interview(interview).map_err(|reason| invalid(path, reason))?;
    }
    let (native_checks, native_run) = raw
        .native
        .map(|native| (native.checks, native.run))
        .unwrap_or_default();
    for (id, entry) in native_run.unwrap_or_default() {
        match parse_native_run(&id, entry) {
            Ok(run) => {
                config.native.run.insert(id, run);
            }
            Err(_) if lenient => {
                let digest = raw_native_run_digest(&raw_run_table(text, &id));
                config.native.invalid_run.insert(id, digest);
            }
            Err(reason) => return Err(invalid(path, reason)),
        }
    }
    for id in native_checks.unwrap_or_default() {
        let Some(check) = NativeBase
            .checks()
            .iter()
            .find(|check| check.id == id.as_ref().as_str())
        else {
            return Err(invalid_at(
                path,
                text,
                id.span(),
                "native.checks must list only native check ids",
            ));
        };
        config.native.checks.insert(check.id);
    }
    if let Some(branch) = raw.branch {
        config.branch = parse_branch(path, text, branch)?;
    }
    if let Some(git) = raw.git {
        config.git.hooks = git.hooks.unwrap_or(false);
    }
    if let Some(gate) = raw.creation_gate {
        config.creation_gate.enabled = gate.enabled.unwrap_or(false);
    }
    if let Some(provider) = raw.provider {
        config.provider = Some(parse_provider(path, text, provider)?);
    }
    if let Some(dir) = raw.worktree.and_then(|worktree| worktree.dir) {
        if !is_usable_worktree_dir(dir.as_ref()) {
            return Err(invalid_at(
                path,
                text,
                dir.span(),
                "worktree.dir must be a non-empty folder without .. and outside .git",
            ));
        }
        config.worktree.dir = PathBuf::from(dir.into_inner());
    }
    if let Some(tests) = raw.tests {
        config.tests = parse_tests(tests).map_err(|reason| invalid(path, reason))?;
    }
    if let Some(nesting) = raw.nesting {
        config.nesting = parse_nesting(path, text, nesting)?;
    }
    for (prefix, table) in raw.prefix.unwrap_or_default() {
        // O projeto soma os átomos aos padrões do tipo: uma lista vazia não os tira.
        let atoms = config.prefixes.entry(prefix).or_default();
        for atom in table.require {
            if !atoms.contains(&atom) {
                atoms.push(atom);
            }
        }
    }

    Ok(config)
}

#[cfg(test)]
mod tests;
