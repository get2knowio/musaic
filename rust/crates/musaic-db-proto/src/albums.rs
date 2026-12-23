//! The scan's save and the catalog's first read.

use std::collections::HashSet;

use musaic_core::Album;
use musaic_core::pycompat::json_string;

use crate::{AlbumRow, Db, Error, Key, Library, LibraryEpoch, Record, Result, SchemaVersion};
use crate::{one, pointers, put, read_one};

/// An album as the scan hands it over, its lists already in the stored form.
pub struct ScannedAlbum(AlbumRow);

fn int_list(list: &[Option<i64>]) -> String {
    let items: Vec<String> = list
        .iter()
        .map(|n| n.map_or_else(|| "null".to_owned(), |n| n.to_string()))
        .collect();
    format!("[{}]", items.join(", "))
}

impl ScannedAlbum {
    pub fn new(library: &str, a: &Album) -> Self {
        let artists: Vec<String> = a
            .track_artists
            .iter()
            .map(|t| {
                format!(
                    "{{\"filename\": {}, \"artist\": {}, \"artist_sort\": {}}}",
                    json_string(&t.filename),
                    json_string(&t.artist),
                    json_string(&t.artist_sort)
                )
            })
            .collect();
        Self(AlbumRow {
            id: a.id.clone(),
            library_path: library.to_owned(),
            path: a.path.clone(),
            dir_name: Some(a.dir_name.clone()),
            title: a.title.clone(),
            artist: a.artist.clone(),
            album_artist: a.album_artist.clone(),
            year: a.year.clone(),
            genre: a.genre.clone(),
            track_count: a.track_count as i64,
            total_seconds: a.total_seconds,
            has_embedded_cover: i64::from(a.has_embedded_cover),
            cover_file: a.cover_file.clone(),
            sample_track: a.sample_track.clone(),
            dir_mtime: a.dir_mtime,
            dir_artist: a.dir_artist.clone(),
            dir_album: a.dir_album.clone(),
            is_compilation: i64::from(a.is_compilation),
            disc_number: a.disc_number,
            disc_total: a.disc_total,
            sample_rate: a.sample_rate.map(i64::from),
            bits_per_sample: a.bits_per_sample.map(i64::from),
            channels: a.channels.map(i64::from),
            track_numbers_json: Some(int_list(&a.track_numbers)),
            mb_release_group_mbid: None,
            mb_release_mbid: None,
            mb_match_score: None,
            mb_last_checked_at: None,
            album_artist_sort: a.album_artist_sort.clone(),
            artist_sort: a.artist_sort.clone(),
            album_sort: a.album_sort.clone(),
            track_artists_json: (!artists.is_empty()).then(|| format!("[{}]", artists.join(", "))),
            metadata_ai_acted_on_at: None,
            missing_since: None,
            track_discs_json: a.track_discs.as_deref().map(int_list),
            tag_disc_total: a.tag_disc_total,
        })
    }
}

/// What a save changed, as `albums::SnapshotResult` says it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Saved {
    pub upserted_count: usize,
    pub newly_missing: Vec<String>,
    pub returned: Vec<String>,
    pub inserted: Vec<String>,
}

impl Db {
    /// The first read after opening.
    pub fn epoch(&self) -> Result<String> {
        let row: Option<LibraryEpoch> = read_one(&self.read()?, &Key::default().number(1).done())?;
        row.map(|r| r.epoch)
            .ok_or_else(|| Error::Corrupt("no library epoch".into()))
    }

    pub fn schema_version(&self) -> Result<i64> {
        let row: Option<SchemaVersion> = read_one(&self.read()?, &Key::default().number(1).done())?;
        row.map(|r| r.version)
            .ok_or_else(|| Error::Corrupt("no schema version".into()))
    }

    /// Set the recorded version, as the start-up copy's measurement needs.
    pub fn set_schema_version(&self, version: i64) -> Result<()> {
        self.write(|txn| put(txn, &SchemaVersion { version }))
    }

    /// Persist a scan of `library`: what `albums::save_snapshot` does, in one
    /// transaction.
    pub fn save_snapshot(
        &self,
        library: &str,
        scanned_at: &str,
        now: &str,
        albums: &[ScannedAlbum],
    ) -> Result<Saved> {
        self.write(|txn| {
            put(
                txn,
                &Library {
                    path: library.to_owned(),
                    scanned_at: scanned_at.to_owned(),
                },
            )?;
            let mut saved = Saved {
                upserted_count: albums.len(),
                ..Default::default()
            };
            for ScannedAlbum(album) in albums {
                let mut row = album.clone();
                match one::<AlbumRow>(txn, &row.key())? {
                    // What the scan does not own survives it.
                    Some(held) => {
                        row.mb_release_group_mbid = held.mb_release_group_mbid;
                        row.mb_release_mbid = held.mb_release_mbid;
                        row.mb_match_score = held.mb_match_score;
                        row.mb_last_checked_at = held.mb_last_checked_at;
                        row.metadata_ai_acted_on_at = held.metadata_ai_acted_on_at;
                        row.missing_since = held.missing_since;
                    }
                    None => saved.inserted.push(row.id.clone()),
                }
                put(txn, &row)?;
            }
            let scanned: HashSet<&str> = albums.iter().map(|a| a.0.id.as_str()).collect();
            let prefix = Key::default().text(library);
            let (from, to) = (prefix.end(), Key::default().text(library).done());
            let held: Vec<Vec<u8>> = {
                use redb::ReadableTable;
                let index = txn.open_table(crate::table("ix_albums_library"))?;
                let mut out = Vec::new();
                for entry in index.range(to.as_slice()..from.as_slice())? {
                    out.push(entry?.1.value().to_vec());
                }
                out
            };
            for key in held {
                let Some(mut row) = one::<AlbumRow>(txn, &key)? else {
                    return Err(Error::Corrupt("the library index names no album".into()));
                };
                match (
                    scanned.contains(row.id.as_str()),
                    row.missing_since.is_some(),
                ) {
                    (true, true) => {
                        row.missing_since = None;
                        saved.returned.push(row.id.clone());
                    }
                    (false, false) => {
                        row.missing_since = Some(now.to_owned());
                        saved.newly_missing.push(row.id.clone());
                    }
                    _ => continue,
                }
                put(txn, &row)?;
            }
            Ok(saved)
        })
    }

    /// The album rows of `library`, by the library index.
    pub(crate) fn albums_of(txn: &redb::ReadTransaction, library: &str) -> Result<Vec<AlbumRow>> {
        let prefix = Key::default().text(library);
        let keys = pointers(
            txn,
            "ix_albums_library",
            &Key::default().text(library).done(),
            &prefix.end(),
        )?;
        let table = txn.open_table(crate::table(AlbumRow::TABLE))?;
        keys.iter()
            .map(|key| {
                crate::get(&table, key)?
                    .ok_or_else(|| Error::Corrupt("the library index names no album".into()))
            })
            .collect()
    }
}
