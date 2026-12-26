//! The `library` and `scan` groups as bytes: bodies and SSE frames for the
//! library folder, albums, tracks, the anchor, the resolution and the scan.

use musaic_app::ops::library::{
    AlbumList, ClearedAnchor, DeletedAlbum, LibraryChoice, LibraryConfig, Lookup, Resolution,
    TrackList,
};
use musaic_app::ops::record::{AlbumRecord, TrackRecord};
use musaic_app::ops::scan::{
    AlbumSource, CancelOutcome, CheckReason, CheckRetry, CheckState, ListedScan, RescanStarted,
    ScanAutomation, ScanChecks, ScanCovers, ScanDetail, ScanEvent, ScanKind, ScanRecord,
    ScanResearch, ScanState, ScanSummary,
};
use musaic_services::Json;
use musaic_services::scan::{ABORT_REASON, CANCEL_REASON};

/// A record's fields in stored order.
fn fields<'a>(it: impl Iterator<Item = (&'a str, &'a Json)>) -> Json {
    Json::obj(it.map(|(k, v)| (k, v.clone())))
}

fn album_dict(a: &AlbumRecord) -> Json {
    fields(a.iter())
}

fn track_dict(t: &TrackRecord) -> Json {
    fields(t.iter())
}

/// `GET /api/config`.
pub fn config(c: &LibraryConfig) -> Json {
    Json::obj([
        ("library_dir", Json::from(c.library_dir.clone())),
        ("exists", Json::Bool(c.exists)),
    ])
}

/// `POST /api/config`.
pub fn library_choice(choice: LibraryChoice) -> Json {
    let mut body = vec![
        ("library_dir", Json::from(choice.library_dir)),
        ("exists", Json::Bool(true)),
    ];
    // Present only when it happened, so the usual answer keeps its shape.
    if choice.kept_stored_spelling {
        body.push(("kept_stored_spelling", Json::Bool(true)));
    }
    Json::obj(body)
}

/// `GET /api/albums`.
pub fn album_list(out: AlbumList) -> Json {
    Json::obj([
        ("library_dir", Json::from(out.library_dir.clone())),
        ("count", Json::from(out.count())),
        ("scanned_at", Json::from(out.scanned_at)),
        (
            "albums",
            Json::Arr(out.albums.iter().map(album_dict).collect()),
        ),
    ])
}

/// `GET /api/albums/{id}`.
pub fn album(a: &AlbumRecord) -> Json {
    album_dict(a)
}

/// `DELETE /api/albums/{id}`.
pub fn deleted_album(d: DeletedAlbum) -> Json {
    Json::obj([
        ("ok", Json::Bool(true)),
        ("deleted_album_id", Json::from(d.album_id)),
    ])
}

/// `GET /api/albums/{id}/tracks`.
pub fn tracks(t: TrackList) -> Json {
    Json::obj([
        ("album_id", Json::from(t.album_id)),
        // Deliberate change: each track carries its ALBUM tag.
        (
            "tracks",
            Json::Arr(t.tracks.iter().map(track_dict).collect()),
        ),
    ])
}

/// `POST /api/albums/{id}/mb-anchor/clear`.
pub fn cleared_anchor(c: ClearedAnchor) -> Json {
    Json::obj([
        ("ok", Json::Bool(true)),
        ("blocked_mbid", Json::from(c.blocked_mbid)),
    ])
}

/// `GET /api/albums/{id}/resolution`: the Python app's `to_dict()`.
pub fn resolution(r: &Resolution) -> serde_json::Value {
    r.to_dict()
}

/// [`resolution`] for a lookup. `incomplete` appears only when a request to
/// the catalog failed, `audio_incomplete` only when matching by audio did not
/// finish, so the usual body is unchanged.
pub fn lookup(l: &Lookup) -> serde_json::Value {
    let mut body = resolution(&l.resolution);
    if let Some(o) = body.as_object_mut() {
        for (key, set) in [
            ("incomplete", l.incomplete),
            ("audio_incomplete", l.audio_incomplete),
        ] {
            if set {
                o.insert(key.into(), true.into());
            }
        }
    }
    body
}

/// `GET /api/scan/status` body (key order of `to_dict`). The cancel is
/// visible only through `status` (`cancelling`, then `cancelled`), so
/// the body keeps the Python app's keys.
///
/// `skipped_non_utf8_count` appears only when something was skipped, so the usual body is unchanged.
pub fn scan_state(s: &ScanState) -> Json {
    let mut pairs = vec![
        ("status", Json::from(s.status_str())),
        ("library_dir", Json::from(s.library_dir.clone())),
        ("force", Json::from(s.force)),
        ("total", Json::from(s.total)),
        ("scanned", Json::from(s.scanned)),
        ("cached_count", Json::from(s.cached_count)),
        ("removed_count", Json::from(s.removed_count)),
        ("started_at", Json::from(s.started_at.clone())),
        ("completed_at", Json::from(s.completed_at.clone())),
        ("error", Json::from(s.error.clone())),
    ];
    if s.skipped_non_utf8 > 0 {
        pairs.push(("skipped_non_utf8_count", Json::from(s.skipped_non_utf8)));
    }
    Json::obj(pairs)
}

/// `POST /api/scan/cancel`.
pub fn cancel(out: &CancelOutcome) -> Json {
    Json::obj([
        ("outcome", Json::from(out.as_str())),
        ("scan", scan_state(out.state())),
    ])
}

/// `POST /api/scan/rescan`.
pub fn rescan(r: RescanStarted) -> Json {
    Json::obj([
        ("status", Json::from("scan started")),
        ("library_dir", Json::from(r.library_dir)),
        ("scan", scan_state(&r.scan)),
    ])
}

/// The one frame of `GET /api/scan/follow` when no scan has run: `idle`,
/// with the scan state (as `GET /api/scan/status` renders it).
pub fn scan_idle_frame(s: &ScanState) -> String {
    format!("event: idle\ndata: {}\n\n", scan_state(s).dumps())
}

/// The scan event's name on the stream.
pub fn scan_event_name(e: &ScanEvent) -> &'static str {
    e.name()
}

/// The scan event's payload in the wire's key order.
pub fn scan_event_data(e: &ScanEvent) -> Json {
    match e {
        ScanEvent::Start {
            library_dir,
            total,
            cached_count,
            force,
        } => Json::obj([
            ("library_dir", Json::from(library_dir.as_str())),
            ("total", Json::from(*total)),
            ("cached_count", Json::from(*cached_count)),
            ("force", Json::from(*force)),
        ]),
        ScanEvent::Album { album, source } => {
            let mut dict = album_dict(album);
            dict.set(
                "_status",
                Json::from(match source {
                    AlbumSource::Fresh => "fresh",
                    AlbumSource::Cached => "cached",
                }),
            );
            dict
        }
        ScanEvent::Progress { scanned, total } | ScanEvent::Cancelling { scanned, total } => {
            Json::obj([
                ("scanned", Json::from(*scanned)),
                ("total", Json::from(*total)),
            ])
        }
        ScanEvent::MarkedMissing { id, path } => Json::obj([
            ("id", Json::from(id.as_str())),
            ("path", Json::from(path.as_str())),
        ]),
        ScanEvent::Adopted {
            old_id,
            id,
            old_path,
            path,
        } => Json::obj([
            ("old_id", Json::from(old_id.as_str())),
            ("id", Json::from(id.as_str())),
            ("old_path", Json::from(old_path.as_str())),
            ("path", Json::from(path.as_str())),
        ]),
        ScanEvent::Done(d) => {
            let mut done = vec![
                ("count", Json::from(d.count)),
                ("marked_missing_count", Json::from(d.marked_missing_count)),
                ("newly_missing_count", Json::from(d.newly_missing_count)),
                ("returned_count", Json::from(d.returned_count)),
                ("scanned_at", Json::from(d.scanned_at.as_str())),
                ("scan_id", Json::from(d.scan_id.as_str())),
                ("new_count", Json::from(d.new_count)),
                ("changed_count", Json::from(d.changed_count)),
            ];
            if let Some(n) = d.skipped_non_utf8_count {
                done.push(("skipped_non_utf8_count", Json::from(n)));
            }
            Json::obj(done)
        }
        ScanEvent::Aborted(a) => Json::obj([
            ("reason", Json::from(ABORT_REASON)),
            ("vanish_ratio", Json::Float(a.vanish_ratio)),
            ("vanish_count", Json::from(a.vanish_count)),
            ("cached_count", Json::from(a.cached_count)),
            ("threshold", Json::Float(a.threshold)),
            ("detail", Json::from(a.detail.as_str())),
        ]),
        ScanEvent::Cancelled(c) => Json::obj([
            ("reason", Json::from(CANCEL_REASON)),
            ("phase", Json::from(c.phase.as_str())),
            ("scanned", Json::from(c.scanned)),
            ("total", Json::from(c.total)),
            ("detail", Json::from(c.detail.as_str())),
        ]),
        ScanEvent::Error { detail } => Json::obj([("detail", Json::from(detail.as_str()))]),
    }
}

/// One frame of `GET /api/scan/follow`: `sse_event(name, payload)`.
pub fn scan_frame(e: &ScanEvent) -> String {
    format!(
        "event: {}\ndata: {}\n\n",
        scan_event_name(e),
        scan_event_data(e).dumps()
    )
}

// ------------------------------------------------------------- scan records

/// A record as the scan routes send it: no library path.
fn record_fields(r: &ScanRecord) -> Vec<(&'static str, Json)> {
    vec![
        ("id", Json::from(r.id.as_str())),
        ("committedAt", Json::from(r.committed_at.as_str())),
        ("firstScan", Json::Bool(r.first_scan)),
        ("albumCount", Json::from(r.album_count)),
        (
            "counts",
            Json::obj([
                ("new", Json::from(r.counts.new)),
                ("changed", Json::from(r.counts.changed)),
                ("returned", Json::from(r.counts.returned)),
                ("missing", Json::from(r.counts.missing)),
            ]),
        ),
    ]
}

fn scan_checks(c: &ScanChecks) -> Json {
    let state = match c.state {
        CheckState::Final => "final",
        CheckState::Running => "running",
        CheckState::Incomplete => "incomplete",
    };
    let incomplete = c
        .incomplete
        .iter()
        .map(|i| {
            let reason = match i.reason {
                CheckReason::Failed => "failed",
                CheckReason::NotEvaluated => "not_evaluated",
                CheckReason::NeedsNetwork => "needs_network",
            };
            Json::obj([
                ("check", Json::from(i.check.as_str())),
                ("reason", Json::from(reason)),
            ])
        })
        .collect::<Vec<_>>();
    Json::obj([
        ("state", Json::from(state)),
        ("incomplete", Json::Arr(incomplete)),
    ])
}

/// What became of the research after a scan.
fn scan_research(r: Option<&ScanResearch>) -> Json {
    let Some(r) = r else {
        return Json::obj([("state", Json::from("none"))]);
    };
    let mut out = vec![("state", Json::from(r.state.as_str()))];
    if let Some(waiting) = r.waiting {
        out.push(("waitingReason", Json::from(waiting.as_str())));
    }
    if let Some(reason) = r.reason {
        out.push(("reason", Json::from(reason.as_str())));
    }
    out.push(("queued", Json::from(r.queued)));
    let left = &r.left_out;
    out.push((
        "leftOut",
        Json::obj([
            ("alreadyAsked", Json::from(left.already_asked)),
            ("awaitingApproval", Json::from(left.awaiting_approval)),
            ("settled", Json::from(left.settled)),
            ("missing", Json::from(left.missing)),
            ("held", Json::from(left.held)),
            ("notAskable", Json::from(left.not_askable)),
        ]),
    ));
    // A batch with no request does not exist.
    if let Some(batch) = r.batch_id.as_deref().filter(|_| r.queued > 0) {
        out.push(("batchId", Json::from(batch)));
    }
    Json::obj(out)
}

/// The automation rule's run of a scan (spec 020).
fn scan_automation(a: Option<&ScanAutomation>) -> Json {
    a.map_or(Json::Null, |a| {
        let mut out = vec![
            ("runId", Json::from(a.run_id.as_str())),
            ("state", Json::from(a.state.as_str())),
            ("confirmed", Json::from(a.confirmed)),
            ("notConfirmed", Json::from(a.not_confirmed)),
        ];
        if let Some(reason) = a.reason {
            out.push(("reason", Json::from(reason.as_str())));
        }
        if let Some(waiting) = a.waiting {
            out.push(("waiting", Json::from(waiting.as_str())));
        }
        Json::obj(out)
    })
}

/// The cover rule's list of a scan (spec 021).
fn scan_covers(c: Option<&ScanCovers>) -> Json {
    c.map_or(Json::Null, |c| {
        Json::obj([
            ("runId", Json::from(c.run_id.as_str())),
            ("state", Json::from(c.state.as_str())),
            ("eligible", Json::from(c.eligible)),
            ("written", Json::from(c.written)),
            ("leftOut", Json::from(c.left_out)),
        ])
    })
}

/// `GET /api/scan/summary`.
pub fn scan_summary(s: Option<&ScanSummary>) -> Json {
    Json::obj([
        (
            "scan",
            s.map_or(Json::Null, |s| Json::obj(record_fields(&s.record))),
        ),
        ("checks", s.map_or(Json::Null, |s| scan_checks(&s.checks))),
        (
            "research",
            s.map_or(Json::Null, |s| scan_research(s.research.as_ref())),
        ),
        (
            "automation",
            s.map_or(Json::Null, |s| scan_automation(s.automation.as_ref())),
        ),
        (
            "coverRule",
            s.map_or(Json::Null, |s| scan_covers(s.cover_rule.as_ref())),
        ),
        (
            "latest",
            s.map_or(Json::Null, |s| {
                Json::obj([
                    ("id", Json::Str(s.latest.id.clone())),
                    ("committedAt", Json::Str(s.latest.committed_at.clone())),
                ])
            }),
        ),
    ])
}

/// `GET /api/scan/records`.
pub fn scan_records(records: &[ListedScan]) -> Json {
    let records = records
        .iter()
        .map(|l| {
            let mut fields = record_fields(&l.record);
            fields.push(("current", Json::Bool(l.current)));
            fields.push(("research", scan_research(l.research.as_ref())));
            fields.push(("automation", scan_automation(l.automation.as_ref())));
            fields.push(("coverRule", scan_covers(l.cover_rule.as_ref())));
            Json::obj(fields)
        })
        .collect::<Vec<_>>();
    Json::obj([("records", Json::Arr(records))])
}

/// `GET /api/scan/records/{id}/albums`.
pub fn scan_record_albums(d: &ScanDetail, kind: ScanKind) -> Json {
    let ids = d
        .albums(kind)
        .iter()
        .map(|id| Json::from(id.as_str()))
        .collect::<Vec<_>>();
    Json::obj([
        ("scanId", Json::from(d.record.id.as_str())),
        ("kind", Json::from(kind.as_str())),
        ("albumIds", Json::Arr(ids)),
    ])
}

/// `POST /api/scan/records/{id}/retry-checks`.
pub fn scan_retry(r: &CheckRetry) -> Json {
    let ran = r
        .ran
        .iter()
        .map(|c| Json::from(c.as_str()))
        .collect::<Vec<_>>();
    Json::obj([("ran", Json::Arr(ran)), ("checks", scan_checks(&r.checks))])
}
