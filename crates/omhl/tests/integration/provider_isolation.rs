//! CA-019 com a EMD-034: só o adaptador do GitHub nomeia e inicia o `gh`; o reconhecedor do Bash
//! só o lê como texto de um comando.

use crate::support;

use std::path::PathBuf;

use std::time::Duration;

use omhl::ports::process::ProcessRunner;
use omhl::ports::provider::GhProvider;
use omhl::provider::{Provider, ProviderError};
use omhl::runner::{CommandRunner, RunError, RunReport, RunSpec};

/// Repassa ao `ProcessRunner` real trocando o programa por um script que dorme, sem mexer no `PATH` do teste.
struct SleepingGh {
    script: PathBuf,
}

impl CommandRunner for SleepingGh {
    fn run(&self, spec: &RunSpec) -> Result<RunReport, RunError> {
        let mut spec = spec.clone();
        spec.argv[0] = self.script.display().to_string();

        ProcessRunner::new().run(&spec)
    }
}

#[test]
fn it_should_end_a_sleeping_gh_at_the_injected_limit_as_a_timeout() {
    let dir = tempfile::TempDir::new().expect("a folder is created");
    let script = dir.path().join("gh");
    support::git::write_executable(&script, "#!/bin/sh\nsleep 30\n");
    let runner = SleepingGh { script };

    let checked = GhProvider::new(&runner, "github.com", Duration::from_millis(200)).preflight();

    assert_eq!(checked, Err(ProviderError::Timeout));
}
