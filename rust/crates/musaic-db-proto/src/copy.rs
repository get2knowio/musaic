//! A copy of the catalog without its secret settings, from one snapshot.

use std::path::Path;

use redb::{ReadableDatabase, ReadableTable};

use crate::{Db, Options, Record, Result, Setting, TABLES, table, tables};

impl Db {
    /// Write every record but the settings named in `secrets` into a new file
    /// at `target`, whose handle has `options` (and a cache of its own).
    pub fn copy_to(&self, target: &Path, options: &Options, secrets: &[&str]) -> Result<()> {
        self.copy_into(&Db::create(target, options)?, secrets)
    }

    /// [`Db::copy_to`] into an empty catalog of the caller's.
    pub fn copy_into(&self, copy: &Db, secrets: &[&str]) -> Result<()> {
        let from = self.db.begin_read()?;
        copy.write(|to| {
            for name in TABLES.iter().chain(&tables::INDEXES) {
                let rows = from.open_table(table(name))?;
                let mut into = to.open_table(table(name))?;
                for entry in rows.iter()? {
                    let (key, value) = entry?;
                    if *name == Setting::TABLE
                        && secrets.contains(&Setting::decode(value.value())?.key.as_str())
                    {
                        continue;
                    }
                    into.insert(key.value(), value.value())?;
                }
            }
            Ok(())
        })
    }
}
