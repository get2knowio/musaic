//! No research answer changes anything until the collector applies it (spec
//! 017, FR-018, FR-019): whatever the cleanup mode, and whatever it says.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use common::{AgentWorld, agent_world_scanned};
use musaic_app::ops::agent::{ApprovalFilter, Principal};
use musaic_app::ops::settings::CleanupMode;
use musaic_commands::PermissionKind as K;
use musaic_commands::auth::hex_encode;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// Every mode. The `match` has no wildcard: a new mode does not compile until
/// it is added here.
fn modes() -> Vec<CleanupMode> {
    let mut all = vec![CleanupMode::Assisted];
    loop {
        match all[all.len() - 1] {
            CleanupMode::Assisted => all.push(CleanupMode::Manual),
            CleanupMode::Manual => all.push(CleanupMode::Intelligent),
            CleanupMode::Intelligent => return all,
        }
    }
}

fn files(dir: &Path) -> BTreeMap<PathBuf, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            if e.metadata().unwrap().is_dir() {
                stack.push(e.path());
            } else {
                let digest = Sha256::digest(std::fs::read(e.path()).unwrap());
                out.insert(e.path(), hex_encode(&digest));
            }
        }
    }
    out
}

/// The album, tag, fingerprint and match rows. A decision stamps the album's
/// "Reviewed" column; `stamp` says whether it counts.
fn rows(w: &AgentWorld, stamp: bool) -> Vec<String> {
    let c = musaic_db::open_connection(w.app.db_path()).unwrap();
    let mut out = Vec::new();
    for table in [
        "albums",
        "track_tags",
        "track_fingerprints",
        "tag_vocabulary",
        "album_blocked_mb_release_groups",
    ] {
        let mut stmt = c.prepare(&format!("SELECT * FROM {table}")).unwrap();
        let columns: Vec<usize> = stmt
            .column_names()
            .enumerate()
            .filter(|(_, name)| stamp || *name != "metadata_ai_acted_on_at")
            .map(|(i, _)| i)
            .collect();
        let mut found = stmt.query([]).unwrap();
        while let Some(r) = found.next().unwrap() {
            let values: Vec<rusqlite::types::Value> =
                columns.iter().map(|i| r.get(*i).unwrap()).collect();
            out.push(format!("{table} {values:?}"));
        }
    }
    out.sort();
    out
}

fn answer(w: &AgentWorld, p: &Principal, work: &str, kind: &str, outcome: &str, value: Value) {
    let call = |name: &str, body: Value| w.call(p, name, body).unwrap().to_json();
    let claim = call(
        "musaic_work_claim",
        json!({"workId": work, "idempotencyKey": format!("claim-{work}")}),
    );
    call(
        "musaic_work_complete",
        json!({
            "workId": work, "claimGeneration": claim["claimGeneration"],
            "leaseToken": claim["leaseToken"], "idempotencyKey": format!("done-{work}"),
            "inputDigest": claim["inputDigest"],
            "result": {"schemaVersion": 1, "workId": work, "kind": kind,
                "inputDigest": claim["inputDigest"], "outcome": outcome, "confidence": 0.8,
                "uncertainties": [],
                "evidence": [{"source": "urn:musaic:fixture:sleeve", "claim": "A sleeve note",
                    "retrievedAt": "2026-11-22T12:00:00Z", "limitations": []}],
                "recommendation": value}
        }),
    );
}

#[test]
fn nothing_changes_until_the_collector_applies_an_answer() {
    for mode in modes() {
        let w = agent_world_scanned();
        let ops = w.app.ops();
        let library = PathBuf::from(w.app.library_dir().unwrap());
        let albums = ops.library().list_albums(false).unwrap().albums;
        let jobs = ops.jobs();
        let item = |album: &str, job: &str| {
            let group = jobs.enqueue(album, job, "", false).unwrap();
            let item = jobs.research_items(&group.id).unwrap().remove(0);
            (group.id, item)
        };
        let (metadata_group, metadata) = item(albums[0].id(), "metadata");
        let (_, cover) = item(albums[1].id(), "cover");
        let (none_group, none) = item(albums[2].id(), "metadata");
        ops.settings().set_cleanup_mode(mode.code()).unwrap();

        let p = w.login(
            &w.pair("researcher", &[K::LibraryRead, K::ProposalSubmit])
                .pairing
                .id,
        );
        // A second assistant asks for a permission of its own.
        let writer = w.login(
            &w.pair("writer", &[K::LibraryRead, K::ProposalSubmit, K::TagsWrite])
                .pairing
                .id,
        );
        w.app
            .ops()
            .agent()
            .set_policy(
                &writer.pairing_id,
                &[(K::TagsWrite, musaic_commands::Decision::Ask)],
            )
            .unwrap();
        let album = albums[3].id();
        let call = |name: &str, body: Value| w.call(&writer, name, body).unwrap().to_json();
        let revision = call("musaic_album_get", json!({"albumId": album}))["revision"].clone();
        let preview = call(
            "musaic_fix_preview",
            json!({"albumId": album, "baseRevision": revision,
                "proposedPatch": {"tags": {"album": {"genre": "Asked"}}}}),
        );
        let asked = call(
            "musaic_fix_apply",
            json!({"proposalId": preview["proposalId"], "digest": preview["digest"],
                "idempotencyKey": "ask-for-genre"}),
        );
        assert_eq!(asked["state"], "awaiting_approval");

        let before = (files(&library), rows(&w, true));
        answer(
            &w,
            &p,
            &metadata.id,
            "metadata.identify",
            "proposal",
            json!({"type": "metadata", "identifiers": [],
                "albumFields": {"album_artist": "Fixture Artist", "genre": "Fixture Genre"},
                "tracks": []}),
        );
        answer(
            &w,
            &p,
            &cover.id,
            "cover.research",
            "proposal",
            json!({"type": "cover", "url": "https://covers.example/a.jpg",
                "sourcePage": "https://covers.example/record",
                "rationale": "Matches the catalog", "rightsUncertainty": "Undocumented"}),
        );
        answer(
            &w,
            &p,
            &none.id,
            "metadata.identify",
            "no_match",
            json!({"type": "unresolved", "explanation": "nothing", "question": "which?"}),
        );
        assert_eq!((files(&library), rows(&w, true)), before, "{mode:?}");

        // The permission request has its own card, whatever the answers.
        let cards = w
            .app
            .ops()
            .agent()
            .list_approvals(ApprovalFilter::Pending)
            .unwrap();
        assert_eq!(cards.len(), 1, "{mode:?}");
        assert_eq!(cards[0].pairing_name, "writer");

        // Applied whole: both changes of the one request.
        let proposed = jobs.research_items(&metadata_group).unwrap().remove(0);
        let digest = proposed.digest.clone().unwrap();
        let shown = jobs.research_preview(&metadata.id, &digest).unwrap();
        let fields: Vec<&str> = shown.diff.tags.iter().map(|t| t.field.as_str()).collect();
        assert!(fields.len() >= 2, "{fields:?}");
        jobs.research_decide(
            &metadata.id,
            shown.revision,
            Some(&digest),
            "apply",
            Some(&shown.digest),
        )
        .unwrap();
        assert_ne!(files(&library), before.0, "{mode:?}");
        // And discarded whole: nothing more changes.
        let after = (files(&library), rows(&w, false));
        let dropped = jobs.research_items(&none_group).unwrap().remove(0);
        jobs.research_decide(
            &none.id,
            dropped.revision,
            dropped.digest.as_deref(),
            "discard",
            None,
        )
        .unwrap();
        assert_eq!((files(&library), rows(&w, false)), after, "{mode:?}");
        assert_eq!(
            w.app
                .ops()
                .agent()
                .list_approvals(ApprovalFilter::Pending)
                .unwrap()
                .len(),
            1
        );
    }
}
