use thiserror::Error;

#[derive(Debug, Error)]
pub enum FormatError {
    #[error("invalid magic: expected {expected}, got {actual}")]
    InvalidMagic { expected: String, actual: String },

    #[error("unexpected end of data at offset {offset} (needed {needed}, len {len})")]
    UnexpectedEof {
        offset: usize,
        needed: usize,
        len: usize,
    },

    #[error("unsupported version {version} in {format}")]
    UnsupportedVersion { format: &'static str, version: u32 },

    #[error("parse error in {format}: {message}")]
    Parse {
        format: &'static str,
        message: String,
    },

    #[error("image decode error: {0}")]
    Image(#[from] image::ImageError),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, FormatError>;
