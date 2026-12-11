//! The text bundle (N-8, D-28). The module loads the English Fluent file at
//! start, and it answers one message for one id.

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};
use unic_langid::langid;

/// The shipped English text (D-28).
pub const EN_US: &str = include_str!("../../../assets/i18n/en-US/bower.ftl");

/// One loaded Fluent bundle.
pub struct Bundle {
    bundle: FluentBundle<FluentResource>,
}

impl Bundle {
    /// The bundle of the shipped English text.
    pub fn load() -> Self {
        Self::from_text(EN_US)
    }

    /// A bundle of one Fluent text.
    ///
    /// A parse error leaves the bundle empty. `message` then answers the id, so
    /// a view never panics.
    fn from_text(text: &str) -> Self {
        let mut bundle = FluentBundle::new(vec![langid!("en-US")]);
        if let Ok(resource) = FluentResource::try_new(text.to_string()) {
            let _ = bundle.add_resource(resource);
        }
        Self { bundle }
    }

    /// The value of one message.
    ///
    /// A missing id answers the id itself, so a view never panics. A message
    /// with a variable keeps the variable place when the caller gives no
    /// argument.
    pub fn message(&self, id: &str) -> String {
        let Some(message) = self.bundle.get_message(id) else {
            return id.to_string();
        };
        let Some(pattern) = message.value() else {
            return id.to_string();
        };
        let mut errors = Vec::new();
        let value = self
            .bundle
            .format_pattern(pattern, None::<&FluentArgs>, &mut errors);
        if value.is_empty() {
            return id.to_string();
        }
        value.into_owned()
    }

    /// Whether the bundle holds one message id.
    pub fn has(&self, id: &str) -> bool {
        self.bundle.get_message(id).is_some()
    }
}

/// The message ids of one Fluent text.
///
/// The rule is simple. A line starts a message when it holds an `=`, and it
/// carries no leading space or tab, and it starts with neither `#` nor `-`. The
/// text before the first `=` is the id. A comment line, a term line, and an
/// indented continuation line give no id.
pub fn ids_of(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| !line.starts_with(' ') && !line.starts_with('\t'))
        .filter(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with('-'))
        .filter_map(|line| line.split_once('='))
        .map(|(id, _)| id.trim().to_string())
        .filter(|id| !id.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_finds_the_app_name() {
        let bundle = Bundle::load();
        assert!(bundle.has("app-name"));
        assert_eq!(bundle.message("app-name"), "Bower");
    }

    #[test]
    fn a_missing_id_answers_the_id() {
        let bundle = Bundle::load();
        assert!(!bundle.has("no-such-message"));
        assert_eq!(bundle.message("no-such-message"), "no-such-message");
    }

    #[test]
    fn ids_of_reads_the_shipped_file() {
        let ids = ids_of(EN_US);
        assert!(ids.len() > 10, "the shipped file holds {} ids", ids.len());
        assert!(ids.iter().any(|id| id == "app-name"));
        assert!(ids.iter().all(|id| !id.is_empty()));
    }
}
