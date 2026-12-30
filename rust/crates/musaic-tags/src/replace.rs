//! Replacing a file by a new one written beside it: the one way this crate
//! changes a music file or a cover file, so that a crash or a power loss at
//! any instant leaves the whole old file or the whole new one. A file moved to
//! another volume takes its name in the same way, never onto another file
//! ([`put_new`], used by `musaic-fsops`).
//!
//! The order is what makes it so: the new file is complete and synced before
//! the rename makes it visible, and the folder is synced after it.
//! - Unix: the rename is atomic, and once the folder is synced it lasts.
//! - Windows: a folder cannot be synced. The new file's bytes are on the disk
//!   before the rename, and NTFS journals the rename, so after a power loss
//!   the name leads to the old file or the new one, both whole; which of the
//!   two is not certain for a save that ended just before.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Write};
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

    /// Give a file a second name; fails if there is one already.
    fn link(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        fs::hard_link(from, to)
    }

    /// Remove the file that was moved, or a cover file that is not to stay.
    fn remove(&mut self, path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }

    /// Whether two names lead to one file, as on a volume that ignores case.
    fn same_file(&mut self, a: &Path, b: &Path) -> io::Result<bool> {
        same_file::is_same_file(a, b)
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
    let replaced = replace_seen(disk, tmp, path, seen)?;
    if replaced && let Some(dir) = path.parent() {
        // The new file is in place and whole either way.
        let _ = disk.sync_dir(dir);
    }
    Ok(replaced)
}

fn replace_seen(disk: &mut dyn Disk, tmp: &Path, path: &Path, seen: Seen) -> io::Result<bool> {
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
    Ok(true)
}

/// Give `tmp`, complete, synced and closed, the name `path`, which must be
/// free: `AlreadyExists`, with nothing done, when anything has it, also when it
/// was taken a moment ago. The folder is not synced.
///
/// A hard link fails if the name is taken, on every platform. Where the volume
/// has none (FAT, exFAT, some network shares) the name is claimed with an empty
/// file and that one replaced; only there can a crash, in between, leave an
/// empty file under the name.
pub fn put_new(disk: &mut dyn Disk, tmp: &Path, path: &Path) -> io::Result<()> {
    match disk.link(tmp, path) {
        Ok(()) => {
            // Where this fails, the name left over is one that is cleaned up.
            let _ = fs::remove_file(tmp);
            return Ok(());
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(e),
        Err(_) => {}
    }
    drop(File::create_new(path)?);
    let taken = || io::Error::new(io::ErrorKind::AlreadyExists, "target exists");
    match Seen::of(path).and_then(|claim| replace_seen(disk, tmp, path, claim)) {
        Ok(true) => Ok(()),
        // Another program has put something there since: theirs.
        Ok(false) => Err(taken()),
        Err(e) => {
            if fs::symlink_metadata(path).is_ok_and(|m| m.len() == 0) {
                let _ = fs::remove_file(path);
            }
            Err(e)
        }
    }
}

/// Sync `dir`, for the names in it. A filesystem that has no such sync is not a
/// reason to refuse; one that failed is.
pub fn sync_folder(disk: &mut dyn Disk, dir: &Path) -> io::Result<()> {
    match disk.sync_dir(dir) {
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::InvalidInput | io::ErrorKind::Unsupported
            ) =>
        {
            Ok(())
        }
        r => r,
    }
}

/// `create_dir_all`, and sync the folder each new one is in: a file written
/// into a folder whose own name a power loss takes back would be lost with it.
pub fn create_dir_synced(disk: &mut dyn Disk, dir: &Path) -> io::Result<()> {
    let new: Vec<&Path> = dir.ancestors().take_while(|d| !d.exists()).collect();
    fs::create_dir_all(dir)?;
    for d in new {
        if let Some(parent) = d.parent() {
            let _ = sync_folder(disk, parent);
        }
    }
    Ok(())
}

/// Make `bytes` the whole content of `path`, replacing what is there: written
/// to `tmp` beside it, synced, renamed over it, and the folder synced. On a
/// failure `path` is as it was and `tmp` is gone. What an earlier crash left in
/// the folder is removed first, as for a tag save.
pub fn write_whole(disk: &mut dyn Disk, tmp: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
    let _under_way = UnderWay::enter(tmp, false)?;
    let written = (|| {
        let mut out = File::create(tmp)?;
        out.write_all(bytes)?;
        disk.wrote()?;
        disk.sync_file(&out)?;
        // Windows will not rename a file that is held open.
        drop(out);
        disk.rename(tmp, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(tmp);
    } else if let Some(dir) = path.parent() {
        // The new file is in place and whole either way.
        let _ = disk.sync_dir(dir);
    }
    written
}

/// The writes under way in this process, by folder.
static UNDER_WAY: Mutex<BTreeMap<PathBuf, Vec<OsString>>> = Mutex::new(BTreeMap::new());

/// One temporary file that is no leftover while this lives.
#[derive(Debug)]
struct UnderWay {
    folder: PathBuf,
    name: OsString,
}

impl UnderWay {
    /// Say that `tmp` is about to be written. What an earlier crash left in the
    /// folder is removed first: each can be as large as a track. Only names
    /// this app gives are touched, and none while another write works there.
    /// With `alone`, a name that is being written already is refused.
    fn enter(tmp: &Path, alone: bool) -> io::Result<UnderWay> {
        let folder = tmp.parent().unwrap_or(Path::new("")).to_path_buf();
        // One key per folder however it was reached.
        let folder = fs::canonicalize(&folder).unwrap_or(folder);
        let name = tmp.file_name().unwrap_or_default().to_os_string();
        let mut under_way = UNDER_WAY.lock().unwrap_or_else(PoisonError::into_inner);
        let here = under_way.entry(folder.clone()).or_default();
        if alone && here.contains(&name) {
            return Err(io::Error::new(
                io::ErrorKind::ResourceBusy,
                "the file is being written already",
            ));
        }
        if here.is_empty() {
            remove_leftovers(&folder, &name);
        }
        here.push(name.clone());
        Ok(UnderWay { folder, name })
    }
}

impl Drop for UnderWay {
    fn drop(&mut self) {
        let mut under_way = UNDER_WAY.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(here) = under_way.get_mut(&self.folder) {
            if let Some(i) = here.iter().position(|n| *n == self.name) {
                here.remove(i);
            }
            if here.is_empty() {
                under_way.remove(&self.folder);
            }
        }
    }
}

/// The temporary file of one tag save, of a cover the cover rule adds, or of
/// one file moved from another volume. Dropped, the file is removed; after the
/// rename there is none.
#[derive(Debug)]
pub struct SaveTemp {
    pub path: PathBuf,
    /// Dropped after the file is removed.
    _under_way: UnderWay,
}

impl SaveTemp {
    /// Claim the temporary name of `target`, and remove what an earlier crash
    /// left in the folder ([`UnderWay::enter`]).
    pub(crate) fn claim(target: &Path) -> io::Result<SaveTemp> {
        SaveTemp::claim_for(target, "musaic-tags")
    }

    /// [`SaveTemp::claim`] for a file that is moved to `target`.
    pub fn claim_move(target: &Path) -> io::Result<SaveTemp> {
        SaveTemp::claim_for(target, "musaic-move")
    }

    /// [`SaveTemp::claim`] for a file the cover rule writes.
    pub fn claim_cover(target: &Path) -> io::Result<SaveTemp> {
        SaveTemp::claim_for(target, "musaic-cover")
    }

    fn claim_for(target: &Path, purpose: &str) -> io::Result<SaveTemp> {
        let path = temporary(target, purpose);
        let under_way = UnderWay::enter(&path, true)?;
        // Never reused: it may carry attributes of its own.
        let _ = fs::remove_file(&path);
        Ok(SaveTemp {
            path,
            _under_way: under_way,
        })
    }
}

impl Drop for SaveTemp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// `own` is left to the write that is about to use it.
fn remove_leftovers(folder: &Path, own: &OsStr) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        // Not a link's target, nor a folder of that name.
        let name = entry.file_name();
        if name != own
            && name.to_str().is_some_and(musaic_scan::is_save_temp)
            && entry.file_type().is_ok_and(|t| t.is_file())
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}
