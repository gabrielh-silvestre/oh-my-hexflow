//! Os comandos de papel anotados por sessão e as linhas de comando dos processos acima deste.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::Write as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

const MAX_ANCESTORS: usize = 8;

pub(crate) struct Claim {
    pub(crate) path: PathBuf,
    pub(crate) command: String,
}

/// Grava o comando e apaga, em todas as sessões, o que passou da validade. Falhar não é erro: nada se prova sem a anotação.
pub(crate) fn record(root: &Path, session: &[u8], command: &str, ttl: Duration) {
    drop_expired(root, ttl);
    let dir = root.join(hex_sha256(session));
    if DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .is_err()
    {
        return;
    }
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(dir.join(hex_sha256(command.as_bytes())));
    if let Ok(mut file) = file {
        let _ = file.write_all(command.as_bytes());
    }
}

pub(crate) fn live(root: &Path, session: &[u8], ttl: Duration) -> Vec<Claim> {
    let Ok(entries) = fs::read_dir(root.join(hex_sha256(session))) else {
        return Vec::new();
    };

    entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| !expired(path, ttl))
        .filter_map(|path| {
            let command = fs::read_to_string(&path).ok()?;
            Some(Claim { path, command })
        })
        .collect()
}

pub(crate) fn forget(claim: &Claim) {
    let _ = fs::remove_file(&claim.path);
}

fn drop_expired(root: &Path, ttl: Duration) {
    let Ok(sessions) = fs::read_dir(root) else {
        return;
    };
    for session in sessions.filter_map(Result::ok) {
        if let Ok(claims) = fs::read_dir(session.path()) {
            for claim in claims.filter_map(Result::ok) {
                if expired(&claim.path(), ttl) {
                    let _ = fs::remove_file(claim.path());
                }
            }
        }
        // Só sai a pasta vazia.
        let _ = fs::remove_dir(session.path());
    }
}

fn expired(path: &Path, ttl: Duration) -> bool {
    fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|at| at.elapsed().ok())
        .is_some_and(|age| age > ttl)
}

fn hex_sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// As linhas de comando do processo pai para cima, sem passar do `stop`. Sem `/proc`, a lista sai vazia.
pub(crate) fn ancestor_command_lines(parent: u32, stop: Option<u32>) -> Vec<String> {
    let mut lines = Vec::new();
    let mut pid = parent;
    for _ in 0..MAX_ANCESTORS {
        if pid <= 1 || Some(pid) == stop {
            break;
        }
        if let Ok(bytes) = fs::read(format!("/proc/{pid}/cmdline")) {
            lines.push(String::from_utf8_lossy(&bytes).into_owned());
        }
        let Some(next) = parent_of(pid) else { break };
        pid = next;
    }

    lines
}

fn parent_of(pid: u32) -> Option<u32> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // O nome do programa vai entre parênteses e pode ter espaço: os campos começam depois do último `)`.
    let (_, fields) = stat.rsplit_once(')')?;

    fields.split_whitespace().nth(1)?.parse().ok()
}
