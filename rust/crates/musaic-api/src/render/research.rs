//! `research.preview` and `research.confirm` on the wire
//! (`specs/015-research-all-unresolved/contracts/research.md`): `snake_case`
//! keys, no path.

use musaic_app::ops::research::{
    AfterScanStatus, AlbumReason, Changes, ConfirmEvent, ConfirmResult, Listed, NotConfirmable,
    Preview, PreviewRow,
};
use serde_json::{Value, json};

use crate::sse;

/// The research-after-scan status (spec 019), `camelCase` as its contract.
pub fn after_scan(s: &AfterScanStatus) -> Value {
    let assistants: Vec<Value> = s
        .assistants
        .iter()
        .map(|(id, name)| json!({"id": id, "name": name}))
        .collect();
    let mut out = json!({
        "state": s.state.as_str(),
        "assistants": assistants,
        "assistantsFingerprint": s.assistants_fingerprint,
        "canEnable": s.can_enable,
        "neverScanned": s.never_scanned,
        "unreadable": s.unreadable,
    });
    if let Some(reason) = s.paused_reason {
        out["pausedReason"] = json!(reason.as_str());
    }
    if let Some(at) = &s.consented_at {
        out["consentedAt"] = json!(at);
    }
    out
}

fn row(row: &PreviewRow) -> Value {
    let questions: Vec<Value> = row
        .questions
        .iter()
        .map(|q| {
            json!({
                "kind": q.kind.as_str(),
                "edition": q.edition,
                "already_requested": q.already_requested,
            })
        })
        .collect();
    json!({
        "album_id": row.album_id,
        "title": row.title,
        "artist": row.artist,
        "questions": questions,
    })
}

pub fn preview(p: &Preview) -> Value {
    let rows: Vec<Value> = p.rows.iter().map(row).collect();
    let exclusions: Vec<Value> = p
        .exclusions
        .iter()
        .map(|group| {
            let sample: Vec<Value> = group
                .sample
                .iter()
                .map(|(id, title)| json!({"album_id": id, "title": title}))
                .collect();
            json!({"reason": group.reason.as_str(), "albums": group.albums, "sample": sample})
        })
        .collect();
    let assistants: Vec<Value> = p
        .assistants
        .iter()
        .map(|a| {
            let permissions: Vec<Value> = a
                .permissions
                .iter()
                .map(|(kind, decision)| {
                    json!({"kind": kind.as_str(), "decision": decision.as_str()})
                })
                .collect();
            json!({
                "pairing_id": a.pairing_id,
                "name": a.name,
                "may_take_work": a.may_take_work,
                "listening": a.listening,
                "permissions": permissions,
            })
        })
        .collect();
    let why = p.not_confirmable.map(|n| match n {
        NotConfirmable::NoAssistant => "no_assistant",
        NotConfirmable::NothingEligible => "nothing_eligible",
    });
    let mut out = json!({
        "preview_id": p.preview_id,
        "albums": p.albums,
        "questions": {
            "identification": p.questions.identification,
            "metadata": p.questions.metadata,
            "artwork": p.questions.artwork,
        },
        "already_requested": p.already_requested,
        "rows": rows,
        "exclusions": exclusions,
        "shared": p.shared,
        "assistants": assistants,
        "confirmable": why.is_none(),
        "not_confirmable_reason": why,
        "hint_limit": p.hint_limit,
    });
    if let Some(c) = &p.changes {
        out["changes"] = changes(c);
    }
    out
}

fn changes(c: &Changes) -> Value {
    let listed = |l: &Listed| json!({"count": l.count, "names": l.names});
    let gone = &c.no_longer_listed;
    let renamed: Vec<Value> = c
        .renamed
        .iter()
        .map(|(from, to)| json!({"from": from, "to": to}))
        .collect();
    json!({
        "comparable": c.comparable,
        "no_longer_listed": {"count": gone.count, "names": gone.names, "ids": gone.ids},
        "newly_listed": listed(&c.newly_listed),
        "renamed": renamed,
        "rows": c.rows.iter().map(row).collect::<Vec<_>>(),
    })
}

fn reasons(albums: &[AlbumReason]) -> Vec<Value> {
    albums
        .iter()
        .map(|a| json!({"album_id": a.album_id, "reason": a.reason}))
        .collect()
}

fn result(r: &ConfirmResult) -> Value {
    json!({
        "batch_id": r.batch_id,
        "queued": r.queued,
        "already_requested": r.already_requested,
        "settled": r.settled,
        "blocked": r.blocked,
        "failed": r.failed,
        "blocked_albums": reasons(&r.blocked_albums),
        "failed_albums": reasons(&r.failed_albums),
    })
}

/// One event of a confirmation: `start`, `progress` or `done`.
pub fn confirm_frame(event: &ConfirmEvent) -> String {
    let (name, data) = match event {
        ConfirmEvent::Start { batch_id, total } => {
            ("start", json!({"batch_id": batch_id, "total": total}))
        }
        ConfirmEvent::Progress { done, total } => {
            ("progress", json!({"done": done, "total": total}))
        }
        ConfirmEvent::Done(r) => ("done", result(r)),
    };
    sse::frame(name, &data.to_string())
}
