//! Rendering the operations surface as HTTP: the one place an [`OpError`]
//! becomes a status (`contracts/errors.md`, rule 1: the status is a function of
//! the variant).

pub mod album_saves;
pub mod analyze;
pub mod apply;
pub mod automation;
pub mod batches;
pub mod checks;
pub mod cover_rule;
pub mod editions;
pub mod fixes;
pub(crate) mod image;
pub mod jobs;
pub mod library;
pub mod research;
pub mod review;
pub mod settings;
pub mod system;
pub mod tags;

use musaic_services::OpError;
use musaic_services::error::Details;
use serde_json::{Map, Value, json};

use crate::http::ApiError;

/// The status of each variant. A variant that needed two would be split.
pub(crate) fn status(e: &OpError) -> u16 {
    match e {
        OpError::InvalidInput { .. } => 422,
        OpError::Rejected { .. } => 400,
        OpError::Refused { .. } => 403,
        OpError::NotFound { .. } => 404,
        OpError::Busy { .. } | OpError::NoLibrary { .. } | OpError::Conflict { .. } => 409,
        OpError::Gone { .. } => 410,
        OpError::TooLarge { .. } => 413,
        OpError::Upstream { .. } => 502,
        OpError::Unavailable { .. } => 503,
        OpError::Internal { .. } | OpError::Failed { .. } => 500,
    }
}

/// `{"detail": message}` with the variant's status; `Internal` goes through
/// [`ApiError::internal`], which logs the cause and sends the plain-text 500.
/// `Failed` keeps the cause in `detail` (a 500 with a body). A refusal's typed
/// `details` are rendered into body keys by the slice that
/// converts a route carrying them.
impl From<OpError> for ApiError {
    fn from(e: OpError) -> Self {
        if let OpError::Internal { message } = &e {
            return ApiError::internal(message);
        }
        let mut out = ApiError::new(status(&e), e.message());
        out.extra = e.details().map(refusal_keys).unwrap_or_default();
        match e {
            OpError::Refused { code, .. } => out.code = Some(code),
            OpError::Gone {
                code: Some(code), ..
            } => out.code = Some(code.into()),
            _ => {}
        }
        out
    }
}

/// The body keys of an album save's refusals (`contracts/album-saves.md`);
/// the other details are rendered by the routes that carry them.
fn refusal_keys(details: &Details) -> Map<String, Value> {
    let body = match details {
        Details::LookupNeeded => json!({"reason": "lookup_needed"}),
        Details::AlbumMissing => json!({"reason": "album_missing"}),
        Details::Stale { changed } => json!({"reason": "stale", "changed": changed}),
        Details::KeyReused => json!({"reason": "key_reused"}),
        Details::AlbumBusy { unfinished: None } => {
            json!({"reason": "album_busy", "busy": "writer"})
        }
        Details::AlbumBusy {
            unfinished: Some(save),
        } => json!({"reason": "album_busy", "busy": "unfinished_save", "save_id": save}),
        Details::OtherLibrary => json!({"reason": "other_library"}),
        Details::LibraryChanged => json!({"reason": "library_changed"}),
        Details::AssistantsChanged => json!({"reason": "assistants_changed"}),
        Details::NoAssistant => json!({"reason": "no_assistant"}),
        Details::Incomplete { why } => json!({"reason": "incomplete", "why": why}),
        Details::TotalsChanged => json!({"reason": "totals_changed"}),
        Details::BatchBusy => json!({"reason": "batch_busy"}),
        Details::ScanRunning => json!({"reason": "scan_running"}),
        Details::SharedFolder => json!({"reason": "shared_folder"}),
        Details::Automation { reason } | Details::CoverRule { reason } => {
            json!({ "reason": reason })
        }
        Details::Refusal(_) | Details::ExistingJob { .. } | Details::OpenFindings { .. } => {
            json!({})
        }
    };
    match body {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use musaic_services::Subject;

    #[test]
    fn statuses_follow_the_variant() {
        let nf = OpError::NotFound {
            details: None,
            what: Subject::Job,
            id: "j".into(),
            message: "Job not found".into(),
        };
        let a = ApiError::from(nf);
        assert_eq!(a.status, 404);
        assert_eq!(a.detail, serde_json::json!("Job not found"));
        let a = ApiError::from(OpError::internal("boom"));
        assert_eq!(a.status, 500);
        assert!(a.detail.is_null());
        // The album lookup keeps its cause in the body.
        let a = ApiError::from(OpError::failed("disk I/O error"));
        assert_eq!(a.status, 500);
        assert_eq!(a.detail, serde_json::json!("disk I/O error"));
    }
}
