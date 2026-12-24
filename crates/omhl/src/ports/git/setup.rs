//! O que o `omhl setup` lê e grava no git da pasta nova.

use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use super::{GitProbe, RawOutput, error, git_error, text_line, utf8_output};
use crate::probe::ProbeError;

/// Commit com assinatura ou gancho morto no meio deixa `index.lock`: o limite é folgado.
const WRITE_TIMEOUT: Duration = Duration::from_secs(60);
/// Só escolhem quais arquivos de configuração o git lê: a conferência e o commit leem os mesmos.
const CONFIG_ENV: [&str; 3] = [
    "GIT_CONFIG_GLOBAL",
    "GIT_CONFIG_SYSTEM",
    "GIT_CONFIG_NOSYSTEM",
];
/// Assinar o commit precisa do agente e do chaveiro da pessoa.
const SIGNING_ENV: [&str; 3] = ["SSH_AUTH_SOCK", "GNUPGHOME", "GPG_TTY"];
/// Um `GIT_DIR` que não existe faz o git ler só a configuração global e a do sistema.
const NO_REPOSITORY: &str = "/dev/null/omhl-no-repository";
const WRITE_MESSAGE_CHARS: usize = 2000;
const MAIN_REF: &str = "refs/heads/main";
const HEADS_PREFIX: &str = "refs/heads/";

impl GitProbe {
    fn configured(&self, args: &[&str]) -> Command {
        let mut command = self.git(args);
        keep_env(&mut command, &CONFIG_ENV);
        command
    }

    /// Falso também para um `.git` pela metade, em que o git responderia pelo repositório pai.
    pub fn has_own_repository(&self) -> Result<bool, ProbeError> {
        let output = self.run(self.configured(&["rev-parse", "--show-toplevel"]))?;
        if !output.status.success() {
            return match String::from_utf8_lossy(&output.stderr).contains("not a git repository") {
                true => Ok(false),
                false => Err(git_error(&output)),
            };
        }
        let top = text_line(output.stdout)?;
        let canonical = |path: &Path| fs::canonicalize(path).ok();

        Ok(canonical(Path::new(&top)) == canonical(&self.dir))
    }

    /// Sem repositório próprio (`own = false`) nada do repositório pai entra na resposta.
    pub fn config_value(&self, key: &str, own: bool) -> Result<Option<String>, ProbeError> {
        let mut command = self.configured(&["config", "--get", key]);
        if !own {
            command.env("GIT_DIR", NO_REPOSITORY);
        }
        let output = self.run(command)?;
        match answered(&output)? {
            true => text_line(output.stdout).map(Some),
            false => Ok(None),
        }
    }

    pub fn head_exists(&self) -> Result<bool, ProbeError> {
        let output = self.run(self.configured(&["rev-parse", "--verify", "-q", "HEAD"]))?;
        answered(&output)
    }

    /// `None` com o HEAD solto.
    pub fn head_branch(&self) -> Result<Option<String>, ProbeError> {
        let output = self.run(self.configured(&["symbolic-ref", "-q", "HEAD"]))?;
        if !answered(&output)? {
            return Ok(None);
        }
        let full = text_line(output.stdout)?;

        Ok(Some(
            full.strip_prefix(HEADS_PREFIX).unwrap_or(&full).to_owned(),
        ))
    }

    /// Nomes do nível de cima do HEAD, que tem de existir.
    pub fn head_entries(&self) -> Result<Vec<OsString>, ProbeError> {
        let stdout = self.run_ok(self.configured(&["ls-tree", "--name-only", "-z", "HEAD"]))?;

        Ok(utf8_output(stdout)?
            .split_terminator('\0')
            .map(OsString::from)
            .collect())
    }

    pub fn untracked(&self) -> Result<Vec<String>, ProbeError> {
        let stdout = self.run_ok(self.configured(&[
            "status",
            "--porcelain",
            "-z",
            "--untracked-files=normal",
        ]))?;

        Ok(String::from_utf8_lossy(&stdout)
            .split_terminator('\0')
            .filter_map(|record| record.strip_prefix("?? "))
            .map(str::to_owned)
            .collect())
    }

    fn write_git(&self, args: &[&str], paths: &[OsString]) -> Result<(), ProbeError> {
        let mut command = self.base_command();
        command.arg("--literal-pathspecs").args(args);
        if !paths.is_empty() {
            command.arg("--").args(paths);
        }
        keep_env(&mut command, &CONFIG_ENV);
        keep_env(&mut command, &SIGNING_ENV);
        let output = self.clone().with_timeout(WRITE_TIMEOUT).run(command)?;
        if output.status.success() {
            return Ok(());
        }
        let said = match output.stderr.is_empty() {
            true => &output.stdout,
            false => &output.stderr,
        };
        let message: String = String::from_utf8_lossy(said)
            .trim()
            .chars()
            .take(WRITE_MESSAGE_CHARS)
            .collect();

        Err(error(message))
    }

    /// Cria o repositório, completa um pela metade e não muda um completo.
    pub fn init_repository(&self) -> Result<(), ProbeError> {
        self.write_git(&["init"], &[])
    }

    pub fn point_head_at_main(&self) -> Result<(), ProbeError> {
        self.write_git(&["symbolic-ref", "HEAD", MAIN_REF], &[])
    }

    /// Só os caminhos dados entram no commit: o que já estava preparado continua no índice.
    pub fn commit_paths(&self, paths: &[OsString], message: &str) -> Result<(), ProbeError> {
        self.write_git(&["add"], paths)?;
        self.write_git(&["commit", "-m", message], paths)
    }
}

/// Saída 0 é sim e 1 é não; qualquer outra é falha de leitura.
fn answered(output: &RawOutput) -> Result<bool, ProbeError> {
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(git_error(output)),
    }
}

fn keep_env(command: &mut Command, keys: &[&str]) {
    for key in keys {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
}
