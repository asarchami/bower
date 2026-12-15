//! The config failure type and its line lookup.

use std::fmt;
use std::path::{Path, PathBuf};

/// One config failure with the file and the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigError {
    /// The file that the failure names.
    pub path: PathBuf,
    /// The one-based line of the failure when known.
    pub line: Option<usize>,
    /// The text of the failure.
    pub message: String,
}

impl ConfigError {
    /// Build one failure with a path, an optional line, and a message.
    pub fn new(path: PathBuf, line: Option<usize>, message: impl Into<String>) -> Self {
        Self {
            path,
            line,
            message: message.into(),
        }
    }

    /// Build an error from a TOML failure and the text that produced it.
    pub fn from_toml(path: &Path, text: &str, error: &toml::de::Error) -> Self {
        let line = error.span().map(|span| line_at(text, span.start));
        Self::new(path.to_path_buf(), line, error.message().to_string())
    }

    /// The file name of the error path, or the full path when it holds no name.
    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.display().to_string())
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "{} line {}: {}", self.file_name(), line, self.message),
            None => write!(f, "{}: {}", self.file_name(), self.message),
        }
    }
}

impl std::error::Error for ConfigError {}

/// The one-based line of a byte offset.
pub fn line_at(text: &str, offset: usize) -> usize {
    let end = offset.min(text.len());
    text[..end].bytes().filter(|byte| *byte == b'\n').count() + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_toml_failure_names_its_line() {
        let text = "[general]\nsort = \"name\"\nbad key here\n";
        let error = toml::from_str::<crate::Config>(text).unwrap_err();
        let failure = ConfigError::from_toml(Path::new("/tmp/config.toml"), text, &error);
        assert_eq!(failure.line, Some(3));
        assert_eq!(failure.file_name(), "config.toml");
        assert!(failure.to_string().starts_with("config.toml line 3:"));
    }
}
