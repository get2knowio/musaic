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
