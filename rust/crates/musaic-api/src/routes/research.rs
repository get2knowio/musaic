//! Researching unresolved albums over `ops().research()` (spec 015). Not
//! routes of the Python app. A preview writes nothing; a confirmation queues
//! research requests and streams how far it got. Neither applies anything.
//! The `after-scan` routes (spec 019) read, give and withdraw the consent to
//! have new albums researched after a scan.
//!
//! A key the contract does not name is refused (422), so a misspelt one never
//! widens what is asked.

use axum::body::Bytes;
use axum::extract::State;
use musaic_app::ops::Listening;
use musaic_app::ops::OpError;
use musaic_app::ops::research::{ConfirmRequest, PreviewRequest, Scope};
use musaic_app::ops::review::{Filter, FilterKind};
use serde_json::{Map, Value, json};
use tokio::sync::oneshot;

use crate::http::{ApiError, ApiResult, blocking, ok_value};
use crate::lax::{err, parse_json_body, unprocessable};
use crate::render::research as render;
use crate::routes::batches::refuse_empty_scan;
use crate::sse;
use crate::state::AppState;

/// The routes, as registered.
pub const PREVIEW_ROUTE: &str = "/api/research/preview";
pub const CONFIRM_ROUTE: &str = "/api/research/confirm";
pub const AFTER_SCAN_ROUTE: &str = "/api/research/after-scan";
pub const AFTER_SCAN_ENABLE_ROUTE: &str = "/api/research/after-scan/enable";
pub const AFTER_SCAN_DISABLE_ROUTE: &str = "/api/research/after-scan/disable";
pub const AFTER_SCAN_CANCEL_ROUTE: &str = "/api/research/after-scan/cancel-waiting";

pub(crate) fn wrong(ty: &str, loc: &[&str], message: &str) -> ApiError {
    let loc = std::iter::once("body")
        .chain(loc.iter().copied())
        .map(|s| json!(s))
        .collect();
    unprocessable(vec![err(ty, loc, message, Value::Null)])
}

/// The object at `loc`, holding no key but `keys`.
pub(crate) fn object<'a>(
    value: Option<&'a Value>,
    loc: &[&str],
    keys: &[&str],
) -> Result<&'a Map<String, Value>, ApiError> {
    let Some(Value::Object(map)) = value else {
        return Err(wrong(
            "model_attributes_type",
            loc,
            "Input should be an object",
        ));
    };
    match map.keys().find(|k| !keys.contains(&k.as_str())) {
        None => Ok(map),
        Some(k) => {
            let mut loc = loc.to_vec();
            loc.push(k);
            Err(wrong(
                "extra_forbidden",
                &loc,
                "Extra inputs are not permitted",
            ))
        }
    }
}

pub(crate) fn text(
    map: &Map<String, Value>,
    loc: &[&str],
    key: &str,
) -> Result<Option<String>, ApiError> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => {
            let mut loc = loc.to_vec();
            loc.push(key);
            Err(wrong("string_type", &loc, "Input should be a valid string"))
        }
    }
}

pub(crate) fn required_text(
    map: &Map<String, Value>,
    loc: &[&str],
    key: &str,
) -> Result<String, ApiError> {
    text(map, loc, key)?.ok_or_else(|| {
        let mut loc = loc.to_vec();
        loc.push(key);
        wrong("missing", &loc, "Field required")
    })
}

pub(crate) fn texts(
    map: &Map<String, Value>,
    loc: &[&str],
    key: &str,
) -> Result<Option<Vec<String>>, ApiError> {
    let refuse = || {
        let mut loc = loc.to_vec();
        loc.push(key);
        wrong("list_type", &loc, "Input should be a valid list of strings")
    };
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| v.as_str().map(str::to_string).ok_or_else(refuse))
            .collect::<Result<_, _>>()
            .map(Some),
        Some(_) => Err(refuse()),
    }
}

fn count(map: &Map<String, Value>, key: &str) -> Result<Option<usize>, ApiError> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(|n| Some(usize::try_from(n).unwrap_or(usize::MAX)))
            .ok_or_else(|| {
                wrong(
                    "int_type",
                    &[key],
                    "Input should be a whole number, 0 or more",
                )
            }),
    }
}

fn filter(value: Option<&Value>) -> Result<Filter, ApiError> {
    let loc = ["scope", "filter"];
    let map = object(value, &loc, &["kind", "check", "album"])?;
    let kind = match required_text(map, &loc, "kind")?.as_str() {
        "all" => FilterKind::All,
        "check" => FilterKind::Check,
        "suggestions" => FilterKind::Suggestions,
        "failed" => FilterKind::Failed,
        _ => {
            return Err(wrong(
                "literal_error",
                &["scope", "filter", "kind"],
                "Input should be 'all', 'check', 'suggestions' or 'failed'",
            ));
        }
    };
    let check = text(map, &loc, "check")?;
    if kind == FilterKind::Check && check.is_none() {
        return Err(wrong(
            "missing",
            &["scope", "filter", "check"],
            "Field required",
        ));
    }
    Ok(Filter {
        kind,
        check,
        album: text(map, &loc, "album")?,
    })
}

/// The scope, and the scan that limits it (`matching` and `selected` only).
fn scope(value: Option<&Value>) -> Result<(Scope, Option<String>), ApiError> {
    let loc = ["scope"];
    let any = object(
        value,
        &loc,
        &["kind", "filter", "album_ids", "album_id", "scan"],
    )?;
    let scan = text(any, &loc, "scan")?;
    refuse_empty_scan(scan.as_deref())?;
    // Each kind takes its own key and no other.
    let scope = match required_text(any, &loc, "kind")?.as_str() {
        "all" => {
            object(value, &loc, &["kind"])?;
            Scope::All
        }
        "matching" => {
            let map = object(value, &loc, &["kind", "filter", "scan"])?;
            Scope::Matching(filter(map.get("filter"))?)
        }
        "selected" => {
            let map = object(value, &loc, &["kind", "album_ids", "scan"])?;
            Scope::Selected(
                texts(map, &loc, "album_ids")?
                    .ok_or_else(|| wrong("missing", &["scope", "album_ids"], "Field required"))?,
            )
        }
        "album" => {
            let map = object(value, &loc, &["kind", "album_id"])?;
            Scope::Album(required_text(map, &loc, "album_id")?)
        }
        _ => {
            return Err(wrong(
                "literal_error",
                &["scope", "kind"],
                "Input should be 'all', 'matching', 'selected' or 'album'",
            ));
        }
    };
    Ok((scope, scan))
}

/// `POST /api/research/preview`: `{scope, offset?, limit?, compare_with?, rows_of?}`,
/// a matching or selected scope with `scan?`.
pub async fn preview(State(st): State<AppState>, body: Bytes) -> ApiResult {
    let body = parse_json_body(&body)?;
    let map = object(
        body.as_ref(),
        &[],
        &["scope", "offset", "limit", "compare_with", "rows_of"],
    )?;
    let (scope, scan) = scope(map.get("scope"))?;
    let request = PreviewRequest {
        scope,
        offset: count(map, "offset")?.unwrap_or(0),
        limit: count(map, "limit")?,
        compare_with: text(map, &[], "compare_with")?,
        rows_of: texts(map, &[], "rows_of")?.unwrap_or_default(),
        scan,
    };
    blocking(move || ok_value(render::preview(&st.ops().research().preview(&request)?))).await?
}

/// `POST /api/research/confirm`: `{preview_id, removed?, hint?}`, answered as a
/// stream of `start`, `progress` and `done`. A refusal is a status, sent before
/// any event.
pub async fn confirm(State(st): State<AppState>, body: Bytes) -> ApiResult {
    let body = parse_json_body(&body)?;
    let map = object(body.as_ref(), &[], &["preview_id", "removed", "hint"])?;
    let request = ConfirmRequest {
        preview_id: required_text(map, &[], "preview_id")?,
        removed: texts(map, &[], "removed")?.unwrap_or_default(),
        hint: text(map, &[], "hint")?,
    };
    let (tx, resp) = sse::channel(&st, 1);
    // Answers once: `Ok` when the first event is out, `Err` with the refusal
    // when the operation ended before any.
    let (ready_tx, ready_rx) = oneshot::channel::<Result<(), OpError>>();
    let ctx = musaic_events::context::current();
    tokio::task::spawn_blocking(move || {
        musaic_events::context::run_in(ctx, || {
            let mut ready = Some(ready_tx);
            let result = st.ops().research().confirm(&request, &mut |event| {
                if let Some(r) = ready.take() {
                    let _ = r.send(Ok(()));
                }
                if tx.send_blocking(render::confirm_frame(&event)) {
                    Listening::Yes
                } else {
                    Listening::Gone
                }
            });
            // A failure after the first event ends the stream without `done`.
            match (ready.take(), result) {
                (Some(r), Err(e)) => {
                    let _ = r.send(Err(e));
                }
                (Some(r), Ok(_)) => {
                    let _ = r.send(Ok(()));
                }
                (None, _) => {}
            }
        })
    });
    match ready_rx.await {
        Ok(Ok(())) => Ok(resp),
        Ok(Err(refused)) => Err(refused.into()),
        Err(_) => Err(ApiError::internal(
            "the confirmation ended without an answer",
        )),
    }
}

/// `GET /api/research/after-scan`.
pub async fn after_scan_status(State(st): State<AppState>) -> ApiResult {
    blocking(move || {
        let status = st.ops().research().after_scan_status()?;
        ok_value(render::after_scan(&status))
    })
    .await?
}

/// `POST /api/research/after-scan/enable`: `{assistantsFingerprint}`.
pub async fn after_scan_enable(State(st): State<AppState>, body: Bytes) -> ApiResult {
    let body = parse_json_body(&body)?;
    let map = object(body.as_ref(), &[], &["assistantsFingerprint"])?;
    let fingerprint = required_text(map, &[], "assistantsFingerprint")?;
    blocking(move || {
        let status = st.ops().research().after_scan_enable(&fingerprint)?;
        ok_value(render::after_scan(&status))
    })
    .await?
}

/// `POST /api/research/after-scan/disable`.
pub async fn after_scan_disable(State(st): State<AppState>) -> ApiResult {
    blocking(move || {
        let status = st.ops().research().after_scan_disable()?;
        ok_value(render::after_scan(&status))
    })
    .await?
}

/// `POST /api/research/after-scan/cancel-waiting`: `{scanId?}`; no body is
/// every scan's.
pub async fn after_scan_cancel_waiting(State(st): State<AppState>, body: Bytes) -> ApiResult {
    let scan_id = if body.is_empty() {
        None
    } else {
        let body = parse_json_body(&body)?;
        let map = object(body.as_ref(), &[], &["scanId"])?;
        match map.get("scanId") {
            None | Some(Value::Null) => None,
            Some(_) => Some(required_text(map, &[], "scanId")?),
        }
    };
    blocking(move || {
        let cancelled = st
            .ops()
            .research()
            .after_scan_cancel_waiting(scan_id.as_deref())?;
        ok_value(json!({"cancelled": cancelled}))
    })
    .await?
}
