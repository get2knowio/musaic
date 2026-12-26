//! The bytes of a FLAC that precede its audio, as raw blocks (spec 021): what
//! the cover rule copies, keeps to restore from, and adds a picture to. Unlike
//! [`crate::flac`], nothing is parsed into fields and written again.
//!
//! The lead is told only when it can be told with certainty: the file starts
//! with `fLaC` (no ID3v2 prefix), every block has a defined header, the whole
//! of it is under [`MAX_LEAD`], and an audio frame starts where the last block
//! ends. Everything from there to the end of the file counts as audio.

use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::Path;

/// The largest lead handled.
pub const MAX_LEAD: u64 = 64 * 1024 * 1024;

/// The largest lead a picture may be added to: with the largest picture block
/// it is still one that can be read, or the file could not be put back.
pub const MAX_LEAD_TO_ADD_TO: u64 = MAX_LEAD - 4 - crate::flac::MAX_BLOCK_SIZE as u64;

const STREAMINFO: u8 = 0;
const VORBIS_COMMENT: u8 = 4;
pub(crate) const PADDING: u8 = 1;
pub(crate) const PICTURE: u8 = 6;
const INVALID: u8 = 127;

#[derive(Debug, thiserror::Error)]
pub enum LayoutError {
    /// The file cannot be read, or is not a FLAC.
    #[error("unreadable: {0}")]
    Unreadable(#[from] io::Error),
    /// A FLAC whose lead cannot be rebuilt exactly.
    #[error("unsupported layout: {0}")]
    Unsupported(&'static str),
}

/// One metadata block: its type, where its header starts in the lead and the
/// length of its body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockAt {
    pub code: u8,
    pub at: usize,
    pub len: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lead {
    /// Every byte before the audio, `fLaC` included.
    pub bytes: Vec<u8>,
    pub blocks: Vec<BlockAt>,
    /// STREAMINFO's MD5 of the decoded audio.
    pub md5: [u8; 16],
    has_picture: bool,
    has_comment_art: bool,
}

impl Lead {
    /// A picture of any type, in a block or kept in a comment.
    pub fn has_art(&self) -> bool {
        self.has_picture || self.has_comment_art
    }
}

fn not_flac(why: &str) -> LayoutError {
    LayoutError::Unreadable(io::Error::new(io::ErrorKind::InvalidData, why.to_owned()))
}

/// Read the lead of the file at `path`.
pub fn read_lead(path: &Path) -> Result<Lead, LayoutError> {
    read_lead_from(&mut BufReader::new(File::open(path)?))
}

/// [`read_lead`] from a reader at the start of the file. It is left two bytes
/// into the audio.
pub fn read_lead_from(r: &mut impl Read) -> Result<Lead, LayoutError> {
    let mut bytes = vec![0u8; 4];
    r.read_exact(&mut bytes)?;
    if bytes.starts_with(b"ID3") {
        return Err(LayoutError::Unsupported("an ID3v2 tag precedes the stream"));
    }
    if bytes != b"fLaC" {
        return Err(not_flac("not a FLAC file"));
    }
    let mut blocks = Vec::new();
    let mut md5 = None;
    let (mut has_picture, mut has_comment_art) = (false, false);
    loop {
        let at = bytes.len();
        let mut header = [0u8; 4];
        r.read_exact(&mut header)?;
        let code = header[0] & 0x7F;
        let len =
            usize::from(header[1]) << 16 | usize::from(header[2]) << 8 | usize::from(header[3]);
        if code == INVALID {
            return Err(LayoutError::Unsupported("a block of the invalid type"));
        }
        if (at + 4 + len) as u64 > MAX_LEAD {
            return Err(LayoutError::Unsupported("the metadata is too large"));
        }
        bytes.extend_from_slice(&header);
        bytes.resize(at + 4 + len, 0);
        r.read_exact(&mut bytes[at + 4..])?;
        let body = &bytes[at + 4..];
        if blocks.is_empty() {
            if code != STREAMINFO || len < 34 {
                return Err(not_flac("no stream information"));
            }
            md5 = body[18..34].try_into().ok();
        }
        match code {
            PICTURE => has_picture = true,
            VORBIS_COMMENT => has_comment_art |= comment_art(body)?,
            _ => {}
        }
        blocks.push(BlockAt { code, at, len });
        if header[0] & 0x80 != 0 {
            break;
        }
    }
    let mut sync = [0u8; 2];
    match r.read_exact(&mut sync) {
        Ok(()) if sync == [0xFF, 0xF8] || sync == [0xFF, 0xF9] => {}
        Ok(()) => {
            return Err(LayoutError::Unsupported(
                "no audio frame follows the metadata",
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => {
            return Err(LayoutError::Unsupported("there is no audio"));
        }
        Err(e) => return Err(e.into()),
    }
    Ok(Lead {
        bytes,
        blocks,
        md5: md5.ok_or_else(|| not_flac("no stream information"))?,
        has_picture,
        has_comment_art,
    })
}

/// Whether a comment block keeps a picture, by its keys.
fn comment_art(body: &[u8]) -> Result<bool, LayoutError> {
    fn take<'a>(rest: &mut &'a [u8], n: usize) -> Result<&'a [u8], LayoutError> {
        let (head, tail) = rest
            .split_at_checked(n)
            .ok_or_else(|| not_flac("a comment block ends early"))?;
        *rest = tail;
        Ok(head)
    }
    fn number(rest: &mut &[u8]) -> Result<usize, LayoutError> {
        let four = take(rest, 4)?
            .try_into()
            .map_err(|_| not_flac("a comment block ends early"))?;
        Ok(u32::from_le_bytes(four) as usize)
    }
    let mut rest = body;
    let vendor = number(&mut rest)?;
    take(&mut rest, vendor)?;
    let mut art = false;
    for _ in 0..number(&mut rest)? {
        let len = number(&mut rest)?;
        let comment = take(&mut rest, len)?;
        let key = comment.split(|&b| b == b'=').next().unwrap_or(comment);
        art |= key.eq_ignore_ascii_case(b"METADATA_BLOCK_PICTURE")
            || key.eq_ignore_ascii_case(b"COVERART");
    }
    Ok(art)
}
