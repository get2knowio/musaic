//! FLAC mutation primitives ported from the Python app's `musaic/tags.py`
//! (Vorbis comment writes, cover embed, `cover.jpg`
//! sidecar).
//!
//! - [`flac`] - metadata model + writer with mutagen's block layout;
//! - [`cover`] - `normalize_to_jpeg` and `_build_picture`;
//! - [`sidecar`] - `save_cover_to_album_dir`;
//! - [`preserve`] - what a rewritten FLAC keeps of the file it replaces;
//! - [`replace`] - how the new file takes the old one's place;
//! - [`apply`] - `apply_to_album_iter` and the file steps of
//!   `services/apply.apply_album_changes_iter`.

pub mod add_picture;
pub mod apply;
pub mod cover;
pub mod flac;
pub mod lead;
pub mod preserve;
#[doc(hidden)]
pub mod replace;
pub mod sidecar;

pub use apply::{
    ConvertedNumbers, CoverInput, DISC_CONVERSION_REMOVES, Diff, DiscConversion, Event, FileChange,
    Numbering, Removals, RenameFailure, Restore, Suggestions, TRACK_FIELDS_NOT_REMOVABLE,
    TrackSuggestions, apply_album_files, apply_disc_conversion, apply_restore, apply_to_album_iter,
    apply_to_album_iter_numbered, default_numbering, is_removable_album_field,
    is_removable_track_field, proposed_filename, proposed_filename_with, removable_album_fields,
    removable_track_fields, removal_aliases,
};
pub use cover::{build_picture, normalize_to_jpeg};
pub use flac::{FlacFile, Picture, SaveReport, VorbisComment};
pub use sidecar::{
    RestoreStopped, is_cover_sidecar_name, restore_cover_sidecars, save_cover_to_album_dir,
    write_cover_file,
};
