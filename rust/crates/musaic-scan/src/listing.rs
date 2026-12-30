//! The one FLAC listing every layer uses.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

/// FLAC files directly inside `album_dir`: regular files (symlinks followed)
/// with a `.flac` extension in any case, AppleDouble `._*` names skipped,
/// sorted by name in code point order, and same-inode duplicates collapsed
/// to the first occurrence (SMB shares can list one file under two names).
/// An unreadable directory yields an empty list. A name that is not valid
/// UTF-8 is not listed (its lossy spelling could not be opened); the library
/// scan counts and logs those during discovery, where it sees every name once.
pub fn list_flacs(album_dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(album_dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = rd
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for name in names {
        if name.starts_with("._") || !has_flac_suffix(&name) {
            continue;
        }
        let path = album_dir.join(&name);
        let Ok(meta) = std::fs::metadata(&path) else {
            continue; // broken symlink etc.: Path.is_file() is False
        };
        if !meta.is_file() {
            continue;
        }
        if let Some(key) = inode_key(&meta)
            && !seen.insert(key)
        {
            continue;
        }
        out.push(path);
    }
    out
}

/// Whether `name` is a temporary one this app gives a file while it writes it
/// into an album folder. Found while nothing is being written, it was left by a
/// crash: the file it was for is whole under its own name, or the write never
/// happened. This is the one place that knows them all:
/// - `.<name>.flac.musaic-tags.tmp`: a tag save (`musaic-tags`);
/// - `.<name>.flac.musaic-cover.tmp` and `.cover.jpg.musaic-cover.tmp`: the
///   cover rule;
/// - `.cover.jpg.tmp`: `cover.jpg` replaced;
/// - `.cover.<ext>.restore.tmp`: a cover file put back by an undo, in the case
///   it had;
/// - `.media-manager-tags.json.tmp`: the track-tag file (`musaic-fsops`);
/// - `.<name>.musaic-move.tmp`: any file moved from another volume.
///
/// Where a name was too long, 64 hex digits stand for it. No suffix is `.flac`,
/// so nothing lists one as a track. The temporary names of a rename are not
/// here: such a file is the track itself. Callers that act on a leftover check
/// that it is a plain file.
pub fn is_save_temp(name: &str) -> bool {
    if matches!(
        name,
        ".cover.jpg.tmp" | ".cover.jpg.musaic-cover.tmp" | ".media-manager-tags.json.tmp"
    ) {
        return true;
    }
    let Some(rest) = name.strip_prefix('.') else {
        return false;
    };
    if let Some(moved) = rest.strip_suffix(".musaic-move.tmp") {
        return !moved.is_empty();
    }
    if let Some(cover) = rest.strip_suffix(".restore.tmp") {
        return ["cover.jpg", "cover.jpeg", "cover.png"]
            .iter()
            .any(|c| cover.eq_ignore_ascii_case(c));
    }
    let Some(stem) = rest
        .strip_suffix(".musaic-tags.tmp")
        .or_else(|| rest.strip_suffix(".musaic-cover.tmp"))
    else {
        return false;
    };
    has_flac_suffix(stem)
        || (stem.len() == 64 && stem.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

/// The names `dir` lists, in the order the listing returns them. `Err` when
/// the directory, or an entry while listing it, cannot be read.
pub fn dir_names(dir: &Path) -> std::io::Result<Vec<OsString>> {
    std::fs::read_dir(dir)?
        .map(|e| e.map(|e| e.file_name()))
        .collect()
}

/// The name under which a directory lists an entry that was just created or
/// renamed as `name`: `name` itself when `names` (the directory's listing)
/// has it, else the one listed entry that is the same file as `entry` (a
/// handle on it, taken right after the rename; same device and inode or
/// file index, never a comparison of strings). A volume that stores names
/// in another form (HFS+ keeps them decomposed, NFD) lists the entry under
/// that spelling, and the scanner derives album ids and file rows from the
/// listing, so whatever records the entry has to use the same spelling.
///
/// `None` when no entry, or more than one (hard links), is the same file,
/// or there is no handle to compare with: the caller cannot tell which
/// spelling is there and must not guess.
pub fn listed_spelling(
    dir: &Path,
    name: &str,
    names: &[OsString],
    entry: Option<&same_file::Handle>,
) -> Option<OsString> {
    if names.iter().any(|n| n == name) {
        return Some(OsString::from(name));
    }
    let entry = entry?;
    let mut same = names
        .iter()
        .filter(|n| same_file::Handle::from_path(dir.join(n)).is_ok_and(|h| h == *entry));
    match (same.next(), same.next()) {
        (Some(n), None) => Some(n.clone()),
        _ => None,
    }
}

/// `Path(name).suffix.lower() == ".flac"`: the suffix starts at the last dot,
/// and a name that starts or ends with its only dot has none.
fn has_flac_suffix(name: &str) -> bool {
    match name.rfind('.') {
        Some(i) if i > 0 && i < name.len() - 1 => name[i..].to_lowercase() == ".flac",
        _ => false,
    }
}

#[cfg(unix)]
fn inode_key(meta: &std::fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Some((meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
fn inode_key(_meta: &std::fs::Metadata) -> Option<(u64, u64)> {
    None
}

/// `Path.resolve()` as Python does it: make the path absolute, drop `.` and
/// `..`, and replace symlinks with their targets, WITHOUT asking the OS for
/// the canonical spelling. On a case-insensitive filesystem the caller's own
/// spelling of each name survives, which matters because the album id hashes
/// this string.
///
/// On Windows, Python's `Path.resolve()` does ask the OS (`ntpath.realpath`):
/// 8.3 short names are expanded, each name gets its on-disk case, and no
/// `\\?\` prefix is left. That is followed there
/// ([`musaic_core::config::windows_realpath`]), so one folder has one id
/// however its path was typed.
pub fn py_resolve(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    if cfg!(windows) {
        return musaic_core::config::windows_realpath(&abs);
    }
    resolve_abs(&abs, 0)
}

fn resolve_abs(abs: &Path, hops: u32) -> PathBuf {
    let comps: Vec<Component> = abs.components().collect();
    let mut out = PathBuf::new();
    for (i, c) in comps.iter().enumerate() {
        match c {
            Component::Prefix(_) | Component::RootDir => out.push(c.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(name) => {
                let candidate = out.join(name);
                match std::fs::read_link(&candidate) {
                    // A symlink: splice its target in and start over, so the
                    // target's own symlinks and `..` are handled too.
                    Ok(target) if hops < 40 => {
                        let mut next = if target.is_absolute() {
                            target
                        } else {
                            out.join(target)
                        };
                        for rest in &comps[i + 1..] {
                            next.push(rest.as_os_str());
                        }
                        return resolve_abs(&next, hops + 1);
                    }
                    _ => out.push(name),
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_names_this_app_gives_are_leftovers() {
        let digest = "0a".repeat(32);
        for n in [
            ".01 - A.flac.musaic-tags.tmp".to_string(),
            ".A.FLAC.musaic-tags.tmp".into(),
            format!(".{digest}.musaic-tags.tmp"),
            ".01 - A.flac.musaic-move.tmp".into(),
            ".rip.log.musaic-move.tmp".into(),
            format!(".{digest}.musaic-move.tmp"),
            ".01 - A.flac.musaic-cover.tmp".into(),
            format!(".{digest}.musaic-cover.tmp"),
            ".cover.jpg.musaic-cover.tmp".into(),
            ".cover.jpg.tmp".into(),
            ".cover.jpg.restore.tmp".into(),
            ".Cover.JPEG.restore.tmp".into(),
            ".cover.png.restore.tmp".into(),
            ".media-manager-tags.json.tmp".into(),
        ] {
            assert!(is_save_temp(&n), "{n}");
        }
        for n in [
            "01 - A.flac.musaic-tags.tmp".to_string(),
            ".01 - A.flac.musaic-tags.tmp.bak".into(),
            ".notes.txt.musaic-tags.tmp".into(),
            "..flac.musaic-tags.tmp".into(),
            ".musaic-tags.tmp".into(),
            ".musaic-move.tmp".into(),
            "rip.log.musaic-move.tmp".into(),
            format!(".{}.musaic-tags.tmp", &digest[1..]),
            format!(".{}.musaic-tags.tmp", digest.to_uppercase()),
            "01 - A.flac".into(),
            // Close to a cover writer's, and the collector's own.
            "cover.jpg.tmp".into(),
            ".cover.jpg".into(),
            ".cover.jpg.tmp.bak".into(),
            ".Cover.jpg.tmp".into(),
            ".cover.png.tmp".into(),
            ".folder.jpg.tmp".into(),
            "cover.jpg.restore.tmp".into(),
            ".folder.jpg.restore.tmp".into(),
            ".cover.gif.restore.tmp".into(),
            ".restore.tmp".into(),
            ".cover.png.musaic-cover.tmp".into(),
            ".scan.jpg.musaic-cover.tmp".into(),
            ".musaic-cover.tmp".into(),
            "media-manager-tags.json.tmp".into(),
            ".media-manager-tags.json".into(),
            ".tmp".into(),
        ] {
            assert!(!is_save_temp(&n), "{n}");
        }
    }

    /// The exact name wins; otherwise the one same-file entry; two
    /// same-file entries (hard links) or no handle say nothing.
    #[test]
    fn listed_spelling_takes_the_exact_name_or_the_one_same_file_entry() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        std::fs::write(dir.join("a.flac"), b"a").unwrap();
        std::fs::write(dir.join("other.flac"), b"b").unwrap();
        let a = same_file::Handle::from_path(dir.join("a.flac")).unwrap();
        let names = dir_names(dir).unwrap();
        let s = |name: &str, names: &[OsString], h: Option<&same_file::Handle>| {
            listed_spelling(dir, name, names, h)
        };
        assert_eq!(s("a.flac", &names, None), Some("a.flac".into()));
        // Listed under another spelling (as a volume that rewrites names
        // would): the entry that is the same file.
        assert_eq!(s("A.FLAC", &names, Some(&a)), Some("a.flac".into()));
        assert_eq!(s("A.FLAC", &names, None), None);
        std::fs::hard_link(dir.join("a.flac"), dir.join("b.flac")).unwrap();
        let names = dir_names(dir).unwrap();
        assert_eq!(s("A.FLAC", &names, Some(&a)), None);
        assert_eq!(s("b.flac", &names, Some(&a)), Some("b.flac".into()));
    }
}
