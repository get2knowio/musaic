//! The collector's consent to research after scans (spec 019):
//! `<config dir>/research-after-scan.json`.
//!
//! The file is outside the database, so a restore neither brings consent back
//! nor removes it. No file means off. A file that cannot be read, or one of
//! another version, counts as off and is left as it is. Consent lapses into
//! `paused`, which only a new consent leaves.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::album_save_record::write_atomic;

pub const FILE_NAME: &str = "research-after-scan.json";
const VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    On,
    Paused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PausedReason {
    AssistantsChanged,
    Restored,
    LibraryChanged,
}

impl PausedReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AssistantsChanged => "assistants_changed",
            Self::Restored => "restored",
            Self::LibraryChanged => "library_changed",
        }
    }
}

/// An assistant consent was given for, with the research rights it had.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub pairing_id: String,
    pub rights: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Consent {
    pub version: u32,
    pub state: State,
    /// New with every consent: what was owed under an earlier one is not
    /// sent under it.
    pub consent_id: String,
    pub consented_at: String,
    pub library_path: String,
    pub epoch: String,
    pub assistants: Vec<Grant>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused_reason: Option<PausedReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused_at: Option<String>,
}

impl Consent {
    /// A consent given now.
    pub fn new(
        consent_id: String,
        consented_at: String,
        library_path: String,
        epoch: String,
        assistants: Vec<Grant>,
    ) -> Consent {
        Consent {
            version: VERSION,
            state: State::On,
            consent_id,
            consented_at,
            library_path,
            epoch,
            assistants,
            paused_reason: None,
            paused_at: None,
        }
    }
}

/// What the file says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stored {
    Off,
    /// There is a file and it says nothing this build can read.
    Unreadable,
    Consent(Consent),
}

fn path(config_dir: &Path) -> PathBuf {
    config_dir.join(FILE_NAME)
}

pub fn load(config_dir: &Path) -> Stored {
    let bytes = match std::fs::read(path(config_dir)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Stored::Off,
        Err(_) => return Stored::Unreadable,
    };
    match serde_json::from_slice::<Consent>(&bytes) {
        Ok(consent) if consent.version == VERSION => Stored::Consent(consent),
        _ => Stored::Unreadable,
    }
}

/// Replace the file, whole or not at all.
pub fn save(config_dir: &Path, consent: &Consent) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(consent).map_err(io::Error::other)?;
    write_atomic(&path(config_dir), &bytes)
}

/// Turn it off: the file is removed.
pub fn delete(config_dir: &Path) -> io::Result<()> {
    match std::fs::remove_file(path(config_dir)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Pause a consent that is on, keeping what was agreed. `true` when it did;
/// one already paused keeps its first reason.
pub fn pause(config_dir: &Path, reason: PausedReason, at: &str) -> io::Result<bool> {
    let Stored::Consent(mut consent) = load(config_dir) else {
        return Ok(false);
    };
    if consent.state != State::On {
        return Ok(false);
    }
    consent.state = State::Paused;
    consent.paused_reason = Some(reason);
    consent.paused_at = Some(at.to_string());
    save(config_dir, &consent)?;
    Ok(true)
}

/// What holds now, to compare a consent with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    /// The database's epoch.
    pub epoch: String,
    /// The configured library folder.
    pub library_path: Option<String>,
    /// The pairing ids of the assistants that may take research work.
    pub assistants: BTreeSet<String>,
}

/// Why what was agreed no longer holds, if it does not. The epoch decides
/// whether the library is the one consented to (a restore and a real change
/// of folder rotate it); `same_folder` only chooses between those two.
pub fn difference(
    consent: &Consent,
    now: &Binding,
    same_folder: impl Fn(&str, &str) -> bool,
) -> Option<PausedReason> {
    if consent.epoch != now.epoch {
        let same = now
            .library_path
            .as_deref()
            .is_some_and(|now| same_folder(&consent.library_path, now));
        return Some(if same {
            PausedReason::Restored
        } else {
            PausedReason::LibraryChanged
        });
    }
    let agreed: BTreeSet<&str> = consent
        .assistants
        .iter()
        .map(|g| g.pairing_id.as_str())
        .collect();
    let present: BTreeSet<&str> = now.assistants.iter().map(String::as_str).collect();
    (agreed != present).then_some(PausedReason::AssistantsChanged)
}
