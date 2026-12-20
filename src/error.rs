//! Unified error type for fallible framework APIs.

use std::fmt;

/// Errors returned by fallible canvat operations (running a backend, loading
/// or constructing an image, ...).
#[derive(Debug)]
pub enum Error {
    /// An underlying I/O error (for example from the terminal backend or
    /// reading an image file).
    Io(std::io::Error),
    /// A backend, decode or validation error with a human-readable
    /// description.
    Message(String),
}

impl Error {
    /// Construct an error from any displayable message.
    pub fn message(message: impl Into<String>) -> Self {
        Error::Message(message.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(err) => write!(f, "{err}"),
            Error::Message(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(err) => Some(err),
            Error::Message(_) => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(err: std::io::Error) -> Self {
        Error::Io(err)
    }
}

impl From<String> for Error {
    fn from(message: String) -> Self {
        Error::Message(message)
    }
}

impl From<&str> for Error {
    fn from(message: &str) -> Self {
        Error::Message(message.to_string())
    }
}

/// Convenience result type for fallible canvat APIs.
pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_conversions_and_display() {
        let e = Error::message("bad input");
        assert_eq!(e.to_string(), "bad input");
        let e: Error = "backend failed".to_string().into();
        assert_eq!(e.to_string(), "backend failed");
        let e: Error = "short".into();
        assert_eq!(e.to_string(), "short");
        let io = std::io::Error::other("disk");
        let e: Error = io.into();
        assert_eq!(e.to_string(), "disk");
        assert!(std::error::Error::source(&e).is_some());
    }
}
