//! Every index is kept by the prototype's code, so after each kind of write it
//! is rebuilt from the records and compared; and a refused or failed write
//! leaves nothing behind.

mod common;

use common::{LIBRARY, NOW, catalog, enqueue, request, scanned};
use musaic_db_proto::{ClaimRequest, Db, Error, NewRequest, Refusal};

fn checked(db: &Db) {
    db.check_indexes().unwrap();
}

fn claim(db: &Db, id: &str, now: i64) -> Result<i64, Error> {
    db.claim(&ClaimRequest {
        work_id: id,
        principal_id: "p",
        idempotency_key: id,
        request_digest: "r",
        lease_token_hash: "t",
        now,
    })
    .map(|reply| reply.claim_generation)
}

fn refusal<T>(result: Result<T, Error>) -> Refusal {
    match result {
        Err(Error::Refused(why)) => why,
        Err(other) => panic!("{other}"),
        Ok(_) => panic!("not refused"),
    }
}

#[test]
fn findings_keep_their_order_and_their_indexes() {
    let tmp = tempfile::tempdir().unwrap();
    let db = catalog(&tmp.path().join("catalog.redb"), 3);
    checked(&db);
    let newer = db
        .upsert_finding("check", None, "warn", "library", None, "t1")
        .unwrap();
    let ids = |db: &Db| -> Vec<i64> {
        db.list_findings(None, 100)
            .unwrap()
            .iter()
            .map(|f| f.id)
            .collect()
    };
    // Newest first, then by id.
    assert_eq!(ids(&db), [newer, 1, 2, 3]);
    assert!(db.resolve_finding(1, "t2").unwrap());
    checked(&db);
    assert!(db.ignore_finding(2, Some("fine"), "t2").unwrap());
    checked(&db);
    assert_eq!(ids(&db), [newer, 3]);
    assert!(db.unignore_finding(2).unwrap());
    // Seen again: reopened.
    let again = db
        .upsert_finding("check", Some("0000000000000000"), "warn", "s", None, "t3")
        .unwrap();
    assert_eq!(again, 1);
    checked(&db);
    assert_eq!(ids(&db), [1, newer, 2, 3]);
    assert_eq!(db.list_findings(Some("check"), 2).unwrap().len(), 2);
}

#[test]
fn a_request_through_all_eight_states() {
    let tmp = tempfile::tempdir().unwrap();
    let db = catalog(&tmp.path().join("catalog.redb"), 4);
    let state = |id: &str| db.work(id).unwrap().unwrap().state;
    let (first, second, third, fourth) = (request(0).0, request(1).0, request(2).0, request(3).0);
    assert_eq!(state(&first), "queued");
    let generation = claim(&db, &first, NOW).unwrap();
    assert_eq!(state(&first), "claimed");
    checked(&db);
    db.progress(&first, "p", generation, NOW).unwrap();
    assert_eq!(state(&first), "running");
    let revision = db.complete(&first, "p", generation, "{}", NOW).unwrap();
    assert_eq!(state(&first), "awaiting_review");
    checked(&db);
    assert_eq!(
        refusal(db.review(&first, revision - 1, "applied", NOW)),
        Refusal::StaleRevision
    );
    db.review(&first, revision, "applied", NOW).unwrap();
    assert_eq!(state(&first), "applied");
    checked(&db);

    let generation = claim(&db, &second, NOW).unwrap();
    let revision = db.complete(&second, "p", generation, "{}", NOW).unwrap();
    db.review(&second, revision, "discarded", NOW).unwrap();
    assert_eq!(state(&second), "discarded");

    let generation = claim(&db, &third, NOW).unwrap();
    db.fail(&third, "p", generation, NOW).unwrap();
    assert_eq!(state(&third), "failed");

    db.cancel(&fourth, 1, NOW).unwrap();
    assert_eq!(state(&fourth), "cancelled");
    checked(&db);
}

#[test]
fn refusals_change_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let db = catalog(&tmp.path().join("catalog.redb"), 2);
    let before = db.dump().unwrap();
    let (id, album_id, digest) = request(0);
    let second = db.enqueue(
        &NewRequest {
            id: "other",
            kind: "metadata.identify",
            album_id: &album_id,
            input_digest: &digest,
            max_attempts: 5,
        },
        NOW,
    );
    assert_eq!(refusal(second), Refusal::Duplicate);
    assert_eq!(refusal(db.cancel(&id, 7, NOW)), Refusal::StaleRevision);
    // An index entry was written before the unique index refused: not kept.
    assert_eq!(db.dump().unwrap(), before);
    checked(&db);

    let generation = claim(&db, &id, NOW).unwrap();
    let late = NOW + 16 * 60 * 1000;
    assert_eq!(
        refusal(db.progress(&id, "p", generation, late)),
        Refusal::LeaseExpired
    );
    db.set_epoch("epoch-2").unwrap();
    assert_eq!(
        refusal(claim(&db, &request(1).0, NOW)),
        Refusal::StaleContext
    );
    checked(&db);
}

#[test]
fn a_save_marks_albums_missing_and_brings_them_back() {
    let tmp = tempfile::tempdir().unwrap();
    let db = catalog(&tmp.path().join("catalog.redb"), 4);
    let gone = db
        .save_snapshot(LIBRARY, "t1", "t1", &scanned(0..2))
        .unwrap();
    assert_eq!(gone.newly_missing.len(), 2);
    checked(&db);
    let back = db
        .save_snapshot(LIBRARY, "t2", "t2", &scanned(0..5))
        .unwrap();
    assert_eq!(back.returned, gone.newly_missing);
    assert_eq!(back.inserted, ["0000000000000004"]);
    checked(&db);
}

#[test]
fn a_prune_moves_the_watermark() {
    let tmp = tempfile::tempdir().unwrap();
    let db = catalog(&tmp.path().join("catalog.redb"), 2);
    enqueue(&db, 9, NOW + 1000);
    assert_eq!(db.event_count().unwrap(), 3);
    assert_eq!(db.prune_events(NOW + 1).unwrap(), 2);
    checked(&db);
    let page = db.events_read(1).unwrap();
    assert_eq!((page.pruned_through, page.head), (2, 3));
    assert_eq!(page.rows.len(), 1);
    assert_eq!(db.prune_events(NOW + 1).unwrap(), 0);
}

#[test]
fn a_copy_holds_everything_but_the_secrets() {
    let tmp = tempfile::tempdir().unwrap();
    let db = catalog(&tmp.path().join("catalog.redb"), 3);
    let target = tmp.path().join("copy.redb");
    db.copy_to(&target, &Default::default(), &["acoustid_api_key"])
        .unwrap();
    let copy = Db::open(&target, &Default::default()).unwrap();
    checked(&copy);
    let mut expected = db.dump().unwrap();
    for (name, rows) in &mut expected {
        if name == "settings" {
            rows.retain(|r| r["key"] != "acoustid_api_key");
        }
    }
    assert_eq!(copy.dump().unwrap(), expected);
}

#[test]
fn the_same_key_gets_the_same_answer() {
    let tmp = tempfile::tempdir().unwrap();
    let db = catalog(&tmp.path().join("catalog.redb"), 1);
    let id = request(0).0;
    assert_eq!(claim(&db, &id, NOW).unwrap(), 1);
    let after = db.dump().unwrap();
    // Claimed once: the retry reads the saved answer and writes nothing.
    assert_eq!(claim(&db, &id, NOW + 1000).unwrap(), 1);
    assert_eq!(db.dump().unwrap(), after);
    let other = db.claim(&ClaimRequest {
        work_id: &id,
        principal_id: "p",
        idempotency_key: &id,
        request_digest: "another request",
        lease_token_hash: "t",
        now: NOW,
    });
    assert_eq!(refusal(other), Refusal::IdempotencyConflict);
}
