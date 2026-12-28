//! The acceptance story of spec 021 over HTTP (`quickstart.md`, steps 1 to 6
//! and 8, with restore's refusals), with invented albums and a stub archive:
//! activate, scan six albums of which one qualifies, approve, restore, approve
//! again and restore around an edit. Nothing goes to the network.

mod common;
#[path = "../../musaic-services/tests/common/flac_audio.rs"]
mod flac_audio;

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use axum::Router;
use common::{Got, Sandbox, call, files};
use flac_audio::Flac;
use musaic_api::{AppState, Network, router};
use musaic_net::{Request, Response, Transport, TransportError};
use serde_json::{Value, json};

/// The archive holds a front image for the releases named; every other request
/// finds nothing.
#[derive(Default)]
struct Stub {
    /// By a part of the URL: the content type and the body.
    images: Mutex<Vec<(String, &'static str, Vec<u8>)>>,
}

impl Transport for Stub {
    fn send(&self, request: &Request) -> Result<Response, TransportError> {
        let url = request.url();
        if request.host().contains("coverart") {
            let held = self.images.lock().unwrap();
            let found = held.iter().find(|(part, ..)| url.contains(part.as_str()));
            return Ok(Response {
                status: if found.is_some() { 200 } else { 404 },
                headers: vec![(
                    "content-type".into(),
                    found.map_or("text/plain", |f| f.1).into(),
                )],
                body: found.map(|f| f.2.clone()).unwrap_or_default(),
            });
        }
        Ok(Response {
            status: 200,
            headers: vec![("content-type".into(), "application/json".into())],
            body: br#"{"count":0,"release-groups":[],"release-count":0,"releases":[],"results":[],"status":"ok"}"#
                .to_vec(),
        })
    }
}

type Files = BTreeMap<PathBuf, (Vec<u8>, SystemTime)>;

const GOOD: &str = "Good";
const SIX: [&str; 6] = [
    GOOD,
    "Art On Three",
    "Folder Image",
    "Undecided",
    "Read Only",
    "No Picture",
];
const REASONS: [(&str, &str); 5] = [
    ("Art On Three", "embedded_art"),
    ("Folder Image", "cover_file_present"),
    ("Undecided", "not_confirmed"),
    ("Read Only", "not_writable"),
    ("No Picture", "image_invalid"),
];

fn release_of(title: &str) -> String {
    let n = SIX.iter().position(|t| *t == title).unwrap() + 1;
    format!("00000000-0000-4000-8000-{n:012}")
}

struct World {
    sb: Sandbox,
    lib: PathBuf,
    state: AppState,
    router: Router,
    free: Arc<AtomicU64>,
}

async fn until<T>(what: &str, mut ready: impl AsyncFnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(found) = ready().await {
            return found;
        }
        assert!(Instant::now() < deadline, "waited for {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// The bytes of every file, without the times.
fn bytes(files: &Files) -> Vec<(PathBuf, Vec<u8>)> {
    files
        .iter()
        .map(|(path, held)| (path.clone(), held.0.clone()))
        .collect()
}

impl World {
    fn new() -> World {
        let sb = Sandbox::new();
        let lib = sb.work.join("covers");
        std::fs::create_dir_all(&lib).unwrap();
        let stub = Arc::new(Stub::default());
        let mut png = Cursor::new(Vec::new());
        image::RgbImage::from_pixel(8, 8, image::Rgb([9, 120, 200]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        for title in SIX {
            let (kind, body) = match title {
                "No Picture" => ("text/html", b"<html>".to_vec()),
                _ => ("image/png", png.get_ref().clone()),
            };
            stub.images
                .lock()
                .unwrap()
                .push((release_of(title), kind, body));
        }
        let free = Arc::new(AtomicU64::new(1 << 40));
        let probe = free.clone();
        let state = AppState::builder(&sb.cfg)
            .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
            .network(Network::Live(stub))
            .fingerprinting(common::no_key_fingerprinting())
            .frontend_dir(None)
            .auto_snapshot(false)
            .check_sweep(true)
            .sweep_network(true)
            .sweep_settle(Duration::from_millis(20))
            .free_space(Arc::new(move |_| Ok(probe.load(Ordering::SeqCst))))
            .build()
            .unwrap();
        let router = router(state.clone());
        World {
            sb,
            lib,
            state,
            router,
            free,
        }
    }

    fn dir(&self, title: &str) -> PathBuf {
        self.lib.join(format!("The Invented - {title} [FLAC]"))
    }

    fn add(&self, title: &str) {
        let dir = self.dir(title);
        std::fs::create_dir_all(&dir).unwrap();
        for n in 1..=3u8 {
            let mut flac = Flac::numbered(n);
            flac.tags = [
                ("ARTIST", "The Invented".to_string()),
                ("ALBUMARTIST", "The Invented".to_string()),
                ("ALBUM", title.to_string()),
                ("TITLE", format!("Track {n}")),
                ("TRACKNUMBER", n.to_string()),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();
            flac.audio.extend(title.bytes());
            if title == "Art On Three" && n == 3 {
                flac.picture = Some(3);
            }
            flac.write(&dir.join(format!("0{n} - Track {n}.flac")));
        }
        if title == "Folder Image" {
            std::fs::write(dir.join("Folder.JPG"), b"a picture of mine").unwrap();
        }
    }

    /// Make the folder read-only, or writable again; a folder's mode is read
    /// even where the process may write anyway. Windows: a track's attribute.
    fn read_only(&self, on: bool) {
        let target = if cfg!(unix) {
            self.dir("Read Only")
        } else {
            self.dir("Read Only").join("02 - Track 2.flac")
        };
        let mut permissions = std::fs::metadata(&target).unwrap().permissions();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            permissions.set_mode(if on { 0o555 } else { 0o755 });
        }
        #[cfg(not(unix))]
        permissions.set_readonly(on);
        std::fs::set_permissions(&target, permissions).unwrap();
    }

    fn id(&self, title: &str) -> String {
        let resolved = musaic_scan::py_resolve(&self.dir(title));
        musaic_core::album_id(&resolved.to_string_lossy())
    }

    fn files(&self) -> Files {
        let mut out = Files::new();
        files(&self.lib, &mut out);
        out
    }

    /// Ask again while the work gate refuses.
    async fn ask(&self, method: &str, path: &str, body: Option<Value>) -> Got {
        until("the work gate", async || {
            let r = call(&self.router, method, path, body.as_ref()).await;
            let busy =
                r.status == 409 && r.json().get("reason").is_none() && r.text().contains("running");
            (!busy).then_some(r)
        })
        .await
    }

    async fn ok(&self, method: &str, path: &str, body: Option<Value>) -> Value {
        let r = self.ask(method, path, body).await;
        assert!(r.status < 300, "{method} {path}: {}", r.text());
        // No answer carries a path of the library.
        let lib = Sandbox::s(&self.lib);
        if !path.ends_with("/preview") && path != "/api/config" {
            assert!(!r.text().contains(&lib), "{method} {path}: {}", r.text());
        }
        r.json()
    }

    async fn run_in(&self, run: &str, state: &str) -> Value {
        until(state, async || {
            let detail = self
                .ok("GET", &format!("/api/cover-rule/runs/{run}"), None)
                .await;
            (detail["state"] == state).then_some(detail)
        })
        .await
    }

    /// Six albums, the choices made, the rule activated and then a scan; the
    /// scan's list, waiting.
    async fn listed(&self) -> String {
        for title in SIX {
            self.add(title);
        }
        self.read_only(true);
        let dir = json!({"library_dir": Sandbox::s(&self.lib)});
        self.ok("POST", "/api/config", Some(dir)).await;
        let preview = self.ok("GET", "/api/cover-rule/preview", None).await;
        let digest = json!({"digest": preview["digest"]});
        self.ok("POST", "/api/cover-rule/activate", Some(digest))
            .await;

        // Each album is held, as a writer would hold it, until its release is
        // chosen, so that the list is prepared of the choices.
        let ids: Vec<String> = SIX.iter().map(|t| self.id(t)).collect();
        let named: Vec<&str> = ids.iter().map(String::as_str).collect();
        let gate = self.state.gate().clone();
        let held = gate.album_slot(&named).expect("nothing has them");
        common::scan(&self.router).await;
        let conn = musaic_db::open_connection(self.state.app().db_path()).unwrap();
        for title in SIX.iter().filter(|t| **t != "Undecided") {
            let n = conn
                .execute(
                    "UPDATE albums SET mb_release_mbid = ?1, mb_anchor_chosen = 1 WHERE id = ?2",
                    [release_of(title), self.id(title)],
                )
                .unwrap();
            assert_eq!(n, 1, "{title}");
            // As a save does: the checks look at the album again.
            let app = self.state.app();
            app.bus().publish(&musaic_events::Event::AlbumMbAnchorSet {
                album_id: self.id(title),
                source: "save".into(),
            });
        }
        drop(held);

        let summary = until("the list", async || {
            let summary = self.ok("GET", "/api/scan/summary", None).await;
            (summary["coverRule"]["state"] == "awaiting_approval").then_some(summary)
        })
        .await;
        assert_eq!(summary["coverRule"]["eligible"], 1, "{summary}");
        assert_eq!(summary["coverRule"]["leftOut"], 5, "{summary}");
        summary["coverRule"]["runId"].as_str().unwrap().to_owned()
    }

    /// A list of the library, asked for.
    async fn ask_library(&self) -> String {
        let body = json!({"scope": "library"});
        let asked = self.ok("POST", "/api/cover-rule/prepare", Some(body)).await;
        asked["id"].as_str().unwrap().to_owned()
    }

    async fn approve(&self, run: &str) -> Value {
        let detail = self.run_in(run, "awaiting_approval").await;
        // The free space the list is read against is said with it.
        assert!(detail["free"]["recoveryBytes"].is_u64(), "{detail}");
        assert!(detail["free"]["libraryBytes"].is_u64(), "{detail}");
        let body = json!({"digest": detail["digest"]});
        self.ok(
            "POST",
            &format!("/api/cover-rule/runs/{run}/approve"),
            Some(body),
        )
        .await;
        self.run_in(run, "done").await
    }
}

fn album<'a>(detail: &'a Value, title: &str) -> &'a Value {
    detail["albums"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["title"] == title)
        .unwrap_or_else(|| panic!("{title}: {detail}"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_acceptance_story() {
    let w = World::new();
    // Steps 1 to 3: nothing is written by activating, scanning or preparing.
    let run = w.listed().await;
    let before = w.files();
    let detail = w.run_in(&run, "awaiting_approval").await;
    assert_eq!(album(&detail, GOOD)["outcome"], "eligible");
    for (title, reason) in REASONS {
        assert_eq!(album(&detail, title)["reason"], reason, "{title}");
    }
    let id = w.id(GOOD);
    let image = format!("/api/cover-rule/runs/{run}/albums/{id}/image");
    let r = call(&w.router, "GET", &image, None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert!(r.body.starts_with(&[0xFF, 0xD8]));
    assert_eq!(w.files(), before);

    // Step 4: only the one album changes.
    let done = w.approve(&run).await;
    assert_eq!(album(&done, GOOD)["outcome"], "written");
    let after = w.files();
    let good = w.dir(GOOD);
    assert!(after.contains_key(&good.join("cover.jpg")));
    for (path, held) in &before {
        if path.starts_with(&good) {
            assert_ne!(after[path].0, held.0, "{path:?}");
        } else {
            assert_eq!(&after[path], held, "{path:?}");
        }
    }
    assert_eq!(after.len(), before.len() + 1);
    let runs = w.ok("GET", "/api/cover-rule/runs", None).await;
    assert_eq!(runs["runs"][0]["restorable"], true, "{runs}");
    assert!(runs["runs"][0]["recoveryBytes"].as_u64().unwrap() > 0);

    // Step 5: restoring gives back the bytes of step 1.
    let restore = format!("/api/cover-rule/runs/{run}/albums/{id}/restore");
    let out = w.ok("POST", &restore, None).await;
    assert_eq!(out["damaged"], false, "{out}");
    assert_eq!(out["sidecar"], "restored", "{out}");
    assert_eq!(out["files"][0]["result"], "restored", "{out}");
    assert_eq!(bytes(&w.files()), bytes(&before));

    // Step 6: a new list is approved, a tag is edited with another tool, and
    // the restore leaves that track.
    let again = w.ask_library().await;
    w.approve(&again).await;
    let track = w.dir(GOOD).join("01 - Track 1.flac");
    let mut flac = musaic_tags::FlacFile::open(&track).unwrap();
    flac.tags_mut().set("TITLE", "My own title");
    flac.save().unwrap();
    let edited = std::fs::read(&track).unwrap();
    let restore_again = format!("/api/cover-rule/runs/{again}/albums/{id}/restore");
    let out = w.ok("POST", &restore_again, None).await;
    assert_eq!(out["files"][0]["name"], "01 - Track 1.flac");
    assert_eq!(out["files"][0]["result"], "left_edited", "{out}");
    assert_eq!(out["files"][1]["result"], "restored", "{out}");
    let now = w.files();
    assert_eq!(now[&track].0, edited);
    for (path, held) in &before {
        if *path != track {
            assert_eq!(now[path].0, held.0, "{path:?}");
        }
    }
    assert_eq!(now.len(), before.len());

    // Discard: confirmed, and then there is nothing to restore.
    let discard = format!("/api/cover-rule/runs/{again}/discard-recovery");
    let out = w.ok("POST", &discard, Some(json!({"confirm": true}))).await;
    assert_eq!(out["recoveryDiscarded"], true, "{out}");
    let r = w.ask("POST", &restore_again, None).await;
    assert_eq!(r.status, 410, "{}", r.text());
    assert_eq!(r.json()["code"], "recovery_discarded", "{}", r.text());

    // Restore's other refusals.
    let refused = async |want: &str| {
        let r = w.ask("POST", &restore, None).await;
        assert_eq!(r.status, 409, "{}", r.text());
        assert_eq!(r.json()["reason"], want, "{}", r.text());
    };
    let conn = musaic_db::open_connection(w.state.app().db_path()).unwrap();
    let missing = |since: Option<&str>| {
        conn.execute(
            "UPDATE albums SET missing_since = ?1 WHERE id = ?2",
            rusqlite::params![since, id],
        )
        .unwrap();
    };
    missing(Some("2030-01-01T00:00:00Z"));
    refused("album_missing").await;
    missing(None);
    let gate = w.state.gate().clone();
    let slot = gate.album_slot(&[id.as_str()]).expect("free");
    refused("album_held").await;
    drop(slot);

    // Step 8: with no room to keep the recovery information nothing is
    // written.
    w.free.store(0, Ordering::SeqCst);
    let unchanged = w.files();
    let asked = w.ask_library().await;
    let listed = w.run_in(&asked, "done").await;
    assert_eq!(listed["counts"]["eligible"], 0, "{listed}");
    assert_eq!(w.files(), unchanged);
    w.read_only(false);
    drop(w.sb);
}
