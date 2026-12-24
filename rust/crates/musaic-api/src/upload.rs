//! Reading one file part of a multipart upload with a cap on the whole body.

use axum::extract::Multipart;

use crate::http::ApiError;

/// Why no part was read.
pub(crate) enum PartError {
    /// Not a readable multipart body, or no file under that name.
    Missing,
    /// The body passed the cap.
    TooLarge,
    Failed(ApiError),
}

/// The content type and bytes of the file part `name`. The body is counted as
/// it is read (every part, not only the wanted one) and reading stops past
/// `limit`.
pub(crate) async fn read_part(
    mut mp: Multipart,
    name: &str,
    limit: usize,
) -> Result<(Option<String>, Vec<u8>), PartError> {
    let mut read: usize = 0;
    while let Some(mut field) = mp.next_field().await.map_err(|_| PartError::Missing)? {
        let wanted = field.name() == Some(name) && field.file_name().is_some();
        let content_type = field.content_type().map(str::to_string);
        let mut bytes = Vec::new();
        while let Some(c) = field
            .chunk()
            .await
            .map_err(|e| PartError::Failed(ApiError::internal(e)))?
        {
            read += c.len();
            if read > limit {
                return Err(PartError::TooLarge);
            }
            if wanted {
                bytes.extend_from_slice(&c);
            }
        }
        if wanted {
            return Ok((content_type, bytes));
        }
    }
    Err(PartError::Missing)
}
