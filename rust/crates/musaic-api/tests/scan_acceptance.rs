//! The acceptance story of spec 018 over HTTP, on a copy of the synthetic
//! library: what a scan records, that the first scan's view never grows, that
//! a restore and a folder change end it, that a cancelled scan leaves nothing,
//! and that looking at it all changes no file, decision or research request.
//! And that of spec 019: research after scans, from off to cancelled.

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

/// Spec 019 over HTTP (quickstart steps 1 to 9).
mod after_scan {
    use super::*;
    use musaic_app::app::DispatchPoint;
    use musaic_checks::{Resolution, ResolutionSource};
    use musaic_commands::auth::{self, ExchangeRequest, client_proof, hex_decode, random_hex};
    use musaic_commands::{Decision, PermissionKind, ToolOutput, parse_call};
    use musaic_net::{Request, Response, Transport, TransportError};
    use musaic_secrets::MemoryStore;
    use musaic_services::production::Fingerprinting;

    const ALBUMS: [&str; 7] = [
        "Mono Harbor - Sorted [FLAC]",
        "Aurora Fields - First Light [FLAC]",
        "Aurora Fields - Second Light [FLAC]",
        "The Lanterns - Porchlight [FLAC]",
        "Mono Harbor - Gaps [FLAC]",
        "Mono Harbor - Dupes [FLAC]",
        "Legacy Folder Name",
    ];

    /// Catalog services that answer and find nothing.
    struct Nothing;

    impl Transport for Nothing {
        fn send(&self, request: &Request) -> Result<Response, TransportError> {
            Ok(Response {
                status: if request.host().contains("coverart") {
                    404
                } else {
                    200
                },
                headers: Vec::new(),
                body: br#"{"release-groups":[],"releases":[],"count":0}"#.to_vec(),
            })
        }
    }

    /// The checks' resolver: nothing to say.
    struct Silent;

    impl ResolutionSource for Silent {
        fn resolve(&self, _: &rusqlite::Connection, _: &str) -> Result<Resolution, String> {
            Ok(Resolution::default())
        }
    }

    struct Printer;

    impl musaic_services::fingerprint::Fingerprinter for Printer {
        fn fingerprint(&self, _: &Path) -> Result<(String, u64), String> {
            Ok(("AQAAstub".into(), 3))
        }
        fn implementation(&self) -> &str {
            musaic_db::FINGERPRINT_IMPL_RUST
        }
    }

    struct Story {
        sb: Sandbox,
        lib: std::path::PathBuf,
        assistants: Arc<MemoryStore>,
        /// Set: the dispatcher ends at its next step, as if the app died.
        die: Arc<AtomicBool>,
        state: AppState,
        app: Router,
    }

    fn start(
        sb: &Sandbox,
        assistants: &Arc<MemoryStore>,
        die: &Arc<AtomicBool>,
    ) -> (AppState, Router) {
        let die = Arc::clone(die);
        let state = AppState::builder(&sb.cfg)
            .secrets(Arc::new(MemoryStore::new()))
            .agent_secrets(assistants.clone())
            .network(Network::Live(Arc::new(Nothing)))
            .checks_resolution(Arc::new(Silent))
            .fingerprinting(Fingerprinting::Local(Arc::new(Printer)))
            .auto_snapshot(false)
            .check_sweep(true)
            .sweep_network(true)
            .sweep_settle(Duration::from_millis(20))
            .dispatch_hook(Arc::new(move |_: &DispatchPoint| {
                !die.load(Ordering::SeqCst)
            }))
            .build()
            .unwrap();
        let app = router(state.clone());
        (state, app)
    }

    impl Story {
        fn new() -> Story {
            let sb = Sandbox::new();
            let lib = sb.work.join("grows");
            std::fs::create_dir(&lib).unwrap();
            let assistants = Arc::new(MemoryStore::new());
            let die = Arc::new(AtomicBool::new(false));
            let (state, app) = start(&sb, &assistants, &die);
            Story {
                sb,
                lib,
                assistants,
                die,
                state,
                app,
            }
        }

        fn restart(&mut self) {
            self.state.shutdown();
            self.die.store(false, Ordering::SeqCst);
            (self.state, self.app) = start(&self.sb, &self.assistants, &self.die);
        }

        async fn ok(&self, method: &str, path: &str, body: Option<Value>) -> Value {
            let deadline = Instant::now() + Duration::from_secs(60);
            loop {
                let r = call(&self.app, method, path, body.as_ref()).await;
                let busy = r.status == 409 && r.json().get("reason").is_none();
                if !busy || Instant::now() > deadline {
                    assert!(r.status < 300, "{method} {path}: {}", r.text());
                    return if r.text().is_empty() {
                        Value::Null
                    } else {
                        r.json()
                    };
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }

        fn add(&self, n: usize) {
            let src = musaic_testdata::synthetic_library().join(ALBUMS[n]);
            copy_dir(&src, &self.lib.join(ALBUMS[n]));
        }

        async fn status(&self) -> Value {
            self.ok("GET", "/api/research/after-scan", None).await
        }

        async fn enable(&self) {
            let fingerprint = self.status().await["assistantsFingerprint"].clone();
            let body = json!({"assistantsFingerprint": fingerprint});
            self.ok("POST", "/api/research/after-scan/enable", Some(body))
                .await;
        }

        async fn newest(&self) -> Value {
            let records = self.ok("GET", "/api/scan/records", None).await;
            records["records"][0].clone()
        }

        /// Scan and wait for its end; the new record's id.
        async fn scan(&self) -> String {
            let before = self.newest().await["id"].clone();
            self.ok("POST", "/api/scan/start", None).await;
            self.ended_scan(&before).await
        }

        async fn ended_scan(&self, before: &Value) -> String {
            call(&self.app, "GET", "/api/scan/follow", None).await;
            let deadline = Instant::now() + Duration::from_secs(60);
            loop {
                let id = self.newest().await["id"].clone();
                if id != *before && !self.state.scan().is_running() {
                    return id.as_str().unwrap().to_string();
                }
                assert!(Instant::now() < deadline, "no new record");
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }

        async fn research_of(&self, scan: &str) -> Value {
            let records = self.ok("GET", "/api/scan/records", None).await;
            records["records"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["id"] == scan)
                .unwrap_or_else(|| panic!("no record {scan}: {records}"))["research"]
                .clone()
        }

        /// What became of the scan's research, once it is no longer owed.
        async fn ended(&self, scan: &str) -> Value {
            let deadline = Instant::now() + Duration::from_secs(90);
            loop {
                let research = self.research_of(scan).await;
                if research["state"] != "owed" {
                    return research;
                }
                assert!(
                    Instant::now() < deadline,
                    "still {research}: {}",
                    self.ok("GET", "/api/scan/summary", None).await
                );
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }

        fn requests(&self, state: &str) -> i64 {
            musaic_db::open_connection(self.state.db_path())
                .unwrap()
                .query_row(
                    "SELECT COUNT(*) FROM delegated_work WHERE state = ?1",
                    [state],
                    |r| r.get(0),
                )
                .unwrap()
        }

        fn all_requests(&self) -> i64 {
            musaic_db::open_connection(self.state.db_path())
                .unwrap()
                .query_row("SELECT COUNT(*) FROM delegated_work", [], |r| r.get(0))
                .unwrap()
        }

        fn pair(&self, name: &str, scopes: &[PermissionKind]) -> String {
            self.state
                .ops()
                .agent()
                .create_pairing(name, scopes)
                .unwrap()
                .pairing
                .id
        }

        /// A scan started through the assistant's tool, after the handshake.
        async fn assistant_scans(&self, pairing: &str) -> String {
            let before = self.newest().await["id"].clone();
            let agent = self.state.ops();
            let agent = agent.agent();
            let hello = agent.hello();
            let config = musaic_core::config::resolve_path(self.state.config_dir()).unwrap();
            let config = auth::config_dir_id(&config.to_string_lossy());
            let secret =
                musaic_secrets::agent::get_secret(self.assistants.as_ref(), &config, pairing)
                    .unwrap()
                    .unwrap();
            let secret = hex_decode(&secret).unwrap();
            let client_nonce = random_hex(16);
            let token = agent
                .exchange(&ExchangeRequest {
                    pairing_id: pairing.to_string(),
                    instance_id: hello.instance_id.clone(),
                    server_nonce: hello.server_nonce.clone(),
                    client_nonce: client_nonce.clone(),
                    client_proof: client_proof(
                        &secret,
                        pairing,
                        &hello.instance_id,
                        &hello.server_nonce,
                        &client_nonce,
                    ),
                })
                .unwrap()
                .token;
            let principal = agent.authenticate(&token).unwrap();
            let call = parse_call("musaic_capabilities", b"{}").unwrap();
            let ToolOutput::Capabilities(caps) = agent.call_tool(&principal, call).unwrap() else {
                panic!("not the capabilities");
            };
            let body = json!({
                "configuredRootId": caps.configured_roots[0].root_id,
                "idempotencyKey": "key-scan-origin",
            });
            let call = parse_call("musaic_scan_start", body.to_string().as_bytes()).unwrap();
            agent.call_tool(&principal, call).unwrap();
            self.ended_scan(&before).await
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn research_after_scans_from_off_to_cancelled() {
        let mut w = Story::new();
        let lib = Sandbox::s(&w.lib);
        w.ok("POST", "/api/config", Some(json!({"library_dir": lib})))
            .await;

        // 1. Off by default.
        w.add(0);
        let scan = w.scan().await;
        assert_eq!(w.status().await["state"], "off");
        assert_eq!(w.ended(&scan).await["reason"], "off");
        assert_eq!(w.all_requests(), 0);

        // 2. Not offered without an assistant; turning on queues nothing.
        assert_eq!(w.status().await["canEnable"], false);
        let helper = w.pair(
            "Helper",
            &[
                PermissionKind::LibraryRead,
                PermissionKind::ProposalSubmit,
                PermissionKind::ComputeScan,
            ],
        );
        w.state
            .ops()
            .agent()
            .set_policy(&helper, &[(PermissionKind::ComputeScan, Decision::Allow)])
            .unwrap();
        assert_eq!(w.status().await["canEnable"], true);
        w.enable().await;
        assert_eq!(w.all_requests(), 0);
        let mut music = BTreeMap::new();

        // 3. New albums: one group, and nothing more from a second scan.
        w.add(1);
        w.add(2);
        files(&w.lib, &mut music);
        let first = w.scan().await;
        let done = w.ended(&first).await;
        assert_eq!(
            (&done["state"], &done["queued"]),
            (&json!("done"), &json!(2)),
            "{done}"
        );
        let again = w.scan().await;
        assert_eq!(w.ended(&again).await["state"], "none");
        assert_eq!(w.all_requests(), 2);

        // 4. The app dies after the scan commits and before the dispatch.
        w.die.store(true, Ordering::SeqCst);
        w.add(3);
        w.add(4);
        files(&w.lib, &mut music);
        let second = w.scan().await;
        assert_eq!(w.research_of(&second).await["state"], "owed");
        w.restart();
        assert_eq!(w.ended(&second).await["queued"], 2);
        assert_eq!(w.all_requests(), 4);

        // 5. A second assistant pauses it; agreeing again sends what follows.
        w.pair(
            "Other",
            &[PermissionKind::LibraryRead, PermissionKind::ProposalSubmit],
        );
        let paused = w.status().await;
        assert_eq!(paused["pausedReason"], "assistants_changed", "{paused}");
        w.add(5);
        files(&w.lib, &mut music);
        let while_paused = w.scan().await;
        assert_eq!(w.ended(&while_paused).await["reason"], "paused");
        w.enable().await;
        assert_eq!(w.research_of(&while_paused).await["state"], "skipped");
        assert_eq!(w.all_requests(), 4);

        // 8. A scan an assistant starts sends nothing.
        w.add(6);
        files(&w.lib, &mut music);
        let theirs = w.assistant_scans(&helper).await;
        assert_eq!(w.ended(&theirs).await["reason"], "assistant_scan");
        assert_eq!(w.all_requests(), 4);

        // 7. Turned off; cancel one group, then the rest.
        w.ok("POST", "/api/research/after-scan/disable", None).await;
        let cancel = "/api/research/after-scan/cancel-waiting";
        let one = w.ok("POST", cancel, Some(json!({"scanId": second}))).await;
        assert_eq!(one, json!({"cancelled": 2}));
        assert_eq!((w.requests("queued"), w.requests("cancelled")), (2, 2));
        assert_eq!(w.ok("POST", cancel, None).await, json!({"cancelled": 2}));
        assert_eq!(w.requests("queued"), 0);

        // 6. A restore pauses it, and so does another folder.
        w.enable().await;
        let snap = w.ok("POST", "/api/db/snapshots", None).await;
        let name = snap["filename"]
            .as_str()
            .or_else(|| snap["name"].as_str())
            .unwrap_or_else(|| panic!("no snapshot name: {snap}"))
            .to_string();
        w.ok("POST", &format!("/api/db/snapshots/{name}/restore"), None)
            .await;
        assert_eq!(w.status().await["pausedReason"], "restored");
        w.enable().await;
        let other = w.sb.work.join("another");
        std::fs::create_dir(&other).unwrap();
        w.ok(
            "POST",
            "/api/config",
            Some(json!({"library_dir": Sandbox::s(&other)})),
        )
        .await;
        assert_eq!(w.status().await["pausedReason"], "library_changed");

        // 9. No file written, nothing proposed, approved or saved.
        let mut now = BTreeMap::new();
        files(&w.lib, &mut now);
        assert_eq!(now, music);
        let t = tables(w.state.db_path());
        for name in ["agent_proposals", "work_results"] {
            assert!(t[name].is_empty(), "{name}");
        }
        assert!(!w.sb.cfg.join("album-saves").exists());
        assert!(!w.sb.cfg.join("album-save-batches").exists());
    }
}
