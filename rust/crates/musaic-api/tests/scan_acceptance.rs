//! The acceptance story of spec 018 over HTTP, on a copy of the synthetic
//! library: what a scan records, that the first scan's view never grows, that
//! a restore and a folder change end it, that a cancelled scan leaves nothing,
//! and that looking at it all changes no file, decision or research request.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use axum::Router;
use common::{Got, Sandbox, call, copy_dir, files, tables};
use musaic_api::{AppState, Network, router};
use serde_json::{Value, json};

struct World {
    sb: Sandbox,
    state: AppState,
    app: Router,
    park: Arc<AtomicBool>,
}

impl World {
    async fn new() -> World {
        let sb = Sandbox::new();
        let park = Arc::new(AtomicBool::new(false));
        let parked = Arc::clone(&park);
        let state = AppState::builder(&sb.cfg)
            .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
            .network(Network::Offline)
            .fingerprinting(common::no_key_fingerprinting())
            .frontend_dir(None)
            .subscribers(false)
            .auto_snapshot(false)
            .check_sweep(false)
            .on_scan_album(Arc::new(move |_, _| {
                let deadline = Instant::now() + Duration::from_secs(30);
                while parked.load(Ordering::SeqCst) {
                    assert!(Instant::now() < deadline, "the scan was never released");
                    std::thread::sleep(Duration::from_millis(2));
                }
            }))
            .build()
            .unwrap();
        let app = router(state.clone());
        let w = World {
            sb,
            state,
            app,
            park,
        };
        w.choose(&w.sb.lib).await;
        w
    }

    /// Ask again while the work gate refuses.
    async fn ask(&self, method: &str, path: &str, body: Option<Value>) -> Got {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let r = call(&self.app, method, path, body.as_ref()).await;
            let busy = r.status == 409 && r.json().get("reason").is_none();
            if !busy || Instant::now() > deadline {
                return r;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    async fn ok(&self, method: &str, path: &str, body: Option<Value>) -> Value {
        let r = self.ask(method, path, body).await;
        assert!(r.status < 300, "{method} {path}: {}", r.text());
        if r.text().is_empty() {
            return Value::Null;
        }
        r.json()
    }

    async fn choose(&self, lib: &Path) {
        self.ok(
            "POST",
            "/api/config",
            Some(json!({"library_dir": Sandbox::s(lib)})),
        )
        .await;
    }

    /// Scan, then run every check, so that what needs review is known.
    async fn scan(&self) {
        let r = self.ask("POST", "/api/scan/start", None).await;
        assert_eq!(r.status, 200, "{}", r.text());
        self.finish().await;
        let checks = self.ok("GET", "/api/checks", None).await;
        let checks = checks["checks"].as_array().unwrap_or_else(|| {
            checks
                .as_array()
                .unwrap_or_else(|| panic!("no check list: {checks}"))
        });
        for c in checks {
            let id = c["meta"]["id"].as_str().unwrap();
            // Without fingerprints or the network every album is
            // unidentified, which would leave no album without a finding.
            if id == "unidentified-album" {
                continue;
            }
            let r = self
                .ask(
                    "POST",
                    &format!("/api/checks/{id}/run"),
                    Some(json!({"scope": "all"})),
                )
                .await;
            assert!(r.status < 500, "{id}: {}", r.text());
        }
    }

    async fn finish(&self) {
        call(&self.app, "GET", "/api/scan/follow", None).await;
        let deadline = Instant::now() + Duration::from_secs(30);
        while self.state.gate().snapshot() != (0, false) {
            assert!(Instant::now() < deadline, "the scan did not let go");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    async fn summary(&self) -> Value {
        self.ok("GET", "/api/scan/summary", None).await
    }

    async fn listed(&self, scan: &str, kind: &str) -> BTreeSet<String> {
        let r = self
            .ok(
                "GET",
                &format!("/api/scan/records/{scan}/albums?kind={kind}"),
                None,
            )
            .await;
        ids(&r["albumIds"])
    }

    /// The albums Review lists.
    async fn needing_review(&self) -> BTreeSet<String> {
        let r = self.ok("GET", "/api/review", None).await;
        r["albums"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["albumId"].as_str().unwrap().to_string())
            .collect()
    }

    /// The id of the album in the library's folder `name`.
    fn id(&self, name: &str) -> String {
        let dir = musaic_scan::py_resolve(&self.sb.lib.join(name));
        musaic_core::album_id(&dir.to_string_lossy())
    }

    fn music(&self) -> BTreeMap<std::path::PathBuf, (Vec<u8>, std::time::SystemTime)> {
        let mut out = BTreeMap::new();
        files(&self.sb.lib, &mut out);
        out
    }

    async fn gone(&self, scan: &str) {
        let r = self
            .ask(
                "GET",
                &format!("/api/scan/records/{scan}/albums?kind=new"),
                None,
            )
            .await;
        assert_eq!(r.status, 410, "{}", r.text());
        assert_eq!(r.json()["code"], "scan_gone");
    }
}

fn ids(v: &Value) -> BTreeSet<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|i| i.as_str().unwrap().to_string())
        .collect()
}

fn folders(lib: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(lib)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn folder(album: &str) -> String {
    format!("New Arrival - {album} [FLAC]")
}

/// Set these tags on every FLAC file of `dir`.
fn retag(dir: &Path, tags: &[(&str, &str)]) {
    for e in std::fs::read_dir(dir).unwrap() {
        let path = e.unwrap().path();
        if path.extension().is_some_and(|x| x == "flac") {
            let mut f = musaic_tags::FlacFile::open(&path).unwrap();
            for (key, value) in tags {
                f.tags_mut().set(key, value);
            }
            f.save().unwrap();
        }
    }
}

/// A new album in the library: a copy of `from` under its own name.
fn arrive(lib: &Path, from: &str, album: &str) {
    let dir = lib.join(folder(album));
    copy_dir(&lib.join(from), &dir);
    retag(
        &dir,
        &[
            ("ARTIST", "New Arrival"),
            ("ALBUMARTIST", "New Arrival"),
            ("ARTISTSORT", "New Arrival"),
            ("ALBUMARTISTSORT", "New Arrival"),
            ("ALBUM", album),
        ],
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_acceptance_story() {
    let w = World::new().await;
    let lib = w.sb.lib.clone();
    w.scan().await;

    // An older backlog, and one album with nothing to say about it.
    let backlog = w.needing_review().await;
    assert!(!backlog.is_empty());
    let names = folders(&lib);
    let clean = "Mono Harbor - Sorted [FLAC]";
    let dirty = "Mono Harbor - Gaps [FLAC]";
    assert!(backlog.contains(&w.id(dirty)), "{backlog:?}");

    // Two folders away (they go Missing), then back with three new albums and
    // one existing album's genre changed.
    let away = w.sb.work.join("away");
    std::fs::create_dir(&away).unwrap();
    let moved: Vec<String> = names
        .iter()
        .filter(|n| n.starts_with("Aurora Fields - ") && n.contains("Light"))
        .cloned()
        .collect();
    assert_eq!(moved.len(), 2, "{names:?}");
    for n in &moved {
        std::fs::rename(lib.join(n), away.join(n)).unwrap();
    }
    w.scan().await;
    for n in &moved {
        std::fs::rename(away.join(n), lib.join(n)).unwrap();
    }
    // Named after their tags: only what the source has wrong is left to say (the third has a gap in its track numbers).
    let new = [(clean, "One"), (clean, "Two"), (dirty, "Three")];
    for (from, album) in new {
        arrive(&lib, from, album);
    }
    let new = new.map(|(_, album)| folder(album));
    let edited = names
        .iter()
        .find(|n| *n != clean && *n != dirty && !moved.contains(n))
        .unwrap();
    retag(&lib.join(edited), &[("GENRE", "Changed Outside")]);
    w.scan().await;

    let first = w.summary().await;
    let scan = first["scan"]["id"].as_str().unwrap().to_string();
    assert_eq!(
        first["scan"]["counts"],
        json!({"new": 3, "changed": 1, "returned": 2, "missing": 0})
    );
    let new_ids = w.listed(&scan, "new").await;
    assert_eq!(new_ids, new.iter().map(|to| w.id(to)).collect());
    // SC-001: the action opens exactly one album.
    let need: Vec<String> = new_ids
        .intersection(&w.needing_review().await)
        .cloned()
        .collect();
    assert_eq!(need, [w.id(&folder("Three"))]);

    // SC-004: looking changes nothing.
    let (music, before) = (w.music(), tables(w.state.db_path()));
    w.summary().await;
    w.ok("GET", "/api/scan/records", None).await;
    for kind in ["new", "changed", "returned", "missing"] {
        w.listed(&scan, kind).await;
    }
    let batch = w
        .ok(
            "POST",
            "/api/review/batches",
            Some(json!({"scope": "category", "filter": "all_open", "scan": scan})),
        )
        .await;
    w.ok(
        "DELETE",
        &format!("/api/review/batches/{}", batch["id"].as_str().unwrap()),
        None,
    )
    .await;
    w.ok(
        "POST",
        "/api/research/preview",
        Some(json!({"scope": {"kind": "matching", "filter": {"kind": "all"}, "scan": scan}})),
    )
    .await;
    assert_eq!(w.music(), music);
    assert_eq!(tables(w.state.db_path()), before);

    // SC-002: a later scan, and the same completion asked for again.
    arrive(&lib, clean, "Later");
    w.scan().await;
    let second = w.summary().await;
    assert_ne!(second["scan"]["id"], scan.as_str());
    assert_eq!(second["scan"]["counts"]["new"], 1);
    assert_eq!(w.listed(&scan, "new").await, new_ids);
    w.ask("GET", "/api/scan/follow", None).await;
    assert_eq!(w.summary().await, second);

    // SC-003: a cancelled scan leaves no record, nothing Missing and no run.
    let records = w.ok("GET", "/api/scan/records", None).await;
    let count = |t: &BTreeMap<String, Vec<String>>, name: &str| t[name].len();
    let before = tables(w.state.db_path());
    std::fs::rename(lib.join(folder("Later")), away.join("Later")).unwrap();
    w.park.store(true, Ordering::SeqCst);
    let r = w.ask("POST", "/api/scan/rescan", None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    w.ok("POST", "/api/scan/cancel", None).await;
    w.park.store(false, Ordering::SeqCst);
    w.finish().await;
    let after = tables(w.state.db_path());
    assert_eq!(w.ok("GET", "/api/scan/records", None).await, records);
    for name in ["scan_commits", "scan_commit_albums", "check_runs"] {
        assert_eq!(count(&after, name), count(&before, name), "{name}");
    }
    assert!(!after["albums"].iter().any(|row| row.contains("missing")));
    assert_eq!(after["albums"].len(), before["albums"].len());
    std::fs::rename(away.join("Later"), lib.join(folder("Later"))).unwrap();

    // SC-002: a restore ends the old view, and so does another folder.
    w.scan().await;
    let held = w.summary().await["scan"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let snap = w.ok("POST", "/api/db/snapshots", None).await;
    let name = snap["filename"]
        .as_str()
        .or_else(|| snap["name"].as_str())
        .unwrap_or_else(|| panic!("no snapshot name: {snap}"))
        .to_string();
    w.ok("POST", &format!("/api/db/snapshots/{name}/restore"), None)
        .await;
    w.gone(&scan).await;
    w.gone(&held).await;
    assert_eq!(w.summary().await["scan"], Value::Null);
    w.scan().await;
    let held = w.summary().await["scan"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    w.listed(&held, "new").await;
    let other = w.sb.work.join("other");
    copy_dir(&lib.join(clean), &other.join("Elsewhere - One [FLAC]"));
    w.choose(&other).await;
    w.gone(&held).await;
}
