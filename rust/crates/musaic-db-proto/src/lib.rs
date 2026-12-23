//! A prototype of the catalog's measured calls on redb, for judging whether
//! to move. Never shipped: nothing the app links depends on it.
//!
//! A record is one value under a byte key that sorts as its columns do. Every
//! index a query needs is kept by this code: [`Record::indexes`] names them,
//! [`put`] and [`delete`] maintain them, [`Db::check_indexes`] rebuilds them
//! from the records and compares.

mod albums;
mod copy;
mod events;
mod findings;
mod tables;
mod work;

pub use albums::{Saved, ScannedAlbum};
pub use events::{EventPage, EventRead};
pub use findings::{Review, ReviewRequest};
pub use tables::*;
pub use work::{ClaimReply, ClaimRequest, NewRequest, Refusal};

use std::collections::BTreeMap;
use std::path::Path;

use redb::{
    CompactionMode, Durability, ReadTransaction, ReadableDatabase, ReadableTable,
    ReadableTableMetadata, StorageBackend, TableDefinition, WriteTransaction,
};

/// Every table and index: byte keys, byte values.
pub(crate) type Bytes = TableDefinition<'static, &'static [u8], &'static [u8]>;

pub(crate) const fn table(name: &'static str) -> Bytes {
    TableDefinition::new(name)
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Store(String),
    #[error("a record cannot be read: {0}")]
    Corrupt(String),
    #[error("a second record for the unique index {0}")]
    Conflict(&'static str),
    #[error("refused: {0:?}")]
    Refused(Refusal),
}

pub type Result<T> = std::result::Result<T, Error>;

macro_rules! store_error {
    ($($from:ty),*) => {$(
        impl From<$from> for Error {
            fn from(error: $from) -> Self {
                Self::Store(format!("{}: {error}", stringify!($from)))
            }
        }
    )*};
}

store_error!(
    redb::DatabaseError,
    redb::TransactionError,
    redb::TableError,
    redb::StorageError,
    redb::CommitError,
    redb::SetDurabilityError,
    redb::CompactionError
);

#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// `None` = redb's own default.
    pub cache_bytes: Option<usize>,
    /// Save the allocator state with each commit, so that the open after a
    /// crash need not walk the file.
    pub quick_repair: bool,
}

pub struct Db {
    db: redb::Database,
    quick_repair: bool,
}

/// An index entry of a record.
pub struct Index {
    pub table: &'static str,
    pub key: Vec<u8>,
    pub unique: bool,
}

/// A row of one of the tables.
pub trait Record: Sized + Clone + serde::Serialize + serde::de::DeserializeOwned {
    const TABLE: &'static str;
    fn key(&self) -> Vec<u8>;
    fn indexes(&self) -> Vec<Index> {
        Vec::new()
    }
    fn encode(&self) -> Vec<u8>;
    fn decode(input: &[u8]) -> Result<Self>;
}

/// A key made of parts that sorts part by part. Text holds no NUL; numbers
/// are not negative.
#[derive(Default)]
pub(crate) struct Key(Vec<u8>);

impl Key {
    pub(crate) fn text(mut self, part: &str) -> Self {
        self.0.extend_from_slice(part.as_bytes());
        self.0.push(0);
        self
    }

    pub(crate) fn number(mut self, part: i64) -> Self {
        self.0.extend_from_slice(&part.unsigned_abs().to_be_bytes());
        self
    }

    /// Text that sorts backwards.
    pub(crate) fn backwards(mut self, part: &str) -> Self {
        self.0.extend(part.bytes().map(|b| !b));
        self.0.push(0xff);
        self
    }

    pub(crate) fn done(self) -> Vec<u8> {
        self.0
    }

    /// The end of the keys that start with this one.
    pub(crate) fn end(&self) -> Vec<u8> {
        let mut end = self.0.clone();
        end.extend_from_slice(&[0xff; 16]);
        end
    }
}

pub(crate) fn get<R: Record>(
    table: &impl ReadableTable<&'static [u8], &'static [u8]>,
    key: &[u8],
) -> Result<Option<R>> {
    match table.get(key)? {
        Some(value) => Ok(Some(R::decode(value.value())?)),
        None => Ok(None),
    }
}

pub(crate) fn read_one<R: Record>(txn: &ReadTransaction, key: &[u8]) -> Result<Option<R>> {
    get(&txn.open_table(table(R::TABLE))?, key)
}

pub(crate) fn one<R: Record>(txn: &WriteTransaction, key: &[u8]) -> Result<Option<R>> {
    get(&txn.open_table(table(R::TABLE))?, key)
}

/// Write a record and keep its indexes.
pub(crate) fn put<R: Record>(txn: &WriteTransaction, record: &R) -> Result<()> {
    let key = record.key();
    let old = one::<R>(txn, &key)?;
    let new = record.indexes();
    for index in old.iter().flat_map(Record::indexes) {
        if !new
            .iter()
            .any(|n| n.table == index.table && n.key == index.key)
        {
            txn.open_table(table(index.table))?
                .remove(index.key.as_slice())?;
        }
    }
    for index in new {
        let mut held = txn.open_table(table(index.table))?;
        if index.unique
            && held
                .get(index.key.as_slice())?
                .is_some_and(|owner| owner.value() != key.as_slice())
        {
            return Err(Error::Conflict(index.table));
        }
        held.insert(index.key.as_slice(), key.as_slice())?;
    }
    txn.open_table(table(R::TABLE))?
        .insert(key.as_slice(), record.encode().as_slice())?;
    Ok(())
}

/// Remove a record and its index entries.
pub(crate) fn delete<R: Record>(txn: &WriteTransaction, record: &R) -> Result<()> {
    for index in record.indexes() {
        txn.open_table(table(index.table))?
            .remove(index.key.as_slice())?;
    }
    txn.open_table(table(R::TABLE))?
        .remove(record.key().as_slice())?;
    Ok(())
}

/// The primary keys an index names under keys from `from` to `to`.
pub(crate) fn pointers(
    txn: &ReadTransaction,
    index: &'static str,
    from: &[u8],
    to: &[u8],
) -> Result<Vec<Vec<u8>>> {
    let held = txn.open_table(table(index))?;
    let mut out = Vec::new();
    for entry in held.range(from..to)? {
        out.push(entry?.1.value().to_vec());
    }
    Ok(out)
}

fn builder(options: &Options) -> redb::Builder {
    let mut builder = redb::Database::builder();
    if let Some(bytes) = options.cache_bytes {
        builder.set_cache_size(bytes);
    }
    builder
}

impl Db {
    fn ready(db: redb::Database, options: &Options) -> Result<Self> {
        Ok(Self {
            db,
            quick_repair: options.quick_repair,
        })
    }

    /// A new file with every table and index.
    pub fn create(path: &Path, options: &Options) -> Result<Self> {
        let db = Self::ready(builder(options).create(path)?, options)?;
        db.create_tables()?;
        Ok(db)
    }

    pub fn open(path: &Path, options: &Options) -> Result<Self> {
        Self::ready(builder(options).open(path)?, options)
    }

    /// On storage of the caller's: opens what it holds, or creates.
    pub fn with_backend(backend: impl StorageBackend, options: &Options) -> Result<Self> {
        let db = Self::ready(builder(options).create_with_backend(backend)?, options)?;
        db.create_tables()?;
        Ok(db)
    }

    fn create_tables(&self) -> Result<()> {
        self.write(|txn| {
            for name in TABLES.iter().chain(&INDEXES) {
                txn.open_table(table(name))?;
            }
            Ok(())
        })
    }

    /// One transaction: all of `change` is committed, on disk, or nothing.
    pub(crate) fn write<T>(
        &self,
        change: impl FnOnce(&WriteTransaction) -> Result<T>,
    ) -> Result<T> {
        let mut txn = self.db.begin_write()?;
        txn.set_durability(Durability::Immediate)?;
        txn.set_quick_repair(self.quick_repair);
        let out = change(&txn)?;
        txn.commit()?;
        Ok(out)
    }

    pub(crate) fn read(&self) -> Result<ReadTransaction> {
        Ok(self.db.begin_read()?)
    }

    /// Write rows given as objects keyed by the columns, all in one
    /// transaction.
    pub fn import(&self, name: &str, rows: Vec<serde_json::Value>) -> Result<()> {
        self.write(|txn| tables::import(txn, name, rows))
    }

    /// Every record of every table, as objects keyed by column.
    pub fn dump(&self) -> Result<Vec<(String, Vec<serde_json::Value>)>> {
        tables::dump(&self.read()?)
    }

    /// Rebuild every index from the records and compare with the one held.
    pub fn check_indexes(&self) -> Result<()> {
        let txn = self.read()?;
        let mut expected: BTreeMap<&str, BTreeMap<Vec<u8>, Vec<u8>>> = BTreeMap::new();
        for name in INDEXES {
            expected.insert(name, BTreeMap::new());
        }
        tables::indexes(&txn, &mut |index, owner| {
            expected
                .entry(index.table)
                .or_default()
                .insert(index.key, owner);
        })?;
        for (name, expected) in expected {
            let held = txn.open_table(TableDefinition::<&[u8], &[u8]>::new(name))?;
            if held.len()? != expected.len() as u64 {
                return Err(Error::Corrupt(format!(
                    "{name}: {} entries held, {} expected",
                    held.len()?,
                    expected.len()
                )));
            }
            for (key, owner) in expected {
                if held.get(key.as_slice())?.map(|v| v.value().to_vec()) != Some(owner) {
                    return Err(Error::Corrupt(format!("{name}: an entry is wrong")));
                }
            }
        }
        Ok(())
    }

    /// Give back the free space of the file.
    pub fn compact(&mut self) -> Result<()> {
        while self.db.compact(CompactionMode::Maximum)? {}
        Ok(())
    }
}
