//! Creating `cover.jpg` where a folder has no cover image (spec 021). One that
//! is there, under any name the app reads, is never replaced.

use std::io::{self, Write};
use std::path::Path;

use crate::cover_eligibility::is_cover_file;

#[derive(Debug, thiserror::Error)]
pub enum SidecarError {
    #[error("the folder already has a cover image")]
    Present,
    #[error(transparent)]
    Io(#[from] io::Error),
}

const NAME: &str = "cover.jpg";

fn names(dir: &Path) -> io::Result<Vec<std::ffi::OsString>> {
    std::fs::read_dir(dir)?
        .map(|e| e.map(|e| e.file_name()))
        .collect()
}

/// Create the sidecar in `dir` and return the name the folder lists it by.
pub fn create(dir: &Path, jpeg: &[u8]) -> Result<String, SidecarError> {
    create_with(dir, jpeg, None)
}

/// [`create`], with a test's hook between the look and the rename.
pub fn create_with(
    dir: &Path,
    jpeg: &[u8],
    before_rename: Option<&dyn Fn()>,
) -> Result<String, SidecarError> {
    if names(dir)?
        .iter()
        .any(|n| n.to_str().is_some_and(is_cover_file))
    {
        return Err(SidecarError::Present);
    }
    let tmp = dir.join(format!(".{NAME}.musaic-cover.tmp"));
    let _ = std::fs::remove_file(&tmp);
    let written = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        file.write_all(jpeg)?;
        file.sync_all()?;
        same_file::Handle::from_file(file)
    })();
    let entry = written.and_then(|entry| {
        if let Some(hook) = before_rename {
            hook();
        }
        musaic_fsops::rename::move_in_place(&tmp, &dir.join(NAME))?;
        Ok(entry)
    });
    let entry = match entry {
        Ok(entry) => entry,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            return Err(match e.kind() {
                io::ErrorKind::AlreadyExists => SidecarError::Present,
                _ => e.into(),
            });
        }
    };
    #[cfg(unix)]
    if let Ok(d) = std::fs::File::open(dir) {
        let _ = d.sync_all();
    }
    // It is there: a folder that cannot be listed now must not make the caller
    // forget the file is its own.
    let listed = names(dir)
        .ok()
        .and_then(|names| musaic_scan::listed_spelling(dir, NAME, &names, Some(&entry)));
    Ok(listed
        .and_then(|n| n.into_string().ok())
        .unwrap_or_else(|| NAME.to_string()))
}
