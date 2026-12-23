//! A disk that fills, and writes lost since the last sync, on storage of the
//! test's own.

mod common;

use std::sync::{Arc, Mutex};

use common::{LIBRARY, NOW, fill, request, scanned};
use musaic_db_proto::{ClaimRequest, Db, Error, Options};
use redb::{BackendError, StorageBackend};

const ALBUMS: usize = 40;

#[derive(Debug, Default)]
struct Disk {
    data: Vec<u8>,
    /// What a power cut would leave: the data at the last sync.
    synced: Vec<u8>,
    written: u64,
    /// Bytes that can still be written; `None` = enough.
    room: Option<u64>,
    /// Writes that still succeed before the power goes; `None` = stays.
    power: Option<u64>,
}

#[derive(Debug, Clone, Default)]
struct Memory(Arc<Mutex<Disk>>);

fn failed(why: &str) -> BackendError {
    BackendError::Io(std::io::Error::other(why))
}

impl Memory {
    fn disk(&self) -> std::sync::MutexGuard<'_, Disk> {
        self.0.lock().unwrap()
    }

    /// Another handle's view of the same bytes, with room and power.
    fn again(&self) -> Self {
        let data = self.disk().data.clone();
        Self(Arc::new(Mutex::new(Disk {
            synced: data.clone(),
            data,
            ..Default::default()
        })))
    }
}

impl StorageBackend for Memory {
    fn len(&self) -> Result<u64, BackendError> {
        Ok(self.disk().data.len() as u64)
    }
    fn read(&self, offset: u64, out: &mut [u8]) -> Result<(), BackendError> {
        let disk = self.disk();
        let from = offset as usize;
        let held = disk
            .data
            .get(from..from + out.len())
            .ok_or_else(|| failed("read past the end"))?;
        out.copy_from_slice(held);
        Ok(())
    }
    fn set_len(&self, len: u64) -> Result<(), BackendError> {
        let mut disk = self.disk();
        let more = len.saturating_sub(disk.data.len() as u64);
        if disk.power == Some(0) || disk.room.is_some_and(|room| more > room) {
            return Err(failed("no space"));
        }
        disk.room = disk.room.map(|room| room - more);
        disk.written += more;
        disk.data.resize(len as usize, 0);
        Ok(())
    }
    fn sync_data(&self) -> Result<(), BackendError> {
        let mut disk = self.disk();
        if disk.power == Some(0) {
            return Err(failed("the power is off"));
        }
        disk.synced = disk.data.clone();
        Ok(())
    }
    fn write(&self, offset: u64, data: &[u8]) -> Result<(), BackendError> {
        let mut disk = self.disk();
        let len = data.len() as u64;
        if disk.power == Some(0) || disk.room.is_some_and(|room| len > room) {
            return Err(failed("no space"));
        }
        disk.power = disk.power.map(|writes| writes - 1);
        disk.room = disk.room.map(|room| room - len);
        disk.written += len;
        let from = offset as usize;
        disk.data[from..from + data.len()].copy_from_slice(data);
        Ok(())
    }
}

/// A catalog in memory, closed.
fn catalog() -> Memory {
    let disk = Memory::default();
    let db = Db::with_backend(disk.clone(), &Options::default()).unwrap();
    fill(&db, ALBUMS);
    drop(db);
    disk
}

fn open(disk: &Memory) -> Db {
    Db::with_backend(disk.clone(), &Options::default()).unwrap()
}

fn claim(db: &Db, i: usize) -> Result<(), Error> {
    let id = request(i).0;
    db.claim(&ClaimRequest {
        work_id: &id,
        principal_id: "p",
        idempotency_key: &id,
        request_digest: "r",
        lease_token_hash: "t",
        now: NOW,
    })
    .map(drop)
}

fn save(db: &Db) -> Result<(), Error> {
    db.save_snapshot(LIBRARY, "t1", "t1", &scanned(10..ALBUMS * 20))
        .map(drop)
}

/// The bytes `change` writes when there is room.
fn needs(change: fn(&Db) -> Result<(), Error>) -> u64 {
    let disk = catalog();
    let db = open(&disk);
    let before = disk.disk().written;
    change(&db).unwrap();
    disk.disk().written - before
}

fn fills(change: fn(&Db) -> Result<(), Error>) {
    let all = needs(change);
    assert!(all > 0);
    for room in [0, all / 4, all / 2, all - 1] {
        let disk = catalog();
        let db = open(&disk);
        let before = db.dump().unwrap();
        disk.disk().room = Some(room);
        let failure = change(&db).expect_err("it does not fit").to_string();
        assert!(failure.contains("no space"), "{failure}");
        // The handle is done for until it is opened again.
        let next = db
            .set_schema_version(1)
            .expect_err("after a failed write")
            .to_string();
        assert!(next.contains("Previous I/O error"), "{next}");
        drop(db);
        let db = open(&disk.again());
        db.check_indexes().unwrap();
        assert_eq!(db.dump().unwrap(), before, "with room for {room} of {all}");
    }
}

#[test]
fn a_claim_on_a_full_disk() {
    fills(|db| claim(db, 0));
}

#[test]
fn a_save_on_a_full_disk() {
    fills(save);
}

#[test]
fn a_copy_on_a_full_disk_leaves_the_catalog_alone() {
    let disk = catalog();
    let db = open(&disk);
    let before = db.dump().unwrap();
    for room in [0, 8 * 1024, 64 * 1024] {
        let target = Memory::default();
        let copy = Db::with_backend(target.clone(), &Options::default()).unwrap();
        target.disk().room = Some(room);
        let failure = db.copy_into(&copy, &[]).expect_err("it does not fit");
        assert!(failure.to_string().contains("no space"), "{failure}");
    }
    assert_eq!(db.dump().unwrap(), before);
    db.set_schema_version(24).unwrap();
}

#[test]
fn losing_what_was_not_synced_keeps_every_returned_commit() {
    let mut cut_inside = 0;
    for writes in [0, 1, 3, 8, 13, 21, 34, 55, 89] {
        let disk = catalog();
        let db = open(&disk);
        disk.disk().power = Some(writes);
        let mut returned = 0;
        while returned < ALBUMS && claim(&db, returned).is_ok() {
            returned += 1;
        }
        cut_inside += usize::from(returned < ALBUMS);
        let left = Memory::default();
        {
            let mut held = left.disk();
            held.data = disk.disk().synced.clone();
            held.synced = held.data.clone();
        }
        drop(db);
        let db = open(&left);
        db.check_indexes().unwrap();
        for i in 0..ALBUMS {
            let state = db.work(&request(i).0).unwrap().unwrap().state;
            let expected = if i < returned { "claimed" } else { "queued" };
            assert_eq!(state, expected, "request {i}, power for {writes} writes");
        }
    }
    assert!(cut_inside >= 5);
}
