//! The bodies of the cover rule's routes (spec 021).

use musaic_app::ops::cover_rule::{
    FileRestore, Preview, Restored, Rule, RuleState, RunAlbum, RunDetail, RunSummary, Status,
};
use serde_json::{Value, json};

fn rule(r: &Rule) -> Value {
    json!({"id": r.id, "version": r.version, "name": r.name, "digest": r.digest})
}

pub fn status(s: &Status) -> Value {
    let state = match s.state {
        RuleState::Off => "off",
        RuleState::Active => "active",
        RuleState::Paused => "paused",
        RuleState::Lapsed => "lapsed",
        RuleState::Unavailable => "unavailable",
        RuleState::Unreadable => "unreadable",
    };
    let mut out = json!({
        "state": state,
        "mode": s.mode.code(),
        "rule": rule(&s.rule),
        "recovery": {"bytes": s.recovery.bytes, "runs": s.recovery.runs},
        "lists": s.lists,
    });
    if let Some(reason) = s.reason {
        out["reason"] = json!(reason);
    }
    if let Some(at) = &s.activated_at {
        out["activatedAt"] = json!(at);
    }
    out
}

pub fn preview(p: &Preview) -> Value {
    let reasons: Vec<Value> = p
        .reasons
        .iter()
        .map(|(code, text)| json!({"code": code, "text": text}))
        .collect();
    json!({
        "rule": rule(&p.rule),
        "digest": p.digest,
        "eligibility": p.eligibility,
        "evidence": p.evidence,
        "effects": p.effects,
        "recovery": p.recovery,
        "timing": p.timing,
        "never": p.never,
        "limits": p.limits,
        "stops": p.stops,
        "reasons": reasons,
        "recoveryLocation": p.recovery_location,
    })
}

pub fn summary(r: &RunSummary) -> Value {
    let n = &r.counts;
    let mut out = json!({
        "id": r.id,
        "kind": r.kind,
        "scanId": r.scan_id,
        "scope": r.scope,
        "state": r.state.as_str(),
        "counts": {
            "eligible": n.eligible,
            "leftOut": n.left_out,
            "written": n.written,
            "partlyDone": n.partly_done,
            "restored": n.restored,
            "partlyRestored": n.partly_restored,
            "gone": n.gone,
            "pending": n.pending,
        },
        "here": r.here,
        "restorable": r.restorable,
        "recoveryBytes": r.recovery_bytes,
        "recoveryDiscarded": r.recovery_discarded,
        "createdAt": r.created_at,
        "endedAt": r.ended_at,
    });
    if let Some(reason) = &r.reason {
        out["reason"] = json!(reason);
    }
    out
}

pub fn runs(list: &[RunSummary]) -> Value {
    json!({"runs": list.iter().map(summary).collect::<Vec<_>>()})
}

fn album(a: &RunAlbum) -> Value {
    let files: Vec<Value> = a
        .files
        .iter()
        .map(|(name, state)| json!({"name": name, "state": state}))
        .collect();
    json!({
        "albumId": a.album_id,
        "title": a.title,
        "artist": a.artist,
        "outcome": a.outcome,
        "reason": a.reason,
        "releaseMbid": a.release_mbid,
        "hasImage": a.image,
        "tracks": a.tracks,
        "recoveryBytes": a.recovery_bytes,
        "libraryBytes": a.library_bytes,
        "files": files,
        "sidecar": a.sidecar,
    })
}

pub fn run(d: &RunDetail) -> Value {
    let mut out = summary(&d.run);
    out["albums"] = d.albums.iter().map(album).collect::<Vec<_>>().into();
    if let Some(digest) = &d.digest {
        out["digest"] = json!(digest);
    }
    if let Some(free) = d.free {
        out["free"] = json!({"recoveryBytes": free.recovery, "libraryBytes": free.library});
    }
    out
}

fn restore_result(r: FileRestore) -> &'static str {
    match r {
        FileRestore::Restored => "restored",
        FileRestore::LeftEdited => "left_edited",
        FileRestore::LeftMissing => "left_missing",
        FileRestore::LeftCopies => "left_copies",
        FileRestore::LeftRenamed => "left_renamed",
        FileRestore::RecoveryDamaged => "recovery_damaged",
        FileRestore::Untouched => "untouched",
    }
}

pub fn restored(r: &Restored) -> Value {
    let files: Vec<Value> = r
        .files
        .iter()
        .map(|(name, result)| json!({"name": name, "result": restore_result(*result)}))
        .collect();
    json!({
        "files": files,
        "sidecar": r.sidecar.map(restore_result),
        "damaged": r.damaged,
    })
}
