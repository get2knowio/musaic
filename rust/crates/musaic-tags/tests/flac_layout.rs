//! What precedes a FLAC's audio, and when it can be told with certainty
//! (spec 021).

#[path = "../../musaic-services/tests/common/flac_audio.rs"]
mod invented;

use std::path::PathBuf;

use invented::{Flac, odd_layouts, picture_block};
use musaic_tags::lead::{LayoutError, Lead, MAX_LEAD, read_lead};

fn file(bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("a.flac");
    std::fs::write(&path, bytes).unwrap();
    (t, path)
}

fn lead(flac: &Flac) -> Result<Lead, LayoutError> {
    let (_t, path) = file(&flac.bytes());
    read_lead(&path)
}

fn unsupported(bytes: &[u8]) {
    let (_t, path) = file(bytes);
    match read_lead(&path) {
        Err(LayoutError::Unsupported(_)) => {}
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_lead_is_everything_before_the_first_frame() {
    for (name, flac) in odd_layouts() {
        let bytes = flac.bytes();
        let got = lead(&flac).unwrap();
        assert_eq!(got.bytes, bytes[..bytes.len() - flac.audio.len()], "{name}");
        assert_eq!(got.md5, [7; 16], "{name}");
        assert!(!got.has_art(), "{name}");
    }
}

#[test]
fn an_id3_prefix_is_unsupported() {
    let flac = Flac {
        id3_prefix: true,
        ..Flac::default()
    };
    unsupported(&flac.bytes());
}

#[test]
fn no_audio_is_unsupported() {
    let flac = Flac {
        audio: Vec::new(),
        ..Flac::default()
    };
    unsupported(&flac.bytes());
}

#[test]
fn audio_without_a_frame_sync_is_unsupported() {
    let flac = Flac {
        audio: vec![0; 100],
        ..Flac::default()
    };
    unsupported(&flac.bytes());
    let variable = Flac {
        audio: vec![0xFF, 0xF9, 1, 2],
        ..Flac::default()
    };
    assert!(lead(&variable).is_ok());
}

#[test]
fn an_invalid_block_type_is_unsupported() {
    let mut bytes = Flac {
        paddings: vec![],
        ..Flac::default()
    }
    .bytes();
    // The header of the second block follows STREAMINFO.
    bytes[4 + 4 + 34] = 0x80 | 127;
    unsupported(&bytes);
}

#[test]
fn a_lead_over_the_cap_is_unsupported() {
    // Five blocks of the largest size, over 64 MiB together.
    let flac = Flac {
        paddings: vec![(1 << 24) - 1; 5],
        ..Flac::default()
    };
    assert!(5 * ((1 << 24) - 1) as u64 > MAX_LEAD);
    unsupported(&flac.bytes());
}

#[test]
fn a_file_that_cannot_be_parsed_is_unreadable() {
    let whole = Flac::default().bytes();
    for bytes in [b"not a flac".as_slice(), &whole[..30], b""] {
        let (_t, path) = file(bytes);
        assert!(
            matches!(read_lead(&path), Err(LayoutError::Unreadable(_))),
            "{bytes:?}"
        );
    }
}

#[test]
fn a_picture_of_any_type_is_seen() {
    assert!(!picture_block(3).is_empty());
    for kind in [0, 3, 4, 20] {
        let flac = Flac {
            picture: Some(kind),
            ..Flac::default()
        };
        assert!(lead(&flac).unwrap().has_art(), "type {kind}");
    }
}

#[test]
fn a_picture_kept_in_a_comment_is_seen() {
    for key in ["METADATA_BLOCK_PICTURE", "coverart", "CoverArt"] {
        let mut flac = Flac::default();
        flac.tags.push((key.into(), "aGVsbG8=".into()));
        assert!(lead(&flac).unwrap().has_art(), "{key}");
    }
}
