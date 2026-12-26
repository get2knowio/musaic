//! Invented albums with their catalog entries, and what a test of the
//! automation rule asks of the [`World`] (spec 020). Included with `#[path]`
//! beside `dispatch_world.rs`.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use musaic_app::ops::automation::Status;
use musaic_db::automation_runs::{self, DecisionRow, Outcome, Run, RunState};

use crate::world::World;

#[path = "rule_catalog.rs"]
mod invented;
pub use invented::*;

/// An album's stored match: group, release and whether it is chosen.
pub type Anchor = (Option<String>, Option<String>, bool);

impl World {
    /// Intelligent automation chosen and the rule activated.
    pub fn activate(&self) -> Status {
        let ops = self.app.ops();
        ops.settings().set_cleanup_mode("intelligent").unwrap();
        let digest = ops.automation().preview().unwrap().digest;
        ops.automation().activate(&digest).unwrap()
    }

    /// A world with the rule activated, over an empty library.
    pub fn ruled() -> World {
        let w = World::off_with(true);
        w.activate();
        w
    }

    /// Put an invented album in the library and its releases in the catalog.
    pub fn invent(&self, title: &str, kind: Kind) {
        invented::build(&self.lib, title);
        let mut answers = self.service.2.answers.lock().unwrap();
        for (request, response) in catalog(title, kind) {
            answers.insert(request.replay_key(), response);
        }
    }

    /// The catalog fails for the search of `title`, or answers again.
    pub fn failing(&self, title: &str, failing: bool) {
        let url = search_url(title);
        let mut held = self.service.2.failing.lock().unwrap();
        held.retain(|u| *u != url);
        if failing {
            held.push(url);
        }
    }

    /// How often the rule searched for `title`.
    pub fn listed(&self, title: &str) -> usize {
        let url = search_url(title);
        let sent = self.service.2.sent.lock().unwrap();
        sent.iter().filter(|u| **u == url).count()
    }

    pub fn run_of(&self, scan: &str) -> Option<Run> {
        automation_runs::for_scan(&self.conn(), scan).unwrap()
    }

    /// Wait until the scan's run is in `state`.
    pub fn run_in(&self, scan: &str, state: RunState) -> Run {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let run = self.run_of(scan);
            if let Some(run) = run.clone().filter(|r| r.state == state) {
                return run;
            }
            assert!(
                Instant::now() < deadline,
                "not {state:?}: {run:?} {:?}, seen {:?}",
                self.decided(scan),
                self.steps.seen.lock().unwrap()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn ran(&self, scan: &str) -> Run {
        self.run_in(scan, RunState::Done)
    }

    pub fn decisions(&self, scan: &str) -> Vec<DecisionRow> {
        match self.run_of(scan) {
            Some(run) => automation_runs::decisions(&self.conn(), &run.id).unwrap(),
            None => Vec::new(),
        }
    }

    /// Each album's outcome and reason, by its title.
    pub fn decided(&self, scan: &str) -> BTreeMap<String, (Option<Outcome>, Option<String>)> {
        self.decisions(scan)
            .into_iter()
            .map(|d| {
                let title = d.title.clone();
                (title, (d.outcome, d.reason))
            })
            .collect()
    }

    pub fn outcome(&self, scan: &str, title: &str) -> Option<Outcome> {
        self.decided(scan).get(title).and_then(|d| d.0)
    }

    pub fn anchor(&self, title: &str) -> Anchor {
        self.conn()
            .query_row(
                "SELECT mb_release_group_mbid, mb_release_mbid, mb_anchor_chosen FROM albums
                 WHERE dir_name = ?1",
                [dir(title)],
                |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0)),
            )
            .unwrap()
    }

    /// How many releases a rule confirmed.
    pub fn confirmations(&self) -> i64 {
        self.count("SELECT COUNT(*) FROM release_confirmations WHERE confirmed_by = 'rule'")
    }

    /// The rule's confirmation of `title`'s one fitting release.
    pub fn is_confirmed(&self, title: &str) -> bool {
        self.anchor(title) == (Some(group_id(title)), Some(release_id(title, 2)), true)
    }
}
