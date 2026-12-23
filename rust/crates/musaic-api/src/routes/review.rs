//! `GET /api/review` over `ops().review()`. Not a route of the Python app.

use axum::extract::State;

use crate::http::{ApiResult, blocking, ok_value};
use crate::render::review as render;
use crate::state::AppState;

pub async fn review(State(st): State<AppState>) -> ApiResult {
    blocking(move || {
        let snapshot = st.ops().review().snapshot()?;
        ok_value(render::snapshot(&snapshot))
    })
    .await?
}
