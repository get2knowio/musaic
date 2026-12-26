//! Who may open a database file while a restore replaces it.
//!
//! A restore moves the live file aside and puts another in its place. An open
//! in between would find no file, or the old one's WAL being moved away, and on
//! Windows would keep the file from being moved. Not every user of the database
//! holds the app's locks over it (reads do not), so it is settled here, where
//! every connection is made: an open waits for the replacement, and the
//! replacement for the opens under way.
//!
//! Neither can wait for the other in a circle, whatever locks their threads
//! hold: an open under way takes no lock, and the thread that replaces the file
//! takes none either while it does ([`crate::backup::restore_from`]); its own
//! opens pass. A connection already open is no matter of this module: SQLite
//! goes on reading the file it opened.

use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::thread::ThreadId;

struct File {
    path: PathBuf,
    /// Opens under way.
    opening: usize,
    /// Opens that wait for the replacement.
    waiting: usize,
    replacing: Option<ThreadId>,
}

/// The files in use now, by the path they are opened by: the app has one
/// spelling of it.
static FILES: Mutex<Vec<File>> = Mutex::new(Vec::new());
static CHANGED: Condvar = Condvar::new();

fn files() -> MutexGuard<'static, Vec<File>> {
    FILES.lock().unwrap_or_else(|p| p.into_inner())
}

fn wait(files: MutexGuard<'static, Vec<File>>) -> MutexGuard<'static, Vec<File>> {
    CHANGED.wait(files).unwrap_or_else(|p| p.into_inner())
}

fn entry<'a>(files: &'a mut Vec<File>, path: &Path) -> &'a mut File {
    let at = files.iter().position(|f| f.path == path);
    let at = at.unwrap_or_else(|| {
        files.push(File {
            path: path.to_path_buf(),
            opening: 0,
            waiting: 0,
            replacing: None,
        });
        files.len() - 1
    });
    &mut files[at]
}

fn tidy(files: &mut Vec<File>) {
    files.retain(|f| f.opening > 0 || f.waiting > 0 || f.replacing.is_some());
    CHANGED.notify_all();
}

/// Held while a connection is being opened and configured. Not to be taken
/// twice by one thread.
pub(crate) struct Opening(Option<PathBuf>);

/// Wait until no other thread is replacing the file at `path`.
pub(crate) fn opening(path: &Path) -> Opening {
    let me = std::thread::current().id();
    let mut files = files();
    if entry(&mut files, path).replacing == Some(me) {
        return Opening(None);
    }
    entry(&mut files, path).waiting += 1;
    while entry(&mut files, path).replacing.is_some() {
        files = wait(files);
    }
    let file = entry(&mut files, path);
    file.waiting -= 1;
    file.opening += 1;
    Opening(Some(path.to_path_buf()))
}

impl Drop for Opening {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            let mut files = files();
            entry(&mut files, path).opening -= 1;
            tidy(&mut files);
        }
    }
}

/// Held while the file is replaced.
pub(crate) struct Replacing(PathBuf);

/// Keep new opens of `path` out, and wait for those under way.
pub(crate) fn replacing(path: &Path) -> Replacing {
    let mut files = files();
    while entry(&mut files, path).replacing.is_some() {
        files = wait(files);
    }
    entry(&mut files, path).replacing = Some(std::thread::current().id());
    while entry(&mut files, path).opening > 0 {
        files = wait(files);
    }
    Replacing(path.to_path_buf())
}

impl Drop for Replacing {
    fn drop(&mut self) {
        let mut files = files();
        entry(&mut files, &self.0).replacing = None;
        tidy(&mut files);
    }
}

/// How many opens of `path` wait for its replacement.
#[cfg(test)]
pub(crate) fn waiting(path: &Path) -> usize {
    files()
        .iter()
        .find(|f| f.path == path)
        .map_or(0, |f| f.waiting)
}
