//! The JSON of a save and of the list of saves (spec 014). No path: an album
//! is named by its id and labels, a file by its name.

use musaic_app::ops::album_saves::{SaveList, SaveView};
use musaic_services::album_save_record::{Outcome, Step};
use serde_json::{Value, json};

fn step(s: &Step) -> Value {
    json!({
        "id": s.id,
        "group": s.group,
        "file": s.file,
        "change_ids": s.change_ids,
        "summary": {"field": s.field, "old": s.old, "new": s.new},
        "outcome": s.outcome.map(Outcome::code),
        "reason": s.reason.map(|r| r.code()),
    })
}

fn view(v: &SaveView) -> serde_json::Map<String, Value> {
    let r = &v.record;
    let count = |o: Option<Outcome>| r.steps.iter().filter(|s| s.outcome == o).count();
    let body = json!({
        "save_id": r.save_id,
        "album_id": r.album.id,
        "album": {"title": r.album.title, "artist": r.album.artist},
        "batch_id": r.batch_id,
        "state": r.state.code(),
        "mode": r.mode,
        "approved_at": r.approved_at,
        "finished_at": r.finished_at,
        "other_library": v.other_library,
        "dismissed": r.dismissed_at.is_some(),
        "counts": {
            "confirmed": count(Some(Outcome::Confirmed)),
            "skipped": count(Some(Outcome::Skipped)),
            "failed": count(Some(Outcome::Failed)),
            "unverified": count(Some(Outcome::Unverified)),
            "pending": count(None),
        },
    });
    match body {
        Value::Object(map) => map,
        _ => serde_json::Map::new(),
    }
}

/// A save with its steps.
fn whole(v: &SaveView) -> Value {
    let mut body = view(v);
    body.insert(
        "steps".into(),
        v.record.steps.iter().map(step).collect::<Vec<_>>().into(),
    );
    if !v.record.warnings.is_empty() {
        body.insert("warnings".into(), v.record.warnings.clone().into());
    }
    Value::Object(body)
}

pub fn save(v: &SaveView) -> Value {
    json!({"save": whole(v)})
}

pub fn current(v: Option<&SaveView>) -> Value {
    json!({"save": v.map(whole)})
}

pub fn list(l: &SaveList) -> Value {
    json!({
        "saves": l.saves.iter().map(|v| Value::Object(view(v))).collect::<Vec<_>>(),
        "revision": l.revision,
    })
}
