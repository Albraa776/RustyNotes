//! # rnotes-core
//!
//! Platform-independent core logic for **RustyNotes**: data model, storage,
//! search, backup engine, crypto and Markdown handling.
//!
//! This crate contains **no UI code** and **no Android-specific code**, so it
//! can be unit-tested anywhere (including plain `cargo test` on Linux in CI).

#![forbid(unsafe_code)]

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
