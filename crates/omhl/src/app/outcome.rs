use std::process::ExitCode;

/// What a run hands back to the edge: a hook denial exits 0, so the exit code alone cannot tell a refusal.
#[derive(Debug)]
pub struct RunOutcome {
    pub exit: ExitCode,
    /// The refusal code, or the code of an omhl failure that let the hook call through.
    pub code: Option<String>,
}

impl RunOutcome {
    pub fn success() -> RunOutcome {
        RunOutcome {
            exit: ExitCode::SUCCESS,
            code: None,
        }
    }

    pub fn with_code(exit: ExitCode, code: &str) -> RunOutcome {
        RunOutcome {
            exit,
            code: Some(code.to_owned()),
        }
    }
}
