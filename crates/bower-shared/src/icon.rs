use std::fmt;

/// One icon of the theme set (design section 3.8).
///
/// The id holds a theme icon token name, for example `dir` or `broken`. A view
/// reads the token from `theme.toml`, so the id holds no colour and no image
/// (R-45).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IconId(pub String);

impl IconId {
    pub fn new(name: &str) -> Self {
        Self(name.to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for IconId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icon_prints_its_token_name() {
        assert_eq!(IconId::new("dir").as_str(), "dir");
        assert_eq!(IconId::new("dir").to_string(), "dir");
        assert_ne!(IconId::new("dir"), IconId::new("file"));
    }
}
