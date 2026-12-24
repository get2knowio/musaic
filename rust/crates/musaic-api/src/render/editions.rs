//! The `editions` routes' JSON (`specs/013-edition-compare-preview/contracts`):
//! snake_case keys, codes the UI writes sentences for.

use musaic_app::ops::editions::{HeldView, Presence, StagedCover};
use musaic_resolve::compare::{Art, Comparison, DiskTrack, Edition};
use musaic_services::change_plan::{
    Certainty, Change, ChangeKind, ChangePlan, CoverState, EffectKind, Group, Mark, Reason,
    Removed, Source,
};
use serde_json::{Value, json};

fn presence(p: Presence) -> &'static str {
    match p {
        Presence::Present => "present",
        Presence::Missing => "missing",
    }
}

fn file(t: &DiskTrack) -> Value {
    json!({
        "file": t.file, "disc": t.disc, "number": t.number,
        "title": t.title, "duration_s": t.duration_s,
    })
}

fn art(a: &Art) -> Value {
    let (state, reason) = match a {
        Art::Held { .. } => ("held", None),
        Art::None => ("none", None),
        Art::Unknown { reason } => ("unknown", reason.as_deref()),
    };
    json!({"state": state, "reason": reason})
}

fn comparison(c: &Comparison) -> Value {
    json!({
        "reading": c.reading.code(),
        "reasons": c.reasons.iter()
            .map(|r| json!({"code": r.code(), "count": r.count()}))
            .collect::<Vec<_>>(),
        "paired": c.paired.iter().map(|p| json!({
            "file": p.file, "disc": p.disc, "number": p.number,
            "title_differs": p.title_differs,
            "duration_diff_ms": p.duration_diff_ms,
        })).collect::<Vec<_>>(),
        "missing_on_disk": c.missing_on_disk.iter()
            .map(|m| json!({"disc": m.disc, "number": m.number, "title": m.title}))
            .collect::<Vec<_>>(),
        "extra_on_disk": c.extra_on_disk,
        "disc_counts": c.disc_counts.iter()
            .map(|d| json!({"disc": d.disc, "edition": d.edition, "files": d.files}))
            .collect::<Vec<_>>(),
        "unknown": c.unknown.iter().map(|u| u.code()).collect::<Vec<_>>(),
    })
}

fn edition(e: &Edition, c: &Comparison) -> Value {
    json!({
        "release_id": e.release_id,
        "group_id": e.group_id,
        "title": e.title,
        "artist": e.artist,
        "date": e.date,
        "country": e.country,
        "format": e.format,
        "labels": e.labels,
        "catalog_numbers": e.catalog_numbers,
        "barcode": e.barcode,
        "tracklist_complete": e.tracklist_complete,
        "matches_hint": e.matches_hint,
        "tracks": e.tracks.iter().map(|t| json!({
            "disc": t.disc, "number": t.number, "position": t.position,
            "title": t.title, "duration_ms": t.length_ms,
        })).collect::<Vec<_>>(),
        "art": art(&e.art),
        "comparison": comparison(c),
    })
}

pub fn held(v: &HeldView) -> Value {
    json!({
        "album_id": v.album_id,
        "presence": presence(v.presence),
        "files": v.files.iter().map(file).collect::<Vec<_>>(),
        "stored_match": v.stored_match.as_ref()
            .map(|m| json!({"group_id": m.group_id, "release_id": m.release_id})),
        "compared_with": v.compared_with,
        "owned_by_stored_match": v.owned_by_stored_match,
        "multi_disc": v.multi_disc,
        "research_waiting": v.research_waiting,
        "editions": v.editions.iter().zip(&v.comparisons)
            .map(|(e, c)| edition(e, c))
            .collect::<Vec<_>>(),
        "indistinguishable": v.indistinguishable,
        "revision": v.revision,
        "looked_up_at": v.looked_up_at,
        "truncated": v.truncated.as_ref()
            .map(|t| json!({"shown": t.shown, "total": t.total, "reason": t.reason})),
    })
}

pub fn staged(s: &StagedCover) -> Value {
    json!({"token": s.token, "mime": s.mime, "width": s.width, "height": s.height})
}

fn change_kind(k: ChangeKind) -> &'static str {
    match k {
        ChangeKind::Match => "match",
        ChangeKind::Tag => "tag",
        ChangeKind::Cover => "cover",
        ChangeKind::File => "file",
    }
}

fn reason(r: &Reason) -> Value {
    let (code, with, detail) = match r {
        Reason::RenameCollision(with) => ("rename_collision", Some(with), None),
        Reason::ValueDisagrees => ("value_disagrees", None, None),
        Reason::SourcesDisagree => ("sources_disagree", None, None),
        Reason::ArtUnavailable(why) => ("art_unavailable", None, Some(why)),
        Reason::NotRequested(needed) => ("not_requested", Some(needed), None),
        Reason::FolderRenameSeparate => ("folder_rename_separate", None, None),
        Reason::ExtraFileUntouched => ("extra_file_untouched", None, None),
        Reason::NoArtwork => ("no_artwork", None, None),
        Reason::ResearchProposalWaiting => ("research_proposal_waiting", None, None),
        Reason::AlbumMissing => ("album_missing", None, None),
    };
    json!({"code": code, "with": with, "detail": detail})
}

fn cover_state(c: &CoverState) -> Value {
    json!({
        "embedded": c.embedded,
        "sidecars": c.sidecars,
        "new": c.new.as_ref().map(|n| json!({
            "ref": n.reference, "mime": n.mime, "width": n.width, "height": n.height,
        })),
    })
}

fn change(c: &Change) -> Value {
    json!({
        "id": c.id,
        "kind": change_kind(c.kind),
        "group": match c.group {
            Group::Verified => "verified",
            Group::Conflict => "conflict",
            Group::Excluded => "excluded",
        },
        "reason": c.reason.as_ref().map(reason),
        "file": c.file,
        "field": c.field,
        "old": c.old,
        "new": c.new,
        "files": c.files.iter()
            .map(|f| json!({"file": f.file, "old": f.old}))
            .collect::<Vec<_>>(),
        "cover": c.cover.as_ref().map(cover_state),
        "source": match c.source {
            Source::Edition => "edition",
            Source::StoredMatch => "stored_match",
            Source::Files => "files",
            Source::Collector => "collector",
        },
        "certainty": match c.certainty {
            Certainty::Verified => "verified",
            Certainty::Likely => "likely",
            Certainty::Unknown => "unknown",
        },
        "marks": c.marks.iter().map(|m| match m {
            Mark::Overwrite => "overwrite",
            Mark::Rename => "rename",
            Mark::Replacement => "replacement",
        }).collect::<Vec<_>>(),
        "effects": c.effects.iter().map(|e| json!({
            "what": match e.what {
                EffectKind::Tags => "tags",
                EffectKind::Rename => "rename",
                EffectKind::EmbedArt => "embed_art",
                EffectKind::WriteSidecar => "write_sidecar",
                EffectKind::RemoveSidecar => "remove_sidecar",
                EffectKind::TagsSidecar => "tags_sidecar",
            },
            "before": e.before,
            "after": e.after,
        })).collect::<Vec<_>>(),
        "requires": c.requires,
        "inseparable": c.inseparable,
        "ticked": c.ticked,
    })
}

fn removed(r: &Removed) -> Value {
    json!({
        "id": r.id, "needed": r.needed, "kind": change_kind(r.kind),
        "field": r.field, "file": r.file,
    })
}

pub fn plan(p: &ChangePlan) -> Value {
    json!({
        "album_id": p.album_id,
        "release_id": p.release_id,
        "presence": if p.missing { "missing" } else { "present" },
        "folder": p.folder,
        "kinds": p.kinds.iter().map(|k| k.code()).collect::<Vec<_>>(),
        "derived_from": p.derived_from,
        "changes": p.changes.iter().map(change).collect::<Vec<_>>(),
        "removed": p.removed.iter().map(removed).collect::<Vec<_>>(),
        "approval": p.approval.as_ref().map(|a| json!({
            "library": a.library,
            "files": a.files,
            "settings": a.settings,
            "evidence": a.evidence,
            "selection": a.selection,
        })),
        "effects": {
            "catalog": p.effects.catalog,
            "tags": p.effects.tags,
            "names": p.effects.names,
            "beside": p.effects.beside,
        },
        "blocked": p.blocked.map(|b| b.code()),
        "unfinished_save": p.unfinished_save,
    })
}
