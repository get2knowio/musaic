//! The event history: read by sequence, trimmed by age.

use redb::{ReadableTable, WriteTransaction};

use crate::{
    Audit, Db, Error, Event, EventState, Key, LibraryEpoch, Record, Result, Work, delete, get, one,
    pointers, put, read_one, table,
};

/// One event and the request it is about.
pub type EventRead = (Event, Option<Work>);

/// What a poller reads: the newest position, the pruned one, and every
/// retained row after it, in pages.
pub struct EventPage {
    pub head: i64,
    pub pruned_through: i64,
    pub rows: Vec<EventRead>,
}

fn watermark(txn: &WriteTransaction, through: i64) -> Result<()> {
    let key = Key::default().number(1).done();
    let mut state =
        one::<EventState>(txn, &key)?.ok_or_else(|| Error::Corrupt("no event state".into()))?;
    state.pruned_through = state.pruned_through.max(through);
    put(txn, &state)
}

impl Db {
    pub fn events_read(&self, page: usize) -> Result<EventPage> {
        let txn = self.read()?;
        let one = Key::default().number(1).done();
        let epoch: LibraryEpoch =
            read_one(&txn, &one)?.ok_or_else(|| Error::Corrupt("no library epoch".into()))?;
        // The audit is never trimmed: walking back stops at the newest row of
        // this epoch.
        let mut head = 0;
        for entry in txn.open_table(table(Audit::TABLE))?.iter()?.rev() {
            let audit = Audit::decode(entry?.1.value())?;
            if audit.library_epoch == epoch.epoch {
                head = audit.sequence;
                break;
            }
        }
        let pruned_through = read_one::<EventState>(&txn, &one)?
            .ok_or_else(|| Error::Corrupt("no event state".into()))?
            .pruned_through;
        let events = txn.open_table(table(Event::TABLE))?;
        let requests = txn.open_table(table(Work::TABLE))?;
        let mut rows = Vec::new();
        let mut after = pruned_through;
        loop {
            let from = Key::default().number(after + 1).done();
            let mut taken = 0;
            for entry in events.range(from.as_slice()..)? {
                let event = Event::decode(entry?.1.value())?;
                after = event.sequence;
                if event.library_epoch != epoch.epoch {
                    continue;
                }
                let work = get(&requests, &Key::default().text(&event.work_id).done())?;
                rows.push((event, work));
                taken += 1;
                if taken == page {
                    break;
                }
            }
            if taken < page {
                break;
            }
        }
        Ok(EventPage {
            head,
            pruned_through,
            rows,
        })
    }

    /// Delete the rows committed before `before_ms` and move the watermark,
    /// in one transaction, as `delegation_events::prune` does.
    pub fn prune_events(&self, before_ms: i64) -> Result<usize> {
        let old = pointers(
            &self.read()?,
            "ix_events_by_time",
            &[],
            &Key::default().number(before_ms).done(),
        )?;
        if old.is_empty() {
            return Ok(0);
        }
        self.write(|txn| {
            let mut top = 0;
            let mut gone = 0;
            for key in &old {
                if let Some(event) = one::<Event>(txn, key)? {
                    top = top.max(event.sequence);
                    delete(txn, &event)?;
                    gone += 1;
                }
            }
            watermark(txn, top)?;
            Ok(gone)
        })
    }

    pub fn event_count(&self) -> Result<usize> {
        use redb::ReadableTableMetadata;
        let txn = self.read()?;
        Ok(usize::try_from(txn.open_table(table(Event::TABLE))?.len()?).unwrap_or(usize::MAX))
    }
}
