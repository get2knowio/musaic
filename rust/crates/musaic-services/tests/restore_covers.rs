//! An undo whose cover files cannot all be put back still publishes what it
//! did change.

mod common;
#[path = "common/editions.rs"]
mod fixture;

use std::ops::ControlFlow;

use common::{build_album, connect, fresh_db, recording_bus};
use musaic_scan::TrackOrder;
use musaic_services::apply::{ApplyEnv, ApplyEvent, NoCovers, RestoreRequest, apply_restore};

#[test]
fn a_failed_restore_announces_the_cover_only_when_one_changed() {
    // The write that fails is the second or the first.
    for (blocked, changed) in [("cover.png", true), ("cover.jpeg", false)] {
        let tmp = tempfile::tempdir().unwrap();
        let lib = musaic_scan::py_resolve(tmp.path()).join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        let mut conn = connect(&fresh_db(tmp.path()));
        let recipe = fixture::night_drive();
        build_album(&lib, &recipe);
        let dir = lib.join(recipe["dir"].as_str().unwrap());
        let lib_s = lib.to_string_lossy().into_owned();
        let album = musaic_scan::scan_album(&dir, TrackOrder::DiscTrack).unwrap();
        let now = || "2030-01-01T00:00:00Z".to_string();
        musaic_db::albums::upsert_album(&mut conn, &lib_s, &now(), &album).unwrap();
        // The temporary name is taken. (Permissions cannot stop a write as
        // root.)
        std::fs::create_dir(dir.join(format!(".{blocked}.restore.tmp"))).unwrap();
        let (bus, events) = recording_bus();
        let mut env = ApplyEnv {
            conn: &mut conn,
            bus: &bus,
            covers: &NoCovers,
            now: &now,
            track_order: TrackOrder::DiscTrack,
        };
        let restore = RestoreRequest {
            sidecars: Some(vec![
                ("cover.jpeg".into(), b"one".to_vec()),
                ("cover.png".into(), b"two".to_vec()),
            ]),
            ..RestoreRequest::default()
        };
        let mut errors = Vec::new();
        apply_restore(
            &mut env,
            &album.id,
            &dir.to_string_lossy(),
            Some(&lib_s),
            &restore,
            &mut |ev| {
                if let ApplyEvent::Error { detail } = ev {
                    errors.push(detail);
                }
                ControlFlow::Continue(())
            },
        );
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].starts_with("the cover files could not be put back"));
        assert_eq!(dir.join("cover.jpeg").is_file(), changed);
        let events = events.lock().unwrap();
        let names: Vec<_> = events.iter().map(|e| e.name()).collect();
        let want: &[&str] = if changed {
            &["AlbumTagsChanged", "AlbumCoverChanged"]
        } else {
            &["AlbumTagsChanged"]
        };
        assert_eq!(names, want, "{blocked}");
    }
}
