//! Qual é a pasta alvo e em que estado ela está.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::super::error::AppError;
use super::refusal::{folder_not_new, linked_path, parent_missing};
use crate::ports::files::list_sorted_capped;
use crate::ports::git::GitProbe;
use crate::project::layout::{
    DIR_ENTRIES_MAX, DOT_GIT_DIR, GITIGNORE_NAME, NOTES_DIR, OMHL_DIR, TMP_PREFIX, TMP_SUFFIX,
};
use crate::project::marker::MARKER_FILE;

const REQUEST_FILE: &str = "setup-request.json";
pub(super) const PLANS_DIR: &str = "plans";
const ATTRIBUTES_NAME: &str = ".gitattributes";
const KEPT_PREFIXES: [&str; 2] = ["README", "LICENSE"];
pub(super) const MAIN_BRANCH: &str = "main";

pub(super) struct Found {
    pub(super) gitignore: bool,
    pub(super) hidden: Vec<String>,
}

pub(super) enum State {
    Resume,
    Configured,
    New(Found),
}

pub(super) fn request_path(folder: &Path) -> PathBuf {
    folder.join(OMHL_DIR).join(NOTES_DIR).join(REQUEST_FILE)
}

/// Os arquivos da pessoa que o commit inicial leva.
pub(super) fn is_kept_file(name: &str) -> bool {
    name == GITIGNORE_NAME
        || name == ATTRIBUTES_NAME
        || KEPT_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

/// A pasta pode faltar; o pai tem de existir.
pub(super) fn resolve(start: &Path, folder: &Path) -> Result<PathBuf, AppError> {
    let path = std::path::absolute(start.join(folder)).map_err(|_| parent_missing())?;
    // Sem a barra final, um arquivo não passa por pasta que falta.
    let path: PathBuf = path.components().collect();
    let not_a_folder = || folder_not_new(&["the path is not a folder".to_owned()]);
    match fs::metadata(&path) {
        Ok(metadata) if metadata.is_dir() => fs::canonicalize(&path).map_err(|_| not_a_folder()),
        Ok(_) => Err(not_a_folder()),
        // Um link sem destino ocupa o nome.
        Err(_) if fs::symlink_metadata(&path).is_ok() => Err(not_a_folder()),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
                return Err(parent_missing());
            };
            let parent = fs::canonicalize(parent).map_err(|_| parent_missing())?;
            match parent.is_dir() {
                true => Ok(parent.join(name)),
                false => Err(parent_missing()),
            }
        }
        Err(_) => Err(folder_not_new(&["the folder cannot be read".to_owned()])),
    }
}

/// Recusa um link ou algo que não é pasta; o que falta passa.
fn refuse_unless_real_dir(folder: &Path, name: &Path) -> Result<(), AppError> {
    let path = folder.join(name);
    let accepted = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata.is_dir(),
        Err(error) => error.kind() == ErrorKind::NotFound,
    };
    match accepted {
        true => Ok(()),
        false => Err(linked_path(&path, name)),
    }
}

/// Um link aqui levaria leituras e escritas do setup para fora da pasta alvo.
pub(super) fn refuse_linked_records(folder: &Path) -> Result<(), AppError> {
    let omhl = Path::new(OMHL_DIR);
    for name in [
        omhl.to_path_buf(),
        omhl.join(NOTES_DIR),
        omhl.join(PLANS_DIR),
    ] {
        refuse_unless_real_dir(folder, &name)?;
    }

    Ok(())
}

/// O git escreve através de um `.git` que é link, e o commit iria parar em outro repositório.
pub(super) fn refuse_linked_repository(folder: &Path) -> Result<(), AppError> {
    refuse_unless_real_dir(folder, Path::new(DOT_GIT_DIR))
}

/// O pedido guardado vem antes do marcador, e o marcador de uma pasta pai não conta.
pub(super) fn state(folder: &Path) -> Result<State, AppError> {
    if fs::symlink_metadata(request_path(folder)).is_ok() {
        return Ok(State::Resume);
    }
    if fs::symlink_metadata(folder.join(MARKER_FILE)).is_ok() {
        return Ok(State::Configured);
    }
    if !folder.is_dir() {
        return Ok(State::New(Found {
            gitignore: false,
            hidden: Vec::new(),
        }));
    }

    inspect(folder).map(State::New)
}

fn names(dir: &Path) -> Result<Vec<String>, AppError> {
    let entries = list_sorted_capped(dir, DIR_ENTRIES_MAX).map_err(|code| {
        let reason = match code {
            "too-many-entries" => "a folder with too many entries",
            _ => "a folder that cannot be read",
        };
        folder_not_new(&[reason.to_owned()])
    })?;

    Ok(entries
        .iter()
        .map(|name| name.to_string_lossy().into_owned())
        .collect())
}

fn inspect(folder: &Path) -> Result<Found, AppError> {
    let mut found = Vec::new();
    let mut hidden = Vec::new();
    let mut gitignore = false;
    for name in names(folder)? {
        let path = folder.join(&name);
        if name == DOT_GIT_DIR {
            found.extend(foreign_repository(folder)?);
        } else if name == OMHL_DIR {
            if !is_own_omhl_dir(&path)? {
                found.push(name);
            }
        } else if name == GITIGNORE_NAME {
            gitignore = true;
        } else if name.starts_with('.') {
            if name != ATTRIBUTES_NAME {
                hidden.push(name);
            }
        } else if !is_kept_file(&name) || path.is_dir() {
            found.push(name);
        }
    }

    match found.is_empty() {
        true => Ok(Found { gitignore, hidden }),
        false => Err(folder_not_new(&found)),
    }
}

/// Um repositório com commit fora da `main` já é um projeto em andamento.
fn foreign_repository(folder: &Path) -> Result<Option<String>, AppError> {
    let git = GitProbe::new(folder);
    let failed = |error: crate::probe::ProbeError| AppError::probe_failed(&error.message);
    if !git.has_own_repository().map_err(failed)? || !git.head_exists().map_err(failed)? {
        return Ok(None);
    }

    Ok(match git.head_branch().map_err(failed)? {
        Some(branch) if branch == MAIN_BRANCH => None,
        Some(branch) => Some(format!("a git repository with commits on branch {branch}")),
        None => Some("a git repository with a detached HEAD".to_owned()),
    })
}

/// Só o que uma parada no meio da criação da pasta de notas deixa para trás.
/// `refuse_linked_records` já garantiu que `.omhl` e `notes` são pastas reais.
fn is_own_omhl_dir(dir: &Path) -> Result<bool, AppError> {
    let entries = names(dir)?;
    if entries.iter().any(|name| name != NOTES_DIR) {
        return Ok(false);
    }
    if entries.is_empty() {
        return Ok(true);
    }

    Ok(names(&dir.join(NOTES_DIR))?.iter().all(|name| {
        name == GITIGNORE_NAME || (name.starts_with(TMP_PREFIX) && name.ends_with(TMP_SUFFIX))
    }))
}
