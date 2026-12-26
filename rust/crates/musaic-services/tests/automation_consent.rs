//! The consent to the automation rule (spec 020): the file under the config
//! dir, and the status computed from it and what holds now.

use std::path::Path;

use musaic_services::automation_consent::{
    self as consent, Binding, Consent, FILE_NAME, LapsedReason, RuleRef, State, Status, Stored,
};

fn rule(version: u32) -> RuleRef {
    RuleRef {
        id: "confirm-unique-release".into(),
        version,
        digest: format!("digest-{version}"),
    }
}

fn agreed(id: &str) -> Consent {
    Consent::new(
        id.into(),
        "2026-03-01T00:00:00Z".into(),
        "/synthetic/library".into(),
        "epoch-1".into(),
        rule(1),
    )
}

fn now() -> Binding {
    Binding {
        epoch: "epoch-1".into(),
        library_path: Some("/synthetic/library".into()),
        intelligent: true,
        rule: rule(1),
    }
}

fn status(dir: &Path, now: &Binding) -> Status {
    consent::effective(&consent::load(dir), now, |a, b| a == b)
}

fn loaded(dir: &Path) -> Consent {
    match consent::load(dir) {
        Stored::Consent(c) => c,
        other => panic!("{other:?}"),
    }
}

fn bytes(dir: &Path) -> Vec<u8> {
    std::fs::read(dir.join(FILE_NAME)).unwrap()
}

#[test]
fn no_file_is_not_activated() {
    let t = tempfile::tempdir().unwrap();
    assert_eq!(consent::load(t.path()), Stored::Absent);
    assert_eq!(status(t.path(), &now()), Status::NotActivated);
    assert!(!consent::pause(t.path()).unwrap());
    assert!(!consent::resume(t.path()).unwrap());
    assert!(!consent::lapse(t.path(), LapsedReason::Restored).unwrap());
    assert!(!t.path().join(FILE_NAME).exists());
}

#[test]
fn written_and_read_back() {
    let t = tempfile::tempdir().unwrap();
    consent::save(t.path(), &agreed("one")).unwrap();
    assert_eq!(loaded(t.path()), agreed("one"));
    assert_eq!(loaded(t.path()).state, State::Active);
    assert_eq!(status(t.path(), &now()), Status::Active);
    consent::save(t.path(), &agreed("two")).unwrap();
    assert_eq!(loaded(t.path()).consent_id, "two");
    assert!(consent::delete(t.path()).unwrap());
    assert!(!consent::delete(t.path()).unwrap());
    assert_eq!(consent::load(t.path()), Stored::Absent);
}

#[test]
fn an_unreadable_file_is_reported_and_not_overwritten() {
    let t = tempfile::tempdir().unwrap();
    for content in ["not json", "{}", ""] {
        std::fs::write(t.path().join(FILE_NAME), content).unwrap();
        assert_eq!(consent::load(t.path()), Stored::Unreadable, "{content}");
        assert_eq!(status(t.path(), &now()), Status::Unreadable);
        assert!(!consent::pause(t.path()).unwrap());
        assert!(!consent::resume(t.path()).unwrap());
        assert!(!consent::lapse(t.path(), LapsedReason::Restored).unwrap());
        assert_eq!(bytes(t.path()), content.as_bytes());
    }
}

#[test]
fn an_unknown_version_is_unreadable() {
    let t = tempfile::tempdir().unwrap();
    consent::save(t.path(), &agreed("one")).unwrap();
    let newer =
        String::from_utf8(bytes(t.path()))
            .unwrap()
            .replacen("\"version\": 1", "\"version\": 2", 1);
    std::fs::write(t.path().join(FILE_NAME), &newer).unwrap();
    assert_eq!(consent::load(t.path()), Stored::Unreadable, "{newer}");
    assert_eq!(bytes(t.path()), newer.as_bytes());
}

#[test]
fn a_stopped_write_leaves_the_earlier_file() {
    let t = tempfile::tempdir().unwrap();
    consent::save(t.path(), &agreed("one")).unwrap();
    let before = bytes(t.path());
    // The temporary file cannot be made, so nothing replaces the record.
    let tmp = t.path().join(format!(".{FILE_NAME}.tmp"));
    std::fs::create_dir(&tmp).unwrap();
    assert!(consent::save(t.path(), &agreed("two")).is_err());
    assert!(consent::pause(t.path()).is_err());
    assert_eq!(bytes(t.path()), before);
    std::fs::remove_dir(&tmp).unwrap();
    std::fs::write(&tmp, "half a rec").unwrap();
    assert_eq!(loaded(t.path()).consent_id, "one");
}

#[test]
fn a_pause_survives_a_restart() {
    let t = tempfile::tempdir().unwrap();
    consent::save(t.path(), &agreed("one")).unwrap();
    assert!(consent::pause(t.path()).unwrap());
    assert!(!consent::pause(t.path()).unwrap());
    // All there is to a restart: the file is read again.
    assert_eq!(status(t.path(), &now()), Status::Paused);
    assert!(consent::resume(t.path()).unwrap());
    assert!(!consent::resume(t.path()).unwrap());
    assert_eq!(status(t.path(), &now()), Status::Active);
}

#[test]
fn resume_never_lifts_a_lapse() {
    let t = tempfile::tempdir().unwrap();
    consent::save(t.path(), &agreed("one")).unwrap();
    assert!(consent::pause(t.path()).unwrap());
    assert!(consent::lapse(t.path(), LapsedReason::ModeChanged).unwrap());
    assert!(!consent::resume(t.path()).unwrap());
    assert!(!consent::pause(t.path()).unwrap());
    assert_eq!(
        status(t.path(), &now()),
        Status::Lapsed(LapsedReason::ModeChanged)
    );
}

#[test]
fn the_first_lapse_reason_is_kept() {
    let t = tempfile::tempdir().unwrap();
    consent::save(t.path(), &agreed("one")).unwrap();
    assert!(consent::lapse(t.path(), LapsedReason::Restored).unwrap());
    let before = bytes(t.path());
    assert!(!consent::lapse(t.path(), LapsedReason::LibraryChanged).unwrap());
    assert_eq!(bytes(t.path()), before);
    // What no longer holds now does not replace the written reason.
    let mut other = now();
    other.intelligent = false;
    assert_eq!(
        status(t.path(), &other),
        Status::Lapsed(LapsedReason::Restored)
    );
}

#[test]
fn another_rule_version_is_a_lapse() {
    let t = tempfile::tempdir().unwrap();
    consent::save(t.path(), &agreed("one")).unwrap();
    let mut newer = now();
    newer.rule = rule(2);
    assert_eq!(
        status(t.path(), &newer),
        Status::Lapsed(LapsedReason::RuleChanged)
    );
    // The other ways it no longer holds, decided by the database's epoch
    // first.
    let cases = [
        (
            Binding {
                epoch: "epoch-2".into(),
                ..now()
            },
            LapsedReason::Restored,
        ),
        (
            Binding {
                epoch: "epoch-2".into(),
                library_path: Some("/elsewhere".into()),
                ..now()
            },
            LapsedReason::LibraryChanged,
        ),
        (
            Binding {
                epoch: "epoch-2".into(),
                library_path: None,
                ..now()
            },
            LapsedReason::LibraryChanged,
        ),
        (
            Binding {
                intelligent: false,
                ..now()
            },
            LapsedReason::ModeChanged,
        ),
    ];
    for (binding, reason) in cases {
        assert_eq!(status(t.path(), &binding), Status::Lapsed(reason));
    }
    // Computing it wrote nothing.
    assert_eq!(loaded(t.path()), agreed("one"));
}
