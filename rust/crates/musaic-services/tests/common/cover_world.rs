//! One invented album in a temp dir and the store its write is recorded in
//! (spec 021). Needs `common` and `invented` beside it.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use musaic_services::cover_eligibility::{TrackFacts, open_for_write, read_tracks};
use musaic_services::cover_record::{CoverStore, RunRecord};
use musaic_services::cover_write::{
    AlbumToWrite, Flow, Point, Restored, WriteOutcome, restore_album, write_album,
};

use crate::invented::Flac;

pub const IMAGE: &[u8] = b"\xFF\xD8\xFF\xE0 invented image bytes";
pub const RUN: &str = "0b8c2f4e-run";

pub fn name(n: u8) -> String {
    format!("{n:02} - Track {n}.flac")
}

pub struct World {
    pub tmp: tempfile::TempDir,
    pub lib: PathBuf,
    pub dir: PathBuf,
    pub config: PathBuf,
    pub store: Arc<CoverStore>,
    pub album: String,
    pub tracks: Vec<TrackFacts>,
    /// Every file of the folder as it was made.
    pub before: BTreeMap<String, Vec<u8>>,
}

impl World {
    pub fn new() -> World {
        World::of([Flac::numbered(1), Flac::numbered(2), Flac::numbered(3)].to_vec())
    }

    pub fn of(flacs: Vec<Flac>) -> World {
        let tmp = tempfile::tempdir().unwrap();
        let base = musaic_scan::py_resolve(tmp.path());
        let lib = base.join("lib");
        let dir = lib.join("Night Drive");
        std::fs::create_dir_all(&dir).unwrap();
        for (i, flac) in flacs.iter().enumerate() {
            flac.write(&dir.join(name(i as u8 + 1)));
        }
        std::fs::write(dir.join("notes.txt"), b"kept").unwrap();
        let config = base.join("config");
        let tracks = read_tracks(&dir, &open_for_write).unwrap();
        let mut w = World {
            album: musaic_core::album_id(&dir.to_string_lossy()),
            store: CoverStore::open(&config.join("cover-runs")),
            tmp,
            lib,
            dir,
            config,
            tracks,
            before: BTreeMap::new(),
        };
        w.before = w.files();
        w
    }

    pub fn files(&self) -> BTreeMap<String, Vec<u8>> {
        std::fs::read_dir(&self.dir)
            .unwrap()
            .map(|e| {
                let e = e.unwrap();
                (
                    e.file_name().to_string_lossy().into_owned(),
                    std::fs::read(e.path()).unwrap_or_default(),
                )
            })
            .collect()
    }

    pub fn lead_path(&self, track: usize) -> PathBuf {
        self.config
            .join("cover-runs")
            .join(RUN)
            .join("0")
            .join(format!("{track}.lead"))
    }

    pub fn stored(&self) -> RunRecord {
        self.store.get(RUN).unwrap()
    }

    pub fn write_at(&self, at: &dyn Fn(Point) -> Flow) -> WriteOutcome {
        let mut record = RunRecord::new(RUN, &self.lib.to_string_lossy(), "epoch");
        record.add(&AlbumToWrite {
            album_id: &self.album,
            path: &self.dir.to_string_lossy(),
            title: "Night Drive",
            artist: "The Invented",
            release_id: "11111111-2222-4333-8444-555555555555",
            tracks: &self.tracks,
            image: IMAGE,
        });
        self.store.save(&record).unwrap();
        write_album(&self.store, &mut record, 0, IMAGE, Some(at))
    }

    pub fn write(&self) -> WriteOutcome {
        self.write_at(&|_| Flow::Continue)
    }

    pub fn restore_at(&self, at: &dyn Fn(Point) -> Flow) -> Restored {
        let mut record = self.stored();
        restore_album(&self.store, &mut record, 0, Some(at)).unwrap()
    }

    pub fn restore(&self) -> Restored {
        self.restore_at(&|_| Flow::Continue)
    }
}
