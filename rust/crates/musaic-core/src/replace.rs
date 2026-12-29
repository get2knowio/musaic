//! The last steps of replacing a small settings file by a new one written
//! beside it, for the crates that cannot use `musaic-tags`' `replace.rs` (this
//! one and the CLI). The order is the same as there: the new file is synced
//! before the rename makes it visible, and the folder is synced after it, so a
//! power loss leaves the old file or the new one, never an empty one. Windows
//! has no folder sync; NTFS journals the rename.

use std::fs::{self, File};
use std::io;
use std::path::Path;

/// The steps a crash can fall between, so that a test can see their order and
/// have one fail.
pub trait Disk {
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

/// Rename `tmp`, completely written through `file`, over `path`. On a failure
/// `path` is as it was, and `tmp` is left to the caller.
pub fn put_synced(disk: &mut dyn Disk, file: File, tmp: &Path, path: &Path) -> io::Result<()> {
    disk.sync_file(&file)?;
    // Windows will not rename a file that is held open.
    drop(file);
    disk.rename(tmp, path)?;
    if let Some(dir) = path.parent() {
        // The new file is in place and whole either way.
        let _ = disk.sync_dir(dir);
    }
    Ok(())
}
