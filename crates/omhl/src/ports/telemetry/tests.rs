use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use super::{rewrite, write_line};

const NOW: u64 = 1_800_000_000 * 1_000_000_000;

struct Replaced {
    folder: TempDir,
    path: PathBuf,
    /// A second name of the file `held` opened: it shows whether a line reached the old file.
    old: PathBuf,
    held: File,
}

/// The file was replaced by a cleanup after `held` opened the one at `path`.
fn replaced() -> Replaced {
    let folder = TempDir::new().expect("the folder is created");
    let path = folder.path().join("telemetry.jsonl");
    let old = folder.path().join("old");
    let other = folder.path().join("replacement");
    let mut held = File::options()
        .append(true)
        .create(true)
        .open(&path)
        .expect("the file is opened for append");

    held.write_all(b"old\n").expect("the old file is written");
    fs::hard_link(&path, &old).expect("the old file keeps a second name");
    fs::write(&other, b"replacement\n").expect("the replacement is written");
    fs::rename(&other, &path).expect("the replacement takes the path");

    Replaced {
        folder,
        path,
        old,
        held,
    }
}

fn content_at(path: &Path) -> Vec<u8> {
    fs::read(path).expect("the file is read")
}

#[test]
fn it_should_write_no_line_through_a_handle_of_the_file_a_cleanup_replaced() {
    let replaced = replaced();

    let written = write_line(&replaced.held, &replaced.path, b"late line\n");

    assert_eq!(written, None);
    assert_eq!(content_at(&replaced.path), b"replacement\n");
    assert_eq!(content_at(&replaced.old), b"old\n");
}

#[test]
fn it_should_not_rewrite_the_file_a_cleanup_replaced_through_a_second_handle() {
    let replaced = replaced();
    replaced
        .held
        .lock()
        .expect("the second handle takes the lock");

    let outcome = rewrite(&replaced.held, &replaced.path, NOW);

    assert!(outcome.is_ok(), "{outcome:?}");
    assert_eq!(content_at(&replaced.path), b"replacement\n");
    assert_eq!(content_at(&replaced.old), b"old\n");
    assert_eq!(
        fs::read_dir(replaced.folder.path())
            .expect("the folder is read")
            .count(),
        2,
        "the replaced file and the old one stay, and no scratch file is left"
    );
}
