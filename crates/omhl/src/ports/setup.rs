//! Escritas em disco do `omhl setup`.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::project::layout::{TMP_PREFIX, TMP_SUFFIX};

const SCRATCH_DB: &str = "omhl.db";
/// O banco e os arquivos que o SQLite deixa ao lado dele.
const SCRATCH_FILES: [&str; 4] = [SCRATCH_DB, "omhl.db-wal", "omhl.db-shm", "omhl.db-journal"];

/// O arquivo aparece inteiro ou não aparece: grava num temporário ao lado e troca por `rename`.
pub fn write_whole(path: &Path, content: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let temp = dir.join(format!("{TMP_PREFIX}{}{TMP_SUFFIX}", unique()));
    let written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .and_then(|mut file| {
            file.write_all(content)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&temp, path));
    if written.is_err() {
        // O erro da gravação é o que importa; falhar ao limpar o temporário não o muda.
        let _ = fs::remove_file(&temp);
    }

    written
}

fn unique() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();

    format!("{}-{nanos}", std::process::id())
}

/// Pasta temporária privada de um banco descartável, removida quando sai de escopo.
pub struct ScratchDir {
    path: PathBuf,
}

impl ScratchDir {
    /// O erro leva o caminho que não pôde ser criado.
    pub fn create() -> Result<ScratchDir, (PathBuf, io::Error)> {
        let path = std::env::temp_dir().join(format!("omhl-setup-{}", unique()));
        match DirBuilder::new().mode(0o700).create(&path) {
            Ok(()) => Ok(ScratchDir { path }),
            Err(error) => Err((path, error)),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn db_path(&self) -> PathBuf {
        self.path.join(SCRATCH_DB)
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        // Uma sobra no temporário do sistema não afeta o projeto: as falhas são ignoradas.
        for name in SCRATCH_FILES {
            let _ = fs::remove_file(self.path.join(name));
        }
        let _ = fs::remove_dir(&self.path);
    }
}
