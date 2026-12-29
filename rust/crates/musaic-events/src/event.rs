//! Event types (`musaic/library_events.py`) and their relay payload
//! (`musaic/services/library_events_relay.py::_event_to_payload` +
//! `services/sse.py::sse_event`).
//!
//! Python models events as a frozen-dataclass hierarchy:
//!
//! ```text
//! Event ─┬─ AlbumScopedEvent ─┬─ AlbumTagsChanged(album_id, fields)
//!        │                    ├─ AlbumCoverChanged(album_id)
//!        │                    ├─ AlbumMbAnchorSet(album_id, source)
//!        │                    ├─ TrackFingerprinted(album_id, filenames)
//!        │                    ├─ AlbumDeleted(album_id)
//!        │                    └─ AlbumMarkedMissing(album_id, missing_since)
//!        ├─ AlbumRenamed(old_album_id, new_album_id)
//!        ├─ LibraryScanCompleted(album_count)
//!        ├─ BulkBatchCompleted()
//!        ├─ LibraryScanStopped(reason, album_count)   (not in the Python app)
//!        ├─ SettingsChanged(keys)                      (not in the Python app)
//!        ├─ ChecksRerunFinished(checks, failed, album_ids)   (not in the Python app)
//!        ├─ AgentStateChanged(what, ids)                (not in the Python app)
//!        ├─ AlbumSaveChanged(save_id, album_id)         (not in the Python app)
//!        ├─ AlbumBatchChanged(batch_id)                 (not in the Python app)
//!        ├─ ScanResearchChanged(scan_id)                (not in the Python app)
//!        ├─ AutomationChanged(run_id)                   (not in the Python app)
//!        ├─ CoverRuleChanged(run_id)                    (not in the Python app)
//!        ├─ AlbumMatchRefreshed(album_id)               (not in the Python app)
//!        └─ CoverAttemptsChanged(ids)                   (not in the Python app)
//! ```
//!
//! `LibraryScanStopped` is new (deliberate change): a scan that ended
//! without saving (aborted by the sanity check, cancelled, failed) publishes
//! it instead of `LibraryScanCompleted`, so nothing reruns after a scan
//! that changed nothing, while subscribers still learn that the scan ended
//! and why. `reason` is `vanish_ratio_exceeded`, `cancelled` or `error`.
//!
//! `SettingsChanged` is new too (deliberate change): a settings write
//! publishes it with the names of the settings it wrote (never a value), so
//! the background check sweep can mark the checks whose results depend on
//! one of them (templates, the AcoustID key) stale.
//!
//! `ChecksRerunFinished` is new too (deliberate change): published once when
//! a batch of check runs has finished and its findings are written (a
//! post-scan or rename rerun, a background sweep pass, a user-started run).
//! The relay forwards it after the findings are in the database, which the
//! event that caused the rerun cannot promise (that one reaches the UI first).
//! It carries references only: the ids of the checks that ran, the ones whose
//! run failed, and the albums the batch was limited to (empty: the whole
//! library; also used when the list would be long, see
//! `musaic_checks::RERUN_ALBUM_LIST_MAX`). Nothing subscribes to it but the
//! relay: it never starts a rerun and never wakes the check sweep.
//!
//! `AgentStateChanged` is new too (deliberate change, the agent bridge):
//! published when a pairing, an approval card or an agent's activity log
//! changed, so the desktop refreshes Settings → Agents and the Review inbox.
//! `what` is `pairings`, `approvals` or `activity`; `ids` are references
//! (pairing or approval ids), never a secret, a token or an argument value.
//! Like `ChecksRerunFinished` it is a report: no rerun subscriber and no
//! findings notification and no check sweep wake either; only the relay carries
//! it.
//!
//! `AlbumMatchRefreshed` is new too (deliberate change): a lookup asked
//! MusicBrainz again about an album's stored match and renewed its time or
//! score, the release staying the same. `AlbumMbAnchorSet` would claim another
//! match, and rerun checks and reload the UI for it. This one only wakes the
//! check sweep, which reads that row.
//!
//! `CoverAttemptsChanged` is new too (deliberate change): a request to find a
//! cover ended or is asked again, or old research was removed. no-cover-art
//! reads those attempts, so it wakes the check sweep, and does nothing else.
//! `AgentStateChanged(work)` goes with it for the UI, and also reports every
//! claim, lease renewal and progress report, which no check reads: a pass of
//! the sweep reads the whole library to find that nothing is to do.
//!
//! Here the concrete classes are one enum ([`Event`]); the two abstract
//! classes become [`Topic::Event`] / [`Topic::AlbumScoped`], and
//! [`EventKind::mro`] reproduces the method resolution order the bus walks.

use std::fmt;

use musaic_core::pycompat::json_string;

/// Which agent state an [`Event::AgentStateChanged`] reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AgentWhat {
    Pairings,
    Approvals,
    Activity,
    /// The recorded changes (an undo marked one `undone`).
    Changes,
    Work,
    Operations,
    /// What a paired host negotiated or last did changed (diagnostics).
    Hosts,
}

impl AgentWhat {
    pub fn as_str(self) -> &'static str {
        match self {
            AgentWhat::Pairings => "pairings",
            AgentWhat::Approvals => "approvals",
            AgentWhat::Activity => "activity",
            AgentWhat::Changes => "changes",
            AgentWhat::Work => "work",
            AgentWhat::Operations => "operations",
            AgentWhat::Hosts => "hosts",
        }
    }

    pub fn parse(s: &str) -> Option<AgentWhat> {
        [
            AgentWhat::Pairings,
            AgentWhat::Approvals,
            AgentWhat::Activity,
            AgentWhat::Changes,
            AgentWhat::Work,
            AgentWhat::Operations,
            AgentWhat::Hosts,
        ]
        .into_iter()
        .find(|w| w.as_str() == s)
    }
}

/// One published library event. Variant and field order follow the
/// dataclass declarations; inherited `album_id` comes first, as in
/// `dataclasses.fields()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    AlbumTagsChanged {
        album_id: String,
        fields: Vec<String>,
    },
    AlbumCoverChanged {
        album_id: String,
    },
    AlbumRenamed {
        old_album_id: String,
        new_album_id: String,
    },
    AlbumMbAnchorSet {
        album_id: String,
        source: String,
    },
    TrackFingerprinted {
        album_id: String,
        filenames: Vec<String>,
    },
    AlbumDeleted {
        album_id: String,
    },
    AlbumMarkedMissing {
        album_id: String,
        missing_since: String,
    },
    LibraryScanCompleted {
        album_count: i64,
        /// The scan's record (spec 018); empty when the event names none.
        scan_id: String,
    },
    BulkBatchCompleted,
    LibraryScanStopped {
        reason: String,
        album_count: i64,
    },
    SettingsChanged {
        keys: Vec<String>,
    },
    ChecksRerunFinished {
        checks: Vec<String>,
        failed: Vec<String>,
        album_ids: Vec<String>,
    },
    AgentStateChanged {
        what: AgentWhat,
        ids: Vec<String>,
    },
    /// An album save moved on (spec 014): a report, with references only.
    /// Not album-scoped, so no subscriber of an album's changes takes it.
    AlbumSaveChanged {
        save_id: String,
        album_id: String,
    },
    /// An approved batch moved on (spec 016): a report, the id only.
    AlbumBatchChanged {
        batch_id: String,
    },
    /// What became of a scan's research changed (spec 019): a report, the id
    /// only.
    ScanResearchChanged {
        scan_id: String,
    },
    /// A run of the automation rule moved on (spec 020): a report, the id
    /// only.
    AutomationChanged {
        run_id: String,
    },
    /// A run of the cover rule moved on (spec 021): a report, the id only.
    CoverRuleChanged {
        run_id: String,
    },
    /// A lookup read an album's stored match from MusicBrainz again and
    /// renewed its time or score; the release is the one it was. Not
    /// album-scoped: no memo is out of date and no rerun is due, but the
    /// check sweep has to know, as the checks read the match's row.
    AlbumMatchRefreshed {
        album_id: String,
    },
    /// The attempts to find covers that a check reads changed: a cover
    /// request ended or is asked again, or research was removed. `ids` are
    /// the requests or old records; empty when any may have changed.
    CoverAttemptsChanged {
        ids: Vec<String>,
    },
}

/// The concrete event class, without its data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum EventKind {
    AlbumTagsChanged,
    AlbumCoverChanged,
    AlbumRenamed,
    AlbumMbAnchorSet,
    TrackFingerprinted,
    AlbumDeleted,
    AlbumMarkedMissing,
    LibraryScanCompleted,
    BulkBatchCompleted,
    LibraryScanStopped,
    SettingsChanged,
    ChecksRerunFinished,
    AgentStateChanged,
    AlbumSaveChanged,
    AlbumBatchChanged,
    ScanResearchChanged,
    AutomationChanged,
    CoverRuleChanged,
    AlbumMatchRefreshed,
    CoverAttemptsChanged,
}

/// What a subscriber registers for: one concrete class, or one of the two
/// abstract bases (`Event` = every event, `AlbumScopedEvent` = every event
/// that carries a single `album_id`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Topic {
    Kind(EventKind),
    AlbumScoped,
    Event,
}

impl EventKind {
    pub const ALL: [EventKind; 20] = [
        EventKind::AlbumTagsChanged,
        EventKind::AlbumCoverChanged,
        EventKind::AlbumRenamed,
        EventKind::AlbumMbAnchorSet,
        EventKind::TrackFingerprinted,
        EventKind::AlbumDeleted,
        EventKind::AlbumMarkedMissing,
        EventKind::LibraryScanCompleted,
        EventKind::BulkBatchCompleted,
        EventKind::LibraryScanStopped,
        EventKind::SettingsChanged,
        EventKind::ChecksRerunFinished,
        EventKind::AgentStateChanged,
        EventKind::AlbumSaveChanged,
        EventKind::AlbumBatchChanged,
        EventKind::ScanResearchChanged,
        EventKind::AutomationChanged,
        EventKind::CoverRuleChanged,
        EventKind::AlbumMatchRefreshed,
        EventKind::CoverAttemptsChanged,
    ];

    /// The Python class name: the SSE `event:` name.
    pub fn name(self) -> &'static str {
        match self {
            EventKind::AlbumTagsChanged => "AlbumTagsChanged",
            EventKind::AlbumCoverChanged => "AlbumCoverChanged",
            EventKind::AlbumRenamed => "AlbumRenamed",
            EventKind::AlbumMbAnchorSet => "AlbumMbAnchorSet",
            EventKind::TrackFingerprinted => "TrackFingerprinted",
            EventKind::AlbumDeleted => "AlbumDeleted",
            EventKind::AlbumMarkedMissing => "AlbumMarkedMissing",
            EventKind::LibraryScanCompleted => "LibraryScanCompleted",
            EventKind::BulkBatchCompleted => "BulkBatchCompleted",
            EventKind::LibraryScanStopped => "LibraryScanStopped",
            EventKind::SettingsChanged => "SettingsChanged",
            EventKind::ChecksRerunFinished => "ChecksRerunFinished",
            EventKind::AgentStateChanged => "AgentStateChanged",
            EventKind::AlbumSaveChanged => "AlbumSaveChanged",
            EventKind::AlbumBatchChanged => "AlbumBatchChanged",
            EventKind::ScanResearchChanged => "ScanResearchChanged",
            EventKind::AutomationChanged => "AutomationChanged",
            EventKind::CoverRuleChanged => "CoverRuleChanged",
            EventKind::AlbumMatchRefreshed => "AlbumMatchRefreshed",
            EventKind::CoverAttemptsChanged => "CoverAttemptsChanged",
        }
    }

    pub fn from_name(name: &str) -> Option<EventKind> {
        EventKind::ALL.into_iter().find(|k| k.name() == name)
    }

    /// Subclass of `AlbumScopedEvent`?
    pub fn is_album_scoped(self) -> bool {
        !matches!(
            self,
            EventKind::AlbumRenamed
                | EventKind::LibraryScanCompleted
                | EventKind::BulkBatchCompleted
                | EventKind::LibraryScanStopped
                | EventKind::SettingsChanged
                | EventKind::ChecksRerunFinished
                | EventKind::AgentStateChanged
                | EventKind::AlbumSaveChanged
                | EventKind::AlbumBatchChanged
                | EventKind::ScanResearchChanged
                | EventKind::AutomationChanged
                | EventKind::CoverRuleChanged
                | EventKind::AlbumMatchRefreshed
                | EventKind::CoverAttemptsChanged
        )
    }

    /// `type(ev).__mro__` minus `object`: the order `publish()` collects
    /// registrations in before its stable priority sort, so on equal
    /// priority a subclass subscriber runs before a base-class one.
    pub fn mro(self) -> &'static [Topic] {
        macro_rules! scoped {
            ($k:ident) => {
                &[Topic::Kind(EventKind::$k), Topic::AlbumScoped, Topic::Event]
            };
        }
        macro_rules! plain {
            ($k:ident) => {
                &[Topic::Kind(EventKind::$k), Topic::Event]
            };
        }
        match self {
            EventKind::AlbumTagsChanged => scoped!(AlbumTagsChanged),
            EventKind::AlbumCoverChanged => scoped!(AlbumCoverChanged),
            EventKind::AlbumMbAnchorSet => scoped!(AlbumMbAnchorSet),
            EventKind::TrackFingerprinted => scoped!(TrackFingerprinted),
            EventKind::AlbumDeleted => scoped!(AlbumDeleted),
            EventKind::AlbumMarkedMissing => scoped!(AlbumMarkedMissing),
            EventKind::AlbumRenamed => plain!(AlbumRenamed),
            EventKind::LibraryScanCompleted => plain!(LibraryScanCompleted),
            EventKind::BulkBatchCompleted => plain!(BulkBatchCompleted),
            EventKind::LibraryScanStopped => plain!(LibraryScanStopped),
            EventKind::SettingsChanged => plain!(SettingsChanged),
            EventKind::ChecksRerunFinished => plain!(ChecksRerunFinished),
            EventKind::AgentStateChanged => plain!(AgentStateChanged),
            EventKind::AlbumSaveChanged => plain!(AlbumSaveChanged),
            EventKind::AlbumBatchChanged => plain!(AlbumBatchChanged),
            EventKind::ScanResearchChanged => plain!(ScanResearchChanged),
            EventKind::AutomationChanged => plain!(AutomationChanged),
            EventKind::CoverRuleChanged => plain!(CoverRuleChanged),
            EventKind::AlbumMatchRefreshed => plain!(AlbumMatchRefreshed),
            EventKind::CoverAttemptsChanged => plain!(CoverAttemptsChanged),
        }
    }
}

impl Topic {
    /// The Python class name the topic stands for.
    pub fn name(self) -> &'static str {
        match self {
            Topic::Kind(k) => k.name(),
            Topic::AlbumScoped => "AlbumScopedEvent",
            Topic::Event => "Event",
        }
    }

    pub fn from_name(name: &str) -> Option<Topic> {
        match name {
            "Event" => Some(Topic::Event),
            "AlbumScopedEvent" => Some(Topic::AlbumScoped),
            _ => EventKind::from_name(name).map(Topic::Kind),
        }
    }
}

impl fmt::Display for Topic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// One dataclass field value. Every event field is a `str`, an `int` or a
/// `tuple[str, ...]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldValue<'a> {
    Str(&'a str),
    Int(i64),
    StrList(&'a [String]),
}

/// Why [`Event::from_fields`] refused its input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FromFieldsError {
    UnknownEvent(String),
    /// Python would raise `TypeError` (missing required argument).
    Missing(&'static str),
    /// Python would raise `TypeError` (unexpected keyword argument).
    Unexpected(String),
    /// The value is not the declared type. Includes `None`: Python does
    /// not check dataclass field types, Rust does (see the crate docs).
    WrongType(&'static str),
}

impl fmt::Display for FromFieldsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FromFieldsError::UnknownEvent(n) => write!(f, "unknown event class {n:?}"),
            FromFieldsError::Missing(n) => write!(f, "missing required field {n:?}"),
            FromFieldsError::Unexpected(n) => write!(f, "unexpected field {n:?}"),
            FromFieldsError::WrongType(n) => write!(f, "field {n:?} has the wrong type"),
        }
    }
}

impl std::error::Error for FromFieldsError {}

/// A field value handed to [`Event::from_fields`]; mirrors the kwargs a
/// Python producer passes. `Null` exists only so callers can express
/// Python's `None` and see it refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArgValue {
    Null,
    Str(String),
    Int(i64),
    StrList(Vec<String>),
    /// Anything else (a float, a mixed list, a mapping...).
    Other,
}

impl Event {
    pub fn kind(&self) -> EventKind {
        match self {
            Event::AlbumTagsChanged { .. } => EventKind::AlbumTagsChanged,
            Event::AlbumCoverChanged { .. } => EventKind::AlbumCoverChanged,
            Event::AlbumRenamed { .. } => EventKind::AlbumRenamed,
            Event::AlbumMbAnchorSet { .. } => EventKind::AlbumMbAnchorSet,
            Event::TrackFingerprinted { .. } => EventKind::TrackFingerprinted,
            Event::AlbumDeleted { .. } => EventKind::AlbumDeleted,
            Event::AlbumMarkedMissing { .. } => EventKind::AlbumMarkedMissing,
            Event::LibraryScanCompleted { .. } => EventKind::LibraryScanCompleted,
            Event::BulkBatchCompleted => EventKind::BulkBatchCompleted,
            Event::LibraryScanStopped { .. } => EventKind::LibraryScanStopped,
            Event::SettingsChanged { .. } => EventKind::SettingsChanged,
            Event::ChecksRerunFinished { .. } => EventKind::ChecksRerunFinished,
            Event::AgentStateChanged { .. } => EventKind::AgentStateChanged,
            Event::AlbumSaveChanged { .. } => EventKind::AlbumSaveChanged,
            Event::AlbumBatchChanged { .. } => EventKind::AlbumBatchChanged,
            Event::ScanResearchChanged { .. } => EventKind::ScanResearchChanged,
            Event::AutomationChanged { .. } => EventKind::AutomationChanged,
            Event::CoverRuleChanged { .. } => EventKind::CoverRuleChanged,
            Event::AlbumMatchRefreshed { .. } => EventKind::AlbumMatchRefreshed,
            Event::CoverAttemptsChanged { .. } => EventKind::CoverAttemptsChanged,
        }
    }

    /// The SSE event name (`type(ev).__name__`).
    pub fn name(&self) -> &'static str {
        self.kind().name()
    }

    /// `ev.album_id` for `AlbumScopedEvent` subclasses.
    pub fn album_id(&self) -> Option<&str> {
        match self {
            Event::AlbumTagsChanged { album_id, .. }
            | Event::AlbumCoverChanged { album_id }
            | Event::AlbumMbAnchorSet { album_id, .. }
            | Event::TrackFingerprinted { album_id, .. }
            | Event::AlbumDeleted { album_id }
            | Event::AlbumMarkedMissing { album_id, .. } => Some(album_id),
            _ => None,
        }
    }

    /// `dataclasses.fields(ev)` with values, in declaration order.
    pub fn fields(&self) -> Vec<(&'static str, FieldValue<'_>)> {
        use FieldValue::*;
        match self {
            Event::AlbumTagsChanged { album_id, fields } => {
                vec![("album_id", Str(album_id)), ("fields", StrList(fields))]
            }
            Event::AlbumCoverChanged { album_id } | Event::AlbumDeleted { album_id } => {
                vec![("album_id", Str(album_id))]
            }
            Event::AlbumRenamed {
                old_album_id,
                new_album_id,
            } => vec![
                ("old_album_id", Str(old_album_id)),
                ("new_album_id", Str(new_album_id)),
            ],
            Event::AlbumMbAnchorSet { album_id, source } => {
                vec![("album_id", Str(album_id)), ("source", Str(source))]
            }
            Event::TrackFingerprinted {
                album_id,
                filenames,
            } => vec![
                ("album_id", Str(album_id)),
                ("filenames", StrList(filenames)),
            ],
            Event::AlbumMarkedMissing {
                album_id,
                missing_since,
            } => vec![
                ("album_id", Str(album_id)),
                ("missing_since", Str(missing_since)),
            ],
            Event::LibraryScanCompleted {
                album_count,
                scan_id,
            } => {
                let mut fields = vec![("album_count", Int(*album_count))];
                if !scan_id.is_empty() {
                    fields.push(("scan_id", Str(scan_id)));
                }
                fields
            }
            Event::BulkBatchCompleted => vec![],
            Event::LibraryScanStopped {
                reason,
                album_count,
            } => vec![("reason", Str(reason)), ("album_count", Int(*album_count))],
            Event::SettingsChanged { keys } => vec![("keys", StrList(keys))],
            Event::ChecksRerunFinished {
                checks,
                failed,
                album_ids,
            } => vec![
                ("checks", StrList(checks)),
                ("failed", StrList(failed)),
                ("album_ids", StrList(album_ids)),
            ],
            Event::AgentStateChanged { what, ids } => {
                vec![("what", Str(what.as_str())), ("ids", StrList(ids))]
            }
            Event::AlbumSaveChanged { save_id, album_id } => {
                vec![("save_id", Str(save_id)), ("album_id", Str(album_id))]
            }
            Event::AlbumBatchChanged { batch_id } => vec![("batch_id", Str(batch_id))],
            Event::ScanResearchChanged { scan_id } => vec![("scan_id", Str(scan_id))],
            Event::AutomationChanged { run_id } => vec![("run_id", Str(run_id))],
            Event::CoverRuleChanged { run_id } => vec![("run_id", Str(run_id))],
            Event::AlbumMatchRefreshed { album_id } => vec![("album_id", Str(album_id))],
            Event::CoverAttemptsChanged { ids } => vec![("ids", StrList(ids))],
        }
    }

    /// The relay's SSE `data:` line: `json.dumps(payload)` with Python's
    /// defaults (`", "` / `": "` separators, `ensure_ascii=True`), keys in
    /// field order, tuples as lists.
    pub fn payload_json(&self) -> String {
        let mut out = String::from("{");
        for (i, (name, value)) in self.fields().into_iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(&json_string(name));
            out.push_str(": ");
            match value {
                FieldValue::Str(s) => out.push_str(&json_string(s)),
                FieldValue::Int(n) => out.push_str(&n.to_string()),
                FieldValue::StrList(items) => {
                    out.push('[');
                    for (j, s) in items.iter().enumerate() {
                        if j > 0 {
                            out.push_str(", ");
                        }
                        out.push_str(&json_string(s));
                    }
                    out.push(']');
                }
            }
        }
        out.push('}');
        out
    }

    /// Build an event from its class name and keyword arguments, applying the
    /// dataclass defaults (`fields=()`, `filenames=()`, `source=""`,
    /// `missing_since=""`).
    pub fn from_fields<'a>(
        class: &str,
        args: impl IntoIterator<Item = (&'a str, ArgValue)>,
    ) -> Result<Event, FromFieldsError> {
        let kind = EventKind::from_name(class)
            .ok_or_else(|| FromFieldsError::UnknownEvent(class.to_owned()))?;
        let mut args: Vec<(&str, ArgValue)> = args.into_iter().collect();
        let mut take = |name: &'static str| -> Option<ArgValue> {
            let i = args.iter().position(|(k, _)| *k == name)?;
            Some(args.remove(i).1)
        };
        fn s(name: &'static str, v: Option<ArgValue>) -> Result<String, FromFieldsError> {
            match v {
                Some(ArgValue::Str(x)) => Ok(x),
                None => Err(FromFieldsError::Missing(name)),
                Some(_) => Err(FromFieldsError::WrongType(name)),
            }
        }
        fn s_or(name: &'static str, v: Option<ArgValue>) -> Result<String, FromFieldsError> {
            match v {
                None => Ok(String::new()),
                v => s(name, v),
            }
        }
        fn list_or(
            name: &'static str,
            v: Option<ArgValue>,
        ) -> Result<Vec<String>, FromFieldsError> {
            match v {
                None => Ok(Vec::new()),
                Some(ArgValue::StrList(x)) => Ok(x),
                Some(_) => Err(FromFieldsError::WrongType(name)),
            }
        }
        let ev = match kind {
            EventKind::AlbumTagsChanged => Event::AlbumTagsChanged {
                album_id: s("album_id", take("album_id"))?,
                fields: list_or("fields", take("fields"))?,
            },
            EventKind::AlbumCoverChanged => Event::AlbumCoverChanged {
                album_id: s("album_id", take("album_id"))?,
            },
            EventKind::AlbumRenamed => Event::AlbumRenamed {
                old_album_id: s("old_album_id", take("old_album_id"))?,
                new_album_id: s("new_album_id", take("new_album_id"))?,
            },
            EventKind::AlbumMbAnchorSet => Event::AlbumMbAnchorSet {
                album_id: s("album_id", take("album_id"))?,
                source: s_or("source", take("source"))?,
            },
            EventKind::TrackFingerprinted => Event::TrackFingerprinted {
                album_id: s("album_id", take("album_id"))?,
                filenames: list_or("filenames", take("filenames"))?,
            },
            EventKind::AlbumDeleted => Event::AlbumDeleted {
                album_id: s("album_id", take("album_id"))?,
            },
            EventKind::AlbumMarkedMissing => Event::AlbumMarkedMissing {
                album_id: s("album_id", take("album_id"))?,
                missing_since: s_or("missing_since", take("missing_since"))?,
            },
            EventKind::LibraryScanCompleted => match take("album_count") {
                Some(ArgValue::Int(n)) => Event::LibraryScanCompleted {
                    album_count: n,
                    scan_id: s_or("scan_id", take("scan_id"))?,
                },
                None => return Err(FromFieldsError::Missing("album_count")),
                Some(_) => return Err(FromFieldsError::WrongType("album_count")),
            },
            EventKind::BulkBatchCompleted => Event::BulkBatchCompleted,
            EventKind::LibraryScanStopped => Event::LibraryScanStopped {
                reason: s("reason", take("reason"))?,
                album_count: match take("album_count") {
                    Some(ArgValue::Int(n)) => n,
                    None => return Err(FromFieldsError::Missing("album_count")),
                    Some(_) => return Err(FromFieldsError::WrongType("album_count")),
                },
            },
            EventKind::SettingsChanged => Event::SettingsChanged {
                keys: list_or("keys", take("keys"))?,
            },
            EventKind::ChecksRerunFinished => Event::ChecksRerunFinished {
                checks: list_or("checks", take("checks"))?,
                failed: list_or("failed", take("failed"))?,
                album_ids: list_or("album_ids", take("album_ids"))?,
            },
            EventKind::AgentStateChanged => Event::AgentStateChanged {
                what: match take("what") {
                    Some(ArgValue::Str(w)) => {
                        AgentWhat::parse(&w).ok_or(FromFieldsError::WrongType("what"))?
                    }
                    None => return Err(FromFieldsError::Missing("what")),
                    Some(_) => return Err(FromFieldsError::WrongType("what")),
                },
                ids: list_or("ids", take("ids"))?,
            },
            EventKind::AlbumSaveChanged => Event::AlbumSaveChanged {
                save_id: s("save_id", take("save_id"))?,
                album_id: s("album_id", take("album_id"))?,
            },
            EventKind::AlbumBatchChanged => Event::AlbumBatchChanged {
                batch_id: s("batch_id", take("batch_id"))?,
            },
            EventKind::ScanResearchChanged => Event::ScanResearchChanged {
                scan_id: s("scan_id", take("scan_id"))?,
            },
            EventKind::AutomationChanged => Event::AutomationChanged {
                run_id: s("run_id", take("run_id"))?,
            },
            EventKind::CoverRuleChanged => Event::CoverRuleChanged {
                run_id: s("run_id", take("run_id"))?,
            },
            EventKind::AlbumMatchRefreshed => Event::AlbumMatchRefreshed {
                album_id: s("album_id", take("album_id"))?,
            },
            EventKind::CoverAttemptsChanged => Event::CoverAttemptsChanged {
                ids: list_or("ids", take("ids"))?,
            },
        };
        if let Some((k, _)) = args.first() {
            return Err(FromFieldsError::Unexpected((*k).to_owned()));
        }
        Ok(ev)
    }
}

/// One SSE frame as `services/sse.py::sse_event` writes it.
pub fn sse_frame(name: &str, data_json: &str) -> String {
    format!("event: {name}\ndata: {data_json}\n\n")
}

/// The handshake the `/api/library-events/stream` handler yields first
/// (`sse_event("ready", {})`).
pub fn ready_frame() -> String {
    sse_frame("ready", "{}")
}
