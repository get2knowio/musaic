//! Whether one album qualifies for the cover rule, or why not (spec 021).
//! Invented albums in a temp dir; the image comes from a stub. Nothing in an
//! album folder may change.

mod common;
#[path = "common/flac_audio.rs"]
mod invented;

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use common::{connect, fresh_db};
use invented::Flac;
use musaic_db::cover_runs::Reason;
use musaic_net::{CoverError, CoverImage};
use musaic_scan::TrackOrder;
use musaic_services::album_save::FullCovers;
use musaic_services::cover_eligibility::{
    Assessment, EligibilityEnv, Qualified, assess, open_for_write,
};
use musaic_services::cover_images::ImageStore;
use musaic_services::scan::HeldAlbums;
use rusqlite::Connection;

const RELEASE: &str = "11111111-2222-4333-8444-555555555555";

struct Covers;

impl FullCovers for Covers {
    fn full_front(&self, release_id: &str) -> Result<CoverImage, CoverError> {
        assert_eq!(release_id, RELEASE);
        let mut png = io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(8, 8, image::Rgb([1, 120, 200]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        Ok(CoverImage {
            bytes: png.into_inner(),
            mime: "image/png".into(),
        })
    }
}

struct World {
    tmp: tempfile::TempDir,
    conn: Connection,
    dir: PathBuf,
    config: PathBuf,
    album: String,
}

fn name(n: u8) -> String {
    format!("{n:02} - Track {n}.flac")
}

fn world() -> World {
    let tmp = tempfile::tempdir().unwrap();
    let base = musaic_scan::py_resolve(tmp.path());
    let lib = base.join("lib");
    let dir = lib.join("The Invented - Night Drive [FLAC]");
    std::fs::create_dir_all(&dir).unwrap();
    for n in 1..=3 {
        Flac::numbered(n).write(&dir.join(name(n)));
    }
    let mut conn = connect(&fresh_db(tmp.path()));
    let album = musaic_scan::scan_album(&dir, TrackOrder::DiscTrack).unwrap();
    musaic_db::albums::upsert_album(
        &mut conn,
        &lib.to_string_lossy(),
        "2030-01-01T00:00:00Z",
        &album,
    )
    .unwrap();
    conn.execute(
        "UPDATE albums SET mb_anchor_chosen = 1, mb_release_mbid = ?1",
        [RELEASE],
    )
    .unwrap();
    let config = base.join("config");
    std::fs::create_dir_all(&config).unwrap();
    World {
        conn,
        dir,
        config,
        album: album.id,
        tmp,
    }
}

/// What an assessment is given besides the files.
struct Seams {
    held: HeldAlbums,
    checks: bool,
    space: fn(&Path) -> io::Result<u64>,
    open: fn(&Path) -> io::Result<()>,
}

impl Default for Seams {
    fn default() -> Seams {
        Seams {
            held: HeldAlbums::default(),
            checks: true,
            space: |_| Ok(u64::MAX),
            open: open_for_write,
        }
    }
}

type Snapshot = BTreeMap<PathBuf, (Vec<u8>, Option<SystemTime>)>;

impl World {
    fn snapshot(&self) -> Snapshot {
        let mut out = Snapshot::new();
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return out;
        };
        out.insert(
            self.dir.clone(),
            (
                Vec::new(),
                std::fs::metadata(&self.dir).unwrap().modified().ok(),
            ),
        );
        for e in entries {
            let e = e.unwrap();
            out.insert(
                e.path(),
                (
                    std::fs::read(e.path()).unwrap_or_default(),
                    std::fs::symlink_metadata(e.path()).unwrap().modified().ok(),
                ),
            );
        }
        out
    }

    /// Assess, and see that nothing in the folder changed.
    fn assess_with(&self, seams: &Seams) -> Assessment {
        let images = ImageStore::new(&self.config);
        let checks = |_: &str| seams.checks;
        let env = EligibilityEnv {
            held: &seams.held,
            checks_finished: &checks,
            images: &images,
            covers: &Covers,
            config_dir: &self.config,
            space: &seams.space,
            open_for_write: &seams.open,
        };
        let before = self.snapshot();
        let got = assess(&self.conn, &self.album, &env).unwrap();
        assert_eq!(self.snapshot(), before, "the folder changed");
        got
    }

    fn assess(&self) -> Assessment {
        self.assess_with(&Seams::default())
    }

    fn left(&self) -> Reason {
        match self.assess() {
            Assessment::Left(reason) => reason,
            other => panic!("{other:?}"),
        }
    }

    fn qualified(&self, seams: &Seams) -> Qualified {
        match self.assess_with(seams) {
            Assessment::Qualifies(q) => *q,
            other => panic!("{other:?}"),
        }
    }

    fn sql(&self, sql: &str) {
        self.conn.execute_batch(sql).unwrap();
    }
}

fn left_with(w: &World, seams: &Seams, want: Reason) {
    match w.assess_with(seams) {
        Assessment::Left(reason) => assert_eq!(reason, want),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_confirmed_album_without_art_qualifies() {
    let w = world();
    let q = w.qualified(&Seams::default());
    assert_eq!(q.release_id, RELEASE);
    let files: Vec<&str> = q.facts.tracks.iter().map(|t| t.file.as_str()).collect();
    assert_eq!(files, [name(1), name(2), name(3)]);
    for t in &q.facts.tracks {
        let bytes = std::fs::read(w.dir.join(&t.file)).unwrap();
        assert_eq!(t.len, bytes.len() as u64);
        assert_eq!(t.lead_len, t.len - Flac::numbered(1).audio.len() as u64);
        assert_eq!(t.sha256.len(), 64);
        assert_eq!(t.audio_md5, "07".repeat(16));
    }
    assert!(ImageStore::new(&w.config).read(&q.image.sha256).is_ok());
}

#[test]
fn not_confirmed() {
    let w = world();
    w.sql("UPDATE albums SET mb_anchor_chosen = 0");
    assert_eq!(w.left(), Reason::NotConfirmed);
}

#[test]
fn a_chosen_mark_without_a_release_id() {
    let w = world();
    for value in ["NULL", "''", "'not an id'"] {
        w.sql(&format!("UPDATE albums SET mb_release_mbid = {value}"));
        assert_eq!(w.left(), Reason::NoReleaseId, "{value}");
    }
}

#[test]
fn one_track_with_embedded_art() {
    let w = world();
    Flac {
        picture: Some(3),
        ..Flac::numbered(3)
    }
    .write(&w.dir.join(name(3)));
    assert_eq!(w.left(), Reason::EmbeddedArt);
}

#[test]
fn embedded_art_of_another_type() {
    let w = world();
    Flac {
        picture: Some(8),
        ..Flac::numbered(1)
    }
    .write(&w.dir.join(name(1)));
    assert_eq!(w.left(), Reason::EmbeddedArt);
    let mut commented = Flac::numbered(1);
    commented.tags.push(("COVERART".into(), "aGk=".into()));
    commented.write(&w.dir.join(name(1)));
    assert_eq!(w.left(), Reason::EmbeddedArt);
}

#[test]
fn an_existing_sidecar() {
    for file in ["cover.jpg", "Folder.JPG", "front.png", "COVER.jpeg"] {
        let w = world();
        std::fs::write(w.dir.join(file), b"art").unwrap();
        assert_eq!(w.left(), Reason::CoverFilePresent, "{file}");
    }
    let w = world();
    std::fs::write(w.dir.join("back.jpg"), b"art").unwrap();
    w.qualified(&Seams::default());
}

#[test]
fn an_unreadable_track() {
    let w = world();
    std::fs::write(w.dir.join(name(2)), b"not audio").unwrap();
    assert_eq!(w.left(), Reason::Unreadable);
}

#[test]
fn a_read_only_target() {
    let w = world();
    let denied = Seams {
        open: |path| {
            if path.to_string_lossy().ends_with("Track 2.flac") {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            open_for_write(path)
        },
        ..Seams::default()
    };
    left_with(&w, &denied, Reason::NotWritable);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode =
            |m| std::fs::set_permissions(&w.dir, std::fs::Permissions::from_mode(m)).unwrap();
        mode(0o555);
        left_with(&w, &Seams::default(), Reason::NotWritable);
        mode(0o755);
    }
}

#[test]
fn two_tracks_are_one_file() {
    let w = world();
    std::fs::remove_file(w.dir.join(name(2))).unwrap();
    std::fs::hard_link(w.dir.join(name(1)), w.dir.join(name(2))).unwrap();
    assert_eq!(w.left(), Reason::SameFile);
}

#[cfg(unix)]
#[test]
fn a_track_with_another_hard_link() {
    let w = world();
    std::fs::hard_link(w.dir.join(name(1)), w.tmp.path().join("elsewhere.flac")).unwrap();
    assert_eq!(w.left(), Reason::SameFile);
}

#[cfg(unix)]
#[test]
fn a_track_that_is_a_symlink() {
    let w = world();
    let outside = w.tmp.path().join("outside.flac");
    Flac::numbered(2).write(&outside);
    std::fs::remove_file(w.dir.join(name(2))).unwrap();
    std::os::unix::fs::symlink(&outside, w.dir.join(name(2))).unwrap();
    assert_eq!(w.left(), Reason::SameFile);
}

#[test]
fn an_unsupported_layout() {
    let w = world();
    Flac {
        id3_prefix: true,
        ..Flac::numbered(2)
    }
    .write(&w.dir.join(name(2)));
    assert_eq!(w.left(), Reason::LayoutUnsupported);
}

#[test]
fn a_missing_album() {
    let w = world();
    w.sql("UPDATE albums SET missing_since = '2030-01-02T00:00:00Z'");
    assert_eq!(w.left(), Reason::Missing);
}

#[test]
fn an_absent_folder() {
    let w = world();
    std::fs::rename(&w.dir, w.tmp.path().join("moved")).unwrap();
    assert_eq!(w.left(), Reason::Unreadable);
}

#[test]
fn a_held_album_and_unfinished_checks() {
    let w = world();
    let mut held = HeldAlbums::default();
    held.ids.insert(w.album.clone());
    let seams = Seams {
        held,
        ..Seams::default()
    };
    left_with(&w, &seams, Reason::Held);
    let seams = Seams {
        checks: false,
        ..Seams::default()
    };
    left_with(&w, &seams, Reason::ChecksUnfinished);
}

#[test]
fn exhausted_recovery_storage() {
    let w = world();
    let seams = Seams {
        space: |p| Ok(if p.ends_with("config") { 1 } else { u64::MAX }),
        ..Seams::default()
    };
    left_with(&w, &seams, Reason::InsufficientRecoveryCapacity);
}

#[test]
fn exhausted_library_space() {
    let w = world();
    let seams = Seams {
        space: |p| Ok(if p.ends_with("config") { u64::MAX } else { 1 }),
        ..Seams::default()
    };
    left_with(&w, &seams, Reason::InsufficientLibraryCapacity);
}

#[test]
fn space_that_cannot_be_read_is_unknown_and_refuses() {
    let w = world();
    let seams = Seams {
        space: |_| Err(io::ErrorKind::Unsupported.into()),
        ..Seams::default()
    };
    left_with(&w, &seams, Reason::SpaceUnknown);
}

#[test]
fn the_space_needed_is_the_sum_the_list_shows() {
    let w = world();
    let q = w.qualified(&Seams::default());
    let leads: u64 = q.facts.tracks.iter().map(|t| t.lead_len).sum();
    assert_eq!(q.facts.recovery_bytes, leads);
    let jpeg = ImageStore::new(&w.config).read(&q.image.sha256).unwrap();
    let block = 4 + musaic_tags::cover::front_picture_block(jpeg.clone()).len() as u64;
    let largest = q.facts.tracks.iter().map(|t| t.len).max().unwrap();
    // Each track grows by the picture, cover.jpg is added, and one new copy
    // of the largest track stands beside its original at a time.
    assert_eq!(
        q.facts.library_bytes,
        3 * block + jpeg.len() as u64 + largest + block
    );
}

#[test]
fn an_album_that_is_gone_is_missing() {
    let w = world();
    w.sql("DELETE FROM albums");
    assert_eq!(w.left(), Reason::Missing);
}

#[test]
fn metadata_too_large_to_be_put_back() {
    let w = world();
    Flac {
        paddings: vec![(1 << 24) - 1; 3],
        ..Flac::numbered(2)
    }
    .write(&w.dir.join(name(2)));
    assert_eq!(w.left(), Reason::LayoutUnsupported);
}
