use std::time::Instant;

use crate::ports::git::restrict_env;
use crate::ports::meter;
use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const SAMPLE_SUFFIX: &str = ".sample";
const SCRIPT_MODE: u32 = 0o755;
const HOOKS_DIR_MODE: u32 = 0o700;

/// Grava num temporário `create_new` (não segue um link plantado) e troca por `rename`, que também
/// substitui um link no lugar do script em vez de escrever através dele.
fn write_script(dir: &Path, name: &str, content: &str) -> io::Result<()> {
    let temp = dir.join(format!(".{name}.tmp-{}", std::process::id()));
    match fs::remove_file(&temp) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(SCRIPT_MODE)
        .open(&temp)?;
    let written = fill_and_rename(&mut file, &temp, &dir.join(name), content);
    if written.is_err() {
        // O erro da gravação é o que importa; falhar ao limpar o temporário não o muda.
        let _ = fs::remove_file(&temp);
    }

    written
}

fn fill_and_rename(
    file: &mut fs::File,
    temp: &Path,
    target: &Path,
    content: &str,
) -> io::Result<()> {
    // O modo do `open` passa pelo `umask`; o `fchmod` garante o 0755 mesmo com `umask 077`.
    file.set_permissions(fs::Permissions::from_mode(SCRIPT_MODE))?;
    file.write_all(content.as_bytes())?;
    file.sync_all()?;

    fs::rename(temp, target)
}

/// Os hooks compartilhados guardam o caminho de um binário só; o instalado só em alguns projetos tem a própria pasta.
pub fn own_hooks_dir() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.join("git-hooks");

    dir.is_dir().then_some(dir)
}

pub struct GitHooks {
    root: PathBuf,
    program: OsString,
}

impl GitHooks {
    pub fn new(root: &Path) -> GitHooks {
        GitHooks {
            root: root.to_path_buf(),
            program: OsString::from("git"),
        }
    }
    pub fn with_program(self, program: impl Into<OsString>) -> GitHooks {
        GitHooks {
            program: program.into(),
            ..self
        }
    }

    fn git(&self, args: &[&OsStr]) -> Result<Output, String> {
        let started = Instant::now();
        let mut command = Command::new(&self.program);
        restrict_env(&mut command);
        // Só escolhem quais arquivos de configuração o git lê.
        for key in [
            "GIT_CONFIG_GLOBAL",
            "GIT_CONFIG_SYSTEM",
            "GIT_CONFIG_NOSYSTEM",
        ] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        let output = command
            .arg("-C")
            .arg(&self.root)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| error.to_string());
        meter::child("git".as_ref(), started);
        output
    }

    fn git_line(&self, args: &[&OsStr]) -> Result<String, String> {
        let output = self.git(args)?;
        if !output.status.success() {
            return Err(stderr_text(&output));
        }

        Ok(stdout_line(&output))
    }
}

fn stdout_line(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout)
        .trim_end_matches('\n')
        .to_owned()
}

fn stderr_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).trim().to_owned()
}

impl GitHooks {
    pub fn resolved_hooks_dir(&self) -> Result<PathBuf, String> {
        let args = ["rev-parse", "--path-format=absolute", "--git-path", "hooks"];

        self.git_line(&args.map(OsStr::new)).map(PathBuf::from)
    }

    pub fn configured_hooks_path(&self) -> Result<Option<String>, String> {
        let output = self.git(&["config", "--get", "core.hooksPath"].map(OsStr::new))?;

        match output.status.code() {
            Some(0) => Ok(Some(stdout_line(&output))),
            Some(1) => Ok(None),
            _ => Err(stderr_text(&output)),
        }
    }

    pub fn has_foreign_hooks(&self, dir: &Path) -> bool {
        match fs::read_dir(dir) {
            Ok(entries) => entries
                .flatten()
                .any(|entry| !entry.file_name().to_string_lossy().ends_with(SAMPLE_SUFFIX)),
            Err(error) if error.kind() == ErrorKind::NotFound => false,
            // Pasta que não se lê pode guardar hooks: recusar é o lado seguro.
            Err(_) => true,
        }
    }

    pub fn linked_worktree_roots(&self) -> Result<Vec<PathBuf>, String> {
        let listing = self.git_line(&["worktree", "list", "--porcelain"].map(OsStr::new))?;

        Ok(listing
            .lines()
            .filter_map(|line| line.strip_prefix("worktree "))
            .skip(1)
            .map(PathBuf::from)
            .collect())
    }

    pub fn binary(&self) -> io::Result<PathBuf> {
        std::env::current_exe()
    }

    /// Unreadable tag counts as absent: this only feeds a warning, never a refusal.
    pub fn in_cargo_build_dir(&self, binary: &Path) -> bool {
        let real = fs::canonicalize(binary).unwrap_or_else(|_| binary.to_path_buf());

        real.ancestors().any(|dir| {
            let mut tag = String::new();
            fs::File::open(dir.join("CACHEDIR.TAG"))
                .and_then(|file| file.take(128).read_to_string(&mut tag))
                .is_ok_and(|_| {
                    tag.starts_with("Signature: 8a477f597d28d172789f06886806bc55")
                        && tag.contains("created by cargo")
                })
        })
    }

    pub fn write_scripts(&self, dir: &Path, scripts: &[(&str, String)]) -> io::Result<()> {
        // Pasta que já existe fica com o modo que tinha.
        DirBuilder::new()
            .recursive(true)
            .mode(HOOKS_DIR_MODE)
            .create(dir)?;
        for (name, content) in scripts {
            write_script(dir, name, content)?;
        }

        Ok(())
    }

    pub fn set_local_hooks_path(&self, dir: &Path) -> Result<(), String> {
        let args = ["config", "--local", "core.hooksPath"].map(OsStr::new);

        self.git_line(&[&args[..], &[dir.as_os_str()]].concat())
            .map(drop)
    }

    pub fn canonical(&self, dir: &Path) -> io::Result<PathBuf> {
        fs::canonicalize(dir)
    }
}
