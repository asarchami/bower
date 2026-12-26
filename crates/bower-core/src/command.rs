use std::fmt;
use std::sync::Arc;

use bower_fs::Storage;
use bower_shared::{Location, Scheme};

use crate::FocusId;
use crate::io::IoSubmit;
use crate::notifier::Notifier;
use crate::plan::ConflictPrompt;
use crate::state::AppState;
use crate::task::TaskEngine;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
/// The stable name of one command (design section 9.1, D-29).
pub struct CommandId(pub &'static str);

impl CommandId {
    /// The stable id text of the command.
    pub fn as_str(self) -> &'static str {
        self.0
    }

    /// The area before the colon, for example `file`.
    pub fn area(self) -> &'static str {
        self.0.split(':').next().unwrap_or(self.0)
    }
}

impl fmt::Display for CommandId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl From<&'static str> for CommandId {
    fn from(value: &'static str) -> Self {
        Self(value)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// The group of a command. The context menu filters on it (design section 9).
pub enum Group {
    Navigate,
    Select,
    File,
    View,
    Tab,
    App,
}

impl Group {
    /// The short name of one group, for a palette row (R-131).
    pub fn label(self) -> &'static str {
        match self {
            Group::Navigate => "navigate",
            Group::Select => "select",
            Group::File => "file",
            Group::View => "view",
            Group::Tab => "tab",
            Group::App => "app",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One answered input row (R-70, D-61).
///
/// The prompt names the question that the answer replies to, so a command that
/// asks twice reads one answer at a time.
pub struct Answer {
    pub prompt: String,
    pub text: String,
}

impl Answer {
    /// One answer to the question `prompt` with the answer text.
    pub fn new(prompt: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            prompt: prompt.into(),
            text: text.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// What a command asks the view to draw when it needs an argument (R-70).
pub struct InputSpec {
    pub prompt: String,
    pub initial: String,
    /// True for a yes/no confirm row. The view takes `y` and `n` without Enter.
    pub confirm: bool,
}

impl InputSpec {
    /// One empty input row for `prompt`.
    pub fn new(prompt: impl Into<String>) -> Self {
        Self {
            prompt: prompt.into(),
            initial: String::new(),
            confirm: false,
        }
    }

    /// One input row for `prompt` with the start text `initial`.
    pub fn with_initial(prompt: impl Into<String>, initial: impl Into<String>) -> Self {
        Self {
            prompt: prompt.into(),
            initial: initial.into(),
            confirm: false,
        }
    }

    /// A yes/no confirm row (R-70). The view answers on the first `y` or `n`.
    pub fn confirm(prompt: impl Into<String>, default_yes: bool) -> Self {
        Self {
            prompt: prompt.into(),
            initial: if default_yes { "yes" } else { "no" }.to_string(),
            confirm: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// The scheme class of one place (design section 4).
///
/// The palette and the context menu filter a command on the scheme class of
/// the focused pane. An archive is local but read-only, and SSH has its own
/// command set (D-106, R-132).
pub enum SchemeClass {
    #[default]
    Local,
    Archive,
    Ssh,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// The place of the focused pane that a palette row reads (R-131, R-132).
///
/// An archive holds read-only data, so the palette must hide a command that
/// writes inside it (D-106). A remote pane hides a command that applies only
/// to local data. The context keeps both rules out of the view.
pub struct PaletteContext {
    /// The scheme class of the focused pane.
    pub scheme: SchemeClass,
}

impl PaletteContext {
    /// The context of a local directory.
    pub fn local() -> Self {
        Self {
            scheme: SchemeClass::Local,
        }
    }

    /// The context of an archive pane (R-132).
    pub fn archive() -> Self {
        Self {
            scheme: SchemeClass::Archive,
        }
    }

    /// The context of an SSH pane.
    pub fn ssh() -> Self {
        Self {
            scheme: SchemeClass::Ssh,
        }
    }

    /// The context of one backend scheme.
    pub fn from_scheme(scheme: &Scheme) -> Self {
        let scheme = match scheme {
            Scheme::Local => SchemeClass::Local,
            Scheme::Archive { .. } => SchemeClass::Archive,
            Scheme::Ssh { .. } => SchemeClass::Ssh,
        };
        Self { scheme }
    }

    /// The context of one location.
    pub fn of_location(at: &Location) -> Self {
        Self::from_scheme(&at.scheme)
    }

    /// True when the context is a local pane.
    pub fn is_local(self) -> bool {
        self.scheme == SchemeClass::Local
    }

    /// True when the context is an archive pane.
    pub fn is_archive(self) -> bool {
        self.scheme == SchemeClass::Archive
    }

    /// True when the context is an SSH pane.
    pub fn is_ssh(self) -> bool {
        self.scheme == SchemeClass::Ssh
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// The result of one command run.
pub enum Outcome {
    Handled,
    NeedsInput(InputSpec),
    Conflict(ConflictPrompt),
    Rejected(String),
}

impl Outcome {
    /// A rejected outcome with the reason text.
    pub fn rejected(reason: impl Into<String>) -> Self {
        Self::Rejected(reason.into())
    }
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Outcome::Handled => f.write_str("handled"),
            Outcome::NeedsInput(spec) => write!(f, "needs input: {}", spec.prompt),
            Outcome::Conflict(prompt) => {
                write!(f, "conflict: {} -> {}", prompt.source, prompt.target)
            }
            Outcome::Rejected(reason) => write!(f, "rejected: {reason}"),
        }
    }
}

/// The handles that a command reads.
///
/// The two template fields join in W8-T4 (D-40). The `notify` field joins in
/// W9-T4. The `opener_rules` field joins in W9-T14 (R-36). The `preview` field
/// joins in W3-T1 (R-100). The two favorite prompt fields join in W10-T2
/// (R-169, R-170). W1 fixes the other fields (tasks.md section 5).
pub struct CmdCtx<'a> {
    pub state: &'a mut AppState,
    pub storage: &'a Arc<dyn Storage>,
    pub tasks: &'a TaskEngine,
    /// The notification area (R-41).
    pub notify: &'a Notifier,
    pub target: FocusId,
    /// The `[shell]` template of `config.toml` (R-37).
    pub shell_template: &'a str,
    /// The `[terminal]` template of `config.toml` (R-37, D-16).
    pub terminal_template: &'a str,
    /// The `[opener]` rules of `config.toml` (R-36).
    pub opener_rules: &'a [bower_config::config::OpenerRule],
    /// The `[preview]` values of `config.toml` (R-100, R-124).
    pub preview: &'a crate::preview::PreviewRules,
    /// True when `sidebar:favorite-add` asks for a name (R-169, D-165).
    pub favorite_prompt_dir: bool,
    /// True when `file:favorite-add` asks for a name (R-170, D-165).
    pub favorite_prompt_file: bool,
    /// The answer to the last input row (R-70, D-61).
    pub answer: Option<&'a Answer>,
    /// The seam that sends one SSH storage job to a worker (D-14).
    pub io: &'a dyn IoSubmit,
}

impl CmdCtx<'_> {
    /// The answer to the question `prompt`, or the request for the row.
    ///
    /// A typed row and a confirm row use the same field, and the prompt tells
    /// the two apart (R-70, R-27).
    pub fn ask(&self, prompt: &str, initial: &str) -> Result<String, Outcome> {
        if let Some(answer) = self.answer
            && answer.prompt == prompt
        {
            return Ok(answer.text.clone());
        }
        Err(Outcome::NeedsInput(InputSpec::with_initial(
            prompt, initial,
        )))
    }

    /// Ask one yes/no question (R-70, R-115).
    ///
    /// A `y` or `Y` gives true. Any other answer gives false. The view reads a
    /// single key for a confirm row, so the user types no Enter.
    pub fn confirm(&self, prompt: &str, default_yes: bool) -> Result<bool, Outcome> {
        if let Some(answer) = self.answer
            && answer.prompt == prompt
        {
            let text = answer.text.trim();
            return Ok(text.eq_ignore_ascii_case("yes") || text.eq_ignore_ascii_case("y"));
        }
        Err(Outcome::NeedsInput(InputSpec::confirm(prompt, default_yes)))
    }
}

/// One app action (D-3, D-22).
pub trait Command: Send + Sync {
    /// The stable id of the command (design section 9.1, D-29).
    fn id(&self) -> CommandId;
    /// The title of the palette row and the context menu.
    fn title(&self) -> &'static str;
    /// The group that the palette and the context menu filter on.
    fn group(&self) -> Group;
    /// The default chords as text, for example `"Ctrl+w v"`. The keymap
    /// loader parses them, and `file:keymap-reset-all` writes them into
    /// `keymap.toml` (D-31, D-38).
    fn default_keys(&self) -> &'static [&'static str];
    /// True when the command can run today (R-90).
    ///
    /// The default keeps a command visible. A catalog stub answers false, so
    /// the palette draws no dead row (D-68).
    fn is_ready(&self) -> bool {
        true
    }
    /// True when the palette lists this command by its group (R-91).
    ///
    /// A key moves the focus faster than a palette row, so the Navigate group
    /// stays out. The `focus:` keys move the same way, and the design files
    /// them under View, so they stay out too.
    fn in_palette(&self) -> bool {
        !matches!(self.group(), Group::Navigate) && !self.id().as_str().starts_with("focus:")
    }
    /// True when the palette lists this command in the place `ctx`
    /// (R-131, R-132, D-106).
    ///
    /// A command that cannot run today gives no row. Inside an archive, a
    /// command that answers false from `archive_ok` gives no row either. On
    /// an SSH pane, a command that answers false from `ssh_ok` gives no row.
    fn available(&self, ctx: &PaletteContext) -> bool {
        if !self.is_ready() {
            return false;
        }
        match ctx.scheme {
            SchemeClass::Local => true,
            SchemeClass::Archive => self.archive_ok(),
            SchemeClass::Ssh => self.ssh_ok(),
        }
    }
    /// True when the command can run inside an archive (R-132, D-107).
    ///
    /// The default keeps the command, because the allowed set is larger than
    /// the rejected set. The commands that R-122 and R-138 reject override
    /// this method and answer false.
    fn archive_ok(&self) -> bool {
        true
    }
    /// True when the command appears on an SSH pane (design section 4).
    ///
    /// A remote-inapplicable row stays out of the palette and the context
    /// menu (NG-2). The id list keeps the rule in one place for the commands
    /// of the earlier waves.
    fn ssh_ok(&self) -> bool {
        !remote_inapplicable(self.id())
    }
    /// Run the command over `cx` and give the outcome.
    fn run(&self, cx: &mut CmdCtx) -> Outcome;
}

/// True when a command applies only to local data (design section 4, NG-2).
///
/// The list holds the commands that an SSH pane hides: trash, compress,
/// extract, open-with, terminal, shell, search, preview, root elevation,
/// mount, and device actions.
fn remote_inapplicable(id: CommandId) -> bool {
    matches!(
        id.as_str(),
        "file:trash"
            | "trash:browse"
            | "trash:restore"
            | "trash:empty"
            | "file:compress"
            | "file:extract"
            | "file:open-with"
            | "archive:browse"
            | "app:terminal"
            | "app:shell"
            | "find:recursive"
            | "find:content"
            | "file:bulk-rename"
            | "file:editor-rename"
            | "preview:open"
            | "pane:elevate"
            | "pane:drop-elevation"
            | "device:mount"
            | "device:unmount"
            | "device:eject"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A palette row that a test reads without a real command.
    struct StubCommand {
        id: &'static str,
        group: Group,
        archive_allowed: bool,
    }

    impl Command for StubCommand {
        fn id(&self) -> CommandId {
            CommandId(self.id)
        }

        fn title(&self) -> &'static str {
            self.id
        }

        fn group(&self) -> Group {
            self.group
        }

        fn default_keys(&self) -> &'static [&'static str] {
            &[]
        }

        fn archive_ok(&self) -> bool {
            self.archive_allowed
        }

        fn run(&self, _cx: &mut CmdCtx) -> Outcome {
            Outcome::Handled
        }
    }

    #[test]
    fn an_id_holds_its_area_and_name() {
        let id = CommandId("file:trash");
        assert_eq!(id.area(), "file");
        assert_eq!(id.as_str(), "file:trash");
        assert_eq!(id.to_string(), "file:trash");
        assert_eq!(CommandId::from("app:quit"), CommandId("app:quit"));
    }

    #[test]
    fn an_input_row_carries_a_prompt_and_a_start() {
        let spec = InputSpec::with_initial("New name", "old.txt");
        assert_eq!(spec.prompt, "New name");
        assert_eq!(spec.initial, "old.txt");
        assert_eq!(
            Outcome::rejected("no pane").to_string(),
            "rejected: no pane"
        );
        assert_eq!(Outcome::Handled.to_string(), "handled");
    }

    #[test]
    fn a_select_row_is_in_the_palette() {
        let command = StubCommand {
            id: "select:toggle",
            group: Group::Select,
            archive_allowed: true,
        };
        assert!(command.in_palette());
        assert!(command.available(&PaletteContext::local()));
    }

    #[test]
    fn a_navigate_row_is_not_in_the_palette() {
        let command = StubCommand {
            id: "cursor:down",
            group: Group::Navigate,
            archive_allowed: true,
        };
        assert!(!command.in_palette());
    }

    #[test]
    fn an_archive_palette_hides_a_rejected_row() {
        let command = StubCommand {
            id: "file:trash",
            group: Group::File,
            archive_allowed: false,
        };
        assert!(command.in_palette());
        assert!(!command.available(&PaletteContext::archive()));
    }

    #[test]
    fn a_local_palette_keeps_a_rejected_row() {
        let command = StubCommand {
            id: "file:trash",
            group: Group::File,
            archive_allowed: false,
        };
        assert!(command.available(&PaletteContext::local()));
        assert!(command.available(&PaletteContext::default()));
        assert!(!command.available(&PaletteContext::archive()));
    }

    #[test]
    fn a_remote_palette_hides_a_local_only_row() {
        let trash = StubCommand {
            id: "file:trash",
            group: Group::File,
            archive_allowed: false,
        };
        assert!(!trash.ssh_ok());
        assert!(!trash.available(&PaletteContext::ssh()));
        let yank = StubCommand {
            id: "file:yank",
            group: Group::File,
            archive_allowed: true,
        };
        assert!(yank.ssh_ok());
        assert!(yank.available(&PaletteContext::ssh()));
    }

    #[test]
    fn a_palette_context_reads_each_scheme_class() {
        assert_eq!(
            PaletteContext::from_scheme(&Scheme::Local),
            PaletteContext::local()
        );
        assert_eq!(
            PaletteContext::from_scheme(&Scheme::Archive {
                container: "/tmp/a.zip".into()
            }),
            PaletteContext::archive()
        );
        let remote = Location::from_parts(
            Scheme::Ssh {
                destination: "box".to_string(),
                session: bower_shared::UNBOUND,
            },
            "/home/ada".into(),
        );
        assert_eq!(PaletteContext::of_location(&remote), PaletteContext::ssh());
        assert!(PaletteContext::ssh().is_ssh());
        assert!(PaletteContext::archive().is_archive());
        assert!(PaletteContext::local().is_local());
    }
}
