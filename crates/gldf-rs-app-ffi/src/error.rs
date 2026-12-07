//! The one error type of the bridge: a stable code per kind and a message.

/// What went wrong (Swift: `GldfAppError`, thrown).
#[derive(Debug, thiserror::Error, uniffi::Error)]
// Flat: Kotlin's exception classes cannot carry a field named `message`
// (it is `Throwable.message`); flat, each case's text is that message.
#[uniffi(flat_error)]
pub enum GldfAppError {
    /// A file or text could not be read.
    #[error("{message}")]
    Parse { message: String },
    /// An input is out of range.
    #[error("{field}: {message}")]
    InvalidInput { field: String, message: String },
    /// The work was cancelled.
    #[error("cancelled")]
    Cancelled,
    /// Something that should not happen.
    #[error("{message}")]
    Internal { message: String },
}
