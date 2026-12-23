//! Deterministic import and export. Nothing here calls an LLM.
//!
//! The approach (ADR-02): find the byte range of every translatable block in the
//! original XHTML, and on export replace only those bytes.

pub mod append;
pub mod book;
pub mod compare;
mod contents;
pub mod epub;
pub mod export;
mod package;
pub mod pictures;
pub mod repair;
mod structure;
mod style;
pub mod typography;
mod upgrade;
pub mod xhtml;

#[derive(Debug, thiserror::Error)]
pub enum IngestError {
    #[error("malformed XHTML at byte {at}: {message}")]
    Malformed { at: usize, message: String },
    #[error("document is not UTF-8")]
    Encoding,
    #[error("unsafe archive: {0}")]
    UnsafeArchive(String),
    #[error("this book is DRM-protected")]
    Drm,
    #[error("not a valid EPUB: {0}")]
    InvalidEpub(String),
    #[error("cannot restore markup: {0:?}")]
    Tokens(Vec<iveq_types::TokenIssue>),
    #[error("no text to translate was found")]
    NoText,
    #[error("chapter pattern is not valid: {0}")]
    Rule(String),
    #[error("overlapping or out-of-range edits")]
    BadSpans,
    #[error(transparent)]
    Zip(#[from] zip::result::ZipError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl IngestError {
    pub fn code(&self) -> iveq_types::ErrorCode {
        use iveq_types::ErrorCode as C;
        match self {
            Self::UnsafeArchive(_) => C::UnsafeArchive,
            Self::Drm => C::DrmProtected,
            Self::Tokens(_) => C::TokensInvalid,
            Self::Rule(_) => C::InvalidInput,
            Self::BadSpans => C::Internal,
            Self::Io(_) => C::Storage,
            Self::Malformed { .. } | Self::Encoding | Self::InvalidEpub(_) | Self::NoText | Self::Zip(_) => {
                C::UnsupportedFile
            }
        }
    }
}
