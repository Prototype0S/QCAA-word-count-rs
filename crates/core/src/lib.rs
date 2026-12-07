//! QCAA word-length core. Pure parsing, classification, counting.
//!
//! No I/O beyond reading a `.docx` and writing a decisions file. No UI.
//! Every rule is transliterated from the Python tool; deviations are
//! documented in `docs/PARITY.md` and must be opt-in.

pub mod captions;
pub mod citations;
pub mod classify;
pub mod count;
pub mod footnotes;
pub mod ingest;
pub mod model;
pub mod parity;
pub mod pipeline;
pub mod regions;
pub mod state;
pub mod stated;
pub mod tables;
pub mod text;

pub use model::*;

use std::path::Path;

/// Hard limits so a hostile `.docx` cannot exhaust memory.
pub const MAX_DOCX_BYTES: u64 = 128 * 1024 * 1024;
pub const MAX_UNCOMPRESSED_BYTES: u64 = 512 * 1024 * 1024;
pub const MAX_ZIP_ENTRIES: usize = 4096;

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("cannot read {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{path} is not a valid .docx: {detail}")]
    Docx { path: String, detail: String },
    #[error("{path} is too large ({bytes} bytes, limit {limit})")]
    TooLarge {
        path: String,
        bytes: u64,
        limit: u64,
    },
    #[error("malformed XML in {part}: {detail}")]
    Xml { part: String, detail: String },
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, CoreError>;

impl CoreError {
    pub fn io(path: &Path, source: std::io::Error) -> Self {
        Self::Io {
            path: path.display().to_string(),
            source,
        }
    }

    pub fn docx(path: &Path, detail: impl Into<String>) -> Self {
        Self::Docx {
            path: path.display().to_string(),
            detail: detail.into(),
        }
    }
}
