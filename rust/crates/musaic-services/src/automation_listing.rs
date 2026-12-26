//! The rule's listing of the releases that could be an album (spec 020).
//!
//! One release looks unique only among the releases read, so the listing says
//! when it may not have read them all. It reads the album's observed group and
//! every group of the name search whose artist and title agree, every page of
//! each, and asks for nothing else: no ranking, no group lookup, no artwork.
//! What the search does not find cannot be excluded.

use std::collections::{BTreeSet, HashSet};

use musaic_net::{MusicBrainzClient, Transport};
use musaic_resolve::compare::{Edition, parse_editions_page};
use musaic_resolve::find_release::parse_release_group;
use musaic_resolve::resolver::is_mbid;
use musaic_resolve::unique_fit::agrees;
use serde_json::Value;

use crate::editions::{Failed, parse_failed, search};

/// Releases read over all groups.
pub const MAX_RELEASES: usize = 100;

/// What to list.
pub struct ListingRequest<'a> {
    /// The names a release group has to agree with, and the search words.
    pub artist: &'a str,
    pub title: &'a str,
    /// The group the album was matched to, read whatever its name.
    pub observed_group: Option<&'a str>,
    pub blocked: &'a BTreeSet<String>,
}

#[derive(Debug)]
pub struct Listing {
    /// Each release once, with the group it was first seen in.
    pub releases: Vec<Edition>,
    /// There may be releases that were not read.
    pub cut_short: bool,
}

#[derive(Debug)]
pub struct LookupFailed {
    pub why: String,
    pub offline: bool,
}

impl From<Failed> for LookupFailed {
    fn from(f: Failed) -> Self {
        LookupFailed {
            why: f.why,
            offline: f.offline,
        }
    }
}

/// Whether a hit's artist and title agree; `None` when a name that would tell
/// is not given.
fn agreeing(hit: &Value, request: &ListingRequest<'_>) -> Option<bool> {
    let body = serde_json::to_vec(hit).ok()?;
    let names = parse_release_group(&body).ok()?;
    let one = |name: Option<String>, ours: &str| name.map(|n| agrees(&n, ours));
    match (
        one(names.artist, request.artist),
        one(names.title, request.title),
    ) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

/// The groups to read, and whether there may be more that agree: any the
/// search counted and did not list, since hits are not listed in the order in
/// which they agree, and any listed that cannot be told or read.
fn groups<T: Transport + ?Sized>(
    mb: &MusicBrainzClient<&T>,
    request: &ListingRequest<'_>,
) -> Result<(Vec<String>, bool), Failed> {
    let asked = MusicBrainzClient::<&T>::listing_search_request(request.artist, request.title);
    let (hits, count) = search(mb, asked)?;
    let mut out: Vec<String> = request
        .observed_group
        .map(str::to_owned)
        .into_iter()
        .collect();
    let mut more = count.is_none_or(|n| n > hits.len());
    for hit in &hits {
        if agreeing(hit, request) == Some(false) {
            continue;
        }
        match hit["id"].as_str().filter(|id| is_mbid(id)) {
            Some(id) if agreeing(hit, request).is_some() => {
                if !out.iter().any(|g| g == id) {
                    out.push(id.to_owned());
                }
            }
            // A blocked group is not read, whatever it is called.
            Some(id) if request.blocked.contains(id) || out.iter().any(|g| g == id) => {}
            _ => more = true,
        }
    }
    out.retain(|g| !request.blocked.contains(g));
    Ok((out, more))
}

/// List the releases. An error is a lookup that failed, of which nothing is
/// kept.
pub fn list<T: Transport + ?Sized>(
    transport: &T,
    request: &ListingRequest<'_>,
) -> Result<Listing, LookupFailed> {
    let mb: MusicBrainzClient<&T> = MusicBrainzClient::new(transport);
    let (groups, mut cut_short) = groups(&mb, request)?;
    let mut releases: Vec<Edition> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    // Releases read, a release of two groups twice.
    let mut read = 0;
    for group in &groups {
        let mut offset = 0;
        loop {
            if read >= MAX_RELEASES {
                cut_short = true;
                break;
            }
            let body = mb
                .body(MusicBrainzClient::<&T>::editions_request(group, offset))
                .map_err(Failed::from)?;
            let page = parse_editions_page(&body).map_err(parse_failed)?;
            offset += page.listed;
            let mut usable = 0;
            for mut release in page.editions {
                if !is_mbid(&release.release_id) {
                    continue;
                }
                usable += 1;
                if read == MAX_RELEASES {
                    cut_short = true;
                    continue;
                }
                read += 1;
                if seen.insert(release.release_id.clone()) {
                    release.group_id = group.clone();
                    releases.push(release);
                }
            }
            cut_short |= usable < page.listed;
            match page.release_count {
                Some(total) if offset >= total => break,
                Some(_) if page.listed > 0 => {}
                _ => {
                    cut_short = true;
                    break;
                }
            }
        }
    }
    Ok(Listing {
        releases,
        cut_short,
    })
}
