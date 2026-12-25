//! A reviewed batch over `ops().batches()` (spec 016). Not routes of the
//! Python app.

use axum::body::Bytes;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use musaic_app::ops::batches::{ApproveBatch, BatchSelect, PageQuery, PrepareBatch};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::http::{ApiError, ApiResult, blocking, json_value, ok_value};
use crate::lax::{Fields, err, parse_json_body, unprocessable};
use crate::render::batches as render;
use crate::render::image::image_response;
use crate::routes::editions::missing;
use crate::state::AppState;

/// The routes, as registered.
pub const PREPARE_ROUTE: &str = "/api/review/batches";
pub const BATCH_ROUTE: &str = "/api/review/batches/{batch_id}";
pub const COVER_ROUTE: &str = "/api/review/batches/{batch_id}/covers/{album_id}";
pub const APPROVE_ROUTE: &str = "/api/review/batches/{batch_id}/approve";
pub const RUNS_ROUTE: &str = "/api/album-batches";
pub const RUN_ROUTE: &str = "/api/album-batches/{batch_id}";
pub const STOP_ROUTE: &str = "/api/album-batches/{batch_id}/stop";
pub const DISMISS_ROUTE: &str = "/api/album-batches/{batch_id}/dismiss";

/// `scan` names a scan or is absent: an empty one never widens what is asked.
pub(crate) fn refuse_empty_scan(scan: Option<&str>) -> Result<(), ApiError> {
    if scan == Some("") {
        return Err(ApiError::new(400, "scan must name a scan"));
    }
    Ok(())
}

pub async fn prepare(State(st): State<AppState>, body: Bytes) -> ApiResult {
    let mut f = Fields::required(parse_json_body(&body)?)?;
    let scope = f.opt_str("scope");
    let filter = f.opt_str("filter");
    let album_ids = f.opt_str_list("album_ids");
    let skipped = f.opt_str_list("skipped");
    let scan = f.opt_str("scan");
    f.finish()?;
    refuse_empty_scan(scan.as_deref())?;
    let request = PrepareBatch {
        scope: scope.ok_or_else(|| missing("scope"))?,
        filter,
        album_ids: album_ids.unwrap_or_default(),
        skipped: skipped.unwrap_or_default(),
        scan,
    };
    blocking(move || {
        let page = st.ops().batches().prepare(&request)?;
        Ok::<_, ApiError>(json_value(201, &render::page(&page)))
    })
    .await?
}

#[derive(Debug, Deserialize)]
pub struct PageParams {
    offset: Option<String>,
    limit: Option<String>,
    sort: Option<String>,
}

fn number(name: &str, text: Option<&str>) -> Result<Option<usize>, ApiError> {
    text.map(|t| {
        t.parse().map_err(|_| {
            unprocessable(vec![err(
                "int_parsing",
                vec![json!("query"), json!(name)],
                "Input should be a valid integer",
                Value::String(t.into()),
            )])
        })
    })
    .transpose()
}

pub async fn page(
    State(st): State<AppState>,
    UrlPath(batch_id): UrlPath<String>,
    Query(q): Query<PageParams>,
) -> ApiResult {
    let query = PageQuery {
        offset: number("offset", q.offset.as_deref())?.unwrap_or(0),
        limit: number("limit", q.limit.as_deref())?,
        sort: q.sort,
    };
    blocking(move || ok_value(render::page(&st.ops().batches().page(&batch_id, &query)?))).await?
}

pub async fn select(
    State(st): State<AppState>,
    UrlPath(batch_id): UrlPath<String>,
    body: Bytes,
) -> ApiResult {
    let mut f = Fields::required(parse_json_body(&body)?)?;
    let exclude = f.opt_str_list("exclude");
    let include = f.opt_str_list("include");
    f.finish()?;
    let request = BatchSelect {
        exclude: exclude.unwrap_or_default(),
        include: include.unwrap_or_default(),
    };
    blocking(move || {
        ok_value(render::totals(
            &st.ops().batches().select(&batch_id, &request)?,
        ))
    })
    .await?
}

pub async fn discard(State(st): State<AppState>, UrlPath(batch_id): UrlPath<String>) -> ApiResult {
    blocking(move || {
        st.ops().batches().discard(&batch_id)?;
        Ok::<_, ApiError>(StatusCode::NO_CONTENT.into_response())
    })
    .await?
}

pub async fn cover(
    State(st): State<AppState>,
    UrlPath((batch_id, album_id)): UrlPath<(String, String)>,
) -> ApiResult {
    blocking(move || {
        let image = st.ops().batches().cover(&batch_id, &album_id)?;
        Ok::<_, ApiError>(image_response(musaic_app::ops::apply::CoverPreview {
            bytes: image.bytes.to_vec(),
            mime: image.mime,
        }))
    })
    .await?
}

pub async fn approve(
    State(st): State<AppState>,
    UrlPath(batch_id): UrlPath<String>,
    body: Bytes,
) -> ApiResult {
    let mut f = Fields::required(parse_json_body(&body)?)?;
    let request_key = f.opt_str("request_key");
    let totals_digest = f.opt_str("totals_digest");
    f.finish()?;
    let request = ApproveBatch {
        request_key: request_key.ok_or_else(|| missing("request_key"))?,
        totals_digest: totals_digest.ok_or_else(|| missing("totals_digest"))?,
    };
    blocking(move || {
        let done = st.ops().batches().approve(&batch_id, &request)?;
        let code = if done.repeated { 200 } else { 202 };
        Ok::<_, ApiError>(json_value(code, &render::accepted(&done.batch_id)))
    })
    .await?
}

pub async fn runs(State(st): State<AppState>) -> ApiResult {
    blocking(move || ok_value(render::runs(&st.ops().batches().list()?))).await?
}

pub async fn run(State(st): State<AppState>, UrlPath(batch_id): UrlPath<String>) -> ApiResult {
    blocking(move || ok_value(render::run(&st.ops().batches().get(&batch_id)?))).await?
}

pub async fn stop(State(st): State<AppState>, UrlPath(batch_id): UrlPath<String>) -> ApiResult {
    blocking(move || {
        st.ops().batches().stop(&batch_id)?;
        Ok::<_, ApiError>(json_value(202, &render::accepted(&batch_id)))
    })
    .await?
}

pub async fn dismiss(State(st): State<AppState>, UrlPath(batch_id): UrlPath<String>) -> ApiResult {
    blocking(move || ok_value(render::run(&st.ops().batches().dismiss(&batch_id)?))).await?
}
