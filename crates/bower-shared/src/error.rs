//! Failure values and error classes shared by every crate.

use std::fmt;

use crate::Location;

/// The result type of the workspace with `BowerError`.
pub type Result<T> = std::result::Result<T, BowerError>;

/// The class of a failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    /// The item does not exist.
    NotFound,
    /// The caller lacks permission.
    Denied,
    /// The backend or the format does not support the call.
    NotSupported,
    /// An input or output call failed.
    Io,
    /// The move crosses two file systems (EXDEV).
    CrossDevice,
    /// The item conflicts with another item.
    Conflict,
    /// The input text has an invalid form.
    Parse,
    /// The task or the preview stopped.
    Cancelled,
}

impl ErrorKind {
    /// The class name in a message.
    pub fn label(self) -> &'static str {
        match self {
            ErrorKind::NotFound => "not found",
            ErrorKind::Denied => "denied",
            ErrorKind::NotSupported => "not supported",
            ErrorKind::Io => "input or output",
            ErrorKind::CrossDevice => "cross-device",
            ErrorKind::Conflict => "conflict",
            ErrorKind::Parse => "parse",
            ErrorKind::Cancelled => "cancelled",
        }
    }
}

/// One failure with a message and an optional location.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BowerError {
    /// The class of the failure.
    pub kind: ErrorKind,
    /// The text that the user reads.
    pub message: String,
    /// The location that the failure names.
    pub at: Option<Location>,
}

impl BowerError {
    /// Build a failure with no location.
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            at: None,
        }
    }

    /// Build a failure at one location.
    pub fn at(kind: ErrorKind, message: impl Into<String>, at: Location) -> Self {
        Self {
            kind,
            message: message.into(),
            at: Some(at),
        }
    }

    /// Build an input or output failure.
    pub fn io(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Io, message)
    }

    /// Build a parse failure.
    pub fn parse(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Parse, message)
    }

    /// Build the failure of a stopped task.
    pub fn cancelled() -> Self {
        Self::new(ErrorKind::Cancelled, "the task stopped")
    }
}

impl fmt::Display for BowerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.at {
            Some(at) => write!(f, "{}: {} ({})", at, self.message, self.kind.label()),
            None => write!(f, "{} ({})", self.message, self.kind.label()),
        }
    }
}

impl std::error::Error for BowerError {}

impl From<std::io::Error> for BowerError {
    fn from(value: std::io::Error) -> Self {
        use std::io::ErrorKind as Io;
        let kind = match value.kind() {
            Io::CrossesDevices => ErrorKind::CrossDevice,
            _ if value.raw_os_error() == Some(18) => ErrorKind::CrossDevice,
            Io::NotFound => ErrorKind::NotFound,
            Io::PermissionDenied => ErrorKind::Denied,
            Io::Unsupported | Io::Other => ErrorKind::NotSupported,
            _ => ErrorKind::Io,
        };
        Self::new(kind, value.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_shows_its_location_and_class() {
        let error = BowerError::at(ErrorKind::Denied, "no entry", Location::new_local("/root"));
        assert_eq!(error.to_string(), "/root: no entry (denied)");
        let plain = BowerError::parse("line 3: unknown key");
        assert_eq!(plain.to_string(), "line 3: unknown key (parse)");
    }

    #[test]
    fn an_io_error_maps_to_its_class() {
        let missing = std::io::Error::from(std::io::ErrorKind::NotFound);
        assert_eq!(BowerError::from(missing).kind, ErrorKind::NotFound);
        assert_eq!(BowerError::cancelled().kind, ErrorKind::Cancelled);
    }

    #[test]
    fn a_cross_device_error_maps_to_its_class() {
        assert_eq!(ErrorKind::CrossDevice.label(), "cross-device");
        let error = BowerError::new(ErrorKind::CrossDevice, "cannot move");
        assert_eq!(error.to_string(), "cannot move (cross-device)");
        let from_kind = std::io::Error::from(std::io::ErrorKind::CrossesDevices);
        assert_eq!(BowerError::from(from_kind).kind, ErrorKind::CrossDevice);
        let raw = std::io::Error::from_raw_os_error(18);
        assert_eq!(BowerError::from(raw).kind, ErrorKind::CrossDevice);
    }
}
