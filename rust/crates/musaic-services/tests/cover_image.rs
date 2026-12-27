//! The front image of a release, fetched, converted and kept (spec 021).
//! A stub transport; nothing goes to the network.

use std::collections::BTreeSet;
use std::io::Cursor;
use std::sync::Mutex;

use musaic_net::{CoverArtClient, CoverError, CoverImage, Request, Response, TransportError};
use musaic_services::album_save::FullCovers;
use musaic_services::cover_images::{ImageError, ImageStore};

const RELEASE: &str = "11111111-2222-4333-8444-555555555555";

/// Answers every request with one reply, and remembers what was asked.
struct Stub {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
    fails: bool,
    asked: Mutex<Vec<String>>,
}

impl Stub {
    fn answering(status: u16, content_type: &'static str, body: Vec<u8>) -> Stub {
        Stub {
            status,
            content_type,
            body,
            fails: false,
            asked: Mutex::default(),
        }
    }

    fn png() -> Stub {
        let mut png = Cursor::new(Vec::new());
        image::RgbImage::from_pixel(8, 8, image::Rgb([1, 120, 200]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        Stub::answering(200, "image/png", png.into_inner())
    }
}

impl musaic_net::Transport for &Stub {
    fn send(&self, request: &Request) -> Result<Response, TransportError> {
        self.asked.lock().unwrap().push(request.url());
        if self.fails {
            return Err(TransportError::Dns {
                host: "coverartarchive.org".into(),
            });
        }
        Ok(Response {
            status: self.status,
            headers: vec![("Content-Type".into(), self.content_type.into())],
            body: self.body.clone(),
        })
    }
}

/// The client over a stub, as the app's covers are.
struct Covers(&'static Stub);

impl FullCovers for Covers {
    fn full_front(&self, release_id: &str) -> Result<CoverImage, CoverError> {
        CoverArtClient::new(self.0).full_front(release_id)
    }
}

fn covers(stub: Stub) -> Covers {
    Covers(Box::leak(Box::new(stub)))
}

fn store() -> (tempfile::TempDir, ImageStore) {
    let t = tempfile::tempdir().unwrap();
    let store = ImageStore::new(t.path());
    (t, store)
}

fn kept(dir: &std::path::Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir.join("cover-images")) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn the_front_of_the_exact_release_is_asked_for_never_the_groups() {
    let (_t, store) = store();
    let c = covers(Stub::png());
    store.fetch(&c, RELEASE).unwrap();
    let asked = c.0.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(
        asked[0].ends_with(&format!("/release/{RELEASE}/front")),
        "{asked:?}"
    );
}

#[test]
fn a_404_is_image_unavailable() {
    let (t, store) = store();
    let c = covers(Stub::answering(404, "text/html", b"none".to_vec()));
    assert!(matches!(
        store.fetch(&c, RELEASE),
        Err(ImageError::Unavailable)
    ));
    assert!(kept(t.path()).is_empty());
}

#[test]
fn a_body_that_is_no_image_is_image_invalid() {
    for stub in [
        Stub::answering(200, "text/html", b"<html>".to_vec()),
        Stub::answering(200, "image/png", b"<html>".to_vec()),
    ] {
        let (t, store) = store();
        assert!(matches!(
            store.fetch(&covers(stub), RELEASE),
            Err(ImageError::Invalid)
        ));
        assert!(kept(t.path()).is_empty());
    }
}

#[test]
fn a_failed_conversion_keeps_nothing() {
    // The signature of a JPEG and nothing behind it.
    let (t, store) = store();
    let c = covers(Stub::answering(
        200,
        "image/jpeg",
        vec![0xFF, 0xD8, 0xFF, 0xE0],
    ));
    assert!(matches!(store.fetch(&c, RELEASE), Err(ImageError::Invalid)));
    assert!(kept(t.path()).is_empty());
}

#[test]
fn a_failed_request_is_not_an_answer() {
    let mut offline = Stub::png();
    offline.fails = true;
    for stub in [offline, Stub::answering(503, "text/html", Vec::new())] {
        let (t, store) = store();
        assert!(matches!(
            store.fetch(&covers(stub), RELEASE),
            Err(ImageError::NoAnswer)
        ));
        assert!(kept(t.path()).is_empty());
    }
}

#[test]
fn the_kept_file_is_named_by_its_digest_and_read_back() {
    let (t, store) = store();
    let got = store.fetch(&covers(Stub::png()), RELEASE).unwrap();
    assert_eq!(kept(t.path()), [format!("{}.jpg", got.sha256)]);
    let bytes = store.read(&got.sha256).unwrap();
    assert!(bytes.starts_with(&[0xFF, 0xD8]));
    assert_eq!(bytes.len() as u64, got.bytes);
    let digest: String = {
        use sha2::{Digest, Sha256};
        Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    };
    assert_eq!(digest, got.sha256);
}

#[test]
fn a_damaged_kept_image_is_refused() {
    let (t, store) = store();
    let got = store.fetch(&covers(Stub::png()), RELEASE).unwrap();
    let path = t
        .path()
        .join("cover-images")
        .join(format!("{}.jpg", got.sha256));
    std::fs::write(&path, b"something else").unwrap();
    assert!(matches!(store.read(&got.sha256), Err(ImageError::Changed)));
    std::fs::remove_file(&path).unwrap();
    assert!(matches!(store.read(&got.sha256), Err(ImageError::Changed)));
    assert!(matches!(store.read("../escape"), Err(ImageError::Changed)));
    // Fetching again repairs it.
    std::fs::write(&path, b"something else").unwrap();
    store.fetch(&covers(Stub::png()), RELEASE).unwrap();
    assert!(store.read(&got.sha256).is_ok());
}

#[test]
fn an_image_nothing_names_is_removed() {
    let (t, store) = store();
    store.fetch(&covers(Stub::png()), RELEASE).unwrap();
    assert_eq!(store.remove_unreferenced(&BTreeSet::new()).unwrap(), 1);
    assert!(kept(t.path()).is_empty());
    // No folder at all is nothing to remove.
    let (_t, empty) = self::store();
    assert_eq!(empty.remove_unreferenced(&BTreeSet::new()).unwrap(), 0);
}

#[test]
fn one_a_list_or_unfinished_record_names_is_kept() {
    let (t, store) = store();
    let got = store.fetch(&covers(Stub::png()), RELEASE).unwrap();
    let named = BTreeSet::from([got.sha256.clone()]);
    assert_eq!(store.remove_unreferenced(&named).unwrap(), 0);
    assert_eq!(kept(t.path()).len(), 1);
}
