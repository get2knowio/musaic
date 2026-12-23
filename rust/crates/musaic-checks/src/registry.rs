//! The check registry (`musaic/checks/__init__.py::REGISTRY`), in dispatch
//! and display order.

use std::sync::Arc;

use crate::base::{Check, CheckMeta};
use crate::checks::{
    DuplicateTracks, FilenameMismatch, InconsistentArtistSort, MultiDiscLayout, NoCoverArt,
    TagsOutOfSync, TrackGaps, UnidentifiedAlbum,
};

/// An ordered list of checks. [`Registry::default`] is the Python app's plus
/// multi-disc-layout; tests and hosts may build their own.
#[derive(Clone)]
pub struct Registry {
    checks: Vec<Arc<dyn Check>>,
}

impl Default for Registry {
    /// Foundations first: identification, then tags, track numbers, sort
    /// clusters, cover, duplicates, the multi-disc layout, filenames. The
    /// layout comes before the filenames because converting a set renames
    /// its files and folder.
    fn default() -> Self {
        Registry::new(vec![
            Arc::new(UnidentifiedAlbum),
            Arc::new(TagsOutOfSync),
            Arc::new(TrackGaps),
            Arc::new(InconsistentArtistSort),
            Arc::new(NoCoverArt),
            Arc::new(DuplicateTracks),
            Arc::new(MultiDiscLayout),
            Arc::new(FilenameMismatch),
        ])
    }
}

impl Registry {
    pub fn new(checks: Vec<Arc<dyn Check>>) -> Self {
        Registry { checks }
    }

    /// `checks.get(check_id)`.
    pub fn get(&self, check_id: &str) -> Option<&Arc<dyn Check>> {
        self.checks.iter().find(|c| c.meta().id == check_id)
    }

    /// `checks.all_meta()`.
    pub fn all_meta(&self) -> Vec<&CheckMeta> {
        self.checks.iter().map(|c| c.meta()).collect()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Arc<dyn Check>> {
        self.checks.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every check is classified on purpose: a finding about several albums is
    /// a row of its own in Review, so a new check must say which it emits.
    #[test]
    fn every_check_says_whether_its_findings_concern_several_albums() {
        let across = r#"{"members":[{"album_id":"a"},{"album_id":"b"},{"album_id":"a"}]}"#;
        let one = r#"{"members":[{"album_id":"a"},{"album_id":"a"}]}"#;
        let ab = || Some(vec!["a".to_string(), "b".to_string()]);
        for check in Registry::default().iter() {
            let id = check.meta().id;
            let (several, single) = match id {
                // A cluster is about an artist, whoever its members are.
                "inconsistent-artist-sort" => (ab(), Some(vec!["a".to_string()])),
                // A set in one folder is about that album.
                "multi-disc-layout" => (ab(), None),
                "unidentified-album" | "tags-out-of-sync" | "track-gaps" | "no-cover-art"
                | "duplicate-tracks" | "filename-mismatch" => (None, None),
                other => panic!("{other} is not classified"),
            };
            assert_eq!(check.group_members(Some(across)), several, "{id}");
            assert_eq!(check.group_members(Some(one)), single, "{id}");
        }
    }
}
