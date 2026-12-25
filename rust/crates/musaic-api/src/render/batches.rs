//! The JSON of a batch (spec 016, `contracts/batches.md`). No path: an album
//! is named by its id and labels.

use musaic_app::ops::batches::{
    BatchChange, BatchLeft, BatchMember, BatchPage, BatchRun, BatchRunDetail, MemberResult, Totals,
};
use serde_json::{Value, json};

fn totals_of(t: &Totals) -> Value {
    json!({
        "albums": t.albums,
        "changes": t.changes,
        "music_files": t.music_files,
        "cover_files": t.cover_files,
        "digest": t.digest,
    })
}

fn change(c: &BatchChange) -> Value {
    json!({
        "id": c.id,
        "kind": c.kind.code(),
        "included": c.included,
        "release_title": c.release_title,
        "music_files": c.music_files,
        "cover_files": c.cover_files,
    })
}

fn member(m: &BatchMember) -> Value {
    json!({
        "album_id": m.album_id,
        "artist": m.artist,
        "title": m.title,
        "tracks": m.tracks,
        "editions_compared": m.editions_compared,
        "listed_in_review": m.listed_in_review,
        "changes": m.changes.iter().map(change).collect::<Vec<_>>(),
    })
}

fn left(l: &BatchLeft) -> Value {
    json!({
        "album_id": l.album_id,
        "artist": l.artist,
        "title": l.title,
        "reason": l.reason.code(),
    })
}

fn summary(r: &BatchRun) -> serde_json::Map<String, Value> {
    let counts: serde_json::Map<String, Value> = r
        .counts
        .iter()
        .map(|(outcome, n)| (outcome.code().to_string(), json!(n)))
        .collect();
    let body = json!({
        "batch_id": r.id,
        "scope": {"kind": r.scope.kind, "filter": r.scope.filter, "label": r.scope.label},
        "state": r.state.code(),
        "started_at": r.started_at,
        "ended_at": r.ended_at,
        "dismissed": r.dismissed,
        "other_library": r.other_library,
        "resolved": r.resolved,
        "totals": totals_of(&r.totals),
        "member_count": r.members,
        "left_out_count": r.left_out,
        "counts": counts,
    });
    match body {
        Value::Object(map) => map,
        _ => serde_json::Map::new(),
    }
}

fn result(m: &MemberResult) -> Value {
    json!({
        "album_id": m.member.album_id,
        "artist": m.member.artist,
        "title": m.member.title,
        "changes": m.member.changes.iter().map(|k| k.code()).collect::<Vec<_>>(),
        "outcome": m.outcome.map(|o| o.code()),
        "reason": m.reason,
        "save_id": m.save_id,
    })
}

pub fn accepted(batch_id: &str) -> Value {
    json!({"batch_id": batch_id})
}

pub fn runs(list: &[BatchRun]) -> Value {
    json!({"batches": list.iter().map(|r| Value::Object(summary(r))).collect::<Vec<_>>()})
}

pub fn run(d: &BatchRunDetail) -> Value {
    let mut body = summary(&d.run);
    body.insert(
        "members".into(),
        d.members.iter().map(result).collect::<Vec<_>>().into(),
    );
    body.insert("excluded".into(), d.excluded.clone().into());
    body.insert(
        "left_out".into(),
        d.left_out.iter().map(left).collect::<Vec<_>>().into(),
    );
    json!({"batch": body})
}

pub fn totals(t: &Totals) -> Value {
    json!({"totals": totals_of(t)})
}

pub fn page(p: &BatchPage) -> Value {
    json!({
        "id": p.id,
        "scope": {"kind": p.scope.kind, "filter": p.scope.filter, "label": p.scope.label},
        "member_count": p.member_count,
        "new_items_in_review": p.new_items_in_review,
        "not_listed": p.not_listed,
        "totals": totals_of(&p.totals),
        "left_out": p.left_out.iter().map(left).collect::<Vec<_>>(),
        "left_out_more": p.left_out_more,
        "offset": p.offset,
        "limit": p.limit,
        "members": p.members.iter().map(member).collect::<Vec<_>>(),
    })
}
