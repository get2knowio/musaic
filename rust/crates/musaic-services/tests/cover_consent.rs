//! The consent to the cover rule (spec 021): its own file under the config
//! dir, with the release rule's states and lapses.

use std::path::Path;

use musaic_services::automation_consent as release;
use musaic_services::cover_consent::{
    self as consent, Binding, Consent, FILE_NAME, LapsedReason, RuleRef, State, Status, Stored,
};
use musaic_services::settings_patch::CleanupMode;

fn rule(version: u32) -> RuleRef {
    RuleRef {
        id: "add-missing-front-cover".into(),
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

fn now_in(mode: CleanupMode) -> Binding {
    Binding {
        epoch: "epoch-1".into(),
        library_path: Some("/synthetic/library".into()),
        intelligent: consent::mode_allows(mode),
        rule: rule(1),
    }
}

fn now() -> Binding {
    now_in(CleanupMode::Assisted)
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

fn bytes(dir: &Path, name: &str) -> Vec<u8> {
    std::fs::read(dir.join(name)).unwrap()
}

#[test]
fn no_file_is_off() {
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
    assert_eq!(FILE_NAME, "cover-rule.json");
    consent::save(t.path(), &agreed("one")).unwrap();
    assert_eq!(loaded(t.path()), agreed("one"));
    assert_eq!(status(t.path(), &now()), Status::Active);
    assert!(consent::delete(t.path()).unwrap());
    assert!(!consent::delete(t.path()).unwrap());
    assert_eq!(consent::load(t.path()), Stored::Absent);
}

#[test]
fn an_unreadable_file_is_reported_and_not_overwritten() {
    let t = tempfile::tempdir().unwrap();
    for content in ["not json", "{}", ""] {
        std::fs::write(t.path().join(FILE_NAME), content).unwrap();
        assert_eq!(status(t.path(), &now()), Status::Unreadable);
        assert!(!consent::pause(t.path()).unwrap());
        assert!(!consent::lapse(t.path(), LapsedReason::Restored).unwrap());
        assert_eq!(bytes(t.path(), FILE_NAME), content.as_bytes());
    }
}

#[test]
fn an_unknown_version_is_unreadable() {
    let t = tempfile::tempdir().unwrap();
    consent::save(t.path(), &agreed("one")).unwrap();
    let mut file: serde_json::Value = serde_json::from_slice(&bytes(t.path(), FILE_NAME)).unwrap();
    file["version"] = serde_json::json!(99);
    std::fs::write(t.path().join(FILE_NAME), file.to_string()).unwrap();
    assert_eq!(consent::load(t.path()), Stored::Unreadable);
}

#[test]
fn a_pause_survives_a_restart() {
    let t = tempfile::tempdir().unwrap();
    consent::save(t.path(), &agreed("one")).unwrap();
    assert!(consent::pause(t.path()).unwrap());
    assert!(!consent::pause(t.path()).unwrap());
    assert_eq!(status(t.path(), &now()), Status::Paused);
    assert!(consent::resume(t.path()).unwrap());
    assert_eq!(status(t.path(), &now()), Status::Active);
}

#[test]
fn resume_never_lifts_a_lapse() {
    let t = tempfile::tempdir().unwrap();
    consent::save(t.path(), &agreed("one")).unwrap();
    assert!(consent::lapse(t.path(), LapsedReason::Restored).unwrap());
    assert!(!consent::resume(t.path()).unwrap());
    assert!(!consent::pause(t.path()).unwrap());
    assert_eq!(loaded(t.path()).state, State::Lapsed);
}

#[test]
fn the_first_lapse_reason_is_kept() {
    let t = tempfile::tempdir().unwrap();
    consent::save(t.path(), &agreed("one")).unwrap();
    assert!(consent::lapse(t.path(), LapsedReason::LibraryChanged).unwrap());
    assert!(!consent::lapse(t.path(), LapsedReason::ModeChanged).unwrap());
    assert_eq!(
        status(t.path(), &now_in(CleanupMode::Manual)),
        Status::Lapsed(LapsedReason::LibraryChanged)
    );
}

#[test]
fn assisted_to_intelligent_is_no_lapse() {
    let t = tempfile::tempdir().unwrap();
    consent::save(t.path(), &agreed("one")).unwrap();
    for mode in [CleanupMode::Assisted, CleanupMode::Intelligent] {
        assert_eq!(status(t.path(), &now_in(mode)), Status::Active, "{mode:?}");
    }
}

#[test]
fn manual_is_a_lapse() {
    let t = tempfile::tempdir().unwrap();
    consent::save(t.path(), &agreed("one")).unwrap();
    assert_eq!(
        status(t.path(), &now_in(CleanupMode::Manual)),
        Status::Lapsed(LapsedReason::ModeChanged)
    );
}

#[test]
fn another_rule_digest_is_a_lapse() {
    let t = tempfile::tempdir().unwrap();
    consent::save(t.path(), &agreed("one")).unwrap();
    let other = Binding {
        rule: rule(2),
        ..now()
    };
    assert_eq!(
        status(t.path(), &other),
        Status::Lapsed(LapsedReason::RuleChanged)
    );
}

#[test]
fn the_two_rules_files_never_touch_each_other() {
    let t = tempfile::tempdir().unwrap();
    release::save(t.path(), &agreed("release")).unwrap();
    let before = bytes(t.path(), release::FILE_NAME);
    consent::save(t.path(), &agreed("cover")).unwrap();
    consent::pause(t.path()).unwrap();
    consent::lapse(t.path(), LapsedReason::Restored).unwrap();
    consent::delete(t.path()).unwrap();
    assert_eq!(bytes(t.path(), release::FILE_NAME), before);

    consent::save(t.path(), &agreed("cover")).unwrap();
    let before = bytes(t.path(), FILE_NAME);
    release::pause(t.path()).unwrap();
    release::delete(t.path()).unwrap();
    assert_eq!(bytes(t.path(), FILE_NAME), before);
}
