//! `clear` / `track_clear` on an apply (issue #210): the explicit request
//! that removes a tag, its dry-run preview, and the refusals of requests that
//! cannot be honoured.

mod common;

use std::time::Duration;

use common::{Sandbox, call};
use musaic_app::ops::OpError;
use musaic_app::ops::apply::ApplyChanges;
use serde_json::{Value, json};

const ALBUM: &str = "Mono Harbor - Sorted [FLAC]";

fn clear(fields: &[&str]) -> ApplyChanges {
    ApplyChanges {
        clear: fields.iter().map(|f| f.to_string()).collect(),
        ..ApplyChanges::default()
    }
}

#[tokio::test]
async fn refused_before_anything_runs() {
    let sb = Sandbox::new();
    let st = sb.state_no_lifespan();
    // Validation comes before the album lookup: an unknown id is fine here.
    let refused = |changes: ApplyChanges| match common::apply(&st, "0000000000000000", changes) {
        Err(OpError::InvalidInput { field, message }) => (field.to_string(), message),
        other => panic!("{other:?}"),
    };
    let (field, message) = refused(clear(&["comment", "genre"]));
    assert_eq!(field, "clear");
    assert!(message.contains("title"), "{message}");

    let (field, message) = refused(ApplyChanges {
        track_clear: vec![(
            "01 - Ordered.flac".into(),
            vec!["tracknumber".into(), "isrc".into()],
        )],
        ..ApplyChanges::default()
    });
    assert_eq!(field, "track_clear");
    assert_eq!(
        message,
        "tracknumber cannot be removed; set a value instead"
    );

    // Both set and removed for the same target: ambiguous, refused.
    let problems = ApplyChanges {
        suggestions: vec![("genre".into(), "Krautrock".into())],
        clear: vec!["genre".into()],
        track_suggestions: vec![(
            "01 - Ordered.flac".into(),
            vec![("title".into(), "Ordered Again".into())],
        )],
        track_clear: vec![
            ("01 - Ordered.flac".into(), vec!["title".into()]),
            ("02 - Indexed.flac".into(), vec!["title".into()]),
        ],
        ..ApplyChanges::default()
    }
    .removal_problems();
    assert_eq!(problems.len(), 2, "{problems:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn clear_previews_then_removes() {
    let sb = Sandbox::new();
    let st = sb.state_no_lifespan();
    let app = musaic_api::router(st.clone());
    let r = call(
        &app,
        "POST",
        "/api/config",
        Some(&json!({"library_dir": Sandbox::s(&sb.lib)})),
    )
    .await;
    assert_eq!(r.status, 200);
    assert!(common::scan(&app).await.text().contains("event: done"));
    assert!(st.bus().wait_background_idle(Duration::from_secs(30)));
    let album = |albums: &Value| {
        albums["albums"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["path"].as_str().unwrap().ends_with(ALBUM))
            .unwrap()
            .clone()
    };
    let row = album(&call(&app, "GET", "/api/albums", None).await.json());
    let id = row["id"].as_str().unwrap().to_string();
    assert_eq!(row["album_artist_sort"], json!("Harbor, Mono"));

    let dry = ApplyChanges {
        dry_run: true,
        ..clear(&["album_artist_sort"])
    };
    let text = common::apply(&st, &id, dry).expect("a dry run");
    assert!(
        text.contains(r#""albumartistsort": {"old": "Harbor, Mono", "new": null}"#),
        "{text}"
    );
    assert!(
        text.contains(r#""cleared": ["album_artist_sort"]"#),
        "{text}"
    );
    let row = album(&call(&app, "GET", "/api/albums", None).await.json());
    assert_eq!(row["album_artist_sort"], json!("Harbor, Mono"));

    let text = common::apply(&st, &id, clear(&["album_artist_sort"])).expect("an apply");
    assert!(text.contains("event: updated_album"), "{text}");
    let row = album(&call(&app, "GET", "/api/albums", None).await.json());
    assert_eq!(row["album_artist_sort"], Value::Null);
    // Other fields are untouched.
    assert_eq!(row["album_artist"], json!("Mono Harbor"));
}
