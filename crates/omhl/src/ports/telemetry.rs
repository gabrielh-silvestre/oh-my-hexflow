//! The telemetry file: the switch of the main checkout, the append, the cleanup and the read.

mod otlp;

use std::fs::{self, File, TryLockError};
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Seek, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::ports::files::{open_for_append, open_for_read, read_followed_regular_utf8};
use crate::project::layout::{EXT_FILE_MAX_BYTES, OMHL_DIR, WORKFLOW_FILE};
use crate::telemetry::{Compacted, Event, compact, is_due};

/// Far above any line omhl writes: only the first line is read to decide on a cleanup.
const HEAD_MAX_BYTES: u64 = 64 * 1024;
const SCRATCH_SUFFIX: &str = ".tmp";

/// The `workflow.toml` of the main checkout, empty when absent, read without starting git.
pub(crate) fn main_workflow(root: &Path) -> io::Result<String> {
    let path = main_project(root)?.join(OMHL_DIR).join(WORKFLOW_FILE);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error),
        Ok(_) => read_followed_regular_utf8(&path, EXT_FILE_MAX_BYTES).map_err(io::Error::other),
    }
}

/// The folder of the main checkout that matches `root`, found through `.git` and `commondir`.
fn main_project(root: &Path) -> io::Result<PathBuf> {
    for checkout in root.ancestors() {
        let dot_git = checkout.join(".git");
        let metadata = match fs::metadata(&dot_git) {
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            found => found?,
        };
        if metadata.is_dir() {
            break;
        }
        let text =
            read_followed_regular_utf8(&dot_git, EXT_FILE_MAX_BYTES).map_err(io::Error::other)?;
        let git_dir = text
            .strip_prefix("gitdir:")
            .ok_or_else(|| io::Error::from(ErrorKind::InvalidData))?;
        let git_dir = checkout.join(git_dir.trim());
        let commondir = git_dir.join("commondir");
        // Sem `commondir` é um submódulo ou um repositório separado: ele é o principal.
        if !commondir.try_exists()? && git_dir.is_dir() {
            break;
        }
        let common =
            read_followed_regular_utf8(&commondir, EXT_FILE_MAX_BYTES).map_err(io::Error::other)?;
        let common = fs::canonicalize(git_dir.join(common.trim()))?;
        // Um repositório bare não tem checkout principal.
        let (Some(main), true) = (common.parent(), common.ends_with(".git")) else {
            break;
        };
        let inside = root.strip_prefix(checkout).map_err(io::Error::other)?;

        return Ok(main.join(inside));
    }

    Ok(root.to_path_buf())
}

/// Appends one line without ever waiting; `false` means the event was dropped.
pub(crate) fn append(path: &Path, event: &Event) -> bool {
    let Some(line) = otlp::encode(event) else {
        return false;
    };
    // Uma segunda troca do arquivo entre o `open` e o lock descarta o evento.
    for _ in 0..2 {
        let Ok(file) = open_for_append(path) else {
            return false;
        };
        if let Some(written) = write_line(&file, path, &line) {
            return written;
        }
    }

    false
}

/// `None` when the file was replaced after it was opened: the caller opens the path again.
fn write_line(mut file: &File, path: &Path, line: &[u8]) -> Option<bool> {
    if file.try_lock_shared().is_err() {
        return Some(false);
    }

    is_at(file, path).then(|| file.write(line).is_ok_and(|written| written == line.len()))
}

/// Whether the open file is still the one at `path`: a cleanup may have replaced it.
fn is_at(file: &File, path: &Path) -> bool {
    let (Ok(open), Ok(current)) = (file.metadata(), fs::metadata(path)) else {
        return false;
    };

    (open.dev(), open.ino()) == (current.dev(), current.ino())
}

/// Rewrites the file once a UTC day, folding old lines; gives up when the lock is busy.
pub(crate) fn clean(path: &Path, now_ns: u64) -> io::Result<()> {
    let Ok(file) = open_for_read(path) else {
        return Ok(());
    };
    if !is_due(first_event(&file)?.as_ref(), now_ns) {
        return Ok(());
    }
    match file.try_lock() {
        Ok(()) => rewrite(&file, path, now_ns),
        Err(TryLockError::WouldBlock) => Ok(()),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

fn first_event(file: &File) -> io::Result<Option<Event>> {
    let mut line = Vec::new();
    BufReader::new(file.take(HEAD_MAX_BYTES)).read_until(b'\n', &mut line)?;

    Ok(otlp::decode(line.trim_ascii_end()))
}

/// Runs under the exclusive lock of `file`.
fn rewrite(mut file: &File, path: &Path, now_ns: u64) -> io::Result<()> {
    let held = Instant::now();
    // Quem já segurava o arquivo antigo não pode regravá-lo por cima do novo.
    if !is_at(file, path) {
        return Ok(());
    }
    let mut bytes = Vec::new();
    file.rewind()?;
    file.read_to_end(&mut bytes)?;
    let lines = split_lines(&bytes)
        .map(|line| (line.to_vec(), otlp::decode(line)))
        .collect();
    let Compacted { totals, kept } = compact(lines, now_ns);

    let mut text = otlp::encode(&Event::Head { at_ns: now_ns }).unwrap_or_default();
    for total in totals {
        // Um total que não se escreve perderia dados: a limpeza desiste.
        let line = otlp::encode(&Event::Total(total))
            .ok_or_else(|| io::Error::from(ErrorKind::InvalidData))?;
        text.extend(line);
    }
    for line in kept {
        text.extend(line);
        text.push(b'\n');
    }

    let mut scratch = path.as_os_str().to_owned();
    scratch.push(SCRATCH_SUFFIX);
    let scratch = PathBuf::from(scratch);
    // Sobra de uma limpeza interrompida.
    let _ = fs::remove_file(&scratch);
    let mut new = open_for_append(&scratch)?;
    let replaced = new
        .write_all(&text)
        .and_then(|()| new.sync_all())
        .and_then(|()| fs::rename(&scratch, path));
    if let Err(error) = replaced {
        let _ = fs::remove_file(&scratch);
        return Err(error);
    }
    let held_ms = u64::try_from(held.elapsed().as_millis()).unwrap_or(u64::MAX);
    let cleanup = Event::Cleanup {
        at_ns: now_ns,
        held_ms,
    };
    if let Some(line) = otlp::encode(&cleanup) {
        new.write_all(&line)?;
    }

    Ok(())
}

/// The events of the file and how many lines omhl could not read.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Contents {
    pub events: Vec<Event>,
    pub unreadable: u64,
}

/// `None` when there is no file.
pub(crate) fn read(path: &Path) -> io::Result<Option<Contents>> {
    let mut file = match open_for_read(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        opened => opened?,
    };
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let mut contents = Contents::default();
    for line in split_lines(&bytes) {
        match otlp::decode_known(line) {
            Some(event) => contents.events.push(event),
            None => contents.unreadable += 1,
        }
    }

    Ok(Some(contents))
}

fn split_lines(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes
        .split_inclusive(|byte| *byte == b'\n')
        .map(|line| line.strip_suffix(b"\n").unwrap_or(line))
}

#[cfg(test)]
mod tests;
