//! The automation rule's consent over `ops().automation()` (spec 020). Not
//! routes of the Python app. The two reads write nothing and look nothing up.
//! A key the contract does not name is refused (422).

use axum::body::Bytes;
use axum::extract::State;

use crate::http::{ApiResult, blocking, ok_value};
use crate::lax::parse_json_body;
use crate::render::automation as render;
use crate::routes::research::{object, required_text};
use crate::state::AppState;

/// The routes, as registered.
pub const STATUS_ROUTE: &str = "/api/automation";
pub const PREVIEW_ROUTE: &str = "/api/automation/preview";
pub const ACTIVATE_ROUTE: &str = "/api/automation/activate";
pub const PAUSE_ROUTE: &str = "/api/automation/pause";
pub const RESUME_ROUTE: &str = "/api/automation/resume";
pub const DEACTIVATE_ROUTE: &str = "/api/automation/deactivate";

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
