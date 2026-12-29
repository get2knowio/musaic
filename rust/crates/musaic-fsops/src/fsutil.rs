//! Moves that never replace an existing file.
//!
//! `std::fs::rename` (like Python's `os.rename` / `shutil.move`) silently
//! replaces an existing target on Unix. The helpers here create the target
//! name with an operation that fails if it exists (a hard link; for a copy
//! also a file opened with `create_new`), and only then drop the source name, so the
//! file always has at least one name and nothing else is overwritten, even
//! if another process creates the target in between.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use musaic_tags::replace::{Disk, RealDisk, SaveTemp, put_new};
use unicode_normalization::UnicodeNormalization;

/// How a name compares on a case- and normalisation-insensitive volume.
pub(crate) fn fold(name: &str) -> String {
    name.nfc().collect::<String>().to_lowercase()
}

/// Whether `dir` lists an entry spelled `name`: the same characters in the
/// same case. Names are compared after NFC normalisation because a volume
/// that stores names decomposed (HFS+) lists an NFC name in its NFD form;
/// a normalisation-only difference is never planned as a rename.
///
/// This reads the directory instead of asking whether the path exists: on
/// a case-insensitive volume `foo.flac` "exists" when the entry is
/// `Foo.flac`, so only the listing says which spelling is on disk.
///
/// `Err` when the directory cannot be read (or an entry cannot be read
/// while listing it): the caller cannot tell, and must not guess, which
/// spelling is there.
pub(crate) fn listed(dir: &Path, name: &str) -> io::Result<bool> {
    for e in fs::read_dir(dir)? {
        if lists_as(&e?.file_name(), name) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether a listed entry `n` is `name` as [`listed`] decides it: the same
/// characters in the same case, after NFC normalisation.
pub(crate) fn lists_as(n: &std::ffi::OsStr, name: &str) -> bool {
    let n = n.to_string_lossy();
    n == name || n.nfc().eq(name.nfc())
}

/// The longest name most volumes accept (255 bytes on ext4 / APFS, 255
/// UTF-16 units on NTFS; a UTF-8 byte count is never smaller).
const NAME_MAX: usize = 255;

/// The `n`th temporary name for an entry called `name`, in the same
/// directory: `.<name>.renaming.tmp`, then `.<name>.renaming.<n>.tmp`; when
/// that would be longer than a volume accepts (a name already near the
/// limit), the short `.musaic-<n>.tmp`.
pub(crate) fn temp_name(name: &str, n: usize) -> String {
    let long = if n == 1 {
        format!(".{name}.renaming.tmp")
    } else {
        format!(".{name}.renaming.{n}.tmp")
    };
    if long.len() <= NAME_MAX {
        long
    } else {
        format!(".musaic-{n}.tmp")
    }
}

/// A name next to `path` that nothing uses yet ([`temp_name`]).
fn free_temp_name(path: &Path) -> io::Result<PathBuf> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    for n in 1..1000 {
        let tmp = path.with_file_name(temp_name(&name, n));
        if fs::symlink_metadata(&tmp).is_err() {
            return Ok(tmp);
        }
    }
    Err(io::Error::new(
        ErrorKind::AlreadyExists,
        "no free temporary name",
    ))
}

/// Rename a directory within its parent without replacing anything.
///
/// When `src` and `dst` are the same directory (a case- or
/// normalisation-only change of spelling on an insensitive volume, decided
/// by same-file, never by comparing strings) the move goes through a
/// temporary name in the same parent, so the new spelling is written by a
/// real rename on every volume. If the second step fails the directory is
/// moved back to `src`; an error that also could not do that names the
/// temporary name the directory is left under.
///
/// Otherwise an existing `dst` is refused (`fs::rename` would replace an
/// empty directory on Unix).
pub(crate) fn rename_dir(src: &Path, dst: &Path) -> io::Result<()> {
    if !same_file::is_same_file(src, dst).unwrap_or(false) {
        if fs::symlink_metadata(dst).is_ok() {
            return Err(io::Error::new(ErrorKind::AlreadyExists, "target exists"));
        }
        return fs::rename(src, dst);
    }
    let tmp = free_temp_name(src)?;
    fs::rename(src, &tmp)?;
    let second = if fs::symlink_metadata(dst).is_ok() {
        // Something took the name while the directory was away.
        Err(io::Error::new(ErrorKind::AlreadyExists, "target exists"))
    } else {
        fs::rename(&tmp, dst)
    };
    if let Err(e) = second {
        if let Err(back) = fs::rename(&tmp, src) {
            musaic_log::error(
                crate::plan::TARGET,
                &format!(
                    "rename: {} could not be renamed to {} ({e}) nor put back ({back}); \
                     it is left at {}",
                    src.display(),
                    dst.display(),
                    tmp.display()
                ),
            );
            let left = tmp
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            return Err(io::Error::new(
                e.kind(),
                format!("{e}; the folder is left as {left}: {back}"),
            ));
        }
        return Err(e);
    }
    Ok(())
}

fn link_then_unlink(src: &Path, dst: &Path) -> io::Result<()> {
    fs::hard_link(src, dst)?;
    if let Err(e) = fs::remove_file(src) {
        // Undo: dst is a second name of the same inode, so this loses nothing.
        let _ = fs::remove_file(dst);
        return Err(e);
    }
    Ok(())
}

/// Rename a regular file within one volume without replacing `dst`.
///
/// Where the filesystem has no hard links (FAT/exFAT, some SMB shares) this
/// falls back to "fail if `dst` exists, else rename": safe against
/// everything except a process creating `dst` in the instant between the
/// check and the rename.
pub(crate) fn rename_noclobber(src: &Path, dst: &Path) -> io::Result<()> {
    match link_then_unlink(src, dst) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Err(e),
        Err(_) => {
            if fs::symlink_metadata(dst).is_ok() {
                return Err(io::Error::new(ErrorKind::AlreadyExists, "target exists"));
            }
            fs::rename(src, dst)
        }
    }
}

/// Move a regular file, possibly to another volume, without replacing `dst`:
/// hard link + unlink, or (no hard links / other volume) [`copy_then_remove`].
pub(crate) fn move_noclobber(src: &Path, dst: &Path) -> io::Result<()> {
    match link_then_unlink(src, dst) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Err(e),
        Err(_) => copy_then_remove(src, dst),
    }
}

/// The cross-volume half of [`move_noclobber`]. The copy is made under a
/// temporary name beside `dst`, with the permissions and the access and
/// modification times, and synced; it takes the name `dst` only if that is free
/// ([`put_new`]), the folder is synced, and only then is the source removed. So a
/// crash or a power loss at any instant leaves the whole file under its old
/// name, its new one or both. On any failure the copy is removed and the source
/// stays where it was.
pub(crate) fn copy_then_remove(src: &Path, dst: &Path) -> io::Result<()> {
    copy_then_remove_on(&mut RealDisk, src, dst)
}

fn copy_then_remove_on(disk: &mut dyn Disk, src: &Path, dst: &Path) -> io::Result<()> {
    let taken = || io::Error::new(ErrorKind::AlreadyExists, "target exists");
    // Before a long copy; what decides is `put_new`.
    if fs::symlink_metadata(dst).is_ok() {
        return Err(taken());
    }
    let tmp = SaveTemp::claim_move(dst).map_err(|e| match e.kind() {
        // Another file is on its way to this name.
        ErrorKind::ResourceBusy => taken(),
        _ => e,
    })?;
    copy_whole(disk, src, &tmp.path)?;
    put_new(disk, &tmp.path, dst)?;
    let moved = sync_names(disk, dst).and_then(|()| match disk.remove(src) {
        // Gone already (a network share can say so of its own removal): the
        // copy may be the only one.
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        r => r,
    });
    if moved.is_err() {
        // The source is still there: drop the copy rather than keep two.
        let _ = fs::remove_file(dst);
        return moved;
    }
    // Undone by a power loss, the removal leaves the file under both names.
    let _ = sync_names(disk, src);
    Ok(())
}

fn copy_whole(disk: &mut dyn Disk, src: &Path, tmp: &Path) -> io::Result<()> {
    let mut input = fs::File::open(src)?;
    let mut out = fs::File::create_new(tmp)?;
    io::copy(&mut input, &mut out)?;
    disk.wrote()?;
    let meta = input.metadata()?;
    // Best effort, as for permissions: a target filesystem that cannot
    // store a time is not a reason to keep the file out of the trash.
    let mut times = fs::FileTimes::new();
    if let Ok(t) = meta.modified() {
        times = times.set_modified(t);
    }
    if let Ok(t) = meta.accessed() {
        times = times.set_accessed(t);
    }
    let _ = out.set_times(times);
    let _ = out.set_permissions(meta.permissions());
    disk.sync_file(&out)
}

/// Sync the folder of `path`. A filesystem that has no such sync is not a
/// reason to refuse; one that failed is.
fn sync_names(disk: &mut dyn Disk, path: &Path) -> io::Result<()> {
    let Some(dir) = path.parent() else {
        return Ok(());
    };
    match disk.sync_dir(dir) {
        Err(e) if matches!(e.kind(), ErrorKind::InvalidInput | ErrorKind::Unsupported) => Ok(()),
        r => r,
    }
}

/// `create_dir_all`, and sync the folder each new one is in: a file moved into
/// a folder whose own name a power loss takes back would be lost with it.
pub(crate) fn create_dir_synced(disk: &mut dyn Disk, dir: &Path) -> io::Result<()> {
    let new: Vec<&Path> = dir.ancestors().take_while(|d| !d.exists()).collect();
    fs::create_dir_all(dir)?;
    for d in new {
        let _ = sync_names(disk, d);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// A name near the limit falls back to the short temporary name;
    /// every other name keeps the descriptive one.
    #[test]
    fn temp_names_stay_within_the_name_limit() {
        assert_eq!(temp_name("a.flac", 1), ".a.flac.renaming.tmp");
        assert_eq!(temp_name("a.flac", 3), ".a.flac.renaming.3.tmp");
        let long = "x".repeat(250);
        assert_eq!(temp_name(&long, 1), ".musaic-1.tmp");
        assert_eq!(temp_name(&long, 2), ".musaic-2.tmp");
        let edge = "y".repeat(NAME_MAX - ".renaming.tmp".len() - 1);
        assert_eq!(temp_name(&edge, 1).len(), NAME_MAX);
        assert!(temp_name(&edge, 2).starts_with(".musaic-"));
    }
    use std::time::{Duration, SystemTime};

    fn old_time() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_500_000_000)
    }

    /// The cross-volume fallback keeps the bytes and the modification time
    /// and leaves no source behind.
    #[test]
    fn copy_keeps_contents_and_modification_time() {
        let tmp = tempfile::tempdir().unwrap();
        let (src, dst) = (tmp.path().join("a.flac"), tmp.path().join("b.flac"));
        fs::write(&src, b"audio").unwrap();
        fs::File::options()
            .write(true)
            .open(&src)
            .unwrap()
            .set_modified(old_time())
            .unwrap();
        copy_then_remove(&src, &dst).unwrap();
        assert!(!src.exists());
        assert_eq!(fs::read(&dst).unwrap(), b"audio");
        assert_eq!(fs::metadata(&dst).unwrap().modified().unwrap(), old_time());
    }

    /// An existing target is never replaced, and the source stays.
    #[test]
    fn copy_never_replaces_the_target() {
        let tmp = tempfile::tempdir().unwrap();
        let (src, dst) = (tmp.path().join("a.flac"), tmp.path().join("b.flac"));
        fs::write(&src, b"new").unwrap();
        fs::write(&dst, b"old").unwrap();
        let e = copy_then_remove(&src, &dst).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&src).unwrap(), b"new");
        assert_eq!(fs::read(&dst).unwrap(), b"old");
    }

    type Folder = BTreeMap<String, Vec<u8>>;

    fn read(dir: &Path) -> Folder {
        fs::read_dir(dir)
            .unwrap()
            .map(|e| {
                let e = e.unwrap();
                let name = e.file_name().to_string_lossy().into_owned();
                (name, fs::read(e.path()).unwrap())
            })
            .collect()
    }

    fn folder(files: &[(&str, &[u8])]) -> Folder {
        files
            .iter()
            .map(|(n, b)| ((*n).to_owned(), b.to_vec()))
            .collect()
    }

    /// The real disk, with both folders as they are at each step written down.
    #[derive(Default)]
    struct Watched {
        from: PathBuf,
        to: PathBuf,
        steps: Vec<(&'static str, Folder, Folder)>,
        fail_at: Option<(&'static str, ErrorKind)>,
        no_links: bool,
        /// Made under the target's name just before the copy takes it.
        appears: Option<&'static [u8]>,
    }

    impl Watched {
        fn at(&mut self, step: &'static str) -> io::Result<()> {
            self.steps.push((step, read(&self.from), read(&self.to)));
            match self.fail_at {
                Some((at, kind)) if at == step => Err(kind.into()),
                _ => Ok(()),
            }
        }

        fn order(&self) -> Vec<&'static str> {
            self.steps.iter().map(|(s, ..)| *s).collect()
        }
    }

    impl Disk for Watched {
        fn wrote(&mut self) -> io::Result<()> {
            self.at("wrote")
        }
        fn sync_file(&mut self, file: &fs::File) -> io::Result<()> {
            self.at("sync file")?;
            RealDisk.sync_file(file)
        }
        fn link(&mut self, from: &Path, to: &Path) -> io::Result<()> {
            self.at("link")?;
            if let Some(theirs) = self.appears {
                fs::write(to, theirs)?;
            }
            if self.no_links {
                return Err(ErrorKind::Unsupported.into());
            }
            RealDisk.link(from, to)
        }
        fn rename(&mut self, from: &Path, to: &Path) -> io::Result<()> {
            self.at("rename")?;
            RealDisk.rename(from, to)
        }
        fn sync_dir(&mut self, dir: &Path) -> io::Result<()> {
            let step = if dir == self.to {
                "sync target folder"
            } else {
                assert_eq!(dir, self.from);
                "sync source folder"
            };
            self.at(step)?;
            RealDisk.sync_dir(dir)
        }
        fn remove(&mut self, path: &Path) -> io::Result<()> {
            self.at("remove")?;
            RealDisk.remove(path)
        }
    }

    const TEMP: &str = ".a.flac.musaic-move.tmp";

    /// `from/a.flac`, an empty `to`, and the disk that watches both.
    fn two_folders() -> (tempfile::TempDir, PathBuf, PathBuf, Watched) {
        let t = tempfile::tempdir().unwrap();
        let (from, to) = (t.path().join("from"), t.path().join("to"));
        fs::create_dir(&from).unwrap();
        fs::create_dir(&to).unwrap();
        let (src, dst) = (from.join("a.flac"), to.join("a.flac"));
        fs::write(&src, b"audio").unwrap();
        let disk = Watched {
            from,
            to,
            ..Default::default()
        };
        (t, src, dst, disk)
    }

    /// Until the copy is whole and synced nothing has the target's name, and
    /// until that name is synced the source stays.
    #[test]
    fn at_every_step_of_a_copy_the_file_is_whole_under_one_of_its_names() {
        for no_links in [false, true] {
            let (_t, src, dst, mut disk) = two_folders();
            disk.no_links = no_links;
            copy_then_remove_on(&mut disk, &src, &dst).unwrap();
            let mut order = vec!["wrote", "sync file", "link"];
            order.extend(no_links.then_some("rename"));
            order.extend(["sync target folder", "remove", "sync source folder"]);
            assert_eq!(disk.order(), order);
            let whole = folder(&[("a.flac", b"audio")]);
            for (step, from, to) in &disk.steps {
                let want = match *step {
                    "wrote" | "sync file" | "link" => folder(&[(TEMP, b"audio")]),
                    // The claim on the name, where there are no hard links.
                    "rename" => folder(&[(TEMP, b"audio"), ("a.flac", b"")]),
                    _ => whole.clone(),
                };
                assert_eq!(*to, want, "{step}");
                let gone = *step == "sync source folder";
                assert_eq!(*from, if gone { Folder::new() } else { whole.clone() });
            }
            assert_eq!(read(&disk.to), whole);
        }
    }

    #[test]
    fn a_step_that_fails_leaves_the_source_and_nothing_else() {
        for (step, no_links) in [
            ("wrote", false),
            ("sync file", false),
            ("rename", true),
            ("sync target folder", false),
            ("sync target folder", true),
            ("remove", false),
        ] {
            let (_t, src, dst, mut disk) = two_folders();
            disk.no_links = no_links;
            disk.fail_at = Some((step, ErrorKind::StorageFull));
            let e = copy_then_remove_on(&mut disk, &src, &dst).unwrap_err();
            assert_eq!(e.kind(), ErrorKind::StorageFull, "{step}");
            assert_eq!(read(&disk.from), folder(&[("a.flac", b"audio")]), "{step}");
            assert_eq!(read(&disk.to), Folder::new(), "{step}");
            // Nothing stays claimed.
            copy_then_remove(&src, &dst).unwrap();
        }
    }

    #[test]
    fn what_does_not_put_the_file_at_risk_does_not_fail_the_move() {
        for (step, kind) in [
            // A filesystem without a folder sync.
            ("sync target folder", ErrorKind::InvalidInput),
            ("sync target folder", ErrorKind::Unsupported),
            ("sync source folder", ErrorKind::StorageFull),
        ] {
            let (_t, src, dst, mut disk) = two_folders();
            disk.fail_at = Some((step, kind));
            copy_then_remove_on(&mut disk, &src, &dst).unwrap();
            assert_eq!(read(&disk.from), Folder::new());
            assert_eq!(read(&disk.to), folder(&[("a.flac", b"audio")]));
        }
    }

    /// A removal that reports the file gone may have been the one that
    /// removed it: the copy is then the only one.
    #[test]
    fn a_source_that_is_gone_does_not_take_the_copy_with_it() {
        let (_t, src, dst, mut disk) = two_folders();
        disk.fail_at = Some(("remove", ErrorKind::NotFound));
        copy_then_remove_on(&mut disk, &src, &dst).unwrap();
        assert_eq!(read(&disk.to), folder(&[("a.flac", b"audio")]));
    }

    /// Also an empty file, which looks like the claim on the name.
    #[test]
    fn a_target_that_appears_during_the_copy_is_not_replaced() {
        for no_links in [false, true] {
            for theirs in [&b"theirs"[..], b""] {
                let (_t, src, dst, mut disk) = two_folders();
                disk.no_links = no_links;
                disk.appears = Some(theirs);
                let e = copy_then_remove_on(&mut disk, &src, &dst).unwrap_err();
                assert_eq!(e.kind(), ErrorKind::AlreadyExists);
                assert_eq!(read(&disk.from), folder(&[("a.flac", b"audio")]));
                assert_eq!(read(&disk.to), folder(&[("a.flac", theirs)]));
            }
        }
    }

    /// Without hard links the name is claimed first; what another program
    /// puts in the claim's place is theirs.
    #[test]
    fn a_claim_that_is_taken_over_is_not_replaced() {
        struct TakenOver;
        impl Disk for TakenOver {
            fn link(&mut self, _: &Path, _: &Path) -> io::Result<()> {
                Err(ErrorKind::Unsupported.into())
            }
            fn rename(&mut self, _: &Path, to: &Path) -> io::Result<()> {
                fs::write(to, b"theirs")?;
                Err(ErrorKind::PermissionDenied.into())
            }
        }
        let (_t, src, dst, disk) = two_folders();
        copy_then_remove_on(&mut TakenOver, &src, &dst).unwrap_err();
        assert_eq!(read(&disk.from), folder(&[("a.flac", b"audio")]));
        assert_eq!(read(&disk.to), folder(&[("a.flac", b"theirs")]));
    }

    /// Two files on their way to one name: the second is told that it is
    /// taken, so that the trash gives it another.
    #[test]
    fn a_name_another_move_is_writing_counts_as_taken() {
        struct Between(PathBuf, PathBuf);
        impl Disk for Between {
            fn sync_file(&mut self, file: &fs::File) -> io::Result<()> {
                let e = copy_then_remove(&self.0, &self.1).unwrap_err();
                assert_eq!(e.kind(), ErrorKind::AlreadyExists);
                RealDisk.sync_file(file)
            }
        }
        let (_t, src, dst, disk) = two_folders();
        let other = disk.from.join("other.flac");
        fs::write(&other, b"other").unwrap();
        copy_then_remove_on(&mut Between(other, dst.clone()), &src, &dst).unwrap();
        assert_eq!(read(&disk.from), folder(&[("other.flac", b"other")]));
        assert_eq!(read(&disk.to), folder(&[("a.flac", b"audio")]));
    }

    #[test]
    fn what_a_crash_left_goes_with_the_next_move_into_the_folder() {
        let (_t, src, dst, disk) = two_folders();
        for left in [TEMP, ".rip.log.musaic-move.tmp"] {
            fs::write(disk.to.join(left), b"aud").unwrap();
            assert_eq!(
                crate::multi_disc::entry_kind_of(left),
                Some(crate::multi_disc::EntryKind::Junk)
            );
        }
        fs::write(disk.to.join(".b.flac.tmp"), b"theirs").unwrap();
        assert!(musaic_scan::list_flacs(&disk.to).is_empty());
        copy_then_remove(&src, &dst).unwrap();
        assert_eq!(
            read(&disk.to),
            folder(&[("a.flac", b"audio"), (".b.flac.tmp", b"theirs")])
        );
    }

    /// A name that leaves no room for the temporary one's addition.
    #[test]
    fn a_file_with_the_longest_name_is_copied() {
        let (_t, src, _, disk) = two_folders();
        let long = format!("{}.flac", "n".repeat(250));
        // Windows limits the whole path, unless told otherwise.
        if let Err(e) = fs::write(disk.from.join(&long), b"long") {
            println!("skipped: the name is too long here: {e}");
            return;
        }
        fs::remove_file(src).unwrap();
        copy_then_remove(&disk.from.join(&long), &disk.to.join(&long)).unwrap();
        assert_eq!(read(&disk.from), Folder::new());
        assert_eq!(read(&disk.to), folder(&[(&long, b"long")]));
    }

    #[cfg(unix)]
    #[test]
    fn the_copy_has_the_mode_before_it_has_the_name() {
        use std::os::unix::fs::PermissionsExt;
        struct Looks(PathBuf);
        impl Disk for Looks {
            fn sync_file(&mut self, file: &fs::File) -> io::Result<()> {
                assert!(!self.0.exists());
                assert_eq!(file.metadata()?.permissions().mode() & 0o777, 0o440);
                RealDisk.sync_file(file)
            }
        }
        let (_t, src, dst, _) = two_folders();
        fs::set_permissions(&src, fs::Permissions::from_mode(0o440)).unwrap();
        copy_then_remove_on(&mut Looks(dst.clone()), &src, &dst).unwrap();
        let mode = fs::metadata(&dst).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o440);
    }

    /// The folder each new one is in, up to the one that was there.
    #[test]
    fn a_new_folder_is_synced_where_it_is_listed() {
        struct Synced(Vec<PathBuf>);
        impl Disk for Synced {
            fn sync_dir(&mut self, dir: &Path) -> io::Result<()> {
                self.0.push(dir.to_path_buf());
                RealDisk.sync_dir(dir)
            }
        }
        let t = tempfile::tempdir().unwrap();
        let (root, dir) = (t.path().join("trash"), t.path().join("trash/Album"));
        let mut disk = Synced(Vec::new());
        create_dir_synced(&mut disk, &dir).unwrap();
        assert!(dir.is_dir());
        assert_eq!(disk.0, [root, t.path().to_path_buf()]);
        disk.0.clear();
        create_dir_synced(&mut disk, &dir).unwrap();
        assert!(disk.0.is_empty());
    }

    /// Two real volumes, where this system has them at hand.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_file_is_moved_to_another_volume() {
        use std::os::unix::fs::MetadataExt;
        let (_t, src, _, disk) = two_folders();
        let Ok(other) = tempfile::tempdir_in("/dev/shm") else {
            println!("skipped: no second volume");
            return;
        };
        let dev = |p: &Path| fs::metadata(p).unwrap().dev();
        if dev(other.path()) == dev(&src) {
            println!("skipped: no second volume");
            return;
        }
        move_noclobber(&src, &other.path().join("a.flac")).unwrap();
        assert_eq!(read(&disk.from), Folder::new());
        assert_eq!(read(other.path()), folder(&[("a.flac", b"audio")]));
    }
}
