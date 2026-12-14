//! The overlay preview (R-97, R-100, R-101, D-80, D-103).
//!
//! `preview:open` reads the cursor entry. A directory enters the directory, as
//! `pane:enter` does. A file stores one waiting request for the preview
//! program, and the app starts the child and keeps the handle (D-81).

use bower_shared::{Kind, Location};

use crate::command::{CmdCtx, Command, CommandId, Group, Outcome};
use crate::commands::{cursor_entry, move_pane};
use crate::process::{ProcessSpec, SpawnMode};

/// The `[preview]` values of `config.toml` (R-100, R-124).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewRules {
    /// The overlay program. The default is `oxeye` (R-100).
    pub program: String,
    /// The arguments before the path. The default is `--preview`.
    pub overlay_args: Vec<String>,
    /// False rejects `preview:open` and starts no child (R-100).
    pub enabled: bool,
    /// The size cap of one archive preview (R-124).
    pub archive_max_bytes: u64,
}

impl Default for PreviewRules {
    fn default() -> Self {
        Self {
            program: "oxeye".to_string(),
            overlay_args: vec!["--preview".to_string()],
            enabled: true,
            archive_max_bytes: 268_435_456,
        }
    }
}

impl From<&bower_config::config::Preview> for PreviewRules {
    fn from(preview: &bower_config::config::Preview) -> Self {
        Self {
            program: preview.program.clone(),
            overlay_args: preview.overlay_args.clone(),
            enabled: preview.enabled,
            archive_max_bytes: preview.archive_max_bytes,
        }
    }
}

/// The waiting child of one file preview (R-100, R-101).
///
/// The program comes from `[preview] program`, the arguments are the overlay
/// arguments and then the path, and the working directory is the folder of
/// the file. The call starts no child, so a test reads the request. A missing
/// program gives the same request, and the app reports the error of the start
/// (R-101).
pub fn preview_spec(rules: &PreviewRules, at: &Location) -> ProcessSpec {
    let mut args = rules.overlay_args.clone();
    args.push(at.to_string());
    ProcessSpec {
        program: rules.program.clone(),
        args,
        cwd: at.parent().unwrap_or_else(|| at.clone()).path,
        mode: SpawnMode::Wait,
    }
}

/// True when the file `at` holds an archive of the supported suffixes.
pub fn is_archive(at: &Location) -> bool {
    bower_fs::format_of(&at.path).is_some()
}

/// Open the preview of the cursor entry (R-97, D-80).
///
/// `l` and `Right` call the command, and `pane:enter` keeps `Enter` (D-80).
#[derive(Clone, Copy, Debug, Default)]
pub struct PreviewOpen;

impl Command for PreviewOpen {
    fn id(&self) -> CommandId {
        CommandId("preview:open")
    }

    fn title(&self) -> &'static str {
        "Preview"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["l", "Right"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some((at, kind)) = cursor_entry(cx.state) else {
            return Outcome::rejected("the pane holds no entry at the cursor");
        };
        if matches!(kind, Kind::Dir | Kind::Symlink) {
            return move_pane(cx, at);
        }
        // TODO W5-T2: an archive file enters the archive root and starts no
        // preview (R-121). Today the archive follows the file rule.
        if !cx.preview.enabled {
            return Outcome::rejected("the preview is disabled");
        }
        cx.state.open_request = Some(preview_spec(cx.preview, &at));
        Outcome::Handled
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bower_fs::{Local, Storage};
    use bower_shared::{Location, PaneId, TabId};

    use super::*;
    use crate::plan::PlanKind;
    use crate::state::AppState;
    use crate::task::TaskEngine;
    use crate::{Notifier, Pane, Tab, commands};

    /// One state with one pane at `at` and the real rows of that directory.
    fn pane_state(at: &std::path::Path, storage: &Arc<dyn Storage>) -> AppState {
        let listing = storage
            .read_dir(&Location::new_local(at))
            .expect("the test read");
        AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)))
    }

    /// One state with one pane at `at` and one file row for each name.
    fn file_state(at: &std::path::Path, storage: &Arc<dyn Storage>, names: &[&str]) -> AppState {
        for name in names {
            storage
                .write(&Location::new_local(at.join(name)), b"")
                .expect("write the test row");
        }
        pane_state(at, storage)
    }

    /// Run one command over `state` with `rules` and give the outcome.
    fn run_with_preview(
        command: &dyn Command,
        state: &mut AppState,
        storage: &Arc<dyn Storage>,
        tasks: &TaskEngine,
        rules: &PreviewRules,
    ) -> Outcome {
        let target = state.focus;
        let notify = Notifier::new();
        let mut cx = CmdCtx {
            state,
            storage,
            tasks,
            notify: &notify,
            target,
            shell_template: "",
            terminal_template: "",
            opener_rules: &[],
            preview: rules,
            answer: None,
        };
        command.run(&mut cx)
    }

    #[test]
    fn a_file_gives_one_waiting_request_for_the_preview_program() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let at = Location::new_local(dir.path().join("a.txt"));
        storage.write(&at, b"hello").expect("write the test row");
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = file_state(dir.path(), &storage, &["a.txt"]);
        let rules = PreviewRules::default();
        assert_eq!(
            run_with_preview(&PreviewOpen, &mut state, &storage, &tasks, &rules),
            Outcome::Handled
        );
        let request = state.open_request.as_ref().expect("the preview request");
        assert_eq!(request.program, "oxeye");
        assert_eq!(request.args, vec!["--preview".to_string(), at.to_string()]);
        assert_eq!(request.cwd, dir.path());
        assert_eq!(request.mode, SpawnMode::Wait);
    }

    #[test]
    fn the_config_names_another_program_and_arguments() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let at = Location::new_local(dir.path().join("a.png"));
        storage.write(&at, b"png").expect("write the test row");
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = file_state(dir.path(), &storage, &["a.png"]);
        let rules = PreviewRules {
            program: "my-preview".to_string(),
            overlay_args: vec!["-p".to_string(), "--one".to_string()],
            ..PreviewRules::default()
        };
        assert_eq!(
            run_with_preview(&PreviewOpen, &mut state, &storage, &tasks, &rules),
            Outcome::Handled
        );
        let request = state.open_request.as_ref().expect("the preview request");
        assert_eq!(request.program, "my-preview");
        assert_eq!(
            request.args,
            vec!["-p".to_string(), "--one".to_string(), at.to_string()]
        );
    }

    #[test]
    fn a_directory_enters_and_starts_no_preview() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let sub = dir.path().join("sub");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        storage
            .create_dir(&Location::new_local(&sub))
            .expect("make the test directory");
        storage
            .write(&Location::new_local(sub.join("inner.txt")), b"")
            .expect("write the inner row");
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = pane_state(dir.path(), &storage);
        let rules = PreviewRules::default();
        assert_eq!(
            run_with_preview(&PreviewOpen, &mut state, &storage, &tasks, &rules),
            Outcome::Handled
        );
        let pane = state.active_tab().and_then(Tab::focused).expect("the pane");
        assert_eq!(pane.at, Location::new_local(&sub));
        assert!(state.open_request.is_none());
    }

    #[test]
    fn a_disabled_preview_is_rejected_and_starts_nothing() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let at = Location::new_local(dir.path().join("a.txt"));
        storage.write(&at, b"hello").expect("write the test row");
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = pane_state(dir.path(), &storage);
        let rules = PreviewRules {
            enabled: false,
            ..PreviewRules::default()
        };
        assert_eq!(
            run_with_preview(&PreviewOpen, &mut state, &storage, &tasks, &rules),
            Outcome::rejected("the preview is disabled")
        );
        assert!(state.open_request.is_none());
    }

    #[test]
    fn a_missing_program_keeps_the_request_and_names_the_program() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let at = Location::new_local(dir.path().join("a.txt"));
        storage.write(&at, b"hello").expect("the write");
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = pane_state(dir.path(), &storage);
        let rules = PreviewRules {
            program: "bower-no-such-program".to_string(),
            ..PreviewRules::default()
        };
        assert_eq!(
            run_with_preview(&PreviewOpen, &mut state, &storage, &tasks, &rules),
            Outcome::Handled
        );
        let request = state.open_request.as_ref().expect("the preview request");
        assert_eq!(request.program, "bower-no-such-program");
        assert_eq!(request.mode, SpawnMode::Wait);
    }

    #[test]
    fn an_archive_file_holds_the_format_of_its_suffix() {
        assert!(is_archive(&Location::new_local("/tmp/one.zip")));
        assert!(is_archive(&Location::new_local("/tmp/one.tar.gz")));
        assert!(!is_archive(&Location::new_local("/tmp/one.txt")));
    }

    #[test]
    fn enter_on_an_archive_submits_one_extract_plan() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        storage
            .write(&Location::new_local(dir.path().join("one.zip")), b"")
            .expect("write the test archive");
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = pane_state(dir.path(), &storage);
        assert_eq!(
            run_with_preview(
                &commands::PaneEnter,
                &mut state,
                &storage,
                &tasks,
                &PreviewRules::default()
            ),
            Outcome::Handled
        );
        let views = tasks.snapshot();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].kind, PlanKind::Extract);
        assert!(state.open_request.is_none());
    }

    #[test]
    fn the_extract_folder_sits_beside_the_archive() {
        let at = Location::new_local("/tmp/one.zip");
        assert_eq!(
            commands::extract_target(&at),
            Location::new_local("/tmp/one")
        );
        let at = Location::new_local("/tmp/two.tar.gz");
        assert_eq!(
            commands::extract_target(&at),
            Location::new_local("/tmp/two")
        );
        let at = Location::new_local("/tmp/three.tar");
        assert_eq!(
            commands::extract_target(&at),
            Location::new_local("/tmp/three")
        );
    }

    #[test]
    fn enter_on_a_text_file_keeps_the_opener_rule() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let at = Location::new_local(dir.path().join("a.txt"));
        storage.write(&at, b"hello").expect("write the test row");
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let mut state = pane_state(dir.path(), &storage);
        assert_eq!(
            run_with_preview(
                &commands::PaneEnter,
                &mut state,
                &storage,
                &tasks,
                &PreviewRules::default()
            ),
            Outcome::Handled
        );
        let request = state.open_request.as_ref().expect("the open request");
        assert_eq!(request.program, "sh");
        assert_eq!(request.mode, SpawnMode::Detached);
    }

    #[test]
    fn the_catalog_holds_one_preview_row_and_no_toggle_row() {
        let rows = crate::rows();
        let row = rows
            .iter()
            .find(|row| row.id == "preview:open")
            .expect("the table holds the preview row");
        assert_eq!(row.chords, &["l", "Right"]);
        assert_eq!(row.section, "mgr");
        assert!(row.requirement.contains("R-97"));
        assert!(
            !rows.iter().any(|row| row.id == "preview:toggle"),
            "the table holds no preview:toggle row"
        );
    }

    #[test]
    fn the_manager_section_routes_l_and_enter_to_the_two_commands() {
        let keymap = bower_config::Keymap::default();
        let bindings = crate::build_keymap(&keymap, &crate::full_registry(), "\\")
            .expect("the default keymap builds");
        let sequence = crate::parse_sequence("l").expect("the chord parses");
        assert_eq!(
            bindings.lookup(crate::Section::Mgr, &sequence),
            Some(CommandId("preview:open"))
        );
        let sequence = crate::parse_sequence("Enter").expect("the chord parses");
        assert_eq!(
            bindings.lookup(crate::Section::Mgr, &sequence),
            Some(CommandId("pane:enter"))
        );
    }

    #[test]
    fn pane_enter_holds_the_enter_chord_only() {
        let row = crate::rows()
            .iter()
            .find(|row| row.id == "pane:enter")
            .expect("the table holds the enter row");
        assert_eq!(row.chords, &["Enter"]);
        assert_eq!(commands::PaneEnter.default_keys(), &["Enter"]);
    }
}
