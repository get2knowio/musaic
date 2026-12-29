//! Who may open a database file while a restore replaces it.
//!
//! A restore moves the live file aside and puts another in its place. An open
//! in between would find no file, or the old one's WAL being moved away. A
//! connection still open on the old file is in the way as well: Windows does
//! not move a file with a handle on it, and elsewhere the last connection to
//! close removes the WAL and its index by their names. SQLite looks whether the
//! file was moved only before it folds the WAL, so a close under way while the
//! files are replaced removes the restored database's WAL, and what was
//! committed to it. Not every user of the database holds
//! the app's locks over it (reads do not), so it is settled here, where every
//! connection is made, in two steps:
//!
//! 1. The file is still whole, and the replacement waits for the connections
//!    others have to close. A new open waits, except one by a thread that has a
//!    connection already: it could not close that one before it has its answer.
//! 2. Once they are closed, the file is replaced, and every open but the
//!    replacing thread's own waits. If one is still open when [`DRAIN_BUDGET`]
//!    is over, there is no second step: the restore is refused, with nothing
//!    changed, on every platform.
//!
//! Only connections of this process are counted. Whether another program has the
//! file open is asked of SQLite's locks once ours are closed (`held_elsewhere`
//! in `backup.rs`).
//!
//! Nothing waits here for good, whatever locks its thread holds: the first step
//! is bounded, an open under way takes no lock of the app's, and the thread that
//! replaces the file takes none while it does
//! ([`crate::backup::restore_from`]). [`Replacing`] ends both steps on every
//! way out.

use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use rusqlite::Connection;
use rusqlite::functions::FunctionFlags;

/// How long a replacement waits for the connections of others to close.
pub(crate) const DRAIN_BUDGET: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Waiting for connections to close; the file is whole, and stays so if
    /// they do not.
    Draining,
    /// There may be no file.
    Moving,
}

struct File {
    path: PathBuf,
    /// Opens under way.
    opening: usize,
    /// Opens that wait for the replacement.
    waiting: usize,
    /// The thread that opened each open connection.
    connections: Vec<ThreadId>,
    replacing: Option<(ThreadId, Step)>,
}

impl File {
    fn lets_in(&self, thread: ThreadId) -> bool {
        match self.replacing {
            None => true,
            Some((_, Step::Draining)) => self.connections.contains(&thread),
            Some((_, Step::Moving)) => false,
        }
    }
}

/// The files in use now, by the path they are opened by: the app has one
/// spelling of it.
static FILES: Mutex<Vec<File>> = Mutex::new(Vec::new());
static CHANGED: Condvar = Condvar::new();

fn me() -> ThreadId {
    std::thread::current().id()
}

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
            connections: Vec::new(),
            replacing: None,
        });
        files.len() - 1
    });
    &mut files[at]
}

fn tidy(files: &mut Vec<File>) {
    files.retain(|f| {
        f.opening > 0 || f.waiting > 0 || !f.connections.is_empty() || f.replacing.is_some()
    });
    CHANGED.notify_all();
}

/// Held while a connection is being opened and configured. Not to be taken
/// twice by one thread.
pub(crate) struct Opening(Option<PathBuf>);

/// Wait until the file at `path` may be opened.
pub(crate) fn opening(path: &Path) -> Opening {
    let me = me();
    let mut files = files();
    if entry(&mut files, path)
        .replacing
        .is_some_and(|(by, _)| by == me)
    {
        return Opening(None);
    }
    entry(&mut files, path).waiting += 1;
    while !entry(&mut files, path).lets_in(me) {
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

/// One open connection, for as long as it lives.
struct Open(PathBuf, ThreadId);

impl Drop for Open {
    fn drop(&mut self) {
        let mut files = files();
        let connections = &mut entry(&mut files, &self.0).connections;
        if let Some(at) = connections.iter().position(|t| *t == self.1) {
            connections.swap_remove(at);
        }
        tidy(&mut files);
    }
}

/// Count `conn` until it is closed. The caller holds its [`Opening`].
///
/// The count hangs on an SQL function nobody calls: SQLite drops a connection's
/// functions once it has closed its files, so this needs no type of its own
/// around every connection.
pub(crate) fn count(conn: &Connection, path: &Path) -> rusqlite::Result<()> {
    let open = Open(path.to_path_buf(), me());
    entry(&mut files(), path).connections.push(open.1);
    conn.create_scalar_function(
        "musaic_connection",
        0,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DIRECTONLY,
        move |_| {
            let _ = &open;
            Ok(true)
        },
    )
}

/// Held while the file is replaced.
pub(crate) struct Replacing(PathBuf);

/// Keep new opens of `path` out. The file is not to be touched before
/// [`Replacing::drain`].
pub(crate) fn replacing(path: &Path) -> Replacing {
    let mut files = files();
    while entry(&mut files, path).replacing.is_some() {
        files = wait(files);
    }
    entry(&mut files, path).replacing = Some((me(), Step::Draining));
    Replacing(path.to_path_buf())
}

impl Replacing {
    /// Wait until no more than `own` connections are open, the caller's, at
    /// most `budget`, and then keep every open out. When it answers `false`
    /// one is still open (or being opened) and the file must not be touched.
    pub(crate) fn drain(&self, own: usize, budget: Duration) -> bool {
        let deadline = Instant::now() + budget;
        let mut files = files();
        loop {
            let file = entry(&mut files, &self.0);
            if file.opening == 0 && file.connections.len() <= own {
                file.replacing = Some((me(), Step::Moving));
                return true;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            files = CHANGED
                .wait_timeout(files, left)
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
    }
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
