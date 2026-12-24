use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

use super::error::AppError;

/// What the request of a run points at, as written; the telemetry keeps only the ids in it.
#[derive(Debug)]
pub enum Target {
    Id(String),
    Branch(String),
    SpecPath(PathBuf),
}

/// What a run hands back to the edge: a hook denial exits 0, so the exit code alone cannot tell a refusal.
#[derive(Debug)]
pub struct RunOutcome {
    pub exit: ExitCode,
    /// The refusal code, or the code of an omhl failure that let the hook call through.
    pub code: Option<String>,
    /// The request path the refusal points at, not yet cut to the segments omhl knows.
    pub field: Option<String>,
    pub target: Vec<Target>,
    /// The warnings the run showed, counted by code.
    pub warnings: BTreeMap<String, u64>,
}

impl RunOutcome {
    pub fn success() -> RunOutcome {
        RunOutcome::exited(ExitCode::SUCCESS)
    }

    pub fn exited(exit: ExitCode) -> RunOutcome {
        RunOutcome {
            exit,
            code: None,
            field: None,
            target: Vec::new(),
            warnings: BTreeMap::new(),
        }
    }

    pub fn with_code(exit: ExitCode, code: &str) -> RunOutcome {
        RunOutcome {
            code: Some(code.to_owned()),
            ..RunOutcome::exited(exit)
        }
    }

    pub fn refused(exit: ExitCode, error: &AppError) -> RunOutcome {
        RunOutcome {
            field: error.first_path().map(str::to_owned),
            ..RunOutcome::with_code(exit, error.code())
        }
    }

    pub fn showing(mut self, warnings: BTreeMap<String, u64>) -> RunOutcome {
        self.warnings = warnings;
        self
    }

    pub fn about(mut self, target: Vec<Target>) -> RunOutcome {
        self.target = target;
        self
    }
}
