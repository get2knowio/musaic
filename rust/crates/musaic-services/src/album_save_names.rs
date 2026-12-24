//! Bringing files out of their temporary names (spec 014, N20), for a running
//! save and for the accounting after one that stopped. A track never stays
//! hidden while any visible name can be had.

use std::io;
use std::path::Path;

use musaic_fsops::rename::move_in_place;

use crate::album_save_record::RenamePair;
use crate::approval::flac_fingerprint;

pub(crate) fn exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

fn same(a: &Path, b: &Path) -> bool {
    same_file::is_same_file(a, b).unwrap_or(false)
}

/// Move `temp` to `dst`. Without a rename that refuses to replace, a move is
/// a link and then an unlink: a stop between them leaves one file under both
/// names, and only the temporary one is left to remove.
fn finish(temp: &Path, dst: &Path) -> io::Result<()> {
    if same(temp, dst) {
        return std::fs::remove_file(temp);
    }
    move_in_place(temp, dst)
}

/// Whether the move to the temporary name stopped between its link and its
/// unlink; the file is then still under its own name only.
pub(crate) fn undo_half_move(dir: &Path, pair: &RenamePair) -> bool {
    let temp = dir.join(&pair.temp);
    same(&temp, &dir.join(&pair.from)) && std::fs::remove_file(temp).is_ok()
}

/// Put back each file of `waiting` whose new name is taken, before any other
/// file gets its new name: one that went on first could take the old name of
/// one that then has to go back. Returns those put back.
pub(crate) fn put_back_blocked(dir: &Path, waiting: &mut Vec<RenamePair>) -> Vec<RenamePair> {
    let mut back = Vec::new();
    while let Some(i) = waiting.iter().position(|p| {
        let (temp, to) = (dir.join(&p.temp), dir.join(&p.to));
        exists(&to) && !same(&temp, &to) && finish(&temp, &dir.join(&p.from)).is_ok()
    }) {
        // Its old name is taken again, which can block another.
        back.push(waiting.remove(i));
    }
    back
}

pub(crate) enum Landed {
    New,
    /// Under its old name; why not the new one.
    Back(io::Error),
    /// Neither name could be had; still under the temporary one.
    Neither(io::Error),
}

/// One file from its temporary name to the new one, or back.
pub(crate) fn land(dir: &Path, pair: &RenamePair) -> Landed {
    let temp = dir.join(&pair.temp);
    let Err(e) = finish(&temp, &dir.join(&pair.to)) else {
        return Landed::New;
    };
    match finish(&temp, &dir.join(&pair.from)) {
        Ok(()) => Landed::Back(e),
        Err(_) => Landed::Neither(e),
    }
}

/// A free visible name for a file that can have neither of its own. The
/// record holds it before [`take_spare`] uses it.
pub(crate) fn spare_name(dir: &Path, from: &str) -> Option<String> {
    let path = Path::new(from);
    let stem = path.file_stem()?.to_string_lossy();
    let ext = path.extension()?.to_string_lossy();
    (1..1000)
        .map(|n| match n {
            1 => format!("{stem} (recovered).{ext}"),
            n => format!("{stem} (recovered {n}).{ext}"),
        })
        .find(|name| !exists(&dir.join(name)))
}

pub(crate) fn take_spare(dir: &Path, pair: &RenamePair, spare: &str) -> io::Result<()> {
    finish(&dir.join(&pair.temp), &dir.join(spare))
}

/// The line that tells the collector where such a file is.
pub(crate) fn spare_warning(pair: &RenamePair, spare: &str) -> String {
    format!(
        "{}: its old and new names were both taken, so it is now named {spare}",
        pair.from
    )
}

/// Whether the file that `pair` moved is the one at `name`; `None` when the
/// record does not say what it held.
pub(crate) fn holds(dir: &Path, pair: &RenamePair, name: &str) -> Option<bool> {
    let content = pair.content.as_ref()?;
    Some(flac_fingerprint(&dir.join(name)).is_ok_and(|now| &now == content))
}

/// Flush a folder's names, where the platform can.
pub(crate) fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Ok(d) = std::fs::File::open(dir) {
        let _ = d.sync_all();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

/// Flush a written file, so that the record never says more than the disk
/// holds after a power cut.
pub(crate) fn sync_file(path: &Path) -> io::Result<()> {
    // Windows flushes only through a handle that may write.
    match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
    {
        Ok(f) => f.sync_all(),
        Err(_) => Ok(()),
    }
}
