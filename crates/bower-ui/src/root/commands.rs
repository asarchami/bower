//! Command run, outcome apply, process start, and notice helpers.

use std::sync::Arc;

use bower_config::ServerRow;
use bower_core::{
    Answer, CmdCtx, ConflictChoice, ConflictPolicy, Notice, NoticeKind, Outcome, PlaceKind,
    ProcessSpec, SpawnMode,
};
use bower_shared::{Location, Scheme};

use crate::dispatch;

use super::model::palette_context_of;
use super::preview::{PreviewChild, lock_value};
use super::root_mode::RETRY_COMMAND;
use super::{CUSTOM_COMMAND_PROMPT, OpenWithReply, OpenWithState, Root};

/// The saved server rows of the sidebar, in row order (R-4, A-5).
fn server_rows(sidebar: &bower_core::SidebarState) -> Vec<ServerRow> {
    sidebar
        .places
        .iter()
        .filter_map(|place| {
            if place.kind != PlaceKind::Server {
                return None;
            }
            match &place.at.scheme {
                Scheme::Ssh { destination, .. } => Some(ServerRow {
                    destination: destination.clone(),
                }),
                Scheme::Local | Scheme::Archive { .. } => None,
            }
        })
        .collect()
}

/// The name of the entry of one request: the last argument, or the folder.
fn request_name(spec: &ProcessSpec) -> String {
    spec.args
        .last()
        .cloned()
        .unwrap_or_else(|| spec.cwd.display().to_string())
}

impl Root {
    /// Push one error notice (R-41).
    pub(super) fn notify_error(&mut self, text: impl Into<String>) {
        self.notifier.push(Notice {
            kind: NoticeKind::Error,
            text: text.into(),
            action: None,
        });
    }

    /// Push one info notice (R-41).
    pub(super) fn notify_info(&mut self, text: impl Into<String>) {
        self.notifier.push(Notice {
            kind: NoticeKind::Info,
            text: text.into(),
            action: None,
        });
    }
}

impl Root {
    /// Run one command and answer true when it took the key (design section 9).
    pub fn run_command(&mut self, id: bower_core::CommandId, answer: Option<&Answer>) -> bool {
        if self.run_nav_ux_command(id, None) {
            return true;
        }
        if id.as_str() == "file:open-with" && answer.is_none() {
            return self.open_with_from_focused_pane();
        }
        if self.run_search_command(id) {
            return true;
        }
        if self.run_modal_command(id, answer) {
            return true;
        }
        let servers_before = server_rows(&self.state.sidebar);
        let outcome = self.run_outcome(id, answer);
        if std::env::var_os("BOWER_KEY_LOG").is_some() {
            eprintln!("bower outcome: {outcome:?}");
        }
        let took = self.apply_outcome(id, outcome);
        self.palette_context = palette_context_of(&self.state);
        self.save_changed_servers(servers_before);
        took
    }

    /// Open the `Open with` chooser for the focused pane entry (R-6).
    fn open_with_from_focused_pane(&mut self) -> bool {
        let target = self.state.active_tab().and_then(|tab| {
            let pane = tab.focused()?;
            let entry = pane.current()?;
            Some(pane.at.join(&entry.name))
        });
        match target {
            Some(target) => self.open_open_with(target),
            None => {
                self.notify_error("the pane holds no entry to act on");
                true
            }
        }
    }

    /// Save the server rows when a command changes them (R-4, A-5).
    ///
    /// Removing a saved row writes only the remaining rows. Live connections
    /// and favorites stay as they are.
    fn save_changed_servers(&mut self, before: Vec<ServerRow>) {
        let rows = server_rows(&self.state.sidebar);
        if rows != before {
            (self.persist).servers(&rows);
        }
    }

    /// Save the sidebar order and collapse state, and keep the mount-refresh
    /// order in sync with the live state (R-7, R-15, D-2).
    pub(super) fn persist_sidebar(&mut self) {
        let snapshot =
            bower_core::sidebar::persist_snapshot(&self.state.sidebar, &self.sidebar_order);
        self.sidebar_order = snapshot.clone();
        (self.persist).sidebar(&snapshot);
    }

    /// Save the favorite and server rows after a sidebar reorder (R-7).
    pub(super) fn persist_sidebar_rows(&mut self) {
        (self.persist).favorites(
            &bower_core::sidebar::favorite_rows(&self.state.sidebar),
            &bower_core::sidebar::favorite_file_rows(&self.state.sidebar),
        );
        (self.persist).servers(&server_rows(&self.state.sidebar));
    }

    /// Draw the result of one command run and answer true when it took the key
    /// (design section 9).
    fn apply_outcome(&mut self, id: bower_core::CommandId, outcome: Outcome) -> bool {
        match outcome {
            Outcome::Handled => {
                // The key handler holds no window, so the next render rebuilds
                // the list and the other views from the state (R-4).
                self.apply_handled_command(id);
                true
            }
            Outcome::Rejected(reason) => {
                self.notify_error(reason);
                // The command took the key, and the notice holds the reason.
                true
            }
            Outcome::NeedsInput(spec) => {
                // The rows wait for the answer, and the view draws the row
                // (R-70, docs/overlays/design.md).
                self.input_text = spec.initial.clone();
                self.input_cursor = spec.initial.chars().count();
                self.input_hover = None;
                self.input = Some(spec);
                self.input_origin = Some(id);
                self.overlay = self.derive_overlay();
                true
            }
            Outcome::Conflict(prompt) => {
                self.open_conflict_modal(prompt, id);
                true
            }
        }
    }

    /// Apply the follow-up side effects of one handled command run (R-4, R-8).
    fn apply_handled_command(&mut self, id: bower_core::CommandId) {
        self.stale = true;
        self.sync_theme_toggle(id);
        self.apply_handled_elevation(id);
        self.persist_handled_rows(id);
        self.apply_handled_create(id);
        // A child that exited frees the slot, so the next request works
        // (R-99).
        self.sync_preview_child();
        // D-43: a command never starts a child. The frame starts the request
        // and clears the field.
        if let Some(spec) = self.state.open_request.take() {
            self.start_request(spec);
        }
    }

    /// Sync the live theme and save the mode after a theme toggle (R-8, A-6).
    fn sync_theme_toggle(&mut self, id: bower_core::CommandId) {
        if id.as_str() != "view:toggle-theme" {
            return;
        }
        let mode = self.state.theme_mode;
        self.theme.mode = mode;
        self.hover_token_set = false;
        if let Err(error) = (self.persist).theme_mode(mode) {
            self.notify_error(error);
        }
    }

    /// Apply the elevation follow-up of one handled command (R-103, R-104).
    fn apply_handled_elevation(&mut self, id: bower_core::CommandId) {
        if id.as_str() == "pane:elevate" {
            self.start_elevation_probe();
        }
        if id.as_str() == "pane:drop-elevation" {
            self.cancel_root_background();
        }
    }

    /// Save the sidebar rows that a handled command changed (R-155, R-167).
    fn persist_handled_rows(&mut self, id: bower_core::CommandId) {
        if matches!(
            id.as_str(),
            "sidebar:favorite-add"
                | "file:favorite-add"
                | "sidebar:favorite-remove"
                | "sidebar:favorite-rename"
                | "sidebar:favorite-move-up"
                | "sidebar:favorite-move-down"
        ) {
            (self.persist).favorites(
                &bower_core::sidebar::favorite_rows(&self.state.sidebar),
                &bower_core::sidebar::favorite_file_rows(&self.state.sidebar),
            );
        }
        if matches!(
            id.as_str(),
            "sidebar:favorite-move-up" | "sidebar:favorite-move-down" | "sidebar:toggle-section"
        ) {
            self.persist_sidebar();
        }
    }

    /// Reload the panes after a handled create command (R-29, N-16).
    fn apply_handled_create(&mut self, id: bower_core::CommandId) {
        if matches!(
            id.as_str(),
            "file:create-dir" | "file:create-file" | "file:create-symlink" | "file:create-hardlink"
        ) {
            self.reload_panes();
        }
    }
}

impl Root {
    /// Run one modal command that the root handles itself (R-7).
    fn run_modal_command(&mut self, id: bower_core::CommandId, answer: Option<&Answer>) -> bool {
        match id.as_str() {
            "file:bulk-rename" => {
                let _ = self.open_bulk_rename();
                true
            }
            "file:editor-rename" => {
                let sources = bower_core::item_list(&self.state);
                let _ = self.start_editor_rename(&sources);
                true
            }
            "file:rename" if answer.is_none() => {
                let items = bower_core::item_list(&self.state);
                if items.len() < 2 {
                    return false;
                }
                let _ = self.open_bulk_rename();
                true
            }
            "file:open-with-custom" => {
                let Some(answer) = answer else {
                    return true;
                };
                let text = answer.text.trim().to_string();
                if text.is_empty() {
                    self.notify_error("the command is empty");
                    return true;
                }
                let id = bower_core::CommandId("file:open-with");
                let answer = Answer::new("Open with", text);
                let outcome = self.run_core_outcome(id, Some(&answer));
                let _ = self.apply_outcome(id, outcome);
                true
            }
            _ => false,
        }
    }

    /// Toggle the `Apply to all` choice of the open conflict modal (R-6).
    pub(super) fn toggle_conflict_apply_all(&mut self) {
        if let Some(state) = self.conflict.as_mut() {
            state.apply_all = !state.apply_all;
        }
    }

    /// Submit one policy from the open conflict modal (R-6, D-3).
    pub(super) fn submit_conflict_policy(&mut self, policy: ConflictPolicy) {
        let apply_all = self.conflict.as_ref().is_some_and(|state| state.apply_all);
        self.submit_conflict_choice(ConflictChoice { policy, apply_all });
    }

    /// Apply one structured conflict choice to the command or drag that asked
    /// (R-6, D-3).
    pub(super) fn submit_conflict_choice(&mut self, choice: ConflictChoice) {
        let Some(state) = self.conflict.take() else {
            return;
        };
        let text = conflict_answer_text(choice);
        if state.origin.as_str() == super::drag::DRAG_DROP_COMMAND {
            let _ = self.submit_drag_conflict(&text);
            self.overlay = self.derive_overlay();
            self.stale = true;
            return;
        }
        let label = Outcome::Conflict(state.prompt).to_string();
        self.overlay = self.derive_overlay();
        let answer = Answer::new(label, text);
        self.run_command(state.origin, Some(&answer));
    }

    /// Close the conflict modal without a choice (R-6).
    pub(super) fn cancel_conflict(&mut self) {
        let Some(state) = self.conflict.take() else {
            return;
        };
        if state.origin.as_str() == super::drag::DRAG_DROP_COMMAND {
            self.pending_drop = None;
            self.overlay = self.derive_overlay();
            self.stale = true;
            return;
        }
        self.overlay = self.derive_overlay();
        let _ = self.run_command(bower_core::CommandId("input:cancel"), None);
    }
}

/// The answer text of one structured conflict choice (R-6, D-3).
fn conflict_answer_text(choice: ConflictChoice) -> String {
    let policy = match choice.policy {
        ConflictPolicy::Replace => "replace",
        ConflictPolicy::KeepBoth => "keep-both",
        ConflictPolicy::Skip => "skip",
        ConflictPolicy::Ask => "ask-each",
    };
    if choice.apply_all {
        format!("{policy}:all")
    } else {
        policy.to_string()
    }
}

impl Root {
    /// Start the child of one request, in its spawn mode (R-37, R-99, D-81).
    pub(super) fn start_request(&mut self, spec: ProcessSpec) {
        match spec.mode {
            SpawnMode::Detached => self.start_detached(&spec),
            SpawnMode::Wait => self.start_preview(&spec),
        }
    }

    /// Start one detached child and report it (R-36, R-37, D-44).
    ///
    /// A started child reports one line, so the user sees that the opener took
    /// the entry. A terminal handler shows no window of its own.
    fn start_detached(&mut self, spec: &ProcessSpec) {
        match bower_core::process::spawn(spec) {
            Ok(()) => self.notify_info(format!("the opener starts: {}", request_name(spec))),
            Err(error) => self.notify_error(error.to_string()),
        }
    }

    /// Start the one preview child, or reject the request (R-99, R-101, D-81).
    ///
    /// A running child rejects the request with one notice, and a missing
    /// program gives one error notice with no handle (R-99, R-101).
    fn start_preview(&mut self, spec: &ProcessSpec) {
        if self.preview_child.is_some() {
            self.notify_error("a preview is open");
            return;
        }
        let storage = Arc::clone(&self.storage);
        match PreviewChild::start(spec, storage) {
            Ok(child) => {
                self.preview_child = Some(child);
                self.notify_info(format!("the preview opens: {}", request_name(spec)));
            }
            Err(error) => self.notify_error(format!(
                "the preview program starts no child: {}: {error}",
                spec.program
            )),
        }
    }
}

impl Root {
    /// Open the `Open with` chooser for one file and start the lookup off the
    /// UI thread (R-6, N-1).
    pub fn open_open_with(&mut self, target: Location) -> bool {
        self.clear_overlays();
        self.open_with_generation = self.open_with_generation.wrapping_add(1);
        let generation = self.open_with_generation;
        *lock_value(&self.open_with_slot) = None;
        self.open_with_pending = true;
        self.open_with = Some(OpenWithState {
            open: true,
            target: target.clone(),
            mime: String::new(),
            apps: Vec::new(),
            cursor: 0,
            loading: true,
            hover: None,
        });
        let lookup = Arc::clone(&self.open_with_lookup);
        let slot = Arc::clone(&self.open_with_slot);
        let path = target.path.clone();
        let built = std::thread::Builder::new()
            .name("bower-open-with".to_string())
            .spawn(move || {
                let mime = bower_fs::mime::detect_mime(&path, false).unwrap_or_default();
                let apps = if mime.is_empty() {
                    Vec::new()
                } else {
                    lookup(&mime)
                };
                *lock_value(&slot) = Some(OpenWithReply {
                    generation,
                    mime,
                    apps,
                });
            });
        if let Err(error) = built {
            self.open_with_pending = false;
            if let Some(state) = self.open_with.as_mut() {
                state.loading = false;
            }
            self.notify_error(format!("the open-with lookup starts no worker: {error}"));
        }
        self.stale = true;
        self.overlay = self.derive_overlay();
        true
    }

    /// Close the `Open with` chooser and drop a running lookup (R-6).
    pub fn close_open_with(&mut self) -> bool {
        self.open_with_generation = self.open_with_generation.wrapping_add(1);
        self.open_with_pending = false;
        *lock_value(&self.open_with_slot) = None;
        let was_open = self.open_with.take().is_some_and(|state| state.open);
        if was_open {
            self.stale = true;
            self.overlay = self.derive_overlay();
        }
        was_open
    }

    /// Apply the one finished desktop-app lookup (R-6, N-1).
    pub fn poll_open_with(&mut self) -> bool {
        let Some(done) = lock_value(&self.open_with_slot).take() else {
            return false;
        };
        if done.generation != self.open_with_generation {
            return false;
        }
        self.open_with_pending = false;
        let Some(state) = self.open_with.as_mut() else {
            return false;
        };
        state.mime = done.mime;
        state.apps = done.apps;
        state.loading = false;
        state.cursor = state.cursor.min(state.apps.len());
        self.stale = true;
        true
    }

    /// Launch one matched desktop application for the chooser target (R-6).
    pub fn choose_open_with_app(&mut self, index: usize) -> bool {
        let Some(state) = self.open_with.clone() else {
            return false;
        };
        let Some(app) = state.apps.get(index).cloned() else {
            return false;
        };
        if !matches!(&state.target.scheme, Scheme::Local) {
            self.notify_error("Open with supports a local file");
            return false;
        }
        match bower_fs::desktop_apps::launch_desktop_app(&app, &state.target.path) {
            Ok(()) => {
                self.open_with = None;
                self.open_with_pending = false;
                self.open_with_generation = self.open_with_generation.wrapping_add(1);
                self.stale = true;
                self.overlay = self.derive_overlay();
                true
            }
            Err(error) => {
                self.notify_error(format!("the app starts no child: {}: {error}", app.name));
                false
            }
        }
    }

    /// Close the chooser and open the custom command input row (R-6, D-5).
    pub fn choose_open_with_custom(&mut self) -> bool {
        if self.open_with.is_none() {
            return false;
        }
        self.close_open_with();
        self.input = Some(bower_core::InputSpec::new(CUSTOM_COMMAND_PROMPT));
        self.input_text.clear();
        self.input_cursor = 0;
        self.input_hover = None;
        self.input_origin = Some(bower_core::CommandId("file:open-with-custom"));
        self.overlay = self.derive_overlay();
        self.stale = true;
        true
    }
}

impl Root {
    /// Run one command and answer its outcome, with no view change (R-70).
    fn run_outcome(&mut self, id: bower_core::CommandId, answer: Option<&Answer>) -> Outcome {
        if id == RETRY_COMMAND {
            return self.retry_answer(answer);
        }
        if let Some(outcome) = self.async_local_navigation(id) {
            return outcome;
        }
        self.run_core_outcome(id, answer)
    }

    /// Run one command without the background navigation intercept (R-8).
    fn run_core_outcome(&mut self, id: bower_core::CommandId, answer: Option<&Answer>) -> Outcome {
        if id.as_str() == "ssh:reconnect" {
            self.cancel_reconnect_tasks();
        }
        let target = self.state.focus;
        let io = self.io_adapter();
        let outcome = {
            let mut cx = CmdCtx {
                state: &mut self.state,
                storage: &self.storage,
                tasks: &self.tasks,
                notify: &self.notifier,
                target,
                shell_template: &self.shell_template,
                terminal_template: &self.terminal_template,
                opener_rules: &self.opener_rules,
                preview: &self.preview,
                favorite_prompt_dir: self.favorite_prompt_dir,
                favorite_prompt_file: self.favorite_prompt_file,
                answer,
                io: &io,
            };
            dispatch::run(&self.dispatcher.registry, id, &mut cx)
        };
        self.absorb_io(&io);
        outcome
    }

    /// Finish one command whose worker resolved its target (R-8).
    pub(super) fn run_core_command(&mut self, id: bower_core::CommandId) {
        let servers_before = server_rows(&self.state.sidebar);
        let outcome = self.run_core_outcome(id, None);
        let _ = self.apply_outcome(id, outcome);
        self.palette_context = palette_context_of(&self.state);
        self.save_changed_servers(servers_before);
    }

    /// Run one command with the text of a `:` line (R-70, R-84).
    pub(super) fn run_with_text(&mut self, id: bower_core::CommandId, text: &str) -> bool {
        let servers_before = server_rows(&self.state.sidebar);
        let first = self.run_outcome(id, None);
        match first {
            Outcome::NeedsInput(spec) => {
                let answer = Answer::new(spec.prompt, text);
                self.run_command(id, Some(&answer))
            }
            _ => {
                self.stale = true;
                self.save_changed_servers(servers_before);
                true
            }
        }
    }

    /// Run one undo or redo step and answer true when the step took effect
    /// (R-129).
    pub(super) fn run_step(&mut self, id: bower_core::CommandId) -> bool {
        let servers_before = server_rows(&self.state.sidebar);
        let outcome = self.run_outcome(id, None);
        let took_effect = matches!(outcome, Outcome::Handled);
        self.apply_outcome(id, outcome);
        self.save_changed_servers(servers_before);
        took_effect
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    use bower_config::ThemeMode;
    use bower_core::{AppState, CommandId, NoticeKind, Pane, Tab};
    use bower_fs::Storage;
    use bower_fs::desktop_apps::DesktopApp;
    use bower_shared::{Location, PaneId, TabId};

    use crate::root::{
        CUSTOM_COMMAND_LABEL, CUSTOM_COMMAND_PROMPT, Overlay, Persist, test_root, wait_until,
    };

    use super::*;

    struct RecordingPersist {
        modes: Mutex<Vec<ThemeMode>>,
        result: Result<(), String>,
    }

    impl Persist for RecordingPersist {
        fn session(&self, _state: &AppState) {}

        fn favorites(&self, _folders: &[(String, String)], _files: &[(String, String)]) {}

        fn servers(&self, _rows: &[bower_config::ServerRow]) {}

        fn frecency(&self, _rows: &[bower_core::frecency::FrecencyRow]) {}

        fn sidebar(&self, _data: &bower_config::SidebarPersist) {}

        fn theme_mode(&self, mode: ThemeMode) -> Result<(), String> {
            self.modes.lock().expect("the persist lock").push(mode);
            self.result.clone()
        }
    }

    fn root_over(dir: &Path) -> Root {
        let storage = bower_fs::Local::new();
        let at = Location::new_local(dir);
        let listing = storage.read_dir(&at).expect("the directory reads");
        test_root(AppState::new(Tab::new(
            TabId(1),
            Pane::new(PaneId(1), listing),
        )))
    }

    fn sample_file(dir: &tempfile::TempDir) -> Location {
        let storage = bower_fs::Local::new();
        let file = Location::new_local(dir.path().join("note.txt"));
        storage.write(&file, b"hello").expect("the test file");
        file
    }

    fn wait_for_open_with(root: &mut Root) {
        assert!(wait_until(|| {
            root.poll_open_with();
            root.open_with.as_ref().is_some_and(|state| !state.loading)
        }));
    }

    fn open_without_apps(root: &mut Root, file: Location) {
        root.open_with_lookup = Arc::new(|_| Vec::new());
        assert!(root.open_open_with(file));
        wait_for_open_with(root);
    }

    #[test]
    fn open_with_lookup_runs_off_thread_and_lists_desktop_apps() {
        let dir = tempfile::tempdir().expect("the test directory");
        let file = sample_file(&dir);
        let mut root = root_over(dir.path());
        let expected = DesktopApp {
            id: "test-editor.desktop".to_string(),
            name: "Test Editor".to_string(),
            exec: "true %f".to_string(),
        };
        let answer = expected.clone();
        root.open_with_lookup = Arc::new(move |mime| {
            if mime == "text/plain" {
                vec![answer.clone()]
            } else {
                Vec::new()
            }
        });
        assert!(root.open_open_with(file.clone()));
        let state = root.open_with.as_ref().expect("the chooser");
        assert!(state.open);
        assert!(state.loading);
        assert_eq!(state.target, file);
        assert!(state.apps.is_empty());
        wait_for_open_with(&mut root);
        let state = root.open_with.as_ref().expect("the chooser");
        assert_eq!(state.mime, "text/plain");
        assert_eq!(state.apps, vec![expected]);
        assert_eq!(state.custom_row(), 1);
        assert_eq!(state.item_count(), 2);
        assert_eq!(CUSTOM_COMMAND_LABEL, "Custom command…");
    }

    #[test]
    fn open_with_without_matching_apps_keeps_the_custom_fallback() {
        let dir = tempfile::tempdir().expect("the test directory");
        let file = sample_file(&dir);
        let mut root = root_over(dir.path());
        open_without_apps(&mut root, file);
        let state = root.open_with.as_ref().expect("the chooser");
        assert!(state.apps.is_empty());
        assert_eq!(state.custom_row(), 0);
        assert_eq!(state.item_count(), 1);
    }

    #[test]
    fn open_with_custom_command_opens_the_input_prompt() {
        let dir = tempfile::tempdir().expect("the test directory");
        let file = sample_file(&dir);
        let mut root = root_over(dir.path());
        open_without_apps(&mut root, file);
        assert!(root.choose_open_with_custom());
        assert!(root.open_with.is_none());
        assert_eq!(root.overlay, Overlay::Input);
        let spec = root.input.as_ref().expect("the input row");
        assert_eq!(spec.prompt, CUSTOM_COMMAND_PROMPT);
        assert_eq!(spec.prompt, "Custom command");
        assert_eq!(root.input_origin, Some(CommandId("file:open-with-custom")));
    }

    #[test]
    fn choose_open_with_app_reports_a_launch_failure_and_keeps_the_chooser() {
        let dir = tempfile::tempdir().expect("the test directory");
        let file = sample_file(&dir);
        let mut root = root_over(dir.path());
        root.open_with = Some(OpenWithState {
            open: true,
            target: file,
            mime: "text/plain".to_string(),
            apps: vec![DesktopApp {
                id: "missing.desktop".to_string(),
                name: "Missing App".to_string(),
                exec: "/nonexistent-bower-test-app %f".to_string(),
            }],
            cursor: 0,
            loading: false,
            hover: None,
        });
        assert!(!root.choose_open_with_app(0));
        assert!(root.open_with.is_some());
        let notices = root.notifier.snapshot();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind, NoticeKind::Error);
    }

    fn toggled_light_root(dir: &Path, result: Result<(), String>) -> Root {
        let mut root = root_over(dir);
        let persist = Arc::new(RecordingPersist {
            modes: Mutex::new(Vec::new()),
            result,
        });
        root.persist = persist.clone();
        assert!(root.run_command(CommandId("view:toggle-theme"), None));
        assert_eq!(root.state.theme_mode, ThemeMode::Light);
        assert_eq!(root.theme.mode, ThemeMode::Light);
        assert_eq!(
            *persist.modes.lock().expect("the persist lock"),
            vec![ThemeMode::Light]
        );
        root
    }

    #[test]
    fn view_toggle_theme_syncs_theme_and_persists_the_mode() {
        let dir = tempfile::tempdir().expect("the test directory");
        let root = toggled_light_root(dir.path(), Ok(()));
        assert!(root.notifier.snapshot().is_empty());
    }

    #[test]
    fn view_toggle_theme_resets_the_hover_tokens() {
        let dir = tempfile::tempdir().expect("the test directory");
        let mut root = root_over(dir.path());
        root.persist = Arc::new(RecordingPersist {
            modes: Mutex::new(Vec::new()),
            result: Ok(()),
        });
        root.hover_token_set = true;
        assert!(root.run_command(CommandId("view:toggle-theme"), None));
        assert!(!root.hover_token_set);
        assert_eq!(root.theme.mode, ThemeMode::Light);
    }

    #[test]
    fn view_toggle_theme_keeps_the_mode_and_reports_a_persist_error() {
        let dir = tempfile::tempdir().expect("the test directory");
        let root = toggled_light_root(dir.path(), Err("the config does not write".to_string()));
        let notices = root.notifier.snapshot();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind, NoticeKind::Error);
        assert_eq!(notices[0].text, "the config does not write");
    }

    #[test]
    fn close_open_with_clears_the_chooser_and_drops_the_reply() {
        let dir = tempfile::tempdir().expect("the test directory");
        let file = sample_file(&dir);
        let mut root = root_over(dir.path());
        root.open_with_lookup = Arc::new(|_| Vec::new());
        assert!(root.open_open_with(file));
        assert!(root.close_open_with());
        assert!(root.open_with.is_none());
        assert!(!root.open_with_pending);
        assert!(!root.poll_open_with());
    }
}
