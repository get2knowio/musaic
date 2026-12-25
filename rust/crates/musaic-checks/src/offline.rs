//! What a check that uses the network does while the app is offline: it is run
//! only for the albums it can judge without a request
//! ([`Check::judged_without_network`]). The others are left exactly as they
//! are, with their findings open and no inputs recorded, so they are stale and
//! are checked once the app is online again.
//!
//! How many those are is read from the recorded inputs ([`not_checked`]): a
//! Present album without a row has not been looked at. For that to hold, a pass
//! that cannot check an album again drops the row its change made outdated
//! ([`Offline::outdated`]). A result merely past its refresh window keeps its
//! row: the album was checked, and nothing about it has changed.

use std::collections::BTreeSet;

use musaic_db::check_inputs;
use rusqlite::Connection;

use crate::base::{Check, CheckEnv, Granularity};
use crate::inputs::StaleWork;
use crate::registry::Registry;

/// The albums `check` can judge offline: none for a check that has one result
/// for the whole library, which would need every album.
pub fn judged(
    check: &dyn Check,
    conn: &Connection,
    library_path: &str,
) -> Result<BTreeSet<String>, musaic_db::Error> {
    match check.granularity() {
        Granularity::Album => check.judged_without_network(conn, library_path),
        Granularity::Library => Ok(BTreeSet::new()),
    }
}

/// A plan as it can be carried out offline.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Offline {
    pub runnable: Vec<StaleWork>,
    /// By check, the recorded rows that no longer describe their album and
    /// cannot be renewed now.
    pub outdated: Vec<(&'static str, Vec<String>)>,
}

/// Limit `plan` ([`crate::inputs::plan_stale`]) to what needs no network.
pub fn limit(
    conn: &Connection,
    env: &CheckEnv,
    library_path: &str,
    plan: Vec<StaleWork>,
) -> Result<Offline, musaic_db::Error> {
    let mut out = Offline::default();
    for mut work in plan {
        if !work.uses_network {
            out.runnable.push(work);
            continue;
        }
        let Some(check) = env.registry.get(work.check_id) else {
            continue;
        };
        let judged = judged(check.as_ref(), conn, library_path)?;
        let mut outdated = std::mem::take(&mut work.outdated);
        outdated.retain(|a| !judged.contains(a));
        if !outdated.is_empty() {
            out.outdated.push((work.check_id, outdated));
        }
        work.albums.retain(|a| judged.contains(a));
        if !work.albums.is_empty() {
            out.runnable.push(work);
        }
    }
    Ok(out)
}

/// How many Present albums a check has not looked at for want of a network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotChecked {
    pub check_id: String,
    pub albums: u64,
}

/// The checks that cannot look at some Present album of `library_path`
/// offline, in display order, each with the number of those albums. Reads the
/// album ids and the recorded rows' keys, and computes no digest: Review asks
/// on every read.
pub fn not_checked(
    conn: &Connection,
    registry: &Registry,
    library_path: &str,
) -> Result<Vec<NotChecked>, musaic_db::Error> {
    let mut out = Vec::new();
    for check in registry.iter().filter(|c| c.uses_network()) {
        let check_id = check.meta().id;
        let mut waiting: BTreeSet<String> =
            check_inputs::albums_without_row(conn, check_id, library_path)?
                .into_iter()
                .collect();
        for album in judged(check.as_ref(), conn, library_path)? {
            waiting.remove(&album);
        }
        if !waiting.is_empty() {
            out.push(NotChecked {
                check_id: check_id.to_string(),
                albums: waiting.len() as u64,
            });
        }
    }
    Ok(out)
}
