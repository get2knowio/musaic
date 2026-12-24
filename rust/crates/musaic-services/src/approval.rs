//! The digests an approval is bound by (spec 014): what a preview read, one
//! part per row of `data-model.md`'s table. Derived with the plan and derived
//! again before a save writes; equal digests are what lets it write.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::OnceLock;
use std::time::UNIX_EPOCH;

use musaic_commands::auth::{hex_encode, random_hex};
use musaic_tags::flac::FlacFile;
use sha2::{Digest, Sha256};

/// A random id of the running process: held editions and staged covers do
/// not outlive it, so neither does an approval (N6).
pub fn process_id() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| random_hex(16))
}

/// A SHA-256 over length-prefixed parts, so no two lists of parts collide.
#[derive(Default)]
pub struct Parts(Sha256);

impl Parts {
    pub fn add(&mut self, part: impl AsRef<[u8]>) -> &mut Self {
        let part = part.as_ref();
        self.0.update((part.len() as u64).to_be_bytes());
        self.0.update(part);
        self
    }

    pub fn hex(self) -> String {
        hex_encode(&self.0.finalize())
    }
}

/// [`same_file::Handle`] reaches a digest only through its `Hash` (N8).
impl std::hash::Hasher for Parts {
    fn finish(&self) -> u64 {
        0
    }

    fn write(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }
}

const SAMPLE: u64 = 1024 * 1024;

fn read_at(file: &mut File, from: u64, len: u64) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(from))?;
    let mut out = Vec::new();
    file.take(len).read_to_end(&mut out)?;
    Ok(out)
}

/// What a file holds. A FLAC: the audio signature of its stream header and
/// its metadata blocks; with no signature, the ends of the file instead. Any
/// other file: all of it.
pub fn content_fingerprint(path: &Path) -> io::Result<String> {
    let flac = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("flac"));
    if !flac {
        let mut parts = Parts::default();
        parts.add(std::fs::read(path)?);
        return Ok(parts.hex());
    }
    flac_fingerprint(path)
}

/// [`content_fingerprint`] of a FLAC under any name, also a temporary one.
pub(crate) fn flac_fingerprint(path: &Path) -> io::Result<String> {
    let mut parts = Parts::default();
    let meta = musaic_scan::flacmeta::read(path).map_err(|e| io::Error::other(e.to_string()))?;
    let audio = FlacFile::open(path)
        .map_err(|e| io::Error::other(e.to_string()))?
        .audio_offset();
    let mut file = File::open(path)?;
    parts.add(read_at(&mut file, 0, audio)?);
    if meta.info.md5 == [0; 16] {
        let len = file.metadata()?.len();
        parts.add(read_at(&mut file, audio, SAMPLE)?);
        parts.add(read_at(&mut file, len.saturating_sub(SAMPLE), SAMPLE)?);
    } else {
        parts.add(meta.info.md5);
    }
    Ok(parts.hex())
}

/// One file's state: its identity, size, modification time and content. A
/// name with no file is part of the state too.
pub fn add_file(parts: &mut Parts, dir: &Path, name: &str) -> io::Result<()> {
    let path = dir.join(name);
    parts.add(name);
    let meta = match std::fs::metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            parts.add("absent");
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    if !meta.is_file() {
        parts.add("not a file");
        return Ok(());
    }
    let mut identity = Parts::default();
    std::hash::Hash::hash(&same_file::Handle::from_path(&path)?, &mut identity);
    parts.add(identity.hex());
    let mtime = meta
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    parts.add(format!("{} {mtime}", meta.len()));
    parts.add(content_fingerprint(&path)?);
    Ok(())
}

/// The `files` part: each named file as it is in `dir` now.
pub fn files_digest(dir: &Path, names: &BTreeSet<String>) -> io::Result<String> {
    let mut parts = Parts::default();
    for name in names {
        add_file(&mut parts, dir, name)?;
    }
    Ok(parts.hex())
}
