//! `cover.jpg` is created only where no folder image is, and never replaces
//! one (spec 021).

use std::path::Path;

use musaic_services::cover_sidecar::{SidecarError, create, create_with};

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn the_sidecar_is_created_only_where_none_is() {
    let t = tempfile::tempdir().unwrap();
    create(t.path(), b"image").unwrap();
    assert_eq!(std::fs::read(t.path().join("cover.jpg")).unwrap(), b"image");
    assert_eq!(names(t.path()), ["cover.jpg"]);
    assert!(matches!(
        create(t.path(), b"other"),
        Err(SidecarError::Present)
    ));
    assert_eq!(std::fs::read(t.path().join("cover.jpg")).unwrap(), b"image");
}

#[test]
fn a_sidecar_in_any_letter_case_is_refused() {
    for existing in ["Cover.JPG", "FOLDER.png", "front.Jpeg"] {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join(existing), b"theirs").unwrap();
        assert!(matches!(
            create(t.path(), b"image"),
            Err(SidecarError::Present)
        ));
        assert_eq!(names(t.path()), [existing]);
    }
}

#[test]
fn one_created_at_the_last_moment_is_not_replaced() {
    let t = tempfile::tempdir().unwrap();
    let theirs = || std::fs::write(t.path().join("cover.jpg"), b"theirs").unwrap();
    assert!(matches!(
        create_with(t.path(), b"image", Some(&theirs)),
        Err(SidecarError::Present)
    ));
    assert_eq!(
        std::fs::read(t.path().join("cover.jpg")).unwrap(),
        b"theirs"
    );
    assert_eq!(names(t.path()), ["cover.jpg"]);
}

#[test]
fn the_name_recorded_is_the_one_listed() {
    let t = tempfile::tempdir().unwrap();
    let name = create(t.path(), b"image").unwrap();
    assert_eq!(names(t.path()), [name]);
}
