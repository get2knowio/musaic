//! The verified front images of the cover rule (spec 021), kept under
//! `<config dir>/cover-images/<sha256>.jpg`: fetched for one exact release,
//! converted strictly, written whole and read back. The source is asked when a
//! list is prepared and not again at the album's turn: what is written is the
//! kept bytes, checked against the digest the list showed.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};

use musaic_net::CoverError;
use musaic_tags::cover::{fits_picture_block, to_jpeg_strict, verify_image};
use sha2::{Digest, Sha256};

use crate::album_save::FullCovers;
use crate::album_save_record::write_atomic;
use crate::automation_rule::hex;

pub const DIR: &str = "cover-images";
const JPEG_QUALITY: u8 = 95;

/// Why there is no verified image.
#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    /// The archive has no front image for the release.
    #[error("the release has no front image")]
    Unavailable,
    /// What it sent is no picture that can be converted and embedded.
    #[error("the image cannot be used")]
    Invalid,
    /// The kept file is missing or is not the bytes its name says.
    #[error("the kept image changed")]
    Changed,
    /// Offline, or the request failed: not an answer about the release.
    #[error("no answer")]
    NoAnswer,
    #[error(transparent)]
    Io(#[from] io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptImage {
    pub sha256: String,
    /// Of the converted JPEG.
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
}

fn digest(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

#[derive(Debug, Clone)]
pub struct ImageStore {
    dir: PathBuf,
}

impl ImageStore {
    pub fn new(config_dir: &Path) -> ImageStore {
        ImageStore {
            dir: config_dir.join(DIR),
        }
    }

    /// The file of a digest; `None` for anything that is not one, so that a
    /// stored value is never joined into another path.
    fn path(&self, sha256: &str) -> Option<PathBuf> {
        (sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| self.dir.join(format!("{sha256}.jpg")))
    }

    /// Ask for the full-size front of `release_id` (never the release
    /// group's), convert it and keep it. The caller passes only an id shaped
    /// like an MBID.
    pub fn fetch(
        &self,
        covers: &dyn FullCovers,
        release_id: &str,
    ) -> Result<KeptImage, ImageError> {
        let got = covers.full_front(release_id).map_err(|e| match e {
            CoverError::Status(404) => ImageError::Unavailable,
            CoverError::Status(_) | CoverError::Transport(_) => ImageError::NoAnswer,
            CoverError::BadUrl(_)
            | CoverError::ContentType(_)
            | CoverError::TooLarge(_)
            | CoverError::Refused(_)
            | CoverError::TooManyRedirects(_)
            | CoverError::NotAnImage(_) => ImageError::Invalid,
        })?;
        let jpeg = to_jpeg_strict(&got.bytes, JPEG_QUALITY).map_err(|_| ImageError::Invalid)?;
        if !fits_picture_block(jpeg.len()) {
            return Err(ImageError::Invalid);
        }
        let (width, height) = verify_image(&jpeg).ok_or(ImageError::Invalid)?;
        let sha256 = digest(&jpeg);
        let path = self.path(&sha256).ok_or(ImageError::Invalid)?;
        write_atomic(&path, &jpeg)?;
        self.read(&sha256)?;
        Ok(KeptImage {
            sha256,
            bytes: jpeg.len() as u64,
            width,
            height,
        })
    }

    /// The kept bytes, if they are still the ones the digest names.
    pub fn read(&self, sha256: &str) -> Result<Vec<u8>, ImageError> {
        let path = self.path(sha256).ok_or(ImageError::Changed)?;
        match std::fs::read(path) {
            Ok(bytes) if digest(&bytes) == sha256 => Ok(bytes),
            Ok(_) => Err(ImageError::Changed),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Err(ImageError::Changed),
            Err(e) => Err(e.into()),
        }
    }

    /// The size of the kept file, if there is one. What it holds is not read:
    /// [`Self::read`] is what says it is still the image.
    pub fn size(&self, sha256: &str) -> Option<u64> {
        let meta = std::fs::metadata(self.path(sha256)?).ok()?;
        meta.is_file().then_some(meta.len())
    }

    /// Remove every file of the folder that no digest of `keep` names: the
    /// images no list and no unfinished record needs, and what a stop left.
    pub fn remove_unreferenced(&self, keep: &BTreeSet<String>) -> io::Result<usize> {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return Err(e),
        };
        let mut removed = 0;
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let named = name
                .to_str()
                .and_then(|n| n.strip_suffix(".jpg"))
                .is_some_and(|d| keep.contains(d));
            if !named && entry.file_type()?.is_file() {
                std::fs::remove_file(entry.path())?;
                removed += 1;
            }
        }
        Ok(removed)
    }
}
