//! A scripted assistant that follows the steps of the work-delegation skill
//! over the real tool and event operations (spec 017): cursor, list, poll,
//! claim, renew, complete. Each step is a method of its own, so a test can put
//! anything between any two. It is test code: it shows what the server does
//! for a client that follows the guide, and it is no verified host.
#![allow(dead_code)]

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use musaic_app::ops::agent::Principal;
use musaic_commands::events::{EVENT_REQUESTED, PollParams, PollResult};
use musaic_commands::tools::work::WorkState;
use serde_json::{Value, json};

use super::AgentWorld;

pub struct Listener<'a> {
    pub w: &'a AgentWorld,
    pub principal: Principal,
    cursor: Option<String>,
    handled: HashSet<String>,
    /// The claims it holds, by work id.
    pub held: BTreeMap<String, Value>,
}

/// A new intent gets a new key, across sessions of one pairing too.
static KEYS: AtomicU64 = AtomicU64::new(0);

impl<'a> Listener<'a> {
    pub fn new(w: &'a AgentWorld, pairing: &str) -> Self {
        Listener {
            w,
            principal: w.login(pairing),
            cursor: None,
            handled: HashSet::new(),
            held: BTreeMap::new(),
        }
    }

    pub fn call(&self, tool: &str, body: Value) -> Result<Value, String> {
        self.w
            .call(&self.principal, tool, body)
            .map(|o| o.to_json())
            .map_err(|e| e.code.as_str().to_string())
    }

    fn key(&self, what: &str) -> String {
        let n = KEYS.fetch_add(1, Ordering::Relaxed);
        format!("{}-{what}-{n:04}", self.principal.pairing_id)
    }

    fn raw_poll(&self, cursor: Option<&str>) -> PollResult {
        let params = PollParams {
            name: EVENT_REQUESTED.into(),
            cursor: cursor.map(str::to_string),
            ..Default::default()
        };
        self.w
            .app
            .ops()
            .agent()
            .events_poll(&self.principal, &params)
            .expect("poll")
    }

    /// The first step: where the events start from.
    pub fn take_cursor(&mut self) {
        self.cursor = Some(self.raw_poll(None).cursor);
    }

    pub fn cursor(&self) -> String {
        self.cursor.clone().expect("a cursor was taken")
    }

    /// Starts again from an earlier cursor, as a reconnect may.
    pub fn rewind(&mut self, cursor: String) {
        self.cursor = Some(cursor);
    }

    /// Every queued item, however many pages.
    pub fn list_queued(&self) -> Vec<Value> {
        let (mut items, mut at) = (Vec::new(), None::<String>);
        loop {
            let mut body = json!({"state": WorkState::Queued.as_str(), "limit": 100});
            if let Some(cursor) = &at {
                body["cursor"] = json!(cursor);
            }
            let page = self.call("musaic_work_list", body).expect("list");
            items.extend(page["items"].as_array().unwrap().iter().cloned());
            match page["nextCursor"].as_str() {
                Some(next) => at = Some(next.into()),
                None => return items,
            }
        }
    }

    /// One poll. Gives the work ids of events not handled before, and whether
    /// the history was cut.
    pub fn poll(&mut self) -> (Vec<String>, bool) {
        let page = self.raw_poll(Some(&self.cursor()));
        self.cursor = Some(page.cursor.clone());
        let fresh = page
            .events
            .iter()
            .filter(|e| self.handled.insert(e.event_id.clone()))
            .map(|e| e.data.work_id.clone())
            .collect();
        (fresh, page.truncated)
    }

    /// One claim of at most 25, and how many it won.
    pub fn claim_many(&mut self) -> usize {
        let key = self.key("claim");
        let won = self
            .call("musaic_work_claim_many", json!({"idempotencyKey": key}))
            .expect("claim_many");
        let claims = won["claims"].as_array().unwrap();
        for claim in claims {
            let id = claim["workId"].as_str().unwrap().to_string();
            self.held.insert(id, claim.clone());
        }
        claims.len()
    }

    /// Claims one item, unless it holds it already.
    pub fn claim(&mut self, work: &str) -> Result<(), String> {
        if self.held.contains_key(work) {
            return Ok(());
        }
        let key = self.key("claim");
        let claim = self.call(
            "musaic_work_claim",
            json!({"workId": work, "idempotencyKey": key}),
        )?;
        self.held.insert(work.into(), claim);
        Ok(())
    }

    fn lease(&self, work: &str) -> Value {
        let c = &self.held[work];
        json!({"workId": work, "claimGeneration": c["claimGeneration"], "leaseToken": c["leaseToken"]})
    }

    pub fn renew(&self, work: &str) -> Result<Value, String> {
        self.call("musaic_work_renew", self.lease(work))
    }

    pub fn progress(&self, work: &str) -> Result<Value, String> {
        let mut body = self.lease(work);
        body["sequence"] = json!(1);
        body["stage"] = json!("comparing releases");
        self.call("musaic_work_progress", body)
    }

    /// Completes one item with `outcome`: `proposal`, `no_match` or
    /// `needs_input`.
    pub fn complete(&mut self, work: &str, outcome: &str) -> Result<Value, String> {
        let claim = self.held[work].clone();
        let kind = self.call("musaic_work_get", json!({"workId": work}))?["work"]["kind"].clone();
        let recommendation = match outcome {
            "proposal" => json!({"type": "metadata", "identifiers": [],
                "albumFields": {"album_artist": "Fixture Artist"}, "tracks": []}),
            "no_match" => json!({"type": "unresolved", "explanation": "Nothing matched.",
                "question": "Is there another pressing?"}),
            _ => json!({"type": "unresolved", "explanation": "Two pressings fit.",
                "question": "Which pressing is this?"}),
        };
        let key = self.key("complete");
        let mut body = self.lease(work);
        body["idempotencyKey"] = json!(key);
        body["inputDigest"] = claim["inputDigest"].clone();
        body["result"] = json!({
            "schemaVersion": 1, "workId": work, "kind": kind,
            "inputDigest": claim["inputDigest"], "outcome": outcome,
            "confidence": 0.5, "uncertainties": [],
            "evidence": [{"source": "urn:musaic:fixture:sleeve", "claim": "Read from the sleeve.",
                "retrievedAt": "2026-11-22T12:00:00Z", "limitations": []}],
            "recommendation": recommendation,
        });
        let done = self.call("musaic_work_complete", body)?;
        self.held.remove(work);
        Ok(done)
    }

    pub fn fail(&mut self, work: &str, retryable: bool) -> Result<Value, String> {
        let mut body = self.lease(work);
        body["code"] = json!("source_missing");
        body["message"] = json!("Nothing to read");
        body["retryable"] = json!(retryable);
        let done = self.call("musaic_work_fail", body)?;
        self.held.remove(work);
        Ok(done)
    }
}
