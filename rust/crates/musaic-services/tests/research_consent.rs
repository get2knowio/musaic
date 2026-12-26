//! The consent to research after scans (spec 019): the file under the config
//! dir, and the comparison of what was agreed with what holds now.

use std::collections::BTreeSet;
use std::path::Path;

use musaic_services::research_consent::{
    self as consent, Binding, Consent, FILE_NAME, Grant, PausedReason, State, Stored,
};

fn grant(id: &str) -> Grant {
    Grant {
        pairing_id: id.into(),
        rights: vec!["library.read".into(), "proposal.submit".into()],
    }
}

fn agreed(id: &str) -> Consent {
    Consent::new(
        id.into(),
        "2026-03-01T00:00:00Z".into(),
        "/synthetic/library".into(),
        "epoch-1".into(),
        vec![grant("p_b"), grant("p_a")],
    )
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
fn no_file_is_off() {
    let t = tempfile::tempdir().unwrap();
    assert_eq!(consent::load(t.path()), Stored::Off);
    assert!(!consent::pause(t.path(), PausedReason::Restored, "now").unwrap());
    assert!(!t.path().join(FILE_NAME).exists());
}

#[test]
fn a_consent_is_written_and_read_back_and_removed() {
    let t = tempfile::tempdir().unwrap();
    consent::save(t.path(), &agreed("one")).unwrap();
    assert_eq!(loaded(t.path()), agreed("one"));
    assert_eq!(loaded(t.path()).state, State::On);
    // Replacing an existing file works on every platform.
    consent::save(t.path(), &agreed("two")).unwrap();
    assert_eq!(loaded(t.path()).consent_id, "two");
    consent::delete(t.path()).unwrap();
    assert_eq!(consent::load(t.path()), Stored::Off);
    consent::delete(t.path()).unwrap();
}

#[test]
fn an_unreadable_file_or_another_version_is_reported_and_left_as_it_is() {
    let t = tempfile::tempdir().unwrap();
    consent::save(t.path(), &agreed("one")).unwrap();
    let newer = String::from_utf8(bytes(t.path()))
        .unwrap()
        .replace("\"version\": 1", "\"version\": 2");
    assert!(newer.contains("\"version\": 2"));
    for content in [newer.as_str(), "not json", "{}", ""] {
        std::fs::write(t.path().join(FILE_NAME), content).unwrap();
        assert_eq!(consent::load(t.path()), Stored::Unreadable, "{content}");
        assert!(!consent::pause(t.path(), PausedReason::Restored, "now").unwrap());
        assert_eq!(bytes(t.path()), content.as_bytes());
    }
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
    assert_eq!(bytes(t.path()), before);
    assert_eq!(loaded(t.path()).consent_id, "one");
    std::fs::remove_dir(&tmp).unwrap();
    // What a killed write left behind is not read.
    std::fs::write(&tmp, "half a rec").unwrap();
    assert_eq!(loaded(t.path()).consent_id, "one");
    consent::save(t.path(), &agreed("two")).unwrap();
    assert_eq!(loaded(t.path()).consent_id, "two");
}

#[test]
fn a_pause_keeps_what_was_agreed_and_the_first_reason_until_a_new_consent() {
    let t = tempfile::tempdir().unwrap();
    consent::save(t.path(), &agreed("one")).unwrap();
    assert!(consent::pause(t.path(), PausedReason::AssistantsChanged, "first").unwrap());
    let paused = loaded(t.path());
    assert_eq!(
        paused,
        Consent {
            state: State::Paused,
            paused_reason: Some(PausedReason::AssistantsChanged),
            paused_at: Some("first".into()),
            ..agreed("one")
        }
    );
    let before = bytes(t.path());
    assert!(!consent::pause(t.path(), PausedReason::Restored, "second").unwrap());
    assert_eq!(bytes(t.path()), before);
    consent::save(t.path(), &agreed("two")).unwrap();
    let again = loaded(t.path());
    assert_eq!(
        (again.state, again.consent_id.as_str(), again.paused_reason),
        (State::On, "two", None)
    );
}

fn now(epoch: &str, path: Option<&str>, assistants: &[&str]) -> Binding {
    Binding {
        epoch: epoch.into(),
        library_path: path.map(str::to_string),
        assistants: assistants
            .iter()
            .map(|s| s.to_string())
            .collect::<BTreeSet<_>>(),
    }
}

fn same(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

fn differs(epoch: &str, path: Option<&str>, assistants: &[&str]) -> Option<PausedReason> {
    consent::difference(&agreed("one"), &now(epoch, path, assistants), same)
}

#[test]
fn the_same_set_in_any_order_and_the_same_epoch_match() {
    let lib = Some("/synthetic/library");
    assert_eq!(differs("epoch-1", lib, &["p_a", "p_b"]), None);
    // The epoch decides: a respelled folder of the same epoch matches.
    assert_eq!(
        differs("epoch-1", Some("/synthetic/library/"), &["p_b", "p_a"]),
        None
    );
}

#[test]
fn one_assistant_more_or_fewer_or_without_a_right_is_a_change_of_assistants() {
    let lib = Some("/synthetic/library");
    for set in [
        &["p_a", "p_b", "p_c"][..],
        // One revoked, or one that lost a research right: it left the set.
        &["p_a"][..],
        &[][..],
        &["p_a", "p_c"][..],
    ] {
        assert_eq!(
            differs("epoch-1", lib, set),
            Some(PausedReason::AssistantsChanged),
            "{set:?}"
        );
    }
}

#[test]
fn another_epoch_is_a_restore_or_another_library_by_the_folder() {
    let set = &["p_a", "p_b"];
    assert_eq!(
        differs("epoch-2", Some("/synthetic/library"), set),
        Some(PausedReason::Restored)
    );
    assert_eq!(
        differs("epoch-2", Some("/synthetic/library/"), set),
        Some(PausedReason::Restored)
    );
    assert_eq!(
        differs("epoch-2", Some("/synthetic/other"), set),
        Some(PausedReason::LibraryChanged)
    );
    assert_eq!(
        differs("epoch-2", None, set),
        Some(PausedReason::LibraryChanged)
    );
    // The library is looked at first.
    assert_eq!(
        differs("epoch-2", Some("/synthetic/other"), &[]),
        Some(PausedReason::LibraryChanged)
    );
}
