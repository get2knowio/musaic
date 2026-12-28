//! Invented albums with chosen releases, their images, and what a test of the
//! cover rule asks of the [`World`] (spec 021). Included with `#[path]` beside
//! `dispatch_world.rs`. The audio is noise; nothing goes to the network.
#![allow(dead_code, unused_imports)]

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use musaic_app::app::CoverPoint;
use musaic_app::ops::OpError;
use musaic_app::ops::cover_rule::{RunAlbum, RunDetail, RunState, Status};
use musaic_db::cover_runs::{self, Run};

use crate::world::{Tweak, World, files, until};

#[path = "../../../musaic-services/tests/common/flac_audio.rs"]
pub mod flac_audio;
pub use flac_audio::Flac;

pub type CoverAct = Box<dyn FnMut(&CoverPoint) -> bool + Send>;

/// What a test sets and reads while the app runs.
#[derive(Default)]
pub struct Seams {
    /// The free space of every volume.
    pub free: AtomicU64,
    pub points: Mutex<Vec<CoverPoint>>,
    pub act: Mutex<Option<CoverAct>>,
    /// Done once, the next time the free space is read: for a list being
    /// prepared, after an album's image is fetched and before the list names it.
    pub at_space: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Seams {
    pub fn then(&self, act: impl FnMut(&CoverPoint) -> bool + Send + 'static) {
        *self.act.lock().unwrap() = Some(Box::new(act));
    }

    fn reach(&self, point: &CoverPoint) -> bool {
        self.points.lock().unwrap().push(point.clone());
        // Taken out while it runs: what it does may reach a point itself.
        let act = self.act.lock().unwrap().take();
        let Some(mut act) = act else {
            return true;
        };
        let go_on = act(point);
        self.act.lock().unwrap().get_or_insert(act);
        go_on
    }
}

pub struct Covers {
    pub w: World,
    pub seams: Arc<Seams>,
}

/// The release chosen for the invented album `title`.
pub fn release_of(title: &str) -> String {
    let n = title.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    format!("00000000-0000-4000-8000-{:012x}", n & 0xffff_ffff_ffff)
}

pub fn folder(title: &str) -> String {
    format!("The Invented - {title} [FLAC]")
}

/// The track files of an invented album.
pub const TRACKS: [&str; 2] = ["01 - Track 1.flac", "02 - Track 2.flac"];

pub fn track(title: &str, n: u8) -> Flac {
    let mut flac = Flac::numbered(n);
    flac.tags = vec![
        ("ARTIST".into(), "The Invented".into()),
        ("ALBUMARTIST".into(), "The Invented".into()),
        ("ALBUM".into(), title.into()),
        ("TITLE".into(), format!("Track {n}")),
        ("TRACKNUMBER".into(), n.to_string()),
        ("DATE".into(), "2001".into()),
    ];
    flac.audio.extend(title.bytes());
    flac
}

fn png(shade: u8) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    image::RgbImage::from_pixel(8, 8, image::Rgb([shade, 120, 200]))
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

impl Covers {
    /// An empty library, the rule never activated.
    pub fn off() -> Covers {
        Covers::off_with(crate::world::no_tweak())
    }

    /// [`Covers::off`], with something more of the test's in every app built.
    pub fn off_with(more: Tweak) -> Covers {
        let seams = Arc::new(Seams::default());
        seams.free.store(1 << 40, Ordering::SeqCst);
        let held = seams.clone();
        let tweak: Tweak = Arc::new(move |builder| {
            let (at, free) = (held.clone(), held.clone());
            more(builder)
                .cover_hook(Arc::new(move |p| at.reach(p)))
                .free_space(Arc::new(move |_| {
                    let act = free.at_space.lock().unwrap().take();
                    if let Some(act) = act {
                        act();
                    }
                    Ok(free.free.load(Ordering::SeqCst))
                }))
        });
        Covers {
            w: World::off_tweaked(true, tweak),
            seams,
        }
    }

    /// [`Covers::off`], the rule activated.
    pub fn on() -> Covers {
        let c = Covers::off();
        c.activate();
        c
    }

    pub fn activate(&self) -> Status {
        let ops = self.w.app.ops();
        let rule = ops.cover_rule();
        let digest = rule.preview().unwrap().digest;
        rule.activate(&digest).unwrap()
    }

    /// The app closed and started again, with no hook left acting.
    pub fn restart(&mut self) {
        *self.seams.act.lock().unwrap() = None;
        self.w.restart();
    }

    pub fn dir(&self, title: &str) -> PathBuf {
        self.w.lib.join(folder(title))
    }

    /// Put an invented album of two tracks in the library.
    pub fn add(&self, title: &str) {
        let dir = self.dir(title);
        std::fs::create_dir_all(&dir).unwrap();
        for (i, name) in TRACKS.iter().enumerate() {
            track(title, i as u8 + 1).write(&dir.join(name));
        }
    }

    /// The archive holds a front image for the album's release.
    pub fn image(&self, title: &str) {
        let shade = title.len() as u8;
        self.w
            .service
            .2
            .images
            .lock()
            .unwrap()
            .insert(release_of(title), png(shade));
    }

    /// The collector chose a release for the album, announced as a save does.
    pub fn choose(&self, title: &str) {
        self.w.sql(&format!(
            "UPDATE albums SET mb_release_mbid = '{}', mb_release_group_mbid = '{}',
                 mb_anchor_chosen = 1 WHERE dir_name = '{}'",
            release_of(title),
            release_of(&format!("group of {title}")),
            folder(title),
        ));
        self.announce_choice(&self.id(title));
    }

    /// What a save publishes once it has stored a release for the album. A
    /// test that writes one by itself has to say so too: nothing else makes
    /// the checks look at the album again.
    pub fn announce_choice(&self, album_id: &str) {
        self.w
            .app
            .bus()
            .publish(&musaic_events::Event::AlbumMbAnchorSet {
                album_id: album_id.to_owned(),
                source: "save".into(),
            });
    }

    /// [`Covers::announce_choice`] of every album.
    pub fn announce_choices(&self) {
        let conn = self.w.conn();
        let mut stmt = conn.prepare("SELECT id FROM albums ORDER BY id").unwrap();
        let ids: Vec<String> = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        for id in ids {
            self.announce_choice(&id);
        }
    }

    pub fn id(&self, title: &str) -> String {
        self.w.id(&folder(title))
    }

    /// Albums that qualify, added and scanned: the scan's id.
    pub fn scan_of(&self, titles: &[&str]) -> String {
        for title in titles {
            self.add(title);
            self.image(title);
        }
        self.w.scan_then(|_| {
            for title in titles {
                self.choose(title);
            }
        })
    }

    pub fn run_of(&self, scan: &str) -> Option<Run> {
        cover_runs::for_scan(&self.w.conn(), scan).unwrap()
    }

    pub fn detail(&self, run: &str) -> RunDetail {
        self.w.app.ops().cover_rule().run(run).unwrap()
    }

    /// Wait until the run is in `state`.
    pub fn run_in(&self, run: &str, state: RunState) -> RunDetail {
        let mut last = None;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            let detail = self.detail(run);
            if detail.run.state == state {
                return detail;
            }
            last.replace(detail);
            assert!(
                std::time::Instant::now() < deadline,
                "not {state:?}: {last:?}, seen {:?} {:?}",
                self.w.steps.seen.lock().unwrap(),
                self.seams.points.lock().unwrap(),
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Wait for the scan's list to be there to approve.
    pub fn listed(&self, scan: &str) -> String {
        let id = until("the scan's list", || self.run_of(scan).map(|r| r.id));
        self.run_in(&id, RunState::AwaitingApproval);
        id
    }

    /// The list of a scan of `titles`, waiting for approval.
    pub fn prepared(&self, titles: &[&str]) -> String {
        let scan = self.scan_of(titles);
        self.listed(&scan)
    }

    pub fn approve_only(&self, run: &str, titles: Option<&[&str]>) -> Result<(), OpError> {
        let digest = self.detail(run).digest.expect("a list to approve");
        let ids: Option<Vec<String>> = titles.map(|t| t.iter().map(|t| self.id(t)).collect());
        // Refused while the work gate is a restore's.
        self.w
            .app
            .ops()
            .cover_rule()
            .approve(run, &digest, ids.as_deref())
            .map(|_| ())
    }

    pub fn approve(&self, run: &str) {
        self.approve_only(run, None).unwrap();
    }

    /// Wait for the run to end and its refresh to be announced.
    pub fn finished(&self, run: &str) -> RunDetail {
        self.run_in(run, RunState::Done)
    }

    /// Prepare, approve and wait.
    pub fn written(&self, titles: &[&str]) -> String {
        let run = self.prepared(titles);
        self.approve(&run);
        self.finished(&run);
        run
    }

    /// One album's entry of a run, by title.
    pub fn album(&self, run: &str, title: &str) -> RunAlbum {
        self.detail(run)
            .albums
            .into_iter()
            .find(|a| a.title == title)
            .unwrap_or_else(|| panic!("{title} is not listed"))
    }

    pub fn outcome(&self, run: &str, title: &str) -> (Option<&'static str>, Option<String>) {
        let album = self.album(run, title);
        (album.outcome, album.reason)
    }

    /// Every library file: its bytes and modification time.
    pub fn files(&self) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
        files(&self.w.lib)
    }

    /// The bytes of each track and of the sidecar of an album.
    pub fn bytes(&self, title: &str) -> BTreeMap<PathBuf, Vec<u8>> {
        files(&self.dir(title))
            .into_iter()
            .map(|(path, (bytes, _))| (path, bytes))
            .collect()
    }

    /// Whether the run wrote the album: a picture in every track and a
    /// `cover.jpg`.
    pub fn has_cover(&self, title: &str) -> bool {
        let dir = self.dir(title);
        dir.join("cover.jpg").is_file()
            && TRACKS.iter().all(|t| {
                musaic_services::cover_eligibility::read_track(&dir.join(t), t.to_string())
                    == Err(musaic_app::ops::cover_rule::Reason::EmbeddedArt)
            })
    }
}
