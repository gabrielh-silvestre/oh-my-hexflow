use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSpec {
    pub argv: Vec<String>,
    pub cwd: PathBuf,
    /// Raiz do projeto de quem chama: a marca de varredura leva o hash dela, nunca o do `cwd` do check.
    pub project_root: PathBuf,
    pub timeout: Duration,
    pub env_set: Vec<(String, String)>,
    pub env_remove: Vec<String>,
    pub max_stream_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunReport {
    pub exit_code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub timed_out: bool,
    pub truncated: bool,
    pub duration: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunErrorKind {
    NotFound,
    PermissionDenied,
    Spawn,
    Io,
    ParentGone,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunError {
    pub kind: RunErrorKind,
    pub message: String,
}

/// Cada campo é opcional por conta própria: o que não deu para ler fica de fora, sem trocar o veredito.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProgramFacts {
    pub resolved: Option<PathBuf>,
    pub sha256: Option<String>,
}

/// O adapter sempre força `NO_COLOR=1` e `LC_ALL=C` depois de aplicar `env_set` e `env_remove`.
pub trait CommandRunner: Send + Sync {
    fn run(&self, spec: &RunSpec) -> Result<RunReport, RunError>;

    fn resolve_program(&self, _spec: &RunSpec) -> Option<PathBuf> {
        None
    }

    /// Recebe o caminho que `resolve_program` achou, sem nova busca no `PATH`.
    fn program_facts(&self, _found: &Path) -> ProgramFacts {
        ProgramFacts::default()
    }
}
