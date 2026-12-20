//! Error types shared across `rnotes-core`.

use std::fmt;

/// Unified error type for all core operations.
#[derive(Debug)]
pub enum CoreError {
    Io(std::io::Error),
    Db(String),
    Json(serde_json::Error),
    Crypto(String),
    Backup(String),
    NotFound(String),
    InvalidInput(String),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreError::Io(e) => write!(f, "I/O error: {e}"),
            CoreError::Db(e) => write!(f, "database error: {e}"),
            CoreError::Json(e) => write!(f, "JSON error: {e}"),
            CoreError::Crypto(e) => write!(f, "crypto error: {e}"),
            CoreError::Backup(e) => write!(f, "backup error: {e}"),
            CoreError::NotFound(e) => write!(f, "not found: {e}"),
            CoreError::InvalidInput(e) => write!(f, "invalid input: {e}"),
        }
    }
}

impl std::error::Error for CoreError {}

impl From<std::io::Error> for CoreError {
    fn from(e: std::io::Error) -> Self {
        CoreError::Io(e)
    }
}

impl From<serde_json::Error> for CoreError {
    fn from(e: serde_json::Error) -> Self {
        CoreError::Json(e)
    }
}

impl From<redb::DatabaseError> for CoreError {
    fn from(e: redb::DatabaseError) -> Self {
        CoreError::Db(e.to_string())
    }
}

impl From<redb::TransactionError> for CoreError {
    fn from(e: redb::TransactionError) -> Self {
        CoreError::Db(e.to_string())
    }
}

impl From<redb::TableError> for CoreError {
    fn from(e: redb::TableError) -> Self {
        CoreError::Db(e.to_string())
    }
}

impl From<redb::StorageError> for CoreError {
    fn from(e: redb::StorageError) -> Self {
        CoreError::Db(e.to_string())
    }
}

impl From<redb::CommitError> for CoreError {
    fn from(e: redb::CommitError) -> Self {
        CoreError::Db(e.to_string())
    }
}

/// Convenient result alias.
pub type Result<T> = std::result::Result<T, CoreError>;
