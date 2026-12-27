//! The operations surface: what a face (HTTP, MCP, a test) calls instead of the
//! services. Blocking functions, typed inputs and results, [`OpError`] for every
//! failure; nothing here knows a status code or a wire format. Rules:
//! `specs/001-operations-without-http/contracts/operations-surface.md`.

pub mod agent;
pub mod album_saves;
pub mod analyze;
pub mod apply;
pub mod automation;
pub mod batches;
pub mod checks;
pub mod cover_rule;
pub mod database;
pub mod editions;
pub mod error;
pub mod events;
pub mod fixes;
pub mod jobs;
pub mod library;
pub mod record;
pub mod research;
pub mod review;
pub mod scan;
mod scan_records;
pub mod settings;
pub mod system;
pub mod tags;

pub use error::{Details, OpError, Subject};
pub use events::{Feed, Listening};

use crate::App;

/// The handle a face holds: an [`App`] and one accessor per group.
#[derive(Clone)]
pub struct Ops {
    app: App,
}

impl Ops {
    pub fn system(&self) -> system::System<'_> {
        system::System { app: &self.app }
    }
    pub fn library(&self) -> library::Library<'_> {
        library::Library { app: &self.app }
    }
    pub fn scan(&self) -> scan::Scan<'_> {
        scan::Scan { app: &self.app }
    }
    pub fn settings(&self) -> settings::Settings<'_> {
        settings::Settings { app: &self.app }
    }
    pub fn database(&self) -> database::Database<'_> {
        database::Database { app: &self.app }
    }
    pub fn tags(&self) -> tags::Tags<'_> {
        tags::Tags { app: &self.app }
    }
    pub fn analyze(&self) -> analyze::Analyze<'_> {
        analyze::Analyze { app: &self.app }
    }
    pub fn apply(&self) -> apply::Apply<'_> {
        apply::Apply { app: &self.app }
    }
    pub fn checks(&self) -> checks::Checks<'_> {
        checks::Checks { app: &self.app }
    }
    pub fn fixes(&self) -> fixes::Fixes<'_> {
        fixes::Fixes { app: &self.app }
    }
    pub fn jobs(&self) -> jobs::Jobs<'_> {
        jobs::Jobs { app: &self.app }
    }
    pub fn automation(&self) -> automation::Automation<'_> {
        automation::Automation { app: &self.app }
    }
    pub fn cover_rule(&self) -> cover_rule::CoverRule<'_> {
        cover_rule::CoverRule { app: &self.app }
    }
    pub fn research(&self) -> research::Research<'_> {
        research::Research { app: &self.app }
    }
    pub fn review(&self) -> review::Review<'_> {
        review::Review { app: &self.app }
    }
    pub fn editions(&self) -> editions::Editions<'_> {
        editions::Editions { app: &self.app }
    }
    pub fn album_saves(&self) -> album_saves::AlbumSaves<'_> {
        album_saves::AlbumSaves { app: &self.app }
    }
    pub fn batches(&self) -> batches::Batches<'_> {
        batches::Batches { app: &self.app }
    }
    pub fn agent(&self) -> agent::Agent<'_> {
        agent::Agent { app: &self.app }
    }
}

impl App {
    /// The operations surface over this app.
    pub fn ops(&self) -> Ops {
        Ops { app: self.clone() }
    }
}
