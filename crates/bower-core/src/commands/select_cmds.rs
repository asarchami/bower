//! Selection commands.

use std::path::Path;

use bower_fs::Glob;
use bower_shared::{Entry, Location};

use crate::layout::{Pane, Tab};
use crate::state::AppState;
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::common::command_meta;
use super::nav_cmds::{CursorStep, cursor_entry, step_cursor};

/// Toggle the mark of the entry under the cursor (R-25, R-133).
///
/// The cursor moves one row down after the toggle, so a run of files takes
/// one key per file (D-108).
#[derive(Clone, Copy, Debug, Default)]
pub struct SelectToggle;

impl Command for SelectToggle {
    command_meta!("select:toggle", "Toggle a mark", Group::Select, &["Space"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some((at, _)) = cursor_entry(cx.state) else {
            return Outcome::rejected("the pane holds no entry at the cursor");
        };
        cx.state.marks.toggle(at);
        step_cursor(cx, CursorStep::Down)
    }
}

/// The locations of the rows of the focused pane that `keep` accepts (R-118).
fn rows_where(state: &AppState, keep: impl Fn(&Entry) -> bool) -> Vec<Location> {
    let Some(pane) = state.active_tab().and_then(Tab::focused) else {
        return Vec::new();
    };
    pane.listing
        .entries
        .iter()
        .filter(|entry| keep(entry))
        .map(|entry| pane.at.join(&entry.name))
        .collect()
}

/// Mark every location of one list (R-118).
fn mark_rows(cx: &mut CmdCtx, rows: Vec<Location>) -> Outcome {
    if rows.is_empty() {
        return Outcome::rejected("no row matches");
    }
    for at in rows {
        cx.state.marks.insert(at);
    }
    Outcome::Handled
}

/// Mark every row of the focused pane (R-118).
#[derive(Clone, Copy, Debug, Default)]
pub struct SelectAll;

impl Command for SelectAll {
    command_meta!("select:all", "Mark every row", Group::Select, &["Ctrl+a"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let rows = rows_where(cx.state, |_| true);
        mark_rows(cx, rows)
    }
}

/// Drop every mark of the app (R-118).
#[derive(Clone, Copy, Debug, Default)]
pub struct SelectNone;

impl Command for SelectNone {
    command_meta!("select:none", "Drop every mark", Group::Select, &["Ctrl+n"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.marks.clear();
        Outcome::Handled
    }
}

/// Flip the mark of every row of the focused pane (R-118).
#[derive(Clone, Copy, Debug, Default)]
pub struct SelectInvert;

impl Command for SelectInvert {
    command_meta!("select:invert", "Invert the marks", Group::Select, &[",v"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let rows = rows_where(cx.state, |_| true);
        if rows.is_empty() {
            return Outcome::rejected("the pane holds no entry");
        }
        for at in rows {
            cx.state.marks.toggle(at);
        }
        Outcome::Handled
    }
}

/// Mark the rows of the focused pane that match one glob (R-118).
#[derive(Clone, Copy, Debug, Default)]
pub struct SelectGlob;

impl Command for SelectGlob {
    command_meta!("select:glob", "Mark a glob", Group::Select, &[",g"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let pattern = match cx.ask("Select pattern", "") {
            Ok(pattern) => pattern,
            Err(need) => return need,
        };
        let glob = match Glob::parse(&pattern) {
            Ok(glob) => glob,
            Err(error) => return Outcome::rejected(error.to_string()),
        };
        let rows = rows_where(cx.state, |entry| glob.matches(entry));
        mark_rows(cx, rows)
    }
}

/// Mark the rows of the focused pane with the suffix of the cursor entry
/// (R-118).
#[derive(Clone, Copy, Debug, Default)]
pub struct SelectSameExt;

impl Command for SelectSameExt {
    command_meta!(
        "select:same-ext",
        "Mark the same suffix",
        Group::Select,
        &[",x"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(wanted) = cursor_extension(cx.state) else {
            return Outcome::rejected("the cursor entry holds no suffix");
        };
        let rows = rows_where(cx.state, |entry| {
            extension_of(&entry.name_lossy()).is_some_and(|suffix| suffix == wanted)
        });
        mark_rows(cx, rows)
    }
}

/// The suffix of the cursor entry, in lower case (R-118).
fn cursor_extension(state: &AppState) -> Option<String> {
    let pane = state.active_tab().and_then(Tab::focused)?;
    extension_of(&pane.current()?.name_lossy())
}

/// The suffix of one name, in lower case (R-118).
fn extension_of(name: &str) -> Option<String> {
    Path::new(name)
        .extension()
        .map(|suffix| suffix.to_string_lossy().to_lowercase())
}

/// The places of the rows between two cursor positions (R-26).
fn rows_between(pane: &Pane, start: usize, end: usize) -> Vec<Location> {
    let entries = &pane.listing.entries;
    if entries.is_empty() {
        return Vec::new();
    }
    let last = entries.len() - 1;
    let low = start.min(end).min(last);
    let high = start.max(end).min(last);
    entries[low..=high]
        .iter()
        .map(|entry| pane.at.join(&entry.name))
        .collect()
}

/// Open a range at the cursor, or mark the rows of the open range (R-26).
#[derive(Clone, Copy, Debug, Default)]
pub struct SelectVisual;

impl Command for SelectVisual {
    command_meta!("select:visual", "Range select", Group::Select, &["v"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let start = cx.state.visual_start;
        let (rows, cursor) = {
            let Some(pane) = cx.state.active_tab().and_then(|tab| tab.focused()) else {
                return Outcome::rejected("the pane is gone");
            };
            let rows = start.map(|start| rows_between(pane, start, pane.cursor));
            (rows, pane.cursor)
        };
        match rows {
            Some(rows) => {
                for at in rows {
                    cx.state.marks.insert(at);
                }
                cx.state.visual_start = None;
            }
            None => cx.state.visual_start = Some(cursor),
        }
        Outcome::Handled
    }
}

/// Drop every mark (R-26).
#[derive(Clone, Copy, Debug, Default)]
pub struct SelectClear;

impl Command for SelectClear {
    command_meta!(
        "select:clear",
        "Clear the marks",
        Group::Select,
        &["Ctrl+Shift+Space"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.marks.clear();
        Outcome::Handled
    }
}

/// Leave the open range and keep the marks (R-26, R-69).
#[derive(Clone, Copy, Debug, Default)]
pub struct InputCancel;

impl Command for InputCancel {
    command_meta!("input:cancel", "Cancel the input", Group::App, &["Esc"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.visual_start = None;
        Outcome::Handled
    }
}
