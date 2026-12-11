//! The `file:open-with` rule match (R-36, design section 21).
//!
//! A rule matches one MIME type or one suffix. A MIME rule wins over a suffix
//! rule.

use bower_config::config::OpenerRule;

/// The text that opens the entry in the app.
const SELF: &str = "self";

/// The placeholder that the call replaces with the entry path.
const PATH: &str = "{path}";

/// The program text of the first rule that matches (R-36).
///
/// A MIME rule wins over a suffix rule. Within one class the first rule of the
/// list wins. The call skips a rule that `is_well_formed` is false for. The
/// call answers `None` when no rule matches.
pub fn resolve(rules: &[OpenerRule], suffix: Option<&str>, mime: Option<&str>) -> Option<String> {
    let matches_mime = |rule: &OpenerRule| match (rule.mime.as_deref(), mime) {
        (Some(rule_mime), Some(mime)) => rule_mime == mime,
        _ => false,
    };
    let matches_suffix = |rule: &OpenerRule| match (rule.suffix.as_deref(), suffix) {
        (Some(rule_suffix), Some(suffix)) => rule_suffix == suffix,
        _ => false,
    };
    let usable = || rules.iter().filter(|rule| rule.is_well_formed());
    if let Some(rule) = usable().find(|rule| matches_mime(rule)) {
        return Some(rule.open.clone());
    }
    usable()
        .find(|rule| matches_suffix(rule))
        .map(|rule| rule.open.clone())
}

/// What `file:open-with` does with the entry (R-36).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenAction {
    /// Open the entry in the app, through `pane:enter`.
    SelfOpen,
    /// Run one program over the entry (R-37 starts the child in W8-T4).
    Run(String),
}

impl OpenAction {
    /// Build the action for the `open` text of one rule.
    ///
    /// The text `self` opens the entry in the app. The call replaces each
    /// `{path}` of another text with the entry path.
    pub fn of(open: &str, path: &str) -> OpenAction {
        if open == SELF {
            OpenAction::SelfOpen
        } else {
            OpenAction::Run(open.replace(PATH, path))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bower_config::config::Opener;

    #[test]
    fn a_mime_rule_wins_over_a_suffix_rule() {
        let rules = Opener::default().rules;
        assert_eq!(
            resolve(&rules, None, Some("inode/directory")),
            Some("self".to_string())
        );
        assert_eq!(
            resolve(&rules, Some("rs"), None),
            Some("code {path}".to_string())
        );
        assert_eq!(
            resolve(&rules, Some("rs"), Some("inode/directory")),
            Some("self".to_string())
        );
        assert_eq!(resolve(&rules, Some("txt"), Some("text/plain")), None);
    }

    #[test]
    fn a_rule_that_is_not_well_formed_is_skipped() {
        let rules = [OpenerRule {
            mime: Some("text/plain".to_string()),
            suffix: Some("txt".to_string()),
            open: "bad".to_string(),
        }];
        assert_eq!(resolve(&rules, Some("txt"), Some("text/plain")), None);
    }

    #[test]
    fn the_self_text_opens_in_the_app_and_another_text_takes_the_path() {
        assert_eq!(OpenAction::of("self", "/tmp/a.rs"), OpenAction::SelfOpen);
        assert_eq!(
            OpenAction::of("code {path}", "/tmp/a.rs"),
            OpenAction::Run("code /tmp/a.rs".to_string())
        );
    }
}
