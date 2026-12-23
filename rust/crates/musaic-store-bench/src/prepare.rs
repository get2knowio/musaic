//! `prepare`: scan the generated collection into a catalog, add what a used
//! catalog holds, and keep the reference answers.

use std::path::{Path, PathBuf};

use musaic_core::{Album, TrackArtist};
use musaic_scan::{TrackOrder, py_resolve, scan_library};
use serde_json::{Value, json};

use crate::fixture::{self, Facts, Params};
use crate::scratch;
use crate::stores::{Input, Workload, sqlite};
use crate::{Result, text};

/// The scanned albums as JSON, with the two columns their API form leaves out.
pub fn albums_to_json(albums: &[Album]) -> Result<Value> {
    albums
        .iter()
        .map(|a| {
            let mut value = serde_json::to_value(a).map_err(text)?;
            value["track_discs"] = json!(a.track_discs);
            value["tag_disc_total"] = json!(a.tag_disc_total);
            Ok(value)
        })
        .collect::<Result<Vec<_>>>()
        .map(Value::Array)
}

pub fn albums_from_json(value: &Value) -> Result<Vec<Album>> {
    let string = |v: &Value| v.as_str().map(str::to_owned);
    let numbers = |v: &Value| -> Vec<Option<i64>> {
        v.as_array()
            .map(|a| a.iter().map(Value::as_i64).collect())
            .unwrap_or_default()
    };
    let list = value.as_array().ok_or("the albums are not a list")?;
    list.iter()
        .map(|a| {
            let need = |key: &str| string(&a[key]).ok_or_else(|| format!("an album has no {key}"));
            Ok(Album {
                id: need("id")?,
                path: need("path")?,
                dir_name: need("dir_name")?,
                title: string(&a["title"]),
                artist: string(&a["artist"]),
                album_artist: string(&a["album_artist"]),
                year: string(&a["year"]),
                genre: string(&a["genre"]),
                track_count: a["track_count"].as_u64().unwrap_or(0) as usize,
                total_seconds: a["total_seconds"].as_f64().unwrap_or(0.0),
                has_embedded_cover: a["has_embedded_cover"].as_bool().unwrap_or(false),
                cover_file: string(&a["cover_file"]),
                sample_track: need("sample_track")?,
                dir_mtime: a["dir_mtime"].as_f64().unwrap_or(0.0),
                dir_artist: string(&a["dir_artist"]),
                dir_album: string(&a["dir_album"]),
                is_compilation: a["is_compilation"].as_bool().unwrap_or(false),
                disc_number: a["disc_number"].as_i64(),
                disc_total: a["disc_total"].as_i64(),
                sample_rate: a["sample_rate"].as_u64().map(|n| n as u32),
                bits_per_sample: a["bits_per_sample"].as_u64().map(|n| n as u8),
                channels: a["channels"].as_u64().map(|n| n as u8),
                track_numbers: numbers(&a["track_numbers"]),
                album_artist_sort: string(&a["album_artist_sort"]),
                artist_sort: string(&a["artist_sort"]),
                album_sort: string(&a["album_sort"]),
                track_artists: a["track_artists"]
                    .as_array()
                    .map(|list| {
                        list.iter()
                            .map(|t| TrackArtist {
                                filename: string(&t["filename"]).unwrap_or_default(),
                                artist: string(&t["artist"]).unwrap_or_default(),
                                artist_sort: string(&t["artist_sort"]).unwrap_or_default(),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                track_discs: (!a["track_discs"].is_null()).then(|| numbers(&a["track_discs"])),
                tag_disc_total: a["tag_disc_total"].as_i64(),
            })
        })
        .collect()
}

pub fn write_json(path: &Path, value: &Value) -> Result<()> {
    std::fs::write(path, format!("{value}\n")).map_err(text)
}

pub fn read_json(path: &Path) -> Result<Value> {
    let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&data).map_err(text)
}

fn digest_of(content: &Value) -> String {
    crate::canonical::digest([crate::canonical::to_text(content).as_str()])
}

/// What `prepare` wrote, read back.
pub struct Prepared {
    pub work: PathBuf,
    /// The folder of the SQLite catalog the copies are made from.
    pub master: PathBuf,
    library: String,
    facts: Facts,
}

impl Prepared {
    pub fn open(work: &Path) -> Result<Self> {
        let work = scratch::open(work)?;
        let catalog = read_json(&work.join("catalog.json"))?;
        let strings = |v: &Value| -> Vec<String> {
            v.as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|s| s.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default()
        };
        let field = |key: &str| catalog[key].as_str().unwrap_or_default().to_owned();
        Ok(Self {
            master: work.join("catalog"),
            library: field("library"),
            facts: Facts {
                missing: strings(&catalog["missing"]),
                queued: strings(&catalog["queued"]),
                principal: field("principal"),
                check_id: field("check_id"),
                epoch: field("epoch"),
            },
            work,
        })
    }

    /// That the catalog still holds what `prepare` wrote.
    pub fn verify(&self) -> Result<()> {
        let held = read_json(&self.work.join("catalog.json"))?;
        let content = sqlite::content(&self.master.join("library.db"))?;
        let candidate = crate::stores::redb::content(&self.master.join("catalog.redb"))?;
        for content in [content, candidate] {
            if held["content_digest"].as_str() != Some(digest_of(&content).as_str()) {
                return Err("a catalog is not the one that was prepared: prepare again".into());
            }
        }
        Ok(())
    }

    /// The inputs of the workloads. The albums of the scan's save are read
    /// only for it, so that they add to no other workload's memory.
    pub fn input(&self, workload: Workload) -> Result<Input> {
        let scanned = if workload == Workload::SnapshotSave {
            albums_from_json(&read_json(&self.work.join("scanned.json"))?)?
        } else {
            Vec::new()
        };
        Ok(Input::from_facts(&self.library, &scanned, &self.facts))
    }

    pub fn reference(&self, workload: Workload) -> Result<Value> {
        read_json(
            &self
                .work
                .join("reference")
                .join(format!("{}.json", workload.id())),
        )
    }
}

/// Build the catalog of `library` (made by the bench generator) under `work`.
pub fn prepare(library: &Path, work: &Path) -> Result<()> {
    let work = scratch::claim(work)?;
    if !library.join(".bench-library").is_file() {
        return Err(format!(
            "refused: {} holds no generated collection (no .bench-library)",
            library.display()
        ));
    }
    let root = py_resolve(library);
    let scanned = scan_library(&root, TrackOrder::default());
    let root = root.to_string_lossy().into_owned();
    let master = work.join("catalog");
    let _ = std::fs::remove_dir_all(&master);
    // What `run` recorded was about the catalog that goes.
    for old in ["samples.jsonl", "failed.json", "sizes.json"] {
        let _ = std::fs::remove_file(work.join(old));
    }
    std::fs::create_dir_all(&master).map_err(text)?;
    std::fs::create_dir_all(work.join("reference")).map_err(text)?;
    let path = master.join("library.db");
    let (db, _) = musaic_db::Db::open_or_create(&path).map_err(text)?;
    drop(db);
    let mut conn = musaic_db::open_connection(&path).map_err(text)?;
    let facts = fixture::generate(
        &mut conn,
        &root,
        &scanned,
        &Params::for_albums(scanned.len()),
        1,
    )?;
    drop(conn);
    musaic_db::checkpoint_on_close(&path, musaic_db::BUSY_TIMEOUT).map_err(text)?;
    write_json(&work.join("scanned.json"), &albums_to_json(&scanned)?)?;

    let tables = sqlite::dump(&path)?;
    let mut rows = serde_json::Map::new();
    let mut empty = Vec::new();
    for (name, table) in &tables {
        if table.is_empty() {
            empty.push(name.clone());
        } else {
            rows.insert(name.clone(), json!(table.len()));
        }
    }
    let content = crate::canonical::summarize(tables, &facts.epoch);
    let digest = digest_of(&content);
    write_json(
        &work.join("catalog.json"),
        &json!({
            "library": root,
            "albums": scanned.len(),
            "content_digest": digest,
            "rows": rows,
            "empty_tables": empty,
            "missing": facts.missing,
            "queued": facts.queued,
            "principal": facts.principal,
            "check_id": facts.check_id,
            "epoch": facts.epoch,
        }),
    )?;

    // The candidate's file is filled from this one, never generated again.
    crate::stores::redb::fill(&path, &master.join("catalog.redb"))?;

    let input = Input::from_facts(&root, &scanned, &facts);
    for workload in Workload::ALL {
        let mut store = sqlite::Sqlite::default();
        let answer = crate::run::answer(&mut store, workload, &input, &work, &master)?;
        write_json(
            &work
                .join("reference")
                .join(format!("{}.json", workload.id())),
            &answer,
        )?;
    }
    // Paths are left out of what is kept as evidence.
    eprintln!("prepared {} albums, content digest {digest}", scanned.len());
    Ok(())
}
