//! An image proxied to the UI: it can only ever be an image (no-store, nosniff,
//! a sandboxing CSP).

use axum::body::Body;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use musaic_app::ops::apply::CoverPreview;

use crate::routes::preview::{PREVIEW_CACHE_CONTROL, PREVIEW_CSP};

pub(crate) fn image_response(p: CoverPreview) -> Response {
    let mut r = Response::new(Body::from(p.bytes));
    *r.status_mut() = StatusCode::OK;
    let h = r.headers_mut();
    if let Ok(ct) = HeaderValue::from_str(&p.mime) {
        h.insert(header::CONTENT_TYPE, ct);
    }
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(PREVIEW_CACHE_CONTROL),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(PREVIEW_CSP),
    );
    r
}
