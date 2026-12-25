//! `GET /api/review`: the snapshot in camelCase keys, like the other research
//! routes.

use musaic_app::ops::review::{Item, NextKind, ReviewSnapshot};
use serde_json::{Map, Value, json};

fn next_kind(kind: NextKind) -> &'static str {
    match kind {
        NextKind::FailedRequest => "failed_request",
        NextKind::Question => "question",
        NextKind::Suggestion => "suggestion",
        NextKind::Finding => "finding",
        NextKind::OpenAlbum => "open_album",
    }
}

fn item(item: &Item) -> Value {
    match item {
        Item::Finding {
            id,
            check_id,
            severity,
            summary,
        } => json!({
            "type": "finding", "id": id, "checkId": check_id,
            "severity": severity, "summary": summary,
        }),
        Item::Request {
            id,
            group_id,
            kind,
            state,
            asks_question,
        } => json!({
            "type": "request", "id": id, "groupId": group_id, "kind": kind,
            "state": state, "asksQuestion": asks_question,
        }),
    }
}

pub fn snapshot(s: &ReviewSnapshot) -> Value {
    let albums: Vec<Value> = s
        .albums
        .iter()
        .map(|a| {
            json!({
                "albumId": a.album_id,
                "title": a.title,
                "artist": a.artist,
                "missing": a.missing,
                "rank": a.rank,
                "next": {"kind": next_kind(a.next.kind), "ref": a.next.target},
                "items": a.items.iter().map(item).collect::<Vec<_>>(),
                "inProgress": a.in_progress,
            })
        })
        .collect();
    let groups: Vec<Value> = s
        .groups
        .iter()
        .map(|g| {
            json!({
                "findingId": g.finding_id,
                "checkId": g.check_id,
                "severity": g.severity,
                "summary": g.summary,
                "rank": g.rank,
                "members": g.members.iter()
                    .map(|m| json!({"albumId": m.album_id, "label": m.label}))
                    .collect::<Vec<_>>(),
                "anchorAlbumId": g.anchor_album_id,
            })
        })
        .collect();
    let requests: Vec<Value> = s
        .requests
        .iter()
        .map(|r| {
            json!({
                "id": r.id, "title": r.title, "albumId": r.album_id,
                "expiresAt": r.expires_at,
            })
        })
        .collect();
    let by_check: Map<String, Value> = s
        .counts
        .by_check
        .iter()
        .map(|(id, n)| (id.clone(), json!(n)))
        .collect();
    json!({
        "revision": s.revision,
        "albums": albums,
        "groups": groups,
        "requests": requests,
        "counts": {
            "albums": s.counts.albums,
            "requests": s.counts.requests,
            "byCheck": by_check,
            "suggestions": s.counts.suggestions,
            "failures": s.counts.failures,
            "waiting": s.counts.waiting,
        },
        "incomplete": s.incomplete,
        "checksFailed": s.checks_failed,
        "needsNetwork": s.needs_network.iter()
            .map(|n| json!({"checkId": n.check_id, "albums": n.albums}))
            .collect::<Vec<_>>(),
        "working": s.working,
    })
}
