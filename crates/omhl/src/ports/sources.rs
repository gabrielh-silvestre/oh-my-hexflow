//! The files a source points at, and the work tree they belong to.

use std::path::{Component, Path, PathBuf};

use hexlog::fact::FILE_SOURCE_MAX_BYTES;

use crate::ports::files::read_followed_regular_utf8;
use crate::ports::git::GitProbe;
use crate::ports::paths::resolve_physical;
use crate::probe::ProbeError;

/// A regular file that resolves inside the project folder.
pub(crate) struct ProjectFile {
    pub(crate) path: PathBuf,
    /// Root of the work tree of the project folder; `None` outside a repository.
    folder_tree: Option<PathBuf>,
    file_tree: Option<PathBuf>,
}

impl ProjectFile {
    pub(crate) fn find(folder: &Path, cited: &str) -> Option<ProjectFile> {
        let folder = resolve_physical(&std::path::absolute(folder).ok()?).ok()?;
        let path = resolve_physical(&folder.join(cited)).ok()?;
        if !path.starts_with(&folder) || !path.is_file() {
            return None;
        }

        Some(ProjectFile {
            folder_tree: work_tree_of(&folder),
            file_tree: work_tree_of(&path),
            path,
        })
    }

    /// The folder to run in, when `cited` does not name the file relative to its own work tree.
    pub(crate) fn unreachable_from(&self, cited: &str) -> Option<&Path> {
        let cited = Path::new(cited);
        let foreign = self.folder_tree.is_some() && self.file_tree != self.folder_tree;
        let indirect =
            cited.is_absolute() || cited.components().any(|part| part == Component::ParentDir);

        (foreign || indirect).then(|| {
            self.file_tree
                .as_deref()
                .unwrap_or_else(|| self.path.parent().unwrap_or(&self.path))
        })
    }

    pub(crate) fn read(&self) -> Result<String, &'static str> {
        read_followed_regular_utf8(&self.path, FILE_SOURCE_MAX_BYTES)
    }
}

fn work_tree_of(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .find(|folder| folder.join(".git").exists())
        .map(Path::to_path_buf)
}

/// `None` outside a repository and before its first commit.
pub(crate) fn head_commit(folder: &Path) -> Result<Option<String>, ProbeError> {
    let folder = std::path::absolute(folder).unwrap_or_else(|_| folder.to_path_buf());
    if work_tree_of(&folder).is_none() {
        return Ok(None);
    }

    GitProbe::new(&folder).ref_commit("HEAD")
}
