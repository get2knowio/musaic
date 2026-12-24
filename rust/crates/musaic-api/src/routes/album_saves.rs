//! Approving a preview and reading saves over `ops().album_saves()` (spec
//! 014). Not routes of the Python app. The save goes on after the answer, and
//! whether or not the client stays.

use axum::body::Bytes;
use axum::extract::{Path as UrlPath, Query, State};
use musaic_app::ops::album_saves::{Approval, Approve};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::http::{ApiError, ApiResult, blocking, json_value, ok_value};
use crate::lax::{Fields, err, parse_json_body, unprocessable};
use crate::render::album_saves as render;
use crate::routes::editions::{missing, preview_request};
use crate::state::AppState;

/// The routes, as registered.
pub const APPROVE_ROUTE: &str = "/api/albums/{album_id}/saves";
pub const CURRENT_ROUTE: &str = "/api/albums/{album_id}/saves/current";
pub const LIST_ROUTE: &str = "/api/album-saves";
pub const SAVE_ROUTE: &str = "/api/album-saves/{save_id}";
pub const RECONCILE_ROUTE: &str = "/api/album-saves/{save_id}/reconcile";
pub const DISMISS_ROUTE: &str = "/api/album-saves/{save_id}/dismiss";

fn approval(map: &Value) -> Result<Approval, ApiError> {
    let value = map.get("approval").ok_or_else(|| missing("approval"))?;
    let part = |name: &str| {
        value
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| {
                unprocessable(vec![err(
                    "string_type",
                    vec![json!("body"), json!("approval"), json!(name)],
                    "Input should be a valid string",
                    Value::Null,
                )])
            })
    };
    Ok(Approval {
        library: part("library")?,
        files: part("files")?,
        settings: part("settings")?,
        evidence: part("evidence")?,
        selection: part("selection")?,
    })
}

pub async fn approve(
    State(st): State<AppState>,
    UrlPath(album_id): UrlPath<String>,
    body: Bytes,
) -> ApiResult {
    let parsed = parse_json_body(&body)?;
    let map = parsed.clone().unwrap_or(Value::Null);
    let mut f = Fields::required(parsed)?;
    let request_key = f.opt_str("request_key");
    f.finish()?;
    let request = Approve {
        request_key: request_key.ok_or_else(|| missing("request_key"))?,
        preview: preview_request(&map)?,
        approval: approval(&map)?,
    };
    blocking(move || {
        let done = st.ops().album_saves().approve(&album_id, &request)?;
        let code = if done.repeated { 200 } else { 202 };
        Ok::<_, ApiError>(json_value(code, &render::save(&done.save)))
    })
    .await?
}

pub async fn current(State(st): State<AppState>, UrlPath(album_id): UrlPath<String>) -> ApiResult {
    blocking(move || {
        let save = st.ops().album_saves().current(&album_id)?;
        ok_value(render::current(save.as_ref()))
    })
    .await?
}

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    album: Option<String>,
    batch: Option<String>,
}

pub async fn list(State(st): State<AppState>, Query(q): Query<ListQuery>) -> ApiResult {
    blocking(move || {
        ok_value(render::list(
            &st.ops()
                .album_saves()
                .list(q.album.as_deref(), q.batch.as_deref())?,
        ))
    })
    .await?
}

pub async fn get(State(st): State<AppState>, UrlPath(save_id): UrlPath<String>) -> ApiResult {
    blocking(move || ok_value(render::save(&st.ops().album_saves().get(&save_id)?))).await?
}

pub async fn reconcile(State(st): State<AppState>, UrlPath(save_id): UrlPath<String>) -> ApiResult {
    blocking(move || ok_value(render::save(&st.ops().album_saves().reconcile(&save_id)?))).await?
}

pub async fn dismiss(State(st): State<AppState>, UrlPath(save_id): UrlPath<String>) -> ApiResult {
    blocking(move || ok_value(render::save(&st.ops().album_saves().dismiss(&save_id)?))).await?
}
