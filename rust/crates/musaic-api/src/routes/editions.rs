//! Edition comparison over `ops().editions()` (spec 013). Not routes of the
//! Python app. Nothing here writes: a lookup only asks the catalog and holds
//! the answer in memory.

use axum::body::Bytes;
use axum::extract::{FromRequest, Multipart, Path as UrlPath, Request, State};
use axum::http::header;
use musaic_app::ops::editions::{CoverSource, PreviewRequest};
use serde_json::{Value, json};

use crate::http::{ApiError, ApiResult, blocking, ok_value};
use crate::lax::{Fields, err, parse_json_body, unprocessable};
use crate::render::editions as render;
use crate::render::image::image_response;
use crate::state::AppState;
use crate::upload::{PartError, read_part};

/// The routes, as registered.
pub const HELD_ROUTE: &str = "/api/albums/{album_id}/editions";
pub const LOOK_UP_ROUTE: &str = "/api/albums/{album_id}/editions/look-up";
pub const PREVIEW_ROUTE: &str = "/api/albums/{album_id}/editions/preview";
pub const ART_ROUTE: &str = "/api/albums/{album_id}/editions/art";
pub const COVER_ROUTE: &str = "/api/albums/{album_id}/editions/art/{reference}";

pub async fn held(State(st): State<AppState>, UrlPath(album_id): UrlPath<String>) -> ApiResult {
    blocking(move || ok_value(render::held(&st.ops().editions().held(&album_id)?))).await?
}

pub async fn look_up(
    State(st): State<AppState>,
    UrlPath(album_id): UrlPath<String>,
    body: Bytes,
) -> ApiResult {
    let mut f = Fields::required(parse_json_body(&body)?)?;
    let hint = f.opt_str("hint").unwrap_or_default();
    f.finish()?;
    blocking(move || {
        ok_value(render::held(
            &st.ops().editions().look_up(&album_id, &hint)?,
        ))
    })
    .await?
}

/// A list of texts in the body, or `None` when the key is absent or null.
fn texts(map: &Value, field: &str) -> Result<Option<Vec<String>>, ApiError> {
    let wrong = || {
        unprocessable(vec![err(
            "list_type",
            vec![json!("body"), json!(field)],
            "Input should be a valid list of strings",
            Value::Null,
        )])
    };
    match map.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| v.as_str().map(str::to_string).ok_or_else(wrong))
            .collect::<Result<_, _>>()
            .map(Some),
        Some(_) => Err(wrong()),
    }
}

pub async fn preview(
    State(st): State<AppState>,
    UrlPath(album_id): UrlPath<String>,
    body: Bytes,
) -> ApiResult {
    let parsed = parse_json_body(&body)?;
    let map = parsed.clone().unwrap_or(Value::Null);
    let mut f = Fields::required(parsed)?;
    let release_id = f.opt_str("release_id");
    let staged_art = f.opt_str("staged_art");
    f.finish()?;
    let request = PreviewRequest {
        release_id: release_id.ok_or_else(|| missing("release_id"))?,
        unticked: texts(&map, "unticked")?.unwrap_or_default(),
        ticked: texts(&map, "ticked")?.unwrap_or_default(),
        kinds: texts(&map, "kinds")?,
        staged_art,
    };
    blocking(move || {
        ok_value(render::plan(
            &st.ops().editions().preview(&album_id, &request)?,
        ))
    })
    .await?
}

fn missing(field: &str) -> ApiError {
    unprocessable(vec![err(
        "missing",
        vec![json!("body"), json!(field)],
        "Field required",
        Value::Null,
    )])
}

fn too_large(limit: usize) -> ApiError {
    ApiError::new(
        413,
        format!("The image is too large (more than {limit} bytes in the request)"),
    )
}

/// The image of a request: a multipart `cover` file, or `{"url": …}`.
async fn art_source(st: &AppState, request: Request) -> Result<CoverSource, ApiError> {
    let limit = st.cover_body_limit();
    let multipart = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("multipart/"));
    if multipart {
        let mp = Multipart::from_request(request, st)
            .await
            .map_err(|_| missing("cover"))?;
        return match read_part(mp, "cover", limit).await {
            Ok((_, bytes)) => Ok(CoverSource::Bytes(bytes)),
            Err(PartError::Missing) => Err(missing("cover")),
            Err(PartError::TooLarge { .. }) => Err(too_large(limit)),
            Err(PartError::Failed(e)) => Err(e),
        };
    }
    let body = axum::body::to_bytes(request.into_body(), limit)
        .await
        .map_err(|_| too_large(limit))?;
    let mut f = Fields::required(parse_json_body(&body)?)?;
    let url = f.opt_str("url");
    f.finish()?;
    url.map(CoverSource::Url).ok_or_else(|| missing("url"))
}

pub async fn stage_cover(
    State(st): State<AppState>,
    UrlPath(album_id): UrlPath<String>,
    request: Request,
) -> ApiResult {
    let source = art_source(&st, request).await?;
    blocking(move || {
        ok_value(render::staged(
            &st.ops().editions().stage_cover(&album_id, source)?,
        ))
    })
    .await?
}

pub async fn cover(
    State(st): State<AppState>,
    UrlPath((album_id, reference)): UrlPath<(String, String)>,
) -> ApiResult {
    blocking(move || {
        Ok(image_response(
            st.ops().editions().cover(&album_id, &reference)?,
        ))
    })
    .await?
}
