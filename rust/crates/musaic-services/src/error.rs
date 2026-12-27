//! The one error type of the operations surface.
//!
//! A variant says what went wrong in the application's terms; it never carries a
//! status code. A face decides how to show it (the HTTP face maps each variant to
//! one status, in `musaic-api`). See `specs/001-operations-without-http/contracts/errors.md`.

use crate::gate::Busy;

/// What a [`OpError::NotFound`] could not find.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    Album,
    Track,
    Finding,
    Check,
    Job,
    Snapshot,
    Cover,
    /// A save record.
    Save,
    /// The record of an approved batch.
    Batch,
    /// A run of the automation rule.
    AutomationRun,
    /// A list or run of the cover rule, or an album of one.
    CoverRun,
}

/// Which "no library" it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoLibraryKind {
    /// No library folder is configured.
    NotConfigured,
    /// One is configured and is not there.
    Missing,
}

/// The outside service an [`OpError::Upstream`] failed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Service {
    MusicBrainz,
    AcoustId,
    CoverArtArchive,
}

/// One reason a plan cannot be carried out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocker {
    pub code: String,
    pub message: String,
}

/// Why a rename / conversion / abandon was refused, with the state to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// Stable code (`reason_code`).
    pub reason_code: String,
    /// A sentence for the user (`user_message`).
    pub user_message: String,
    pub blockers: Vec<Blocker>,
    /// The digest of the freshly derived plan, when the refusal is that the
    /// plan changed.
    pub digest: Option<String>,
}

/// What a refusal carries besides its message. Typed, so no face has to parse a
/// document to read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Details {
    /// Boxed so the error stays small enough to return by value.
    Refusal(Box<Refusal>),
    /// A job enqueue / retry that met the album's existing active job.
    ExistingJob { job_id: String, status: String },
    /// A bulk run confirmed for a number of findings that the check no longer
    /// has open: `open` is what there is now.
    OpenFindings { open: usize },
    /// The album is Missing: nothing may be written to it (spec 014).
    AlbumMissing,
    /// What the approval was bound by is no longer so; the parts that differ.
    Stale { changed: Vec<String> },
    /// The request key is known with other content.
    KeyReused,
    /// The album has a writer now, or `unfinished` names the save that was
    /// interrupted and is not yet accounted for.
    AlbumBusy { unfinished: Option<String> },
    /// The save belongs to another library.
    OtherLibrary,
    /// The library was switched or restored since the preview (spec 015).
    LibraryChanged,
    /// The assistants that may take work are not those the preview showed,
    /// or there is none.
    AssistantsChanged,
    /// No assistant may take research work, so there is nothing to agree to
    /// (spec 019).
    NoAssistant,
    /// The stored match's corrections are not held: the album has to be
    /// looked up first. A preview never does that itself.
    LookupNeeded,
    /// "All matching" was asked while the results are not complete (spec 016);
    /// why, as codes.
    Incomplete { why: Vec<String> },
    /// The totals approved are not the batch's now.
    TotalsChanged,
    /// A batch run is going.
    BatchBusy,
    /// A scan is running.
    ScanRunning,
    /// Members' folders are one folder or lie one inside another.
    SharedFolder,
    /// Why the automation rule's consent or a run of it was not changed
    /// (spec 020), as a code.
    Automation { reason: &'static str },
    /// Why the cover rule's consent, a list or a restore of it was not
    /// changed (spec 021), as a code.
    CoverRule { reason: &'static str },
}

/// An operation's failure. Every variant carries `message`, a plain sentence
/// (for `Internal`, the cause: a face shows something generic).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpError {
    /// A value's meaning is not acceptable.
    InvalidInput {
        field: String,
        message: String,
    },
    /// Understood, but its content is refused.
    Rejected {
        message: String,
        details: Option<Details>,
    },
    NotFound {
        what: Subject,
        id: String,
        message: String,
        /// Why, when the refusal explains itself (a multi-disc conversion's
        /// `reason_code` and sentence); `None` for a plain lookup.
        details: Option<Details>,
    },
    /// A restore is running, or work is and a restore was asked for.
    Busy {
        reason: Busy,
        message: String,
    },
    NoLibrary {
        kind: NoLibraryKind,
        message: String,
    },
    /// The current state forbids it.
    Conflict {
        message: String,
        details: Option<Details>,
    },
    Gone {
        message: String,
        /// Stable, where a face tells one kind of gone from another.
        code: Option<&'static str>,
    },
    /// The collector's own settings forbid it (an operation on several albums
    /// in Manual). `code` is stable.
    Refused {
        code: String,
        message: String,
    },
    TooLarge {
        limit: u64,
        message: String,
    },
    Upstream {
        service: Service,
        message: String,
    },
    Unavailable {
        message: String,
    },
    Internal {
        message: String,
    },
    /// An unexpected failure whose cause today's route shows in the body
    /// (`{"detail": cause}`, status 500) instead of the plain-text 500: the
    /// album lookup that reads the database, and a multi-disc conversion that
    /// could not start or finish its record (which also says why, in
    /// `details`). Raised nowhere else.
    Failed {
        message: String,
        details: Option<Details>,
    },
}

impl OpError {
    pub fn message(&self) -> &str {
        match self {
            OpError::InvalidInput { message, .. }
            | OpError::Rejected { message, .. }
            | OpError::NotFound { message, .. }
            | OpError::Busy { message, .. }
            | OpError::NoLibrary { message, .. }
            | OpError::Conflict { message, .. }
            | OpError::Gone { message, .. }
            | OpError::Refused { message, .. }
            | OpError::TooLarge { message, .. }
            | OpError::Upstream { message, .. }
            | OpError::Unavailable { message }
            | OpError::Internal { message }
            | OpError::Failed { message, .. } => message,
        }
    }

    /// A refusal because of an album's own state.
    pub fn conflict(details: Details) -> Self {
        let message = match &details {
            Details::AlbumMissing => "The album's folder is missing from the library.",
            Details::Stale { .. } => {
                "Something changed since this preview. Preview the changes again."
            }
            Details::KeyReused => "This approval was already used for other changes.",
            Details::AlbumBusy { unfinished: None } => {
                "Another change to this album is running. Try again when it finishes."
            }
            Details::AlbumBusy { .. } => "An interrupted save of this album is not finished yet.",
            Details::OtherLibrary => "That save belongs to another library.",
            Details::LibraryChanged => "The library changed since this preview.",
            Details::AssistantsChanged => {
                "The assistants that may take work changed since this preview."
            }
            Details::Incomplete { .. } => {
                "The results are not complete yet, so not every matching album can be named."
            }
            Details::TotalsChanged => "What is included changed. Look at the totals again.",
            Details::BatchBusy => "Another batch is being saved.",
            Details::ScanRunning => "A library scan is running. Approve when it has finished.",
            Details::SharedFolder => "Two of the albums share a folder. Prepare the batch again.",
            _ => "The current state does not allow this.",
        };
        OpError::Conflict {
            message: message.into(),
            details: Some(details),
        }
    }

    /// The typed extra a refusal carries, if any.
    pub fn details(&self) -> Option<&Details> {
        match self {
            OpError::Rejected { details, .. }
            | OpError::NotFound { details, .. }
            | OpError::Conflict { details, .. }
            | OpError::Failed { details, .. } => details.as_ref(),
            _ => None,
        }
    }

    /// An unexpected failure whose cause the face shows ([`OpError::Failed`]).
    pub fn failed(cause: impl std::fmt::Display) -> Self {
        OpError::Failed {
            message: cause.to_string(),
            details: None,
        }
    }

    pub fn internal(cause: impl std::fmt::Display) -> Self {
        OpError::Internal {
            message: cause.to_string(),
        }
    }

    /// [`OpError::Failed`] as [`OpError::Internal`], anything else unchanged: for
    /// the callers whose route answered a failed database read with the
    /// plain-text 500 rather than a body that shows the cause.
    pub fn failed_as_internal(self) -> Self {
        match self {
            OpError::Failed { message, .. } => OpError::Internal { message },
            other => other,
        }
    }
}

impl std::fmt::Display for OpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for OpError {}

impl From<Busy> for OpError {
    fn from(b: Busy) -> Self {
        OpError::Busy {
            reason: b,
            message: b.detail().to_string(),
        }
    }
}

impl From<musaic_db::Error> for OpError {
    fn from(e: musaic_db::Error) -> Self {
        OpError::internal(e)
    }
}

impl From<rusqlite::Error> for OpError {
    fn from(e: rusqlite::Error) -> Self {
        OpError::internal(e)
    }
}
