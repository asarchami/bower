//! Key names without a modifier (design section 3.7).

use std::fmt;

/// A key name without a modifier, for example `j`, `Space`, or `F5`.
///
/// The keymap trie holds this type, so a test builds a chord without a gpui
/// window (design section 3.7).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PlatformKey(String);

/// The reason that a key name does not parse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyParseError(pub String);

const NAMED: &[&str] = &[
    "Space",
    "Enter",
    "Esc",
    "Tab",
    "Backspace",
    "Delete",
    "Insert",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Up",
    "Down",
    "Left",
    "Right",
];

impl PlatformKey {
    /// Read one key name. A single character passes. A named key passes.
    pub fn parse(name: &str) -> Result<Self, KeyParseError> {
        if name.is_empty() {
            return Err(KeyParseError("an empty key name".into()));
        }
        if name.chars().count() == 1 {
            return Ok(Self(name.to_string()));
        }
        let lower = name.to_ascii_lowercase();
        for candidate in NAMED {
            if candidate.to_ascii_lowercase() == lower {
                return Ok(Self((*candidate).to_string()));
            }
        }
        if let Some(digits) = lower.strip_prefix('f')
            && let Ok(number) = digits.parse::<u8>()
            && (1..=24).contains(&number)
        {
            return Ok(Self(format!("F{number}")));
        }
        Err(KeyParseError(format!("unknown key name {name:?}")))
    }

    /// The key name text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PlatformKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Display for KeyParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for KeyParseError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_character_and_named_keys_pass() {
        assert_eq!(PlatformKey::parse("j").unwrap().as_str(), "j");
        assert_eq!(PlatformKey::parse("space").unwrap().as_str(), "Space");
        assert_eq!(PlatformKey::parse("f5").unwrap().as_str(), "F5");
        assert_eq!(PlatformKey::parse("F24").unwrap().as_str(), "F24");
    }

    #[test]
    fn an_unknown_name_fails() {
        assert!(PlatformKey::parse("").is_err());
        assert!(PlatformKey::parse("meta").is_err());
        assert!(PlatformKey::parse("F25").is_err());
    }
}
