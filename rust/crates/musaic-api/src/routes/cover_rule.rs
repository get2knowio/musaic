//! The cover rule over `ops().cover_rule()` (spec 021): its consent, its
//! lists and runs, restore and discard. Not routes of the Python app. The
//! reads write nothing and look nothing up. A key the contract does not name
//! is refused (422).

use axum::body::Bytes;
use axum::extract::{Path as UrlPath, State};
use axum::response::IntoResponse;
use musaic_app::ops::cover_rule::Scope;
use serde_json::Value;

use crate::http::{ApiError, ApiResult, blocking, ok_value};
use crate::lax::parse_json_body;
use crate::render::cover_rule as render;
use crate::render::image::image_response;
use crate::routes::research::{object, required_text, text, texts, wrong};
use crate::state::AppState;

/// The routes, as registered.
pub const STATUS_ROUTE: &str = "/api/cover-rule";
pub const PREVIEW_ROUTE: &str = "/api/cover-rule/preview";
pub const ACTIVATE_ROUTE: &str = "/api/cover-rule/activate";
pub const PAUSE_ROUTE: &str = "/api/cover-rule/pause";
pub const RESUME_ROUTE: &str = "/api/cover-rule/resume";
pub const DEACTIVATE_ROUTE: &str = "/api/cover-rule/deactivate";
pub const RUNS_ROUTE: &str = "/api/cover-rule/runs";
pub const RUN_ROUTE: &str = "/api/cover-rule/runs/{id}";
pub const PREPARE_ROUTE: &str = "/api/cover-rule/prepare";
pub const APPROVE_ROUTE: &str = "/api/cover-rule/runs/{id}/approve";
pub const CANCEL_ROUTE: &str = "/api/cover-rule/runs/{id}/cancel";
pub const STOP_ROUTE: &str = "/api/cover-rule/runs/{id}/stop";
pub const IMAGE_ROUTE: &str = "/api/cover-rule/runs/{id}/albums/{album}/image";
pub const KEEP_ROUTE: &str = "/api/cover-rule/runs/{id}/albums/{album}/keep";
pub const RESTORE_ROUTE: &str = "/api/cover-rule/runs/{id}/albums/{album}/restore";
pub const DISCARD_ROUTE: &str = "/api/cover-rule/runs/{id}/discard-recovery";

/// `GET /api/cover-rule`.
pub async fn status(State(st): State<AppState>) -> ApiResult {
    blocking(move || ok_value(render::status(&st.ops().cover_rule().status()?))).await?
}

/// `GET /api/cover-rule/preview`.
pub async fn preview(State(st): State<AppState>) -> ApiResult {
    blocking(move || ok_value(render::preview(&st.ops().cover_rule().preview()?))).await?
}

/// `POST /api/cover-rule/activate`: `{digest}`.
pub async fn activate(State(st): State<AppState>, body: Bytes) -> ApiResult {
    let body = parse_json_body(&body)?;
    let map = object(body.as_ref(), &[], &["digest"])?;
    let digest = required_text(map, &[], "digest")?;
    blocking(move || ok_value(render::status(&st.ops().cover_rule().activate(&digest)?))).await?
}

/// `POST /api/cover-rule/pause`.
pub async fn pause(State(st): State<AppState>) -> ApiResult {
    blocking(move || ok_value(render::status(&st.ops().cover_rule().pause()?))).await?
}

/// `POST /api/cover-rule/resume`.
pub async fn resume(State(st): State<AppState>) -> ApiResult {
    blocking(move || ok_value(render::status(&st.ops().cover_rule().resume()?))).await?
}

/// `POST /api/cover-rule/deactivate`.
pub async fn deactivate(State(st): State<AppState>) -> ApiResult {
    blocking(move || ok_value(render::status(&st.ops().cover_rule().deactivate()?))).await?
}

/// `GET /api/cover-rule/runs`.
pub async fn runs(State(st): State<AppState>) -> ApiResult {
    blocking(move || ok_value(render::runs(&st.ops().cover_rule().runs()?))).await?
}

/// `GET /api/cover-rule/runs/{id}`.
pub async fn run(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> ApiResult {
    blocking(move || ok_value(render::run(&st.ops().cover_rule().run(&id)?))).await?
}

/// Exactly one of `"library"`, `{"scan": id}`, `{"albums": [..]}` under
/// `scope`.
fn scope(body: Option<&Value>) -> Result<Scope, ApiError> {
    let map = object(body, &[], &["scope"])?;
    let value = map.get("scope");
    if value.and_then(Value::as_str) == Some("library") {
        return Ok(Scope::Library);
    }
    let named = object(value, &["scope"], &["scan", "albums"])?;
    let scan = text(named, &["scope"], "scan")?;
    let albums = texts(named, &["scope"], "albums")?;
    match (scan, albums) {
        (Some(id), None) => Ok(Scope::Scan(id)),
        (None, Some(ids)) => Ok(Scope::Albums(ids)),
        _ => Err(wrong(
            "value_error",
            &["scope"],
            "Name \"library\", a scan or a list of albums.",
        )),
    }
}

/// `POST /api/cover-rule/prepare`: `{scope}`.
pub async fn prepare(State(st): State<AppState>, body: Bytes) -> ApiResult {
    let body = parse_json_body(&body)?;
    let scope = scope(body.as_ref())?;
    blocking(move || {
        let ops = st.ops();
        let rule = ops.cover_rule();
        let id = rule.prepare(&scope)?;
        ok_value(render::run(&rule.run(&id)?))
    })
    .await?
}

/// `POST /api/cover-rule/runs/{id}/approve`: `{digest, albums?}`.
pub async fn approve(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    body: Bytes,
) -> ApiResult {
    let body = parse_json_body(&body)?;
    let map = object(body.as_ref(), &[], &["digest", "albums"])?;
    let digest = required_text(map, &[], "digest")?;
    let albums = texts(map, &[], "albums")?;
    blocking(move || {
        let ops = st.ops();
        let summary = ops.cover_rule().approve(&id, &digest, albums.as_deref())?;
        ok_value(render::summary(&summary))
    })
    .await?
}

/// `POST /api/cover-rule/runs/{id}/cancel`.
pub async fn cancel(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> ApiResult {
    blocking(move || ok_value(render::summary(&st.ops().cover_rule().cancel(&id)?))).await?
}

/// `POST /api/cover-rule/runs/{id}/stop`.
pub async fn stop(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> ApiResult {
    blocking(move || ok_value(render::summary(&st.ops().cover_rule().stop(&id)?))).await?
}

/// `GET /api/cover-rule/runs/{id}/albums/{album}/image`.
pub async fn image(
    State(st): State<AppState>,
    UrlPath((id, album)): UrlPath<(String, String)>,
) -> ApiResult {
    blocking(move || Ok(image_response(st.ops().cover_rule().image(&id, &album)?).into_response()))
        .await?
}

/// `POST /api/cover-rule/runs/{id}/albums/{album}/keep`.
pub async fn keep(
    State(st): State<AppState>,
    UrlPath((id, album)): UrlPath<(String, String)>,
) -> ApiResult {
    blocking(move || ok_value(render::summary(&st.ops().cover_rule().keep(&id, &album)?))).await?
}

/// `POST /api/cover-rule/runs/{id}/albums/{album}/restore`.
pub async fn restore(
    State(st): State<AppState>,
    UrlPath((id, album)): UrlPath<(String, String)>,
) -> ApiResult {
    blocking(move || {
        ok_value(render::restored(
            &st.ops().cover_rule().restore(&id, &album)?,
        ))
    })
    .await?
}

/// `POST /api/cover-rule/runs/{id}/discard-recovery`: `{confirm: true}`.
pub async fn discard_recovery(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    body: Bytes,
) -> ApiResult {
    let body = parse_json_body(&body)?;
    let map = object(body.as_ref(), &[], &["confirm"])?;
    let confirm = match map.get("confirm") {
        Some(Value::Bool(b)) => *b,
        None => return Err(wrong("missing", &["confirm"], "Field required")),
        Some(_) => {
            return Err(wrong(
                "bool_type",
                &["confirm"],
                "Input should be a valid boolean",
            ));
        }
    };
    blocking(move || {
        let ops = st.ops();
        let summary = ops.cover_rule().discard_recovery(&id, confirm)?;
        ok_value(render::summary(&summary))
    })
    .await?
}
