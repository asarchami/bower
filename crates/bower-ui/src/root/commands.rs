//! Command run, outcome apply, process start, and notice helpers.

use std::sync::Arc;

use bower_core::{Answer, CmdCtx, Notice, NoticeKind, Outcome, ProcessSpec, SpawnMode};

use crate::dispatch;

use super::Root;
use super::preview::PreviewChild;
use super::root_mode::RETRY_COMMAND;

/// The name of the entry of one request: the last argument, or the folder.
fn request_name(spec: &ProcessSpec) -> String {
    spec.args
        .last()
        .cloned()
        .unwrap_or_else(|| spec.cwd.display().to_string())
}

impl Root {
    /// Run one command and answer true when it took the key (design section 9).
    pub fn run_command(&mut self, id: bower_core::CommandId, answer: Option<&Answer>) -> bool {
        let outcome = self.run_outcome(id, answer);
        if std::env::var_os("BOWER_KEY_LOG").is_some() {
            eprintln!("bower outcome: {outcome:?}");
        }
        self.apply_outcome(id, outcome)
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
                self.notifier.push(Notice {
                    kind: NoticeKind::Error,
                    text: reason,
                    action: None,
                });
                // The command took the key, and the notice holds the reason.
                true
            }
            Outcome::NeedsInput(spec) => {
                // The rows wait for the answer, and the view draws the row
                // (R-70, docs/overlays/design.md).
                self.input_text = spec.initial.clone();
                self.input_cursor = spec.initial.chars().count();
                self.input = Some(spec);
                self.input_origin = Some(id);
                self.overlay = self.derive_overlay();
                true
            }
        }
    }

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
            Ok(()) => self.notifier.push(Notice {
                kind: NoticeKind::Info,
                text: format!("the opener starts: {}", request_name(spec)),
                action: None,
            }),
            Err(error) => self.notifier.push(Notice {
                kind: NoticeKind::Error,
                text: error.to_string(),
                action: None,
            }),
        }
    }

    /// Start the one preview child, or reject the request (R-99, R-101, D-81).
    ///
    /// A running child rejects the request with one notice, and a missing
    /// program gives one error notice with no handle (R-99, R-101).
    fn start_preview(&mut self, spec: &ProcessSpec) {
        if self.preview_child.is_some() {
            self.notifier.push(Notice {
                kind: NoticeKind::Error,
                text: "a preview is open".to_string(),
                action: None,
            });
            return;
        }
        let storage = Arc::clone(&self.storage);
        match PreviewChild::start(spec, storage) {
            Ok(child) => {
                self.preview_child = Some(child);
                self.notifier.push(Notice {
                    kind: NoticeKind::Info,
                    text: format!("the preview opens: {}", request_name(spec)),
                    action: None,
                });
            }
            Err(error) => self.notifier.push(Notice {
                kind: NoticeKind::Error,
                text: format!(
                    "the preview program starts no child: {}: {error}",
                    spec.program
                ),
                action: None,
            }),
        }
    }

    /// Run one command and answer its outcome, with no view change (R-70).
    fn run_outcome(&mut self, id: bower_core::CommandId, answer: Option<&Answer>) -> Outcome {
        if id == RETRY_COMMAND {
            return self.retry_answer(answer);
        }
        if let Some(outcome) = self.root_mode_navigation(id) {
            return outcome;
        }
        let target = self.state.focus;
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
            answer,
        };
        dispatch::run(&self.dispatcher.registry, id, &mut cx)
    }

    /// Run one command with the text of a `:` line (R-70, R-84).
    pub(super) fn run_with_text(&mut self, id: bower_core::CommandId, text: &str) -> bool {
        let first = self.run_outcome(id, None);
        match first {
            Outcome::NeedsInput(spec) => {
                let answer = Answer::new(spec.prompt, text);
                self.run_command(id, Some(&answer))
            }
            _ => {
                self.stale = true;
                true
            }
        }
    }

    /// Run one undo or redo step and answer true when the step took effect
    /// (R-129).
    pub(super) fn run_step(&mut self, id: bower_core::CommandId) -> bool {
        let outcome = self.run_outcome(id, None);
        let took_effect = matches!(outcome, Outcome::Handled);
        self.apply_outcome(id, outcome);
        took_effect
    }
}
