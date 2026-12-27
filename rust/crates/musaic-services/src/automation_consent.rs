//! The collector's consent to the automation rule (spec 020):
//! `<config dir>/automation.json`.
//!
//! The file is outside the database, so a restore neither brings consent back
//! nor removes it, and it holds no secret. No file means the rule was never
//! activated. A file that cannot be read, or one of another version, gives no
//! consent and is left as it is. A lapse is written and stays: only a new
//! consent leaves it.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::album_save_record::write_atomic;

pub const FILE_NAME: &str = "automation.json";
const VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Active,
    Paused,
    Lapsed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LapsedReason {
    Restored,
    LibraryChanged,
    ModeChanged,
    RuleChanged,
}

/// The rule that was agreed to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleRef {
    pub id: String,
    pub version: u32,
    pub digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Consent {
    pub version: u32,
    pub state: State,
    /// New with every consent: what was owed under an earlier one is not
    /// done under it.
    pub consent_id: String,
    pub activated_at: String,
    pub library_path: String,
    pub library_epoch: String,
    pub rule: RuleRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lapsed_reason: Option<LapsedReason>,
}

impl Consent {
    /// A consent given now.
    pub fn new(
        consent_id: String,
        activated_at: String,
        library_path: String,
        library_epoch: String,
        rule: RuleRef,
    ) -> Consent {
        Consent {
            version: VERSION,
            state: State::Active,
            consent_id,
            activated_at,
            library_path,
            library_epoch,
            rule,
            lapsed_reason: None,
        }
    }
}

/// What the file says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stored {
    Absent,
    /// There is a file and it says nothing this build can read.
    Unreadable,
    Consent(Consent),
}

/// One rule's consent file. Each rule has its own; the cover rule's is
/// [`crate::cover_consent`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct File(pub(crate) &'static str);

const RELEASE: File = File(FILE_NAME);

pub fn load(config_dir: &Path) -> Stored {
    RELEASE.load(config_dir)
}

/// Replace the file, whole or not at all.
pub fn save(config_dir: &Path, consent: &Consent) -> io::Result<()> {
    RELEASE.save(config_dir, consent)
}

/// Withdraw it: the file is removed. `true` when there was one.
pub fn delete(config_dir: &Path) -> io::Result<bool> {
    RELEASE.delete(config_dir)
}

/// Pause an active consent. `true` when it did.
pub fn pause(config_dir: &Path) -> io::Result<bool> {
    RELEASE.pause(config_dir)
}

/// Resume a paused consent; never a lapsed one. `true` when it did.
pub fn resume(config_dir: &Path) -> io::Result<bool> {
    RELEASE.resume(config_dir)
}

/// Record that a consent no longer holds. `true` when it did; one already
/// lapsed keeps its first reason.
pub fn lapse(config_dir: &Path, reason: LapsedReason) -> io::Result<bool> {
    RELEASE.lapse(config_dir, reason)
}

impl File {
    fn path(self, config_dir: &Path) -> PathBuf {
        config_dir.join(self.0)
    }

    pub(crate) fn load(self, config_dir: &Path) -> Stored {
        let bytes = match std::fs::read(self.path(config_dir)) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Stored::Absent,
            Err(_) => return Stored::Unreadable,
        };
        match serde_json::from_slice::<Consent>(&bytes) {
            Ok(consent) if consent.version == VERSION => Stored::Consent(consent),
            _ => Stored::Unreadable,
        }
    }

    pub(crate) fn save(self, config_dir: &Path, consent: &Consent) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(consent).map_err(io::Error::other)?;
        write_atomic(&self.path(config_dir), &bytes)
    }

    pub(crate) fn delete(self, config_dir: &Path) -> io::Result<bool> {
        match std::fs::remove_file(self.path(config_dir)) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Change a readable consent; `change` says whether there is anything to
    /// write.
    fn change(
        self,
        config_dir: &Path,
        change: impl FnOnce(&mut Consent) -> bool,
    ) -> io::Result<bool> {
        let Stored::Consent(mut consent) = self.load(config_dir) else {
            return Ok(false);
        };
        if !change(&mut consent) {
            return Ok(false);
        }
        self.save(config_dir, &consent)?;
        Ok(true)
    }

    pub(crate) fn pause(self, config_dir: &Path) -> io::Result<bool> {
        self.change(config_dir, |c| {
            let was = c.state == State::Active;
            if was {
                c.state = State::Paused;
            }
            was
        })
    }

    pub(crate) fn resume(self, config_dir: &Path) -> io::Result<bool> {
        self.change(config_dir, |c| {
            let was = c.state == State::Paused;
            if was {
                c.state = State::Active;
            }
            was
        })
    }

    pub(crate) fn lapse(self, config_dir: &Path, reason: LapsedReason) -> io::Result<bool> {
        self.change(config_dir, |c| {
            let was = c.state != State::Lapsed;
            if was {
                c.state = State::Lapsed;
                c.lapsed_reason = Some(reason);
            }
            was
        })
    }
}

/// What holds now, to compare a consent with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    /// The database's epoch.
    pub epoch: String,
    /// The configured library folder.
    pub library_path: Option<String>,
    /// The cleanup mode allows the rule: Intelligent automation for the
    /// release rule, any mode but Manual for the cover rule.
    pub intelligent: bool,
    /// The rule this build carries out.
    pub rule: RuleRef,
}

/// Why what was agreed no longer holds, if it does not. The epoch decides
/// whether the library is the one consented to (a restore and a real change
/// of folder rotate it); `same_folder` only chooses between those two.
pub fn difference(
    consent: &Consent,
    now: &Binding,
    same_folder: impl Fn(&str, &str) -> bool,
) -> Option<LapsedReason> {
    if consent.library_epoch != now.epoch {
        let same = now
            .library_path
            .as_deref()
            .is_some_and(|now| same_folder(&consent.library_path, now));
        return Some(if same {
            LapsedReason::Restored
        } else {
            LapsedReason::LibraryChanged
        });
    }
    if !now.intelligent {
        return Some(LapsedReason::ModeChanged);
    }
    (consent.rule != now.rule).then_some(LapsedReason::RuleChanged)
}

/// The consent as it counts now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    NotActivated,
    Active,
    Paused,
    Lapsed(LapsedReason),
    Unreadable,
}

/// The file held against what holds now. Writes nothing: a lapse not yet
/// written is reported all the same, and a written one keeps its reason.
pub fn effective(
    stored: &Stored,
    now: &Binding,
    same_folder: impl Fn(&str, &str) -> bool,
) -> Status {
    let consent = match stored {
        Stored::Absent => return Status::NotActivated,
        Stored::Unreadable => return Status::Unreadable,
        Stored::Consent(c) => c,
    };
    let lapsed = match consent.state {
        State::Lapsed => Some(consent.lapsed_reason.unwrap_or(LapsedReason::RuleChanged)),
        _ => difference(consent, now, same_folder),
    };
    match lapsed {
        Some(reason) => Status::Lapsed(reason),
        None if consent.state == State::Paused => Status::Paused,
        None => Status::Active,
    }
}
