//! Which directories under `agent-changes` a start removes: those a crash left
//! without a row, once older than the time rows are kept.

mod common;

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use common::{connect, fresh_db};
use musaic_db::agent::{ChangeRow, insert_change};
use musaic_services::agent_changes::remove_orphans;
use rusqlite::Connection;

const ORPHAN: &str = "ch_0123456789abcdef";

struct World {
    tmp: tempfile::TempDir,
    conn: Connection,
}

impl World {
    fn new() -> World {
        let tmp = tempfile::tempdir().unwrap();
        let conn = connect(&fresh_db(tmp.path()));
        World { tmp, conn }
    }

    fn root(&self) -> PathBuf {
        self.tmp.path().join("agent-changes")
    }

    /// A record's directory as a crash leaves it, written now.
    fn record(&self, id: &str) -> PathBuf {
        let dir = self.root().join(id);
        std::fs::create_dir_all(dir.join("pictures")).unwrap();
        std::fs::write(dir.join("before.json"), "{}").unwrap();
        std::fs::write(dir.join("pictures/one.jpg"), "a picture").unwrap();
        dir
    }

    /// Everything here was written before this cutoff.
    fn remove_older(&self) -> Vec<String> {
        self.remove(SystemTime::now() + Duration::from_secs(60))
    }

    fn remove(&self, cutoff: SystemTime) -> Vec<String> {
        remove_orphans(&self.conn, self.tmp.path(), cutoff)
    }
}

#[test]
fn an_old_directory_without_a_row_is_removed_and_one_with_a_row_stays() {
    let w = World::new();
    assert!(w.remove_older().is_empty(), "there is no folder yet");
    let orphan = w.record(ORPHAN);
    let kept = w.record("ch_fedcba9876543210");
    insert_change(
        &w.conn,
        &ChangeRow {
            id: "ch_fedcba9876543210".into(),
            pairing_id: None,
            proposal_id: "p".into(),
            approval_id: None,
            album_id: "a".into(),
            created_at: "2030-01-01T00:00:00Z".into(),
            state: "recorded".into(),
            before: "{}".into(),
            outcome: None,
            after: None,
            undoes: None,
        },
    )
    .unwrap();
    assert_eq!(w.remove_older(), [ORPHAN]);
    assert!(!orphan.exists());
    assert!(kept.join("before.json").is_file());
}

/// After a restore the row can be in another copy of the database.
#[test]
fn one_recent_file_keeps_the_directory() {
    let w = World::new();
    let dir = w.record(ORPHAN);
    assert!(
        w.remove(SystemTime::now() - Duration::from_secs(60))
            .is_empty()
    );
    let later = SystemTime::now() + Duration::from_secs(3600);
    std::fs::File::options()
        .write(true)
        .open(dir.join("pictures/one.jpg"))
        .unwrap()
        .set_modified(later)
        .unwrap();
    assert!(w.remove_older().is_empty());
    assert!(dir.join("before.json").is_file());
}

#[test]
fn only_the_exact_name_of_a_change_is_looked_at() {
    let w = World::new();
    let names = [
        "ch_0123456789abcde",
        "ch_0123456789abcdef0",
        "ch_0123456789abcdeg",
        "ch_0123456789ABCDEF",
        "0123456789abcdef",
        "notes",
    ];
    for name in names {
        w.record(name);
    }
    std::fs::write(w.root().join("ch_1111111111111111"), "a file").unwrap();
    assert!(w.remove_older().is_empty());
    for name in names {
        assert!(w.root().join(name).join("before.json").is_file(), "{name}");
    }
    assert!(w.root().join("ch_1111111111111111").is_file());
}

#[test]
fn nothing_is_removed_when_the_rows_cannot_be_read() {
    let w = World::new();
    let dir = w.record(ORPHAN);
    w.conn.execute("DROP TABLE agent_changes", []).unwrap();
    let (removed, lines) = musaic_log::capture(|| w.remove_older());
    assert!(removed.is_empty() && dir.join("before.json").is_file());
    assert_eq!(lines.len(), 1);
    let said = &lines[0].message;
    assert!(said.contains(ORPHAN), "{said}");
    assert!(!said.contains(&*w.tmp.path().to_string_lossy()), "{said}");
}

#[cfg(unix)]
#[test]
fn a_link_is_never_followed() {
    use std::os::unix::fs::symlink;
    let w = World::new();
    let outside = w.tmp.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("theirs"), "kept").unwrap();
    let theirs = |p: &std::path::Path| p.join("theirs").is_file();
    std::fs::create_dir(w.root()).unwrap();
    symlink(&outside, w.root().join(ORPHAN)).unwrap();
    let holds_one = w.record("ch_1111111111111111");
    symlink(&outside, holds_one.join("sidecars")).unwrap();
    assert!(w.remove_older().is_empty());
    assert!(
        theirs(&outside) && theirs(&w.root().join(ORPHAN)) && theirs(&holds_one.join("sidecars"))
    );

    // Nor is the folder of the records itself, when it is one.
    let w = World::new();
    let elsewhere = w.tmp.path().join("elsewhere");
    std::fs::create_dir_all(elsewhere.join(ORPHAN)).unwrap();
    symlink(&elsewhere, w.root()).unwrap();
    assert!(w.remove_older().is_empty());
    assert!(elsewhere.join(ORPHAN).is_dir());
}
