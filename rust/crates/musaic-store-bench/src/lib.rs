//! Measures the app's catalog store, and a candidate beside it, on a generated
//! catalog. Dev-only: nothing the app ships depends on this crate. The
//! procedure is in `scripts/bench/store/README.md`.

#![cfg(feature = "harness")]

pub mod build;
pub mod canonical;
pub mod fixture;
pub mod prepare;
pub mod run;
pub mod scratch;
pub mod stores;
pub mod summary;

/// Everything here fails with a message for the person running it.
pub type Result<T> = std::result::Result<T, String>;

/// `map_err(text)`.
pub fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}
