//! Adding a front picture to a FLAC that has none (spec 021), never in place:
//! the metadata blocks are copied as raw bytes with the one new block, the
//! audio follows, and the new file replaces the old one by a rename.
//!
//! Two steps, so that the caller can record the new file's digest before
//! anything is replaced: [`stage`] writes the temporary file, [`commit`]
//! renames it. A crash leaves either the old or the new file.

use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sha2::{Digest, Sha256};

use crate::cover::{fits_picture_block, front_picture_block};
use crate::flac::create_replacement;
use crate::lead::{LayoutError, Lead, MAX_LEAD_TO_ADD_TO, PADDING, PICTURE, read_lead_from};
use crate::preserve;

#[derive(Debug, thiserror::Error)]
pub enum AddError {
    #[error("the file already has a picture")]
    HasArt,
    #[error("unsupported layout: {0}")]
    Unsupported(&'static str),
    /// Not the file that was expected, or changed meanwhile.
    #[error("the file has changed")]
    Changed,
    /// A symbolic link, or a file with other hard links.
    #[error("the file is also reached under another name")]
    Linked,
    #[error("the image is too large for a picture block")]
    TooLarge,
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl From<LayoutError> for AddError {
    fn from(e: LayoutError) -> Self {
        match e {
            LayoutError::Unreadable(e) => AddError::Io(e),
            LayoutError::Unsupported(why) => AddError::Unsupported(why),
        }
    }
}

/// The longest file name every supported filesystem takes, in bytes.
const MAX_NAME: usize = 255;

/// Where the new file is written before it takes `path`'s name. A track whose
/// name leaves no room for the addition gets a digest of it instead: found out
/// at its turn, that would leave the album partly done.
pub fn temporary(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let whole = format!(".{name}.musaic-cover.tmp");
    path.with_file_name(if whole.len() <= MAX_NAME {
        whole
    } else {
        format!(".{}.musaic-cover.tmp", hex(&Sha256::digest(&name)))
    })
}

/// What tells the file replaced is still the one copied.
#[derive(Debug)]
struct Seen {
    file: same_file::Handle,
    len: u64,
    modified: SystemTime,
}

impl Seen {
    fn of(path: &Path) -> io::Result<Seen> {
        let meta = fs::symlink_metadata(path)?;
        Ok(Seen {
            file: same_file::Handle::from_path(path)?,
            len: meta.len(),
            modified: meta.modified()?,
        })
    }
}

/// The new file, written and synced beside the old one. Dropped without
/// [`commit`], it is removed.
#[derive(Debug)]
pub struct Staged {
    path: PathBuf,
    tmp: PathBuf,
    sha256: String,
    seen: Option<Seen>,
    /// What the new file could not keep, one sentence each.
    warnings: Vec<String>,
}

impl Staged {
    /// The new file's digest.
    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        // Gone already after a commit.
        let _ = fs::remove_file(&self.tmp);
    }
}

fn hex(digest: &[u8]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// The lead with `picture` after the last block that is not padding.
fn with_picture(lead: &Lead, picture: &[u8]) -> Vec<u8> {
    let after = lead
        .blocks
        .iter()
        .rposition(|b| b.code != PADDING)
        .map_or(0, |i| i + 1);
    let mut blocks: Vec<(u8, &[u8])> = lead
        .blocks
        .iter()
        .map(|b| (b.code, &lead.bytes[b.at + 4..b.at + 4 + b.len]))
        .collect();
    blocks.insert(after, (PICTURE, picture));
    let mut out = b"fLaC".to_vec();
    let last = blocks.len() - 1;
    for (i, (code, body)) in blocks.into_iter().enumerate() {
        out.push(if i == last { code | 0x80 } else { code });
        out.extend_from_slice(&(body.len() as u32).to_be_bytes()[1..]);
        out.extend_from_slice(body);
    }
    out
}

/// Write the file `path` would become with `jpeg` as its front picture, if it
/// is the file whose whole-file SHA-256 is `expected` and has no picture.
pub fn stage(path: &Path, expected: &str, jpeg: &[u8]) -> Result<Staged, AddError> {
    stage_with(path, expected, true, |lead| {
        if lead.has_art() {
            return Err(AddError::HasArt);
        }
        if lead.bytes.len() as u64 > MAX_LEAD_TO_ADD_TO {
            return Err(AddError::Unsupported("the metadata is too large"));
        }
        if !fits_picture_block(jpeg.len()) {
            return Err(AddError::TooLarge);
        }
        Ok(with_picture(lead, &front_picture_block(jpeg.to_vec())))
    })
}

/// Write the file `path` would become with `bytes` for everything before its
/// audio, if it is the file whose digest is `expected`. This puts a kept lead
/// back; the caller compares [`Staged::sha256`] with the digest it wants. A
/// hard link made since is no obstacle: the other name keeps what it has.
pub fn stage_lead(path: &Path, expected: &str, bytes: &[u8]) -> Result<Staged, AddError> {
    stage_with(path, expected, false, |_| Ok(bytes.to_vec()))
}

fn stage_with(
    path: &Path,
    expected: &str,
    refuse_hard_links: bool,
    head: impl FnOnce(&Lead) -> Result<Vec<u8>, AddError>,
) -> Result<Staged, AddError> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(unix)]
    let linked = std::os::unix::fs::MetadataExt::nlink(&meta) > 1;
    // Windows: std has no hard-link count.
    #[cfg(not(unix))]
    let linked = false;
    if meta.file_type().is_symlink() || (linked && refuse_hard_links) {
        return Err(AddError::Linked);
    }
    let seen = Seen::of(path)?;
    let mut source = File::open(path)?;
    let meta = source.metadata()?;
    let lead = read_lead_from(&mut BufReader::new(&source))?;
    let head = head(&lead)?;
    source.seek(SeekFrom::Start(lead.bytes.len() as u64))?;

    let tmp = temporary(path);
    // Left by a run that stopped here.
    let _ = fs::remove_file(&tmp);
    let mut out = create_replacement(path, &tmp)?;
    let mut staged = Staged {
        path: path.to_path_buf(),
        tmp,
        sha256: String::new(),
        seen: Some(seen),
        warnings: Vec::new(),
    };
    let (mut old, mut new) = (Sha256::new(), Sha256::new());
    old.update(&lead.bytes);
    new.update(&head);
    out.write_all(&head)?;
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let n = source.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        old.update(&buffer[..n]);
        new.update(&buffer[..n]);
        out.write_all(&buffer[..n])?;
    }
    if hex(&old.finalize()) != expected {
        return Err(AddError::Changed);
    }
    staged.warnings = preserve::carry_over(&source, &meta, &out)?;
    out.sync_all()?;
    staged.sha256 = hex(&new.finalize());
    Ok(staged)
}

/// Put the staged file in place of the one it was copied from, unless that one
/// has changed since.
pub fn commit(mut staged: Staged) -> Result<(), AddError> {
    let Some(seen) = staged.seen.take() else {
        return Err(AddError::Changed);
    };
    let now = Seen::of(&staged.path).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => AddError::Changed,
        _ => AddError::Io(e),
    })?;
    if now.file != seen.file || now.len != seen.len || now.modified != seen.modified {
        return Err(AddError::Changed);
    }
    // Windows will not replace a file that is held open.
    drop((now, seen));
    fs::rename(&staged.tmp, &staged.path)?;
    #[cfg(unix)]
    if let Some(Ok(dir)) = staged.path.parent().map(File::open) {
        let _ = dir.sync_all();
    }
    Ok(())
}
