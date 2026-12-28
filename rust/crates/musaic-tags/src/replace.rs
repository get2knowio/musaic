//! Replacing a FLAC by a new file written beside it: the one way this crate
//! changes a music file, so that a crash or a power loss at any instant
//! leaves the whole old file or the whole new one.
//!
//! The order is what makes it so: the new file is complete and synced before
//! the rename makes it visible, and the folder is synced after it.
//! - Unix: the rename is atomic, and once the folder is synced it lasts.
//! - Windows: a folder cannot be synced. The new file's bytes are on the disk
//!   before the rename, and NTFS journals the rename, so after a power loss
//!   the name leads to the old file or the new one, both whole; which of the
//!   two is not certain for a save that ended just before.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use sha2::{Digest, Sha256};

/// The steps a crash can fall between, so that a test can look at the files
/// at each one, see that the syncs are made, and have one fail.
pub trait Disk {
    /// Part of the new file has been written.
    fn wrote(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn sync_file(&mut self, file: &File) -> io::Result<()> {
        file.sync_all()
    }

    fn rename(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }

    fn sync_dir(&mut self, dir: &Path) -> io::Result<()> {
        #[cfg(unix)]
        return File::open(dir)?.sync_all();
        #[cfg(not(unix))]
        {
            let _ = dir;
            Ok(())
        }
    }
}

/// The disk itself.
pub struct RealDisk;

impl Disk for RealDisk {}

/// The longest file name every supported filesystem takes, in bytes.
const MAX_NAME: usize = 255;

pub(crate) fn hex(digest: &[u8]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// The hidden name beside `path` for its new file: `.<name>.<purpose>.tmp`,
/// or a digest for `<name>` where that leaves no room for the addition.
pub(crate) fn temporary(path: &Path, purpose: &str) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let whole = format!(".{name}.{purpose}.tmp");
    path.with_file_name(if whole.len() <= MAX_NAME {
        whole
    } else {
        format!(".{}.{purpose}.tmp", hex(&Sha256::digest(&name)))
    })
}

/// What tells the file replaced is still the one copied.
#[derive(Debug)]
pub(crate) struct Seen {
    file: same_file::Handle,
    len: u64,
    modified: SystemTime,
}

impl Seen {
    pub(crate) fn of(path: &Path) -> io::Result<Seen> {
        let meta = fs::symlink_metadata(path)?;
        Ok(Seen {
            file: same_file::Handle::from_path(path)?,
            len: meta.len(),
            modified: meta.modified()?,
        })
    }
}

/// Rename `tmp`, complete, synced and closed, over `path`. `false`, with
/// nothing done, when `path` is no longer the file `seen` was taken of:
/// another program's edit since would be lost.
pub(crate) fn put_in_place(
    disk: &mut dyn Disk,
    tmp: &Path,
    path: &Path,
    seen: Seen,
) -> io::Result<bool> {
    let now = match Seen::of(path) {
        Ok(now) => now,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    if now.file != seen.file || now.len != seen.len || now.modified != seen.modified {
        return Ok(false);
    }
    // Windows will not replace a file that is held open.
    drop((now, seen));
    disk.rename(tmp, path)?;
    if let Some(dir) = path.parent() {
        // The new file is in place and whole either way.
        let _ = disk.sync_dir(dir);
    }
    Ok(true)
}

/// The saves under way in this process, by folder.
static UNDER_WAY: Mutex<BTreeMap<PathBuf, Vec<OsString>>> = Mutex::new(BTreeMap::new());

/// The temporary file of one tag save. Dropped, the file is removed; after
/// the rename there is none.
#[derive(Debug)]
pub(crate) struct SaveTemp {
    pub(crate) path: PathBuf,
    folder: PathBuf,
    name: OsString,
}

impl SaveTemp {
    /// Claim the temporary name of `target`. What an earlier crash left in
    /// the folder is removed first: each is as large as a track. Only names
    /// this app gives are touched, and none while another save works there.
    pub(crate) fn claim(target: &Path) -> io::Result<SaveTemp> {
        let path = temporary(target, "musaic-tags");
        let folder = target.parent().unwrap_or(Path::new("")).to_path_buf();
        // One key per folder however it was reached.
        let folder = fs::canonicalize(&folder).unwrap_or(folder);
        let name = path.file_name().unwrap_or_default().to_os_string();
        let mut under_way = UNDER_WAY.lock().unwrap_or_else(PoisonError::into_inner);
        let here = under_way.entry(folder.clone()).or_default();
        if here.contains(&name) {
            return Err(io::Error::new(
                io::ErrorKind::ResourceBusy,
                "the file is being saved already",
            ));
        }
        if here.is_empty() {
            remove_leftovers(&folder);
        }
        // Never reused: it may carry attributes of its own.
        let _ = fs::remove_file(&path);
        here.push(name.clone());
        Ok(SaveTemp { path, folder, name })
    }
}

impl Drop for SaveTemp {
    fn drop(&mut self) {
        let mut under_way = UNDER_WAY.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = fs::remove_file(&self.path);
        if let Some(here) = under_way.get_mut(&self.folder) {
            here.retain(|p| *p != self.name);
            if here.is_empty() {
                under_way.remove(&self.folder);
            }
        }
    }
}

fn remove_leftovers(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        // Not a link's target, nor a folder of that name.
        if entry
            .file_name()
            .to_str()
            .is_some_and(musaic_scan::is_save_temp)
            && entry.file_type().is_ok_and(|t| t.is_file())
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}
