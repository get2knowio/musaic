//! The cover rule's consent over `ops().cover_rule()` (spec 021). Not routes
//! of the Python app. The reads write nothing and look nothing up. A key the
//! contract does not name is refused (422).

use axum::body::Bytes;
use axum::extract::State;

use crate::http::{ApiResult, blocking, ok_value};
use crate::lax::parse_json_body;
use crate::render::cover_rule as render;
use crate::routes::research::{object, required_text};
use crate::state::AppState;

/// The routes, as registered.
pub const STATUS_ROUTE: &str = "/api/cover-rule";
pub const PREVIEW_ROUTE: &str = "/api/cover-rule/preview";
pub const ACTIVATE_ROUTE: &str = "/api/cover-rule/activate";
pub const PAUSE_ROUTE: &str = "/api/cover-rule/pause";
pub const RESUME_ROUTE: &str = "/api/cover-rule/resume";
pub const DEACTIVATE_ROUTE: &str = "/api/cover-rule/deactivate";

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
