//! A tag save replaces the file and never writes in it: at every step the
//! name leads to the whole old file or the whole new one. What a crash leaves
//! is what is on the disk at that step, so the tests read it there.

#[path = "../../musaic-services/tests/common/flac_audio.rs"]
mod invented;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use invented::Flac;
use musaic_tags::FlacFile;
use musaic_tags::add_picture::temporary;
use musaic_tags::replace::{Disk, RealDisk};
use sha2::{Digest, Sha256};

/// Every file of a folder by name.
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

fn names(dir: &Path) -> Vec<String> {
    read(dir).into_keys().collect()
}

/// The real disk, with the folder as it is at each step written down.
struct Watched {
    dir: PathBuf,
    steps: Vec<(&'static str, Folder)>,
    fail_at: Option<&'static str>,
}

impl Watched {
    fn new(dir: &Path) -> Watched {
        Watched {
            dir: dir.to_path_buf(),
            steps: Vec::new(),
            fail_at: None,
        }
    }

    fn at(&mut self, step: &'static str) -> io::Result<()> {
        self.steps.push((step, read(&self.dir)));
        if self.fail_at == Some(step) {
            return Err(io::ErrorKind::StorageFull.into());
        }
        Ok(())
    }

    fn order(&self) -> Vec<&'static str> {
        self.steps.iter().map(|(s, _)| *s).collect()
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
        RealDisk.rename(from, to)?;
        self.at("renamed")
    }
    fn sync_dir(&mut self, dir: &Path) -> io::Result<()> {
        assert_eq!(dir, self.dir);
        self.at("sync folder")?;
        RealDisk.sync_dir(dir)
    }
}

const TEMP: &str = ".a.flac.musaic-tags.tmp";

fn track() -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("a.flac");
    Flac::numbered(1).write(&path);
    // The layout a save gives, so that a small edit keeps the size.
    edit(&path, SMALL[0], &mut RealDisk).unwrap();
    (t, path)
}

/// Titles of one length: the second fits where the first is.
const SMALL: [&str; 2] = ["Dusk", "Dawn"];

/// One that fits, one that does not.
fn values() -> [String; 2] {
    [
        SMALL[1].to_owned(),
        "Recorded in an invented hall. ".repeat(1000),
    ]
}

fn edit(path: &Path, title: &str, disk: &mut dyn Disk) -> io::Result<()> {
    let mut f = FlacFile::open(path)?;
    f.tags_mut().set("TITLE", title);
    f.save_on(disk).map(drop)
}

fn title(path: &Path) -> String {
    let f = FlacFile::open(path).unwrap();
    f.tags().unwrap().first("TITLE").unwrap().to_owned()
}

#[test]
fn at_every_step_the_file_is_the_old_or_the_new_one() {
    for (value, same_size) in values().iter().zip([true, false]) {
        let (t, path) = track();
        let old = fs::read(&path).unwrap();
        let mut disk = Watched::new(t.path());
        edit(&path, value, &mut disk).unwrap();
        let new = fs::read(&path).unwrap();
        assert_ne!(old, new);
        assert_eq!(old.len() == new.len(), same_size);
        assert_eq!(title(&path), *value);
        // The new file is whole and synced before it takes the name, and the
        // name's change is synced after it.
        assert_eq!(
            disk.order(),
            ["wrote", "sync file", "rename", "renamed", "sync folder"]
        );
        for (step, folder) in &disk.steps {
            let renamed = matches!(*step, "renamed" | "sync folder");
            let want = if renamed { &new } else { &old };
            assert!(folder["a.flac"] == *want, "{step}");
            assert_eq!(folder.contains_key(TEMP), !renamed, "{step}");
            if matches!(*step, "sync file" | "rename") {
                assert!(folder[TEMP] == new, "{step}: the new file is not whole");
            }
        }
        assert_eq!(names(t.path()), ["a.flac"]);
    }
}

#[test]
fn a_step_that_fails_leaves_the_old_file_and_nothing_else() {
    for value in values() {
        for step in ["wrote", "sync file", "rename"] {
            let (t, path) = track();
            let before = read(t.path());
            let mut disk = Watched::new(t.path());
            disk.fail_at = Some(step);
            let e = edit(&path, &value, &mut disk).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::StorageFull, "{step}");
            assert!(read(t.path()) == before, "{step}");
            // Nothing is left claimed: the next save goes through.
            edit(&path, &value, &mut RealDisk).unwrap();
            assert_eq!(title(&path), value);
        }
    }
}

/// The new file is in place by then, and whole.
#[test]
fn a_folder_that_cannot_be_synced_does_not_fail_the_save() {
    let (t, path) = track();
    let mut disk = Watched::new(t.path());
    disk.fail_at = Some("sync folder");
    edit(&path, SMALL[1], &mut disk).unwrap();
    assert_eq!(title(&path), SMALL[1]);
}

#[test]
fn what_a_crash_left_in_the_folder_goes_with_the_next_save() {
    let (t, path) = track();
    let dir = t.path();
    let ours = [
        TEMP.to_owned(),
        // Of a track that has another name by now.
        ".b.flac.musaic-tags.tmp".into(),
        format!(".{}.musaic-tags.tmp", "0a".repeat(32)),
        // Of the cover writers and of the track-tag file.
        ".b.flac.musaic-cover.tmp".into(),
        format!(".{}.musaic-cover.tmp", "0a".repeat(32)),
        ".cover.jpg.musaic-cover.tmp".into(),
        ".cover.jpg.tmp".into(),
        ".cover.PNG.restore.tmp".into(),
        ".media-manager-tags.json.tmp".into(),
    ];
    let theirs = [
        "a.flac.musaic-tags.tmp",
        ".notes.txt.musaic-tags.tmp",
        ".b.flac.tmp",
        "cover.jpg.tmp",
        ".cover.png.tmp",
        ".folder.jpg.restore.tmp",
        ".scan.jpg.musaic-cover.tmp",
    ];
    for n in ours.iter().map(String::as_str).chain(theirs) {
        fs::write(dir.join(n), b"half a file").unwrap();
    }
    // Not a file, so not one of ours.
    fs::create_dir(dir.join(".c.flac.musaic-tags.tmp")).unwrap();
    assert_eq!(musaic_scan::list_flacs(dir), std::slice::from_ref(&path));

    edit(&path, SMALL[1], &mut RealDisk).unwrap();

    fs::remove_dir(dir.join(".c.flac.musaic-tags.tmp")).unwrap();
    let mut left = theirs.to_vec();
    left.push("a.flac");
    left.sort_unstable();
    assert_eq!(names(dir), left);
}

/// Another save's temporary file is no leftover, and a track cannot be saved
/// twice at once.
#[test]
fn a_save_leaves_another_under_way_alone() {
    struct Between(PathBuf, PathBuf);
    impl Disk for Between {
        fn sync_file(&mut self, file: &File) -> io::Result<()> {
            edit(&self.1, SMALL[1], &mut RealDisk).unwrap();
            let e = edit(&self.0, "Third", &mut RealDisk).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::ResourceBusy);
            RealDisk.sync_file(file)
        }
    }
    let (t, path) = track();
    let other = t.path().join("b.flac");
    fs::copy(&path, &other).unwrap();
    edit(&path, SMALL[1], &mut Between(path.clone(), other.clone())).unwrap();
    assert_eq!(
        (title(&path), title(&other)),
        (SMALL[1].into(), SMALL[1].into())
    );
    assert_eq!(names(t.path()), ["a.flac", "b.flac"]);
}

/// Nor is a cover file's or a track's that the cover rule has written and not
/// yet put in place.
#[test]
fn a_save_leaves_a_cover_under_way_alone() {
    struct Between(PathBuf);
    impl Disk for Between {
        fn rename(&mut self, from: &Path, to: &Path) -> io::Result<()> {
            edit(&self.0, SMALL[1], &mut RealDisk).unwrap();
            RealDisk.rename(from, to)
        }
    }
    let (t, path) = track();
    let saved = [("cover.jpg".to_owned(), b"image".to_vec())];
    let mut disk = Between(path.clone());
    musaic_tags::sidecar::restore_cover_sidecars_on(&mut disk, t.path(), &saved).unwrap();
    assert_eq!(names(t.path()), ["a.flac", "cover.jpg"]);

    let other = t.path().join("b.flac");
    fs::copy(&path, &other).unwrap();
    let digest: String = Sha256::digest(fs::read(&other).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let staged = musaic_tags::add_picture::stage(&other, &digest, b"image").unwrap();
    edit(&path, SMALL[0], &mut RealDisk).unwrap();
    musaic_tags::add_picture::commit(staged).unwrap();
    assert_eq!(names(t.path()), ["a.flac", "b.flac", "cover.jpg"]);
}

#[test]
fn an_edit_made_while_the_file_is_copied_is_not_lost() {
    struct Editor(PathBuf);
    impl Disk for Editor {
        fn sync_file(&mut self, file: &File) -> io::Result<()> {
            let mut bytes = fs::read(&self.0)?;
            bytes.push(0);
            fs::write(&self.0, bytes)?;
            RealDisk.sync_file(file)
        }
    }
    let (t, path) = track();
    let mut theirs = fs::read(&path).unwrap();
    theirs.push(0);
    assert!(edit(&path, SMALL[1], &mut Editor(path.clone())).is_err());
    assert!(fs::read(&path).unwrap() == theirs);
    assert_eq!(names(t.path()), ["a.flac"]);
}

/// The small edit too: written through, it would show under every name and
/// could be torn under every name.
#[test]
fn another_hard_link_keeps_the_old_file() {
    for value in values() {
        let (t, path) = track();
        let other = t.path().join("elsewhere.flac");
        if let Err(e) = fs::hard_link(&path, &other) {
            println!("skipped: no hard links on this filesystem: {e}");
            return;
        }
        let old = fs::read(&path).unwrap();
        edit(&path, &value, &mut RealDisk).unwrap();
        assert_eq!(title(&path), value);
        assert!(fs::read(&other).unwrap() == old);
    }
}

#[cfg(unix)]
#[test]
fn a_symlink_stays_one_and_its_target_is_saved() {
    for value in values() {
        let (t, path) = track();
        let links = tempfile::tempdir().unwrap();
        let link = links.path().join("link.flac");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        edit(&link, &value, &mut RealDisk).unwrap();
        assert_eq!(fs::read_link(&link).unwrap(), path);
        assert_eq!(title(&path), value);
        assert_eq!(names(t.path()), ["a.flac"]);
        assert_eq!(names(links.path()), ["link.flac"]);
    }
}

/// A name that leaves no room for the temporary one's addition.
#[test]
fn a_track_with_the_longest_name_is_saved() {
    let (t, path) = track();
    let long = t.path().join(format!("{}.flac", "n".repeat(250)));
    assert!(temporary(&long).file_name().unwrap().len() < 255);
    // Windows limits the whole path, unless told otherwise.
    if let Err(e) = fs::rename(&path, &long) {
        println!("skipped: the name is too long here: {e}");
        return;
    }
    for value in values() {
        edit(&long, &value, &mut RealDisk).unwrap();
        assert_eq!(title(&long), value);
    }
    assert_eq!(names(t.path()).len(), 1);
}
