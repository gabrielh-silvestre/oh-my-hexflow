use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Tira a leitura da pasta até o fim do escopo.
pub struct Unreadable(PathBuf);

impl Unreadable {
    /// Falha quando o processo ignora permissões (root): sem a pasta ilegível o teste não prova nada.
    pub fn new(dir: &Path) -> Unreadable {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o000)).expect("permissions change");
        let guard = Unreadable(dir.to_owned());

        assert!(
            fs::read_dir(dir).is_err(),
            "{} must be unreadable; run the tests as a non-root user",
            dir.display()
        );
        guard
    }
}

impl Drop for Unreadable {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
    }
}
