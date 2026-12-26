//! The automation rule's consent, its runs and Run now over
//! `ops().automation()` (spec 020). Not routes of the Python app. The reads
//! write nothing and look nothing up. A key the contract does not name is
//! refused (422).

use axum::body::Bytes;
use axum::extract::{Path as UrlPath, State};
use musaic_app::ops::automation::RunScope;
use serde_json::Value;

use crate::http::{ApiResult, blocking, ok_value};
use crate::lax::parse_json_body;
use crate::render::automation as render;
use crate::routes::research::{object, required_text, text, texts, wrong};
use crate::state::AppState;

/// The routes, as registered.
pub const STATUS_ROUTE: &str = "/api/automation";
pub const PREVIEW_ROUTE: &str = "/api/automation/preview";
pub const ACTIVATE_ROUTE: &str = "/api/automation/activate";
pub const PAUSE_ROUTE: &str = "/api/automation/pause";
pub const RESUME_ROUTE: &str = "/api/automation/resume";
pub const DEACTIVATE_ROUTE: &str = "/api/automation/deactivate";
pub const RUNS_ROUTE: &str = "/api/automation/runs";
pub const RUN_ROUTE: &str = "/api/automation/runs/{id}";
pub const RUN_NOW_ROUTE: &str = "/api/automation/run-now";
pub const APPROVE_ROUTE: &str = "/api/automation/runs/{id}/approve";
pub const CANCEL_ROUTE: &str = "/api/automation/runs/{id}/cancel";

/// `GET /api/automation`.
pub async fn status(State(st): State<AppState>) -> ApiResult {
    blocking(move || ok_value(render::status(&st.ops().automation().status()?))).await?
}

/// `GET /api/automation/preview`.
pub async fn preview(State(st): State<AppState>) -> ApiResult {
    blocking(move || ok_value(render::preview(&st.ops().automation().preview()?))).await?
}

/// `POST /api/automation/activate`: `{digest}`.
pub async fn activate(State(st): State<AppState>, body: Bytes) -> ApiResult {
    let body = parse_json_body(&body)?;
    let map = object(body.as_ref(), &[], &["digest"])?;
    let digest = required_text(map, &[], "digest")?;
    blocking(move || ok_value(render::status(&st.ops().automation().activate(&digest)?))).await?
}

/// `POST /api/automation/pause`.
pub async fn pause(State(st): State<AppState>) -> ApiResult {
    blocking(move || ok_value(render::status(&st.ops().automation().pause()?))).await?
}

/// `POST /api/automation/resume`.
pub async fn resume(State(st): State<AppState>) -> ApiResult {
    blocking(move || ok_value(render::status(&st.ops().automation().resume()?))).await?
}

/// `POST /api/automation/deactivate`.
pub async fn deactivate(State(st): State<AppState>) -> ApiResult {
    blocking(move || ok_value(render::status(&st.ops().automation().deactivate()?))).await?
}

/// `GET /api/automation/runs`.
pub async fn runs(State(st): State<AppState>) -> ApiResult {
    blocking(move || ok_value(render::runs(&st.ops().automation().runs()?))).await?
}

/// `GET /api/automation/runs/{id}`.
pub async fn run(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> ApiResult {
    blocking(move || ok_value(render::run(&st.ops().automation().run(&id)?))).await?
}

/// Exactly one of `{"scope": "library"}`, `{"scan": id}`, `{"albums": [..]}`.
fn scope(body: Option<&Value>) -> Result<RunScope, crate::http::ApiError> {
    let map = object(body, &[], &["scope", "scan", "albums"])?;
    let library = text(map, &[], "scope")?;
    let scan = text(map, &[], "scan")?;
    let albums = texts(map, &[], "albums")?;
    match (library.as_deref(), scan, albums) {
        (Some("library"), None, None) => Ok(RunScope::Library),
        (None, Some(id), None) => Ok(RunScope::Scan(id)),
        (None, None, Some(ids)) => Ok(RunScope::Albums(ids)),
        _ => Err(wrong(
            "value_error",
            &["scope"],
            "Name one scope: the library, a scan or albums",
        )),
    }
}

/// `POST /api/automation/run-now`.
pub async fn run_now(State(st): State<AppState>, body: Bytes) -> ApiResult {
    let body = parse_json_body(&body)?;
    let scope = scope(body.as_ref())?;
    blocking(move || {
        let id = st.ops().automation().run_now_prepare(&scope)?;
        ok_value(render::prepared(&id))
    })
    .await?
}

/// `POST /api/automation/runs/{id}/approve`: `{digest}`.
pub async fn approve(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    body: Bytes,
) -> ApiResult {
    let body = parse_json_body(&body)?;
    let map = object(body.as_ref(), &[], &["digest"])?;
    let digest = required_text(map, &[], "digest")?;
    blocking(move || {
        let run = st.ops().automation().run_now_approve(&id, &digest)?;
        ok_value(render::summary(&run))
    })
    .await?
}

/// `POST /api/automation/runs/{id}/cancel`.
pub async fn cancel(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> ApiResult {
    blocking(move || ok_value(render::summary(&st.ops().automation().run_now_cancel(&id)?))).await?
}
