//! Command run, outcome apply, process start, and notice helpers.

use std::sync::Arc;

use bower_config::ServerRow;
use bower_core::{Answer, CmdCtx, Notice, NoticeKind, Outcome, PlaceKind, ProcessSpec, SpawnMode};
use bower_shared::Scheme;

use crate::dispatch;

use super::Root;
use super::model::palette_context_of;
use super::preview::PreviewChild;
use super::root_mode::RETRY_COMMAND;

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
        if self.run_search_command(id) {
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

    /// Draw the result of one command run and answer true when it took the key
    /// (design section 9).
    fn apply_outcome(&mut self, id: bower_core::CommandId, outcome: Outcome) -> bool {
        match outcome {
            Outcome::Handled => {
                // The key handler holds no window, so the next render rebuilds
                // the list and the other views from the state (R-4).
                self.stale = true;
                if id.as_str() == "pane:elevate" {
                    self.start_elevation_probe();
                }
                if id.as_str() == "pane:drop-elevation" {
                    self.cancel_root_background();
                }
                // Each handled favorite command saves the new rows (R-155,
                // R-167).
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
                // A create writes on the command thread, so the pane reads
                // its directory again here (R-29, N-16).
                if matches!(
                    id.as_str(),
                    "file:create-dir"
                        | "file:create-file"
                        | "file:create-symlink"
                        | "file:create-hardlink"
                ) {
                    self.reload_panes();
                }
                // A child that exited frees the slot, so the next request
                // works (R-99).
                self.sync_preview_child();
                // D-43: a command never starts a child. The frame starts the
                // request and clears the field.
                if let Some(spec) = self.state.open_request.take() {
                    self.start_request(spec);
                }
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
            // The conflict modal opens in W5.
            Outcome::Conflict(_) => true,
        }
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
