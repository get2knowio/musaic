//! The HTTP layer: the Python app's FastAPI routes (`musaic/main.py`,
//! `musaic/api/*.py`) on axum, wiring the crates together.
//!
//! * [`router`] builds the app from an [`AppState`]
//!   ([`AppState::builder`]: config dir, secrets store, network, clock).
//! * Every route of the Python app's OpenAPI document is registered:
//!   implemented ones in [`router`], the rest as explicit `501` stubs listed
//!   in [`STUBS`] ([`PLACEHOLDERS`], routes answering a fixed state, is
//!   empty now that the fingerprint pool is wired). Nothing is silently missing; `tests/inventory.rs`
//!   checks the router against `testdata/golden/api/routes.json`.
//! * Unknown `/api/*` paths are a JSON 404, never the SPA; other
//!   methods on unknown paths are 405, as in the Python app.
//! * Blocking crate calls run on `spawn_blocking` with the musaic-events
//!   guard flags carried over ([`http::blocking`]).

pub mod agent_guard;
pub mod ai;
pub mod bind;
pub mod files;
pub mod gate;
pub mod host_check;
pub mod http;
pub mod jpegdec;
pub mod keyscrub;
pub mod launch;
pub mod lax;
pub mod logging;
pub mod loopback;
pub mod render;
pub mod route_table;
pub mod routes;
pub mod sources;
pub mod sse;
pub mod starlette_routing;
pub mod state;
pub mod thumb_pool;
pub mod thumbs;
mod upload;
pub mod verification;
pub mod work;

use axum::Router;
use axum::extract::{MatchedPath, Request};
use axum::middleware::{self, Next};
use axum::response::Response;

pub use gate::{Busy, RestoreGuard, WorkGate, WorkGuard, WorkKind};
pub use host_check::AllowedHosts;
pub use launch::LaunchGate;
pub use loopback::{LoopbackOptions, LoopbackServer, StopReport, serve_loopback};
pub use musaic_app::agent::claude_desktop::{HostEnv, MountKind};
pub use musaic_app::ops::agent::{BundleShape, HandOffError};
pub use musaic_commands::claude_desktop::Platform;
pub use route_table::RouteRow;
pub use sources::{Fingerprinting, Network};
pub use state::{
    AppState, AppStateBuilder, COVER_BODY_LIMIT, RESTORE_UPLOAD_LIMIT, SharedAnalyzer,
    SharedSecrets, StartupError, WallClock,
};
pub use work::WorkSnapshot;

use routes::{
    agent, album_saves, analyze, automation, batches, checks, cover_rule, editions, fixes, jobs,
    library, preview, research, review, settings, system, tags,
};

/// Python app routes registered as `501 Not Implemented` (method, path in the
/// Python app's spelling, why). None left: the last one, the duplicate-tracks
/// canonical lookup, is built.
pub const STUBS: &[(&str, &str, &str)] = &[];

/// Routes the Python app does not have: deliberate additions (method, path,
/// why). `tests/inventory.rs` pins this list and checks that every
/// registered route is either a Python app route or listed here.
pub const EXTRA_ROUTES: &[(&str, &str, &str)] = &[
    (
        "GET",
        routes::preview::COVER_PREVIEW_ROUTE,
        "same-origin preview of a job's suggested remote cover (the desktop CSP allows img-src 'self' only); not a route of the Python app",
    ),
    (
        "GET",
        routes::preview::ALBUM_COVER_PREVIEW_ROUTE,
        "same-origin preview of the Cover Art Archive cover the resolver proposes for an anchored album, with no job (issues #183, #184); not a route of the Python app",
    ),
    (
        "POST",
        SCAN_CANCEL_ROUTE,
        "cancel the running library scan (the Python app could not cancel a scan); not a route of the Python app",
    ),
    (
        "GET",
        SCAN_FOLLOW_ROUTE,
        "follow the running (or last) library scan without starting one, for the Activity panel (issue #332); not a route of the Python app",
    ),
    (
        "POST",
        SCAN_START_ROUTE,
        "start the library scan without subscribing to it; not a route of the Python app",
    ),
    (
        "GET",
        SCAN_SUMMARY_ROUTE,
        "the latest committed scan and whether the checks on its new albums have finished (spec 018); not a route of the Python app",
    ),
    (
        "GET",
        SCAN_RECORDS_ROUTE,
        "the kept scan records (spec 018); not a route of the Python app",
    ),
    (
        "GET",
        SCAN_RECORD_ALBUMS_ROUTE,
        "one list of a scan record's albums (spec 018); not a route of the Python app",
    ),
    (
        "POST",
        SCAN_RETRY_CHECKS_ROUTE,
        "run again the checks that did not finish on a scan's new albums (spec 018); not a route of the Python app",
    ),
    (
        "GET",
        STORED_RESOLUTION_ROUTE,
        "the resolution already held for an album, without resolving, so opening an album looks nothing up; not a route of the Python app",
    ),
    (
        "GET",
        CHECK_SWEEP_ROUTE,
        "the background check sweep's progress (issue #187: every check runs on its own); not a route of the Python app",
    ),
    (
        "GET",
        MULTI_DISC_PREVIEW_ROUTE,
        "read-only preview of converting a multi-disc set to one folder, re-derived from disk (issue #296; the multi-disc-layout check is not a check of the Python app); not a route of the Python app",
    ),
    (
        "POST",
        MULTI_DISC_CONVERT_ROUTE,
        "convert a multi-disc set, kept in one folder or in one folder per disc, exactly as its preview shows, re-derived from disk, with a record kept under the config dir (issue #296); answers JSON, or an SSE stream of its progress when asked for one; not a route of the Python app",
    ),
    (
        "POST",
        MULTI_DISC_ABANDON_ROUTE,
        "stop treating an unfinished multi-disc conversion as one: its record is closed as abandoned and every file stays where it is (issue #296); not a route of the Python app",
    ),
    (
        "GET",
        UI_PREFS_ROUTE,
        "the light/dark theme and Library tile size, kept on the server because the desktop window's address changes on every launch, so browser storage would forget them; not a route of the Python app",
    ),
    (
        "PUT",
        UI_PREFS_ROUTE,
        "change those preferences; not a route of the Python app",
    ),
    (
        "PUT",
        CLEANUP_MODE_ROUTE,
        "choose the cleanup mode (specs 014 and 020); not a route of the Python app",
    ),
    (
        "GET",
        "/api/research/groups/{group}",
        "read a desktop research group; not a route of the Python app",
    ),
    (
        "GET",
        "/api/research/work",
        "the delegated work in its six listed states with holder, heartbeat, lease and whether anyone is listening; for Activity; not a route of the Python app",
    ),
    (
        "POST",
        "/api/research/{id}/preview/{digest}",
        "preview an immutable result against the current album; not a route of the Python app",
    ),
    (
        "POST",
        "/api/research/{id}/decision",
        "record a desktop research decision; not a route of the Python app",
    ),
    (
        "GET",
        RESEARCH_BATCHES_ROUTE,
        "the research batches bulk Fix all made, with origin, size and counts by state, so Review and Activity show one entry per batch (spec 006); not a route of the Python app",
    ),
    (
        "GET",
        RESEARCH_BATCH_ROUTE,
        "one research batch with its items (spec 006); not a route of the Python app",
    ),
    (
        "POST",
        RESEARCH_BATCH_CANCEL_ROUTE,
        "cancel every waiting or held request of a research batch in one action (spec 006); not a route of the Python app",
    ),
    (
        "POST",
        routes::research::PREVIEW_ROUTE,
        "what researching the unresolved albums of a scope would ask, writing nothing; a read sent as a POST for its body (spec 015); not a route of the Python app",
    ),
    (
        "POST",
        routes::research::CONFIRM_ROUTE,
        "queue the research requests a preview listed, applying nothing (spec 015); not a route of the Python app",
    ),
    (
        "GET",
        routes::research::AFTER_SCAN_ROUTE,
        "whether new albums are researched after a scan, and for which assistants; writes nothing (spec 019); not a route of the Python app",
    ),
    (
        "POST",
        routes::research::AFTER_SCAN_ENABLE_ROUTE,
        "agree to have new albums researched after scans, for the assistants shown (spec 019); not a route of the Python app",
    ),
    (
        "POST",
        routes::research::AFTER_SCAN_DISABLE_ROUTE,
        "stop researching new albums after scans; queued requests stay (spec 019); not a route of the Python app",
    ),
    (
        "POST",
        routes::research::AFTER_SCAN_CANCEL_ROUTE,
        "cancel the requests made after a scan that still wait to be picked up (spec 019); not a route of the Python app",
    ),
    (
        "GET",
        routes::automation::STATUS_ROUTE,
        "where the automation rule stands; writes nothing (spec 020); not a route of the Python app",
    ),
    (
        "GET",
        routes::automation::PREVIEW_ROUTE,
        "what activating the automation rule would cover, without a lookup; writes nothing (spec 020); not a route of the Python app",
    ),
    (
        "POST",
        routes::automation::ACTIVATE_ROUTE,
        "agree to the automation rule as previewed (spec 020); not a route of the Python app",
    ),
    (
        "POST",
        routes::automation::PAUSE_ROUTE,
        "pause the automation rule (spec 020); not a route of the Python app",
    ),
    (
        "POST",
        routes::automation::RESUME_ROUTE,
        "resume a paused automation rule (spec 020); not a route of the Python app",
    ),
    (
        "POST",
        routes::automation::DEACTIVATE_ROUTE,
        "withdraw the consent to the automation rule (spec 020); not a route of the Python app",
    ),
    (
        "GET",
        routes::automation::RUNS_ROUTE,
        "the automation rule's runs, newest first; writes nothing (spec 020); not a route of the Python app",
    ),
    (
        "GET",
        routes::automation::RUN_ROUTE,
        "one run of the automation rule and what it decided; writes nothing (spec 020); not a route of the Python app",
    ),
    (
        "POST",
        routes::automation::RUN_NOW_ROUTE,
        "evaluate a scope the collector names; changes nothing until approved (spec 020); not a route of the Python app",
    ),
    (
        "POST",
        routes::automation::APPROVE_ROUTE,
        "approve an evaluated list (spec 020); not a route of the Python app",
    ),
    (
        "POST",
        routes::automation::CANCEL_ROUTE,
        "end a list the collector asked for (spec 020); not a route of the Python app",
    ),
    (
        "GET",
        routes::cover_rule::STATUS_ROUTE,
        "where the cover rule stands; writes nothing (spec 021); not a route of the Python app",
    ),
    (
        "GET",
        routes::cover_rule::PREVIEW_ROUTE,
        "what activating the cover rule would cover; writes nothing (spec 021); not a route of the Python app",
    ),
    (
        "POST",
        routes::cover_rule::ACTIVATE_ROUTE,
        "agree to the cover rule as previewed (spec 021); not a route of the Python app",
    ),
    (
        "POST",
        routes::cover_rule::PAUSE_ROUTE,
        "pause the cover rule (spec 021); not a route of the Python app",
    ),
    (
        "POST",
        routes::cover_rule::RESUME_ROUTE,
        "resume a paused cover rule (spec 021); not a route of the Python app",
    ),
    (
        "POST",
        routes::cover_rule::DEACTIVATE_ROUTE,
        "withdraw the consent to the cover rule (spec 021); not a route of the Python app",
    ),
    (
        "GET",
        routes::cover_rule::RUNS_ROUTE,
        "the cover rule's lists and runs; writes nothing (spec 021); not a route of the Python app",
    ),
    (
        "GET",
        routes::cover_rule::RUN_ROUTE,
        "one list or run of the cover rule; writes nothing (spec 021); not a route of the Python app",
    ),
    (
        "POST",
        routes::cover_rule::PREPARE_ROUTE,
        "have a list of covers prepared; writes no library file (spec 021); not a route of the Python app",
    ),
    (
        "POST",
        routes::cover_rule::APPROVE_ROUTE,
        "write what a shown list of covers holds (spec 021); not a route of the Python app",
    ),
    (
        "POST",
        routes::cover_rule::CANCEL_ROUTE,
        "end a list of covers that was not approved (spec 021); not a route of the Python app",
    ),
    (
        "POST",
        routes::cover_rule::STOP_ROUTE,
        "stop a cover run before its next album (spec 021); not a route of the Python app",
    ),
    (
        "GET",
        routes::cover_rule::IMAGE_ROUTE,
        "the kept image of a listed album (spec 021); not a route of the Python app",
    ),
    (
        "POST",
        routes::cover_rule::KEEP_ROUTE,
        "keep a partly done album as it is; writes no file (spec 021); not a route of the Python app",
    ),
    (
        "POST",
        routes::cover_rule::RESTORE_ROUTE,
        "put a written album back where nothing changed it since (spec 021); not a route of the Python app",
    ),
    (
        "POST",
        routes::cover_rule::DISCARD_ROUTE,
        "remove the recovery information of a cover run (spec 021); not a route of the Python app",
    ),
    (
        "POST",
        RESEARCH_GROUP_CANCEL_ROUTE,
        "cancel the research behind one job card: its waiting or held requests, leaving those awaiting review (spec 006); not a route of the Python app",
    ),
    (
        "GET",
        REVIEW_ROUTE,
        "what needs the user, one row per album, read in one snapshot for Review, the navigation and the scan sentence (spec 011); not a route of the Python app",
    ),
    (
        "POST",
        routes::album_saves::APPROVE_ROUTE,
        "save what a preview showed, once per request key (spec 014); not a route of the Python app",
    ),
    (
        "GET",
        routes::album_saves::CURRENT_ROUTE,
        "the album's running or unfinished save (spec 014); not a route of the Python app",
    ),
    (
        "GET",
        routes::album_saves::LIST_ROUTE,
        "the saves kept, newest first (spec 014); not a route of the Python app",
    ),
    (
        "GET",
        routes::album_saves::SAVE_ROUTE,
        "one save and what became of each change (spec 014); not a route of the Python app",
    ),
    (
        "POST",
        routes::album_saves::RECONCILE_ROUTE,
        "account for an interrupted save from the files (spec 014); not a route of the Python app",
    ),
    (
        "POST",
        routes::album_saves::DISMISS_ROUTE,
        "mark an ended save as seen (spec 014); not a route of the Python app",
    ),
    (
        "POST",
        routes::batches::PREPARE_ROUTE,
        "prepare a reviewed batch (spec 016); not a route of the Python app",
    ),
    (
        "GET",
        routes::batches::BATCH_ROUTE,
        "one page of a prepared batch (spec 016); not a route of the Python app",
    ),
    (
        "PATCH",
        routes::batches::BATCH_ROUTE,
        "leave changes out of a prepared batch (spec 016); not a route of the Python app",
    ),
    (
        "DELETE",
        routes::batches::BATCH_ROUTE,
        "discard a prepared batch (spec 016); not a route of the Python app",
    ),
    (
        "GET",
        routes::batches::COVER_ROUTE,
        "same-origin image of a batch member's new cover (spec 016); not a route of the Python app",
    ),
    (
        "POST",
        routes::batches::APPROVE_ROUTE,
        "approve a prepared batch and start saving it (spec 016); not a route of the Python app",
    ),
    (
        "POST",
        routes::batches::STOP_ROUTE,
        "start no further album of a batch (spec 016); not a route of the Python app",
    ),
    (
        "POST",
        routes::batches::DISMISS_ROUTE,
        "mark a batch's results seen (spec 016); not a route of the Python app",
    ),
    (
        "GET",
        routes::batches::RUNS_ROUTE,
        "the batches kept, with counts by outcome (spec 016); not a route of the Python app",
    ),
    (
        "GET",
        routes::batches::RUN_ROUTE,
        "what became of each album of a batch (spec 016); not a route of the Python app",
    ),
    (
        "GET",
        routes::editions::HELD_ROUTE,
        "the held editions of an album beside its files (spec 013); not a route of the Python app",
    ),
    (
        "POST",
        routes::editions::LOOK_UP_ROUTE,
        "look up an album's editions, storing no match (spec 013); not a route of the Python app",
    ),
    (
        "POST",
        routes::editions::PREVIEW_ROUTE,
        "what choosing a held edition would change; a read sent as a POST for its body (spec 013); not a route of the Python app",
    ),
    (
        "POST",
        routes::editions::ART_ROUTE,
        "hold the collector's own image for a change preview (spec 013); not a route of the Python app",
    ),
    (
        "GET",
        routes::editions::COVER_ROUTE,
        "same-origin image of a held edition's art or a staged image (spec 013); not a route of the Python app",
    ),
    (
        "GET",
        AGENT_PAIRINGS_ROUTE,
        "the assistants paired with this app, for Settings -> Agents (the agent bridge); not a route of the Python app",
    ),
    (
        "POST",
        AGENT_PAIRINGS_ROUTE,
        "pair an assistant: a name and the permissions it may be given; the secret goes to the OS keyring and is never returned; not a route of the Python app",
    ),
    (
        "DELETE",
        AGENT_PAIRING_ROUTE,
        "revoke a pairing: its tokens stop at once and its keyring entry is deleted; not a route of the Python app",
    ),
    (
        "PUT",
        AGENT_POLICY_ROUTE,
        "set a pairing's Allow / Ask / Refuse decisions per permission; not a route of the Python app",
    ),
    (
        "POST",
        AGENT_RESEARCH_RIGHTS_ROUTE,
        "give a pairing the two rights research needs and no other; only the person at the window can; not a route of the Python app",
    ),
    (
        "GET",
        AGENT_ACTIVITY_ROUTE,
        "the last 100 calls a pairing made (tool and outcome, never argument values); not a route of the Python app",
    ),
    (
        "GET",
        AGENT_APPROVALS_ROUTE,
        "the approval cards assistants asked for, for the Review inbox; not a route of the Python app",
    ),
    (
        "POST",
        AGENT_APPROVE_ROUTE,
        "approve an assistant's request: only the person at the window can; not a route of the Python app",
    ),
    (
        "POST",
        AGENT_DENY_ROUTE,
        "deny an assistant's request; nothing is changed; not a route of the Python app",
    ),
    (
        "GET",
        AGENT_CHANGES_ROUTE,
        "the recent changes assistants applied, each with whether Undo would run now, for Settings -> Assistants; not a route of the Python app",
    ),
    (
        "GET",
        AGENT_DIAGNOSTICS_ROUTE,
        "per pairing, four separate facts with times (paired, bridge reachable, subscription active, last work claimed) and what the host reported; for Settings -> Agents; not a route of the Python app",
    ),
    (
        "GET",
        AGENT_CLAUDE_DESKTOP_ROUTE,
        "what Connect Claude Desktop reports before anything is written: whether Claude Desktop was found, whose musaic entry its configuration file holds, the exact command the extension would run; read-only; for Settings -> Agents; not a route of the Python app",
    ),
    (
        "GET",
        AGENT_READINESS_ROUTE,
        "per added assistant, whether it was ever connected, whether it listens for work and which research rights it lacks, for the Research all dialog; read-only; not a route of the Python app",
    ),
    (
        "GET",
        AGENT_SKILL_ARCHIVE_ROUTE,
        "the Musaic skill as a zip to upload in Claude's skills settings, the same bytes for the same version; not a route of the Python app",
    ),
    (
        "POST",
        AGENT_UNDO_ROUTE,
        "undo an assistant's applied change from its recorded before-image: only the person at the window can, and only while the album still holds what the change left; not a route of the Python app",
    ),
    (
        "POST",
        agent_guard::HELLO,
        "the agent CLI's handshake, part one: this app instance's id and a one-time nonce; has its own guard and never accepts the launch cookie; not a route of the Python app",
    ),
    (
        "POST",
        agent_guard::EXCHANGE,
        "the handshake, part two: a mutual proof of the pairing secret, answered with a 15-minute token; not a route of the Python app",
    ),
    (
        "GET",
        agent_guard::TOOLS,
        "the agent tool catalog (the bytes of docs/agent-tools.json plus its digest); not a route of the Python app",
    ),
    (
        "POST",
        agent_guard::TOOL,
        "call one agent tool; authorization, the work gate and the events are the operation's; not a route of the Python app",
    ),
    (
        "POST",
        agent_guard::TASK_CREATE,
        "create an authenticated assistant task; not a route of the Python app",
    ),
    (
        "POST",
        agent_guard::TASK_GET,
        "get an authenticated assistant task; not a route of the Python app",
    ),
    (
        "POST",
        agent_guard::TASK_UPDATE,
        "update an authenticated assistant task; not a route of the Python app",
    ),
    (
        "POST",
        agent_guard::TASK_CANCEL,
        "cancel an authenticated assistant task; not a route of the Python app",
    ),
    (
        "POST",
        agent_guard::EVENTS_LIST,
        "the delegated-work event types an agent may read; not a route of the Python app",
    ),
    (
        "POST",
        agent_guard::EVENTS_POLL,
        "one poll of the delegated-work event history after a cursor, optionally waiting a bounded time; not a route of the Python app",
    ),
    (
        "POST",
        agent_guard::SESSION_OBSERVE,
        "the agent CLI tells the app what its host negotiated (name, version, profile, extensions); diagnostics only; not a route of the Python app",
    ),
    (
        "GET",
        agent_guard::SESSION,
        "the pairing's own stored host observation and subscription state, for `doctor`; not a route of the Python app",
    ),
];

/// The agent bridge's routes for the webview ([`EXTRA_ROUTES`]).
pub const AGENT_PAIRINGS_ROUTE: &str = "/api/agent/pairings";
pub const AGENT_PAIRING_ROUTE: &str = "/api/agent/pairings/{pairing_id}";
pub const AGENT_POLICY_ROUTE: &str = "/api/agent/pairings/{pairing_id}/policy";
/// `POST /api/agent/pairings/{pairing_id}/research-rights` ([`EXTRA_ROUTES`]).
pub const AGENT_RESEARCH_RIGHTS_ROUTE: &str = "/api/agent/pairings/{pairing_id}/research-rights";
pub const AGENT_ACTIVITY_ROUTE: &str = "/api/agent/pairings/{pairing_id}/activity";
pub const AGENT_APPROVALS_ROUTE: &str = "/api/agent/approvals";
pub const AGENT_APPROVE_ROUTE: &str = "/api/agent/approvals/{approval_id}/approve";
pub const AGENT_DENY_ROUTE: &str = "/api/agent/approvals/{approval_id}/deny";
pub const AGENT_CHANGES_ROUTE: &str = "/api/agent/changes";
pub const AGENT_UNDO_ROUTE: &str = "/api/agent/changes/{change_id}/undo";
pub const AGENT_DIAGNOSTICS_ROUTE: &str = "/api/agent/diagnostics";
pub const AGENT_CLAUDE_DESKTOP_ROUTE: &str = "/api/agent/claude-desktop";
pub const AGENT_SKILL_ARCHIVE_ROUTE: &str = "/api/agent/skill-archive";
/// `GET /api/agent/research-readiness` ([`EXTRA_ROUTES`]).
pub const AGENT_READINESS_ROUTE: &str = "/api/agent/research-readiness";

/// `GET` / `PUT /api/ui-prefs` ([`EXTRA_ROUTES`]).
pub const UI_PREFS_ROUTE: &str = "/api/ui-prefs";

/// `PUT /api/settings/cleanup-mode` ([`EXTRA_ROUTES`]).
pub const CLEANUP_MODE_ROUTE: &str = "/api/settings/cleanup-mode";

/// `GET /api/checks/multi-disc-layout/findings/{finding_id}/conversion-preview`
/// ([`EXTRA_ROUTES`]).
pub const MULTI_DISC_PREVIEW_ROUTE: &str =
    "/api/checks/multi-disc-layout/findings/{finding_id}/conversion-preview";

/// `POST /api/checks/multi-disc-layout/findings/{finding_id}/convert`
/// ([`EXTRA_ROUTES`]).
pub const MULTI_DISC_CONVERT_ROUTE: &str =
    "/api/checks/multi-disc-layout/findings/{finding_id}/convert";

/// `POST /api/checks/multi-disc-layout/findings/{finding_id}/abandon-conversion`
/// ([`EXTRA_ROUTES`]).
pub const MULTI_DISC_ABANDON_ROUTE: &str =
    "/api/checks/multi-disc-layout/findings/{finding_id}/abandon-conversion";

/// `GET /api/research/batches` ([`EXTRA_ROUTES`]).
pub const RESEARCH_BATCHES_ROUTE: &str = "/api/research/batches";

/// `GET /api/research/batches/{batch_id}` ([`EXTRA_ROUTES`]).
pub const RESEARCH_BATCH_ROUTE: &str = "/api/research/batches/{batch_id}";

/// `POST /api/research/batches/{batch_id}/cancel` ([`EXTRA_ROUTES`]).
pub const RESEARCH_BATCH_CANCEL_ROUTE: &str = "/api/research/batches/{batch_id}/cancel";

/// `POST /api/ai/jobs/{job_id}/cancel` ([`EXTRA_ROUTES`]).
pub const RESEARCH_GROUP_CANCEL_ROUTE: &str = "/api/ai/jobs/{job_id}/cancel";

/// `GET /api/review` ([`EXTRA_ROUTES`]).
pub const REVIEW_ROUTE: &str = "/api/review";

/// `GET /api/checks/sweep` ([`EXTRA_ROUTES`]).
pub const CHECK_SWEEP_ROUTE: &str = "/api/checks/sweep";

/// `POST /api/scan/cancel` ([`EXTRA_ROUTES`]).
pub const SCAN_CANCEL_ROUTE: &str = "/api/scan/cancel";

/// `GET /api/scan/summary` ([`EXTRA_ROUTES`]).
pub const SCAN_SUMMARY_ROUTE: &str = "/api/scan/summary";
/// `GET /api/scan/records` ([`EXTRA_ROUTES`]).
pub const SCAN_RECORDS_ROUTE: &str = "/api/scan/records";
/// `GET /api/scan/records/{id}/albums` ([`EXTRA_ROUTES`]).
pub const SCAN_RECORD_ALBUMS_ROUTE: &str = "/api/scan/records/{id}/albums";
/// `POST /api/scan/records/{id}/retry-checks` ([`EXTRA_ROUTES`]).
pub const SCAN_RETRY_CHECKS_ROUTE: &str = "/api/scan/records/{id}/retry-checks";
/// `GET /api/scan/follow` ([`EXTRA_ROUTES`]).
pub const SCAN_FOLLOW_ROUTE: &str = "/api/scan/follow";
/// `POST /api/scan/start` ([`EXTRA_ROUTES`]).
pub const SCAN_START_ROUTE: &str = "/api/scan/start";
pub const STORED_RESOLUTION_ROUTE: &str = "/api/albums/{album_id}/resolution/stored";

/// Registrations that are not routes of their own on the wire: each
/// reproduces how Starlette routes a request the Python app has no route for
/// at that pattern (first full match in registration order, where axum
/// prefers the static segment). (method, axum path, the Python app route that
/// answers it.) Pinned in `tests/inventory.rs`; the behaviour against
/// testdata/golden/api/route_order.json in `tests/starlette_routing.rs`.
/// Reproductions, not deliberate changes.
pub const ROUTING_ALIASES: &[(&str, &str, &str)] = &[
    (
        "DELETE",
        "/api/ai/jobs/stream",
        "DELETE /api/ai/jobs/{job_id}",
    ),
    (
        "POST",
        "/api/ai/jobs/active/{album_id}",
        "GET /api/ai/jobs/active/{album_id}",
    ),
];

/// Python app routes that answer with the Python app's shape but a fixed state,
/// because the subsystem behind them is not built. None left.
pub const PLACEHOLDERS: &[(&str, &str, &str)] = &[];

/// The route a request matched, as a response extension (tests read it; it
/// never reaches the wire).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteTag(pub String);

pub(crate) async fn tag_route(req: Request, next: Next) -> Response {
    let tag = req
        .extensions()
        .get::<MatchedPath>()
        .map(|m| m.as_str().to_string());
    let mut resp = next.run(req).await;
    if let Some(t) = tag {
        resp.extensions_mut().insert(RouteTag(t));
    }
    resp
}

/// Optional layers in front of the routes ([`router_with`]).
#[derive(Clone, Default)]
pub struct RouterOptions {
    /// Require the per-launch cookie on every request (the desktop
    /// app). `None` (the server binary): no token.
    pub launch: Option<std::sync::Arc<LaunchGate>>,
}

/// The application router. Every route, the fallback and the
/// method-not-allowed answers sit behind the Host / Origin check.
/// No launch token: the plain server binary.
pub fn router(state: AppState) -> Router {
    router_with(state, RouterOptions::default())
}

/// Every route of the application, registered through
/// [`route_table::Table`] so the table of (method, path, query parameters)
/// is the router's own (`tests/inventory.rs`).
fn routes() -> (Router<AppState>, Vec<RouteRow>) {
    use route_table::{Table, delete, get, on, post, put};
    let mut t = Table::default()
        .route("/api/health", get(system::health))
        .route(
            "/api/config",
            get(library::get_config).post(library::post_config),
        )
        .route("/api/albums", get(library::list_albums).query(&["refresh"]))
        .route("/api/scan/status", get(library::scan_status))
        .route(
            "/api/library-events/stream",
            get(system::library_events_stream),
        )
        .route(
            "/api/fingerprint-pool/status",
            get(system::fingerprint_pool_status),
        )
        .route(
            "/api/fingerprint-pool/stream",
            get(system::fingerprint_pool_stream),
        )
        .route("/api/scan/rescan", post(library::rescan))
        // Not a Python app route: cancel a running scan ([`EXTRA_ROUTES`]).
        .route(SCAN_CANCEL_ROUTE, post(library::scan_cancel))
        // Not a Python app route: watch a scan, never start one ([`EXTRA_ROUTES`]).
        .route(SCAN_FOLLOW_ROUTE, get(library::scan_follow))
        // Not a Python app route: start a scan without watching it ([`EXTRA_ROUTES`]).
        .route(SCAN_START_ROUTE, post(library::scan_start))
        // Not Python app routes: what each scan found ([`EXTRA_ROUTES`]).
        .route(SCAN_SUMMARY_ROUTE, get(library::scan_summary))
        .route(SCAN_RECORDS_ROUTE, get(library::scan_records))
        .route(
            SCAN_RECORD_ALBUMS_ROUTE,
            get(library::scan_record_albums).query(&["kind"]),
        )
        .route(SCAN_RETRY_CHECKS_ROUTE, post(library::scan_retry_checks))
        .route(
            "/api/albums/{album_id}",
            get(library::get_album).delete(library::delete_album),
        )
        .route(
            "/api/albums/{album_id}/cover",
            get(library::get_cover).query(&["size"]),
        )
        .route("/api/albums/{album_id}/tracks", get(library::get_tracks))
        .route(
            "/api/albums/{album_id}/mb-anchor/clear",
            post(library::clear_mb_anchor),
        )
        .route(
            "/api/albums/{album_id}/resolution",
            get(library::get_resolution).query(&["force", "hint"]),
        )
        // Not a Python app route: read what is held, resolve nothing ([`EXTRA_ROUTES`]).
        .route(STORED_RESOLUTION_ROUTE, get(library::get_stored_resolution))
        .route(
            "/api/settings",
            get(settings::get_settings).patch(settings::patch_settings),
        )
        // Not Python app routes: the UI preferences ([`EXTRA_ROUTES`]).
        .route(
            UI_PREFS_ROUTE,
            get(settings::ui_prefs).put(settings::put_ui_prefs),
        )
        .route(CLEANUP_MODE_ROUTE, put(settings::put_cleanup_mode))
        .route("/api/db/info", get(settings::db_info))
        .route("/api/db/backup", get(settings::db_backup))
        .route(
            "/api/db/restore",
            post(settings::db_restore).no_body_limit(),
        )
        .route(
            "/api/db/snapshots",
            get(settings::list_snapshots).post(settings::create_snapshot),
        )
        .route(
            "/api/db/snapshots/{name}",
            delete(settings::delete_snapshot),
        )
        .route(
            "/api/db/snapshots/{name}/restore",
            post(settings::restore_snapshot),
        )
        .route("/api/checks/stream", get(checks::checks_stream))
        // Not a Python app route: the check sweep's progress ([`EXTRA_ROUTES`]).
        .route(CHECK_SWEEP_ROUTE, get(checks::sweep_status))
        .route(
            "/api/checks/findings",
            get(checks::list_all_findings).query(&[
                "album_id",
                "check_id",
                "include_ignored",
                "include_resolved",
            ]),
        )
        .route("/api/checks", get(checks::list_checks))
        .route("/api/checks/{check_id}", get(checks::get_check))
        .route("/api/checks/{check_id}/run", post(checks::run_check))
        .route(
            "/api/checks/{check_id}/findings/{finding_id}/ignore",
            post(checks::ignore_finding),
        )
        .route(
            "/api/checks/{check_id}/findings/{finding_id}/unignore",
            post(checks::unignore_finding),
        )
        .route(
            "/api/checks/filename-mismatch/findings/{finding_id}/plan-preview",
            get(checks::plan_preview),
        )
        .route(
            "/api/checks/duplicate-tracks/findings/{finding_id}/cluster-preview",
            get(checks::cluster_preview),
        )
        // Not a Python app route: the multi-disc conversion preview ([`EXTRA_ROUTES`]).
        .route(MULTI_DISC_PREVIEW_ROUTE, get(checks::conversion_preview))
        .route(
            "/api/checks/duplicate-tracks/findings/{finding_id}/canonical",
            get(checks::duplicate_canonical),
        )
        .route(
            "/api/albums/{album_id}/analyze/stream",
            post(analyze::analyze_stream),
        )
        // Not Python app routes: approved saves ([`EXTRA_ROUTES`]).
        .route(
            routes::album_saves::APPROVE_ROUTE,
            post(album_saves::approve),
        )
        .route(
            routes::album_saves::CURRENT_ROUTE,
            get(album_saves::current),
        )
        .route(routes::album_saves::LIST_ROUTE, get(album_saves::list))
        .route(routes::album_saves::SAVE_ROUTE, get(album_saves::get))
        .route(
            routes::album_saves::RECONCILE_ROUTE,
            post(album_saves::reconcile),
        )
        .route(
            routes::album_saves::DISMISS_ROUTE,
            post(album_saves::dismiss),
        )
        // Not Python app routes: edition comparison ([`EXTRA_ROUTES`]).
        .route(routes::batches::PREPARE_ROUTE, post(batches::prepare))
        .route(routes::batches::APPROVE_ROUTE, post(batches::approve))
        .route(routes::batches::STOP_ROUTE, post(batches::stop))
        .route(routes::batches::DISMISS_ROUTE, post(batches::dismiss))
        .route(routes::batches::RUNS_ROUTE, get(batches::runs))
        .route(routes::batches::RUN_ROUTE, get(batches::run))
        .route(
            routes::batches::BATCH_ROUTE,
            get(batches::page)
                .patch(batches::select)
                .delete(batches::discard),
        )
        .route(routes::batches::COVER_ROUTE, get(batches::cover))
        .route(routes::editions::HELD_ROUTE, get(editions::held))
        .route(routes::editions::LOOK_UP_ROUTE, post(editions::look_up))
        .route(routes::editions::PREVIEW_ROUTE, post(editions::preview))
        .route(
            routes::editions::ART_ROUTE,
            // Capped in the handler (AppState::cover_body_limit).
            post(editions::stage_cover).no_body_limit(),
        )
        .route(routes::editions::COVER_ROUTE, get(editions::cover))
        .route(
            "/api/albums/{album_id}/tags",
            get(tags::get_album_tags)
                .put(tags::replace_album_tags)
                .post(tags::add_album_tag),
        )
        .route(
            "/api/albums/{album_id}/tags/{tag}",
            delete(tags::remove_album_tag),
        )
        .route(
            "/api/albums/{album_id}/tracks/{filename}/tags",
            post(tags::add_track_tag),
        )
        .route(
            "/api/albums/{album_id}/tracks/{filename}/tags/{tag}",
            delete(tags::remove_track_tag),
        )
        .route("/api/tags", get(tags::list_tags))
        .route("/api/tags/{tag}/tracks", get(tags::tracks_for_tag))
        .route(
            "/api/vocabulary",
            get(tags::list_vocabulary).post(tags::add_vocabulary_entry),
        )
        .route(
            "/api/vocabulary/orphans/{tag}/promote",
            post(tags::promote_orphan_tag),
        )
        .route(
            "/api/vocabulary/{tag}",
            delete(tags::delete_vocabulary_entry)
                .query(&["strip_from_tracks"])
                .patch(tags::patch_vocabulary_entry),
        )
        .route(
            "/api/vocabulary/{tag}/merge",
            post(tags::merge_vocabulary_entry),
        )
        .route(
            "/api/vocabulary/{tag}/rename",
            post(tags::rename_vocabulary_entry),
        )
        .route(
            "/api/checks/{check_id}/findings/{finding_id}/fix",
            post(fixes::fix_finding),
        )
        .route(
            "/api/checks/{check_id}/quick-fix-all",
            post(fixes::quick_fix_all).query(&["research", "confirmed"]),
        )
        .route(
            "/api/checks/filename-mismatch/findings/{finding_id}/apply",
            post(fixes::apply_filename_rename),
        )
        .route(
            "/api/checks/duplicate-tracks/findings/{finding_id}/delete-file",
            post(fixes::delete_duplicate_file),
        )
        .route(
            "/api/checks/inconsistent-artist-sort/findings/{finding_id}/apply-sort",
            post(fixes::apply_cluster_sort),
        )
        // Not a Python app route: the multi-disc conversion ([`EXTRA_ROUTES`]).
        .route(MULTI_DISC_CONVERT_ROUTE, post(fixes::convert_multi_disc))
        .route(
            MULTI_DISC_ABANDON_ROUTE,
            post(fixes::abandon_multi_disc_conversion),
        )
        .route(
            "/api/ai/jobs",
            get(jobs::list_jobs)
                .query(&["status"])
                .post(jobs::enqueue_job)
                .delete(jobs::bulk_delete_jobs)
                .query(&["status"]),
        )
        // Starlette takes the first full match in registration order, so
        // DELETE on the static `stream` path reaches `/api/ai/jobs/{job_id}`
        // (testdata/golden/api/route_order.json).
        .route(
            "/api/ai/jobs/stream",
            get(jobs::jobs_stream).delete(jobs::delete_job_shadowed),
        )
        .route(
            "/api/ai/jobs/active/{album_id}",
            get(jobs::active_job_for_album).post(jobs::post_shadowed_by_active),
        )
        .route(
            "/api/ai/jobs/{job_id}",
            get(jobs::get_job).delete(jobs::delete_job),
        )
        .route("/api/research/work", get(jobs::research_work))
        .route("/api/research/groups/{group}", get(jobs::research_items))
        .route(
            "/api/research/{id}/preview/{digest}",
            post(jobs::research_preview),
        )
        .route("/api/research/{id}/decision", post(jobs::research_decide))
        // Not Python app routes: research batches and the card cancel ([`EXTRA_ROUTES`]).
        .route(RESEARCH_BATCHES_ROUTE, get(jobs::research_batches))
        .route(RESEARCH_BATCH_ROUTE, get(jobs::research_batch))
        .route(
            RESEARCH_BATCH_CANCEL_ROUTE,
            post(jobs::cancel_research_batch),
        )
        .route(routes::research::PREVIEW_ROUTE, post(research::preview))
        .route(routes::research::CONFIRM_ROUTE, post(research::confirm))
        .route(
            routes::research::AFTER_SCAN_ROUTE,
            get(research::after_scan_status),
        )
        .route(
            routes::research::AFTER_SCAN_ENABLE_ROUTE,
            post(research::after_scan_enable),
        )
        .route(
            routes::research::AFTER_SCAN_DISABLE_ROUTE,
            post(research::after_scan_disable),
        )
        .route(
            routes::research::AFTER_SCAN_CANCEL_ROUTE,
            post(research::after_scan_cancel_waiting),
        )
        .route(routes::automation::STATUS_ROUTE, get(automation::status))
        .route(routes::automation::PREVIEW_ROUTE, get(automation::preview))
        .route(
            routes::automation::ACTIVATE_ROUTE,
            post(automation::activate),
        )
        .route(routes::automation::PAUSE_ROUTE, post(automation::pause))
        .route(routes::automation::RESUME_ROUTE, post(automation::resume))
        .route(
            routes::automation::DEACTIVATE_ROUTE,
            post(automation::deactivate),
        )
        .route(routes::automation::RUNS_ROUTE, get(automation::runs))
        .route(routes::automation::RUN_ROUTE, get(automation::run))
        .route(routes::automation::RUN_NOW_ROUTE, post(automation::run_now))
        .route(routes::automation::APPROVE_ROUTE, post(automation::approve))
        .route(routes::automation::CANCEL_ROUTE, post(automation::cancel))
        .route(routes::cover_rule::STATUS_ROUTE, get(cover_rule::status))
        .route(routes::cover_rule::PREVIEW_ROUTE, get(cover_rule::preview))
        .route(
            routes::cover_rule::ACTIVATE_ROUTE,
            post(cover_rule::activate),
        )
        .route(routes::cover_rule::PAUSE_ROUTE, post(cover_rule::pause))
        .route(routes::cover_rule::RESUME_ROUTE, post(cover_rule::resume))
        .route(
            routes::cover_rule::DEACTIVATE_ROUTE,
            post(cover_rule::deactivate),
        )
        .route(routes::cover_rule::RUNS_ROUTE, get(cover_rule::runs))
        .route(routes::cover_rule::RUN_ROUTE, get(cover_rule::run))
        .route(routes::cover_rule::PREPARE_ROUTE, post(cover_rule::prepare))
        .route(routes::cover_rule::APPROVE_ROUTE, post(cover_rule::approve))
        .route(routes::cover_rule::CANCEL_ROUTE, post(cover_rule::cancel))
        .route(routes::cover_rule::STOP_ROUTE, post(cover_rule::stop))
        .route(routes::cover_rule::IMAGE_ROUTE, get(cover_rule::image))
        .route(routes::cover_rule::KEEP_ROUTE, post(cover_rule::keep))
        .route(routes::cover_rule::RESTORE_ROUTE, post(cover_rule::restore))
        .route(
            routes::cover_rule::DISCARD_ROUTE,
            post(cover_rule::discard_recovery),
        )
        .route(
            RESEARCH_GROUP_CANCEL_ROUTE,
            post(jobs::cancel_research_group),
        )
        .route(REVIEW_ROUTE, get(review::review))
        // Not Python app routes: the cover preview proxy ([`EXTRA_ROUTES`]).
        .route(
            preview::COVER_PREVIEW_ROUTE,
            get(preview::job_cover_preview),
        )
        .route(
            preview::ALBUM_COVER_PREVIEW_ROUTE,
            get(preview::album_cover_preview),
        )
        // Not Python app routes: the agent bridge's desktop family ([`EXTRA_ROUTES`]).
        .route(
            AGENT_PAIRINGS_ROUTE,
            get(agent::list_pairings).post(agent::create_pairing),
        )
        .route(AGENT_PAIRING_ROUTE, delete(agent::revoke_pairing))
        .route(AGENT_POLICY_ROUTE, put(agent::set_policy))
        .route(
            AGENT_RESEARCH_RIGHTS_ROUTE,
            post(agent::grant_research_rights),
        )
        .route(AGENT_ACTIVITY_ROUTE, get(agent::pairing_activity))
        .route(
            AGENT_APPROVALS_ROUTE,
            get(agent::list_approvals).query(&["state"]),
        )
        .route(AGENT_APPROVE_ROUTE, post(agent::approve))
        .route(AGENT_DENY_ROUTE, post(agent::deny))
        .route(
            AGENT_CHANGES_ROUTE,
            get(agent::list_changes).query(&["pairing"]),
        )
        .route(AGENT_UNDO_ROUTE, post(agent::undo_change))
        .route(AGENT_DIAGNOSTICS_ROUTE, get(agent::diagnostics))
        .route(
            AGENT_CLAUDE_DESKTOP_ROUTE,
            get(agent::claude_desktop_status),
        )
        .route(AGENT_SKILL_ARCHIVE_ROUTE, get(agent::skill_archive))
        .route(AGENT_READINESS_ROUTE, get(agent::research_readiness))
        .route("/", get(system::spa_root))
        .route("/{*full_path}", get(system::spa_fallback));
    for (method, path, _) in STUBS {
        t = t.route(path, on(method, system::not_implemented));
    }
    t.finish()
}

/// The router's route table: every registered (method, path) with the
/// query parameters its handler reads, in registration order. Built from
/// the same calls that register the handlers (see [`route_table`]).
pub fn route_table() -> Vec<RouteRow> {
    let mut rows = routes().1;
    // The agent family is routed before everything else
    // ([`agent_guard::agent_router`]) and has its own guard.
    rows.extend(agent_guard::ROUTES.iter().map(|(method, path)| RouteRow {
        method,
        path,
        query: &[],
    }));
    rows
}

/// [`router`] with the optional layers. With a launch gate the order,
/// outermost first, is Host / Origin check → launch token → Starlette-style routing
/// → routes (see [`launch`]).
pub fn router_with(state: AppState, opts: RouterOptions) -> Router {
    let (r, _) = routes();
    let frontend = state.0.frontend_dir.is_some();
    let outer_state = state.clone();
    let agent = agent_guard::agent_router(state.clone());
    let inner = r
        .route_layer(middleware::from_fn(tag_route))
        .method_not_allowed_fallback(system::method_not_allowed)
        .fallback(system::unmatched)
        .with_state(state.clone())
        .layer(middleware::from_fn_with_state(
            state,
            host_check::host_origin_guard,
        ));
    // Route on the decoded path, refuse HEAD and set the
    // Python app's `Allow` (starlette_routing).
    let outer = Router::new()
        .fallback(move |req: Request| starlette_routing::dispatch(inner.clone(), frontend, req));
    let main = match opts.launch {
        None => outer,
        Some(gate) => outer
            .layer(middleware::from_fn_with_state(gate, launch::launch_guard))
            .layer(middleware::from_fn_with_state(
                outer_state,
                host_check::host_origin_guard,
            )),
    };
    // The agent route family is answered before the Host / Origin check and the
    // launch gate: it has its own guard and never reads the launch cookie. The
    // checks above stay exactly as they were for every other path.
    Router::new().fallback(move |req: Request| {
        let agent = agent.clone();
        let main = main.clone();
        async move {
            use tower::ServiceExt;
            let r = if req.uri().path().starts_with(agent_guard::PREFIX) {
                agent.oneshot(req).await
            } else {
                main.oneshot(req).await
            };
            match r {
                Ok(resp) => resp,
                Err(never) => match never {},
            }
        }
    })
}
