//! The research part of an album's inputs digest (schema v24): what a check
//! can read (a request for a cover that ended, and with what) makes the album's
//! checks stale; a request made, claimed, renewed, worked on, answered or
//! cancelled, or one about something else, does not. Counting those would rerun
//! every check of every album being researched, network checks included, at
//! each step of an assistant.

mod common;

use common::{Sandbox, setup};
use musaic_checks::inputs::album_digests;
use musaic_db::delegated_work::{self, NewWork};
use serde_json::json;

const ALBUM: &str = "a000000000000001";

fn digest(conn: &rusqlite::Connection, sb: &Sandbox) -> String {
    album_digests(conn, &sb.lib_s, None).unwrap()[ALBUM].clone()
}

fn enqueue(conn: &rusqlite::Connection, kind: &str) {
    delegated_work::enqueue(
        conn,
        &[NewWork {
            id: "00000000-0000-4000-8000-000000000001",
            group_id: "00000000-0000-4000-8000-000000000002",
            kind,
            album_id: ALBUM,
            base_revision: "r1",
            input_json: "{}",
            input_digest: "d1",
            max_attempts: 3,
        }],
        1_000,
    )
    .unwrap();
}

#[test]
fn only_a_cover_request_that_ended_moves_the_digest() {
    for (kind, state, moves) in [
        ("cover.research", "queued", false),
        ("cover.research", "claimed", false),
        ("cover.research", "running", false),
        ("cover.research", "awaiting_review", false),
        ("cover.research", "cancelled", false),
        ("cover.research", "failed", true),
        ("cover.research", "applied", true),
        ("cover.research", "discarded", true),
        ("metadata.identify", "failed", false),
        ("metadata.identify", "discarded", false),
    ] {
        let (sb, db) = Sandbox::new();
        setup(
            &sb,
            db.connection(),
            &json!({ "albums": [{
                "id": ALBUM, "library_path": "<LIB>", "path": format!("<LIB>/{ALBUM}"),
                "dir_name": ALBUM, "title": "T", "artist": "A", "album_artist": "A",
            }] }),
        );
        let conn = db.connection();
        let without = digest(conn, &sb);
        enqueue(conn, kind);
        // Who holds it, as the table asks of a held request.
        let held = matches!(state, "claimed" | "running").then_some("p_1");
        conn.execute(
            "UPDATE delegated_work SET state = ?1, principal_id = ?2,
                 lease_token_hash = ?2, lease_expires_at = CASE WHEN ?2 IS NULL THEN NULL ELSE 9 END",
            rusqlite::params![state, held],
        )
        .unwrap();
        let with = digest(conn, &sb);
        assert_eq!(with != without, moves, "{kind} {state}");

        // What a renewal or a progress report changes on the request row.
        conn.execute(
            "UPDATE delegated_work SET revision = revision + 1, updated_at = updated_at + 60000",
            [],
        )
        .unwrap();
        assert_eq!(digest(conn, &sb), with, "a heartbeat is not an input");
    }
}
