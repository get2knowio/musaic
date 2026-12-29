//! A cover file is replaced and never written in: at every step the name leads
//! to the whole old image or the whole new one, and the new one is synced
//! before it takes the name. What a crash leaves is what is on the disk at that
//! step, so the tests read it there.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use musaic_tags::replace::{Disk, RealDisk};
use musaic_tags::sidecar::{restore_cover_sidecars_on, save_cover_to_album_dir_on};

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

struct Watched {
    dir: PathBuf,
    steps: Vec<(&'static str, Folder)>,
    fail_at: Option<&'static str>,
}

impl Watched {
    fn at(&mut self, step: &'static str) -> io::Result<()> {
        self.steps.push((step, read(&self.dir)));
        if self.fail_at == Some(step) {
            return Err(io::ErrorKind::StorageFull.into());
        }
        Ok(())
    }
}

impl Disk for Watched {
    fn wrote(&mut self) -> io::Result<()> {
        self.at("wrote")
    }
    fn sync_file(&mut self, file: &File) -> io::Result<()> {
        self.at("sync file")?;
        RealDisk.sync_file(file)
    }
    fn rename(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        self.at("rename")?;
        RealDisk.rename(from, to)
    }
    fn remove(&mut self, path: &Path) -> io::Result<()> {
        self.at("remove")?;
        RealDisk.remove(path)
    }
    fn sync_dir(&mut self, dir: &Path) -> io::Result<()> {
        assert_eq!(dir, self.dir);
        self.at("sync folder")?;
        RealDisk.sync_dir(dir)
    }
}

/// A folder with an old cover, and one that competes with it.
fn album(fail_at: Option<&'static str>) -> (tempfile::TempDir, Watched) {
    let t = tempfile::tempdir().unwrap();
    fs::write(t.path().join("cover.jpg"), b"old").unwrap();
    fs::write(t.path().join("cover.png"), b"other").unwrap();
    let disk = Watched {
        dir: t.path().to_path_buf(),
        steps: Vec::new(),
        fail_at,
    };
    (t, disk)
}

type Writer = fn(&mut Watched, &Path) -> bool;

/// Each writer, the temporary name it uses and what it leaves.
fn writers() -> [(Writer, &'static str); 2] {
    [
        (
            |disk, dir| save_cover_to_album_dir_on(disk, dir, b"new").is_some(),
            ".cover.jpg.tmp",
        ),
        (
            |disk, dir| {
                let saved = [
                    ("cover.jpg".to_owned(), b"new".to_vec()),
                    ("cover.png".to_owned(), b"other".to_vec()),
                ];
                restore_cover_sidecars_on(disk, dir, &saved).is_ok()
            },
            ".cover.jpg.restore.tmp",
        ),
    ]
}

#[test]
fn at_every_step_the_cover_is_the_old_or_the_new_one() {
    for (write, temp) in writers() {
        let (t, mut disk) = album(None);
        assert!(write(&mut disk, t.path()));
        let order: Vec<_> = disk.steps.iter().map(|(s, _)| *s).collect();
        assert_eq!(order, ["wrote", "sync file", "rename", "sync folder"]);
        assert!(
            musaic_scan::is_save_temp(temp),
            "{temp} is known as a leftover"
        );
        for (step, seen) in &disk.steps {
            // The competing file goes only once the new cover will last.
            let want = if *step == "sync folder" {
                folder(&[("cover.jpg", b"new"), ("cover.png", b"other")])
            } else {
                folder(&[
                    ("cover.jpg", b"old"),
                    ("cover.png", b"other"),
                    (temp, b"new"),
                ])
            };
            assert_eq!(*seen, want, "{temp}, {step}");
        }
        let left = read(t.path());
        assert_eq!(left["cover.jpg"], b"new");
        assert!(!left.contains_key(temp));
    }
}

#[test]
fn a_step_that_fails_leaves_the_folder_as_it_was() {
    for (write, temp) in writers() {
        for step in ["wrote", "sync file", "rename"] {
            let (t, mut disk) = album(Some(step));
            let before = read(t.path());
            assert!(!write(&mut disk, t.path()), "{temp}, {step}");
            assert_eq!(read(t.path()), before, "{temp}, {step}");
        }
    }
}

/// The new cover is in place by then, and whole.
#[test]
fn a_folder_that_cannot_be_synced_does_not_fail_the_write() {
    for (write, _) in writers() {
        let (t, mut disk) = album(Some("sync folder"));
        assert!(write(&mut disk, t.path()));
        assert_eq!(read(t.path())["cover.jpg"], b"new");
    }
}

fn saved(files: &[(&str, &[u8])]) -> Vec<(String, Vec<u8>)> {
    folder(files).into_iter().collect()
}

/// An undo: the change made a `cover.jpg` where there were two others.
#[test]
fn an_undo_removes_a_cover_only_once_the_saved_ones_are_there() {
    let before: [(&str, &[u8]); 2] = [("cover.jpeg", b"one"), ("cover.png", b"two")];
    for fail_at in [None, Some("rename"), Some("remove")] {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("cover.jpg"), b"the change's").unwrap();
        fs::write(t.path().join("folder.jpg"), b"never touched").unwrap();
        let mut disk = Watched {
            dir: t.path().to_path_buf(),
            steps: Vec::new(),
            fail_at,
        };
        let result = restore_cover_sidecars_on(&mut disk, t.path(), &saved(&before));
        let mut want = folder(&before);
        want.insert("folder.jpg".into(), b"never touched".to_vec());
        for (step, seen) in &disk.steps {
            assert!(
                seen.contains_key("cover.jpg"),
                "{step}: the folder lost its cover first"
            );
        }
        let removing: Vec<_> = disk.steps.iter().filter(|(s, _)| *s == "remove").collect();
        match fail_at {
            None => assert!(result.unwrap()),
            // Nothing saved could be written: the folder is as it was.
            Some("rename") => {
                assert!(!result.unwrap_err().changed);
                want = folder(&[("folder.jpg", b"never touched")]);
                want.insert("cover.jpg".into(), b"the change's".to_vec());
            }
            _ => {
                assert!(result.unwrap_err().changed, "the saved ones were written");
                want.insert("cover.jpg".into(), b"the change's".to_vec());
            }
        }
        assert_eq!(read(t.path()), want, "{fail_at:?}");
        if fail_at != Some("rename") {
            assert_eq!(removing.len(), 1);
            for (name, bytes) in before {
                assert_eq!(removing[0].1[name], bytes, "{name} was not there yet");
            }
        }
    }
}

/// On a volume that ignores case, where a test runs on one, `Cover.jpg` takes
/// the place of `cover.jpg`; elsewhere the two are different files.
#[test]
fn a_saved_cover_whose_name_differs_only_in_case_is_the_one_left() {
    let t = tempfile::tempdir().unwrap();
    fs::write(t.path().join("cover.jpg"), b"the change's").unwrap();
    let saved = saved(&[("Cover.jpg", b"theirs")]);
    assert!(restore_cover_sidecars_on(&mut RealDisk, t.path(), &saved).unwrap());
    assert_eq!(read(t.path()), folder(&[("Cover.jpg", b"theirs")]));
    assert!(!restore_cover_sidecars_on(&mut RealDisk, t.path(), &saved).unwrap());
}

/// A volume that ignores case and keeps the spelling a file has when another
/// is renamed over it.
#[derive(Default)]
struct IgnoresCase {
    removed: Vec<PathBuf>,
    respelling_fails: bool,
}

fn listed_as(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    fs::read_dir(path.parent()?)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name))
        .map(|e| e.path())
}

impl Disk for IgnoresCase {
    fn rename(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        match listed_as(to) {
            Some(there) if there == from => {
                if self.respelling_fails {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                fs::rename(from, to)
            }
            Some(there) => fs::rename(from, there),
            None => fs::rename(from, to),
        }
    }
    fn remove(&mut self, path: &Path) -> io::Result<()> {
        self.removed.push(path.to_path_buf());
        fs::remove_file(path)
    }
    fn same_file(&mut self, a: &Path, b: &Path) -> io::Result<bool> {
        let there = |p| listed_as(p).ok_or(io::ErrorKind::NotFound);
        Ok(there(a)? == there(b)?)
    }
}

#[test]
fn a_cover_just_written_under_another_spelling_is_not_removed() {
    for respelling_fails in [false, true] {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("cover.jpg"), b"the change's").unwrap();
        fs::write(t.path().join("cover.png"), b"not saved").unwrap();
        let mut disk = IgnoresCase {
            respelling_fails,
            ..Default::default()
        };
        let saved = saved(&[("Cover.jpg", b"theirs")]);
        assert!(restore_cover_sidecars_on(&mut disk, t.path(), &saved).unwrap());
        let name = if respelling_fails {
            "cover.jpg"
        } else {
            "Cover.jpg"
        };
        assert_eq!(read(t.path()), folder(&[(name, b"theirs")]));
        assert_eq!(disk.removed, [t.path().join("cover.png")]);
    }
}

/// Two names of one file where case counts: the saved one is listed, so the
/// other is no spelling of it.
#[test]
fn another_link_to_a_saved_cover_is_removed() {
    let t = tempfile::tempdir().unwrap();
    fs::write(t.path().join("cover.jpg"), b"theirs").unwrap();
    if let Err(e) = fs::hard_link(t.path().join("cover.jpg"), t.path().join("cover.png")) {
        println!("skipped: no hard links on this filesystem: {e}");
        return;
    }
    let saved = saved(&[("cover.jpg", b"theirs")]);
    assert!(restore_cover_sidecars_on(&mut RealDisk, t.path(), &saved).unwrap());
    assert_eq!(read(t.path()), folder(&[("cover.jpg", b"theirs")]));
}
