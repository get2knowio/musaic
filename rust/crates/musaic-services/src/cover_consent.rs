//! The collector's consent to the cover rule (spec 021):
//! `<config dir>/cover-rule.json`.
//!
//! The same states, lapses and file handling as the release rule's consent
//! ([`crate::automation_consent`]), in a file of its own, so that nothing done
//! to one rule touches the other. One difference: this rule is allowed in
//! every cleanup mode but Manual, so moving between Assisted and Intelligent
//! automation is no lapse.

use std::io;
use std::path::Path;

use crate::automation_consent::File;
pub use crate::automation_consent::{
    Binding, Consent, LapsedReason, RuleRef, State, Status, Stored, difference, effective,
};
use crate::settings_patch::CleanupMode;

pub const FILE_NAME: &str = "cover-rule.json";
const FILE: File = File(FILE_NAME);

/// What [`Binding::intelligent`] holds for this rule.
pub fn mode_allows(mode: CleanupMode) -> bool {
    mode != CleanupMode::Manual
}

pub fn load(config_dir: &Path) -> Stored {
    FILE.load(config_dir)
}

/// Replace the file, whole or not at all.
pub fn save(config_dir: &Path, consent: &Consent) -> io::Result<()> {
    FILE.save(config_dir, consent)
}

/// Withdraw it: the file is removed. `true` when there was one.
pub fn delete(config_dir: &Path) -> io::Result<bool> {
    FILE.delete(config_dir)
}

/// Pause an active consent. `true` when it did.
pub fn pause(config_dir: &Path) -> io::Result<bool> {
    FILE.pause(config_dir)
}

/// Resume a paused consent; never a lapsed one. `true` when it did.
pub fn resume(config_dir: &Path) -> io::Result<bool> {
    FILE.resume(config_dir)
}

/// Record that a consent no longer holds. `true` when it did; one already
/// lapsed keeps its first reason.
pub fn lapse(config_dir: &Path, reason: LapsedReason) -> io::Result<bool> {
    FILE.lapse(config_dir, reason)
}
