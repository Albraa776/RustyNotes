//! # rnotes-core
//!
//! Platform-independent core logic for **RustyNotes**: data model, storage,
//! search, markup scanning, alarm scheduling, backup engine and vault crypto.
//!
//! This crate contains **no UI code** and **no Android-specific code**, so it
//! can be unit-tested anywhere (including plain `cargo test` on Linux in CI).

#![forbid(unsafe_code)]

pub mod alarm;
pub mod backup;
pub mod crypto;
pub mod error;
pub mod keep_import;
pub mod markdown;
pub mod markup;
pub mod model;
pub mod search;
pub mod settings;
pub mod store;
pub mod templates;
pub mod vault;

pub use error::{CoreError, Result};

/// Display name of the application.
pub const APP_NAME: &str = "RustyNotes";

/// Android application id / bundle identifier.
pub const APP_ID: &str = "io.github.albraa776.rustynotes";

/// Version of the on-disk database layout.
pub const DB_SCHEMA_VERSION: u32 = 1;

/// Returns the human-readable application version.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_constants_are_consistent() {
        assert_eq!(APP_NAME, "RustyNotes");
        assert_eq!(APP_ID, "io.github.albraa776.rustynotes");
        assert!(version().starts_with("0."));
    }
}
