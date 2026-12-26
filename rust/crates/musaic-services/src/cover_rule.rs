//! The cover rule (spec 021), "Add missing covers only with verified
//! recovery": what it is. Its preview is made of closed lists of terms, which
//! the UI words, and of the reasons an album is left alone, with words. Any
//! change to a term, a reason or its words changes the rule's digest, and a
//! consent given to the earlier rule lapses.

use musaic_db::cover_runs::Reason;
use sha2::{Digest, Sha256};

use crate::automation_consent::RuleRef;
use crate::automation_rule::hex;

pub const RULE_ID: &str = "add-missing-front-cover";
/// Raised with any change to what the rule does.
pub const RULE_VERSION: u32 = 1;
pub const RULE_NAME: &str = "Add missing covers with verified recovery";

macro_rules! terms {
    ($(#[$doc:meta])* $name:ident { $($variant:ident = $code:literal,)+ }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name { $($variant,)+ }

        impl $name {
            /// The codes of every term, in the order shown.
            pub const CODES: &'static [&'static str] = &[$($code,)+];
        }
    };
}

terms!(
    /// What an album needs to qualify.
    Eligibility {
        Present = "present",
        ChosenRelease = "chosen_release",
        ChecksFinished = "checks_finished",
        TracksRebuildable = "tracks_rebuildable",
        TracksWritable = "tracks_writable",
        NoArt = "no_art",
        NoCoverFile = "no_cover_file",
        NotHeld = "not_held",
        RecoveryCapacity = "recovery_capacity",
        LibraryCapacity = "library_capacity",
    }
);

terms!(
    /// What the image is held to.
    Evidence {
        ExactRelease = "front_image_of_exact_release",
        Converted = "converted_to_jpeg",
        Digest = "verified_by_digest",
    }
);

terms!(
    /// What it changes, once approved.
    Effect {
        Embeds = "embeds_front_picture_in_every_track",
        Sidecar = "writes_cover_jpg_in_album_folder",
    }
);

terms!(
    /// What is kept to restore from.
    Recovery {
        Before = "stored_before_first_write",
        Where = "kept_in_config_folder",
        Bounded = "bounded_by_free_space",
        Discard = "size_shown_and_discarded_only_when_confirmed",
        Unchanged = "restores_only_unchanged_files",
        BytesOnly = "restores_bytes_not_times_or_links",
    }
);

terms!(
    /// When it works.
    Timing {
        AfterScan = "after_scan",
        PrepareNow = "prepare_now",
        Approval = "writes_only_after_approval",
    }
);

terms!(
    /// What it never does.
    Never {
        BeforeApproval = "writes_before_approval",
        ReplacesArt = "replaces_or_removes_art",
        OtherTags = "changes_other_tags",
        Renames = "renames_or_moves",
        Merges = "merges_or_removes_albums",
        Confirms = "confirms_release",
        Assistant = "contacts_assistant",
        Approves = "approves_anything",
    }
);

terms!(
    /// What it cannot promise.
    Limit {
        NotAllRestorable = "not_every_change_can_be_restored",
        Edited = "a_file_edited_since_is_left_as_it_is",
        FolderAtTurn = "folder_write_is_checked_at_the_approved_turn",
        Window = "an_edit_during_a_write_is_found_afterwards",
    }
);

terms!(
    /// What stops it.
    Stop {
        Pause = "pause",
        TurnOff = "turn_off",
        StopRun = "stop_run",
        Manual = "mode_manual",
        Library = "library_change",
        Restore = "database_restore",
        Rule = "rule_change",
    }
);

/// Why an album is left alone or was not written, in words.
pub fn reason_text(reason: Reason) -> &'static str {
    match reason {
        Reason::NotConfirmed => "No release has been chosen or confirmed for it.",
        Reason::NoReleaseId => "Its chosen match names no release.",
        Reason::ImageUnavailable => "The release has no front image in the Cover Art Archive.",
        Reason::ImageInvalid => "The image could not be read as a picture or converted to JPEG.",
        Reason::ImageChanged => "The kept image is no longer the one that was shown.",
        Reason::EmbeddedArt => "A track already carries a picture.",
        Reason::CoverFilePresent => "The folder already has a cover, folder or front image.",
        Reason::Unreadable => "A file or the folder could not be read.",
        Reason::NotWritable => "A track or the folder cannot be written.",
        Reason::SameFile => "A track is a link, or is the same file as another one.",
        Reason::LayoutUnsupported => "A track is laid out in a way that cannot be rebuilt exactly.",
        Reason::Held => "A save, a conversion or a batch of this album is not finished.",
        Reason::Missing => "The album is Missing.",
        Reason::ChecksUnfinished => "Its checks have not finished, or could not look at it.",
        Reason::InsufficientRecoveryCapacity => {
            "There is not enough space to keep the recovery information."
        }
        Reason::InsufficientLibraryCapacity => "There is not enough space where the library is.",
        Reason::SpaceUnknown => "The free space could not be read.",
        Reason::ContentChanged => "A file changed after the list was shown.",
        Reason::ReleaseChanged => "Its release changed after the list was shown.",
        Reason::ConsentEnded => "The rule was turned off or lapsed before its turn.",
        Reason::Offline => "The app is offline and no verified image is kept.",
        Reason::Io => "Reading or writing failed.",
        Reason::Stopped => "The run was stopped before its turn.",
        Reason::Interrupted => "The app stopped before its turn.",
        Reason::Paused => "The rule was paused before its turn.",
        Reason::NotApproved => "It was not among the albums approved.",
    }
}

/// Every reason's code and words.
pub fn reasons() -> Vec<(&'static str, &'static str)> {
    Reason::ALL
        .into_iter()
        .map(|r| (r.as_str(), reason_text(r)))
        .collect()
}

/// The rule as this build carries it out.
pub fn rule_ref() -> RuleRef {
    let mut text = format!("{RULE_ID}\n{RULE_VERSION}\n{RULE_NAME}\n");
    for list in [
        Eligibility::CODES,
        Evidence::CODES,
        Effect::CODES,
        Recovery::CODES,
        Timing::CODES,
        Never::CODES,
        Limit::CODES,
        Stop::CODES,
    ] {
        text.push_str(&list.join(","));
        text.push('\n');
    }
    for (code, words) in reasons() {
        text.push_str(&format!("{code}: {words}\n"));
    }
    RuleRef {
        id: RULE_ID.to_owned(),
        version: RULE_VERSION,
        digest: hex(&Sha256::digest(text.as_bytes())),
    }
}
