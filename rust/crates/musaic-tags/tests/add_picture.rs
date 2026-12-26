//! Adding the one picture a file has none of (spec 021): raw blocks copied, a
//! new file beside the old one, renamed into place.

#[path = "../../musaic-services/tests/common/flac_audio.rs"]
mod invented;

use std::path::{Path, PathBuf};

use invented::{Flac, odd_layouts};
use musaic_tags::FlacFile;
use musaic_tags::add_picture::{AddError, commit, stage};
#[cfg(unix)]
use musaic_tags::add_picture::stage_lead;
use musaic_tags::cover::front_picture_block;
use musaic_tags::lead::{Lead, read_lead};
use sha2::{Digest, Sha256};

const IMAGE: &[u8] = b"\xFF\xD8\xFF\xE0 invented image bytes";

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn file(flac: &Flac) -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("a.flac");
    flac.write(&path);
    (t, path)
}

fn add(path: &Path) {
    let before = sha(&std::fs::read(path).unwrap());
    let staged = stage(path, &before, IMAGE).unwrap();
    commit(staged).unwrap();
}

/// Each block's type and body.
fn blocks(lead: &Lead) -> Vec<(u8, Vec<u8>)> {
    lead.blocks
        .iter()
        .map(|b| (b.code, lead.bytes[b.at + 4..b.at + 4 + b.len].to_vec()))
        .collect()
}

fn names(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

fn refused(path: &Path, expected: &str) -> AddError {
    match stage(path, expected, IMAGE) {
        Err(e) => e,
        Ok(_) => panic!("staged"),
    }
}

/// The blocks of the written file are the old ones, byte for byte and in
/// order, with the picture after the last that is not padding.
fn assert_only_a_picture_was_added(name: &str, flac: &Flac) {
    let (_t, path) = file(flac);
    let old = read_lead(&path).unwrap();
    add(&path);
    let bytes = std::fs::read(&path).unwrap();
    // `read_lead` also shows that the flags still end the metadata where the
    // audio starts.
    let new = read_lead(&path).unwrap();
    let mut want = blocks(&old);
    let after = want.iter().rposition(|(code, _)| *code != 1).unwrap() + 1;
    want.insert(after, (6, front_picture_block(IMAGE.to_vec())));
    assert_eq!(blocks(&new), want, "{name}");
    assert_eq!(&bytes[new.bytes.len()..], flac.audio, "{name}");
}

#[test]
fn every_other_block_is_byte_identical() {
    for (name, flac) in odd_layouts() {
        assert_only_a_picture_was_added(name, &flac);
    }
}

#[test]
fn the_audio_is_bit_identical() {
    let mut flac = Flac::numbered(1);
    // An ID3v1 tag behind the frames counts as audio and stays.
    flac.audio.extend_from_slice(b"TAG");
    flac.audio.extend_from_slice(&[0; 125]);
    let (_t, path) = file(&flac);
    add(&path);
    assert!(std::fs::read(&path).unwrap().ends_with(&flac.audio));
}

#[test]
fn paddings_stay() {
    let flac = Flac {
        paddings: vec![16, 0, 2048],
        ..Flac::numbered(1)
    };
    let (_t, path) = file(&flac);
    add(&path);
    let lead = read_lead(&path).unwrap();
    let paddings: Vec<usize> = lead
        .blocks
        .iter()
        .filter(|b| b.code == 1)
        .map(|b| b.len)
        .collect();
    assert_eq!(paddings, [16, 0, 2048]);
}

#[test]
fn the_file_is_replaced_even_when_the_picture_fits_the_padding() {
    let flac = Flac {
        paddings: vec![100_000],
        ..Flac::numbered(1)
    };
    let (_t, path) = file(&flac);
    let old = same_file::Handle::from_path(&path).unwrap();
    let len = std::fs::metadata(&path).unwrap().len();
    add(&path);
    assert!(same_file::Handle::from_path(&path).unwrap() != old);
    assert!(std::fs::metadata(&path).unwrap().len() > len);
}

#[test]
fn a_file_with_any_picture_is_refused() {
    let mut commented = Flac::numbered(1);
    commented
        .tags
        .push(("METADATA_BLOCK_PICTURE".into(), "aGk=".into()));
    for flac in [
        Flac {
            picture: Some(4),
            ..Flac::numbered(1)
        },
        commented,
    ] {
        let (t, path) = file(&flac);
        let bytes = flac.bytes();
        assert!(matches!(refused(&path, &sha(&bytes)), AddError::HasArt));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(names(t.path()), ["a.flac"]);
    }
}

#[cfg(unix)]
#[test]
fn attributes_are_carried_over() {
    use std::os::unix::fs::PermissionsExt;
    let (_t, path) = file(&Flac::numbered(1));
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
    add(&path);
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o7777, 0o640);
}

#[test]
fn the_result_opens_and_carries_exactly_the_image() {
    for (name, flac) in odd_layouts() {
        // The reader refuses the odd seektable's length, not the file.
        let (_t, path) = file(&flac);
        add(&path);
        let opened = FlacFile::open(&path).unwrap();
        let pictures = opened.pictures();
        assert_eq!(pictures.len(), 1, "{name}");
        assert_eq!(
            (pictures[0].kind, &pictures[0].data[..]),
            (3, IMAGE),
            "{name}"
        );
    }
}

#[test]
fn the_staged_digest_is_the_written_files() {
    let (t, path) = file(&Flac::numbered(1));
    let bytes = std::fs::read(&path).unwrap();
    let staged = stage(&path, &sha(&bytes), IMAGE).unwrap();
    let digest = staged.sha256().to_owned();
    // Nothing is replaced until the commit.
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(names(t.path()).len(), 2);
    commit(staged).unwrap();
    assert_eq!(sha(&std::fs::read(&path).unwrap()), digest);
    assert_eq!(names(t.path()), ["a.flac"]);
}

#[test]
fn a_dropped_stage_leaves_nothing_behind() {
    let (t, path) = file(&Flac::numbered(1));
    let bytes = std::fs::read(&path).unwrap();
    drop(stage(&path, &sha(&bytes), IMAGE).unwrap());
    assert_eq!(names(t.path()), ["a.flac"]);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}

#[test]
fn a_file_that_is_not_the_expected_one_is_refused() {
    let (t, path) = file(&Flac::numbered(1));
    assert!(matches!(refused(&path, &sha(b"other")), AddError::Changed));
    assert_eq!(names(t.path()), ["a.flac"]);
}

#[test]
fn an_edit_between_the_stage_and_the_commit_is_refused() {
    let (t, path) = file(&Flac::numbered(1));
    let bytes = std::fs::read(&path).unwrap();
    let staged = stage(&path, &sha(&bytes), IMAGE).unwrap();
    let mut edited = bytes.clone();
    edited.push(0);
    std::fs::write(&path, &edited).unwrap();
    assert!(matches!(commit(staged), Err(AddError::Changed)));
    assert_eq!(std::fs::read(&path).unwrap(), edited);
    assert_eq!(names(t.path()), ["a.flac"]);
}

/// Everything before the audio of a written file.
#[cfg(unix)]
fn lead_of(flac: &Flac, bytes: &[u8]) -> Vec<u8> {
    bytes[..bytes.len() - flac.audio.len()].to_vec()
}

#[test]
fn a_track_with_the_longest_name_is_written() {
    let t = tempfile::tempdir().unwrap();
    // As long as a name may be, in bytes; some of them of two.
    let path = t.path().join(format!("{}é.flac", "n".repeat(248)));
    assert_eq!(path.file_name().unwrap().len(), 255);
    Flac::numbered(1).write(&path);
    add(&path);
    assert!(read_lead(&path).unwrap().has_art());
    assert_eq!(names(t.path()).len(), 1);
}

#[test]
fn a_lead_that_could_not_be_put_back_is_not_added_to() {
    // Readable, and over the largest that can be read with a picture in it.
    let flac = Flac {
        paddings: vec![(1 << 24) - 1; 3],
        ..Flac::default()
    };
    let (t, path) = file(&flac);
    assert!(read_lead(&path).is_ok());
    let before = sha(&std::fs::read(&path).unwrap());
    assert!(matches!(refused(&path, &before), AddError::Unsupported(_)));
    assert_eq!(names(t.path()), ["a.flac"]);
}

// A second name given to the file since the write must not keep it from being
// put back; the other name keeps what it has.
#[cfg(unix)]
#[test]
fn a_lead_is_put_back_in_a_file_linked_since() {
    let flac = Flac::numbered(1);
    let (t, path) = file(&flac);
    let before = std::fs::read(&path).unwrap();
    add(&path);
    let written = std::fs::read(&path).unwrap();
    let other = t.path().join("other.flac");
    std::fs::hard_link(&path, &other).unwrap();
    assert!(matches!(refused(&path, &sha(&written)), AddError::Linked));
    commit(stage_lead(&path, &sha(&written), &lead_of(&flac, &before)).unwrap()).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(std::fs::read(&other).unwrap(), written);
}
