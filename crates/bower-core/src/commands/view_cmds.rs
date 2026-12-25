//! Sort, filter, hidden, and line mode commands.

use bower_config::LineMode;
use bower_fs::{Glob, SortKey};
use bower_shared::{BowerError, ErrorKind};

use crate::state::AppState;
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::common::*;

/// Sort the focused pane on one key and build its rows (R-32).
fn set_sort(cx: &mut CmdCtx, key: SortKey) -> Outcome {
    let Some(pane) = focused_pane(cx.state) else {
        return Outcome::rejected("the pane is gone");
    };
    pane.sort = key;
    pane.resort();
    Outcome::Handled
}

#[derive(Clone, Copy, Debug, Default)]
/// Sort the focused pane by name (R-32).
pub struct SortName;

impl Command for SortName {
    command_meta!("view:sort-name", "Sort by name", Group::View, &[]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        set_sort(cx, SortKey::Name)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Sort the focused pane by size (R-32).
pub struct SortSize;

impl Command for SortSize {
    command_meta!("view:sort-size", "Sort by size", Group::View, &[]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        set_sort(cx, SortKey::Size)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Sort the focused pane by modification time (R-32).
pub struct SortMtime;

impl Command for SortMtime {
    command_meta!("view:sort-mtime", "Sort by time", Group::View, &[]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        set_sort(cx, SortKey::Mtime)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Sort the focused pane by extension (R-32).
pub struct SortExt;

impl Command for SortExt {
    command_meta!("view:sort-ext", "Sort by extension", Group::View, &[]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        set_sort(cx, SortKey::Ext)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Reverse the order of the focused pane (R-32).
pub struct SortReverse;

impl Command for SortReverse {
    command_meta!("view:sort-reverse", "Reverse the order", Group::View, &[]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(pane) = focused_pane(cx.state) else {
            return Outcome::rejected("the pane is gone");
        };
        pane.reverse = !pane.reverse;
        pane.resort();
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Ask for a glob pattern for the focused pane (R-33).
pub struct ViewFilter;

impl Command for ViewFilter {
    command_meta!("view:filter", "Filter", Group::View, &[]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let pattern = match cx.ask("Filter pattern", "") {
            Ok(pattern) => pattern,
            Err(need) => return need,
        };
        match apply_filter(cx.state, &pattern) {
            Ok(()) => Outcome::Handled,
            Err(error) => Outcome::rejected(error.to_string()),
        }
    }
}

/// Apply one glob pattern to the focused pane (R-33).
///
/// An empty pattern drops the filter. Any other pattern parses first, so a bad
/// pattern gives its error and leaves the pane unchanged.
pub fn apply_filter(state: &mut AppState, pattern: &str) -> bower_shared::Result<()> {
    let Some(pane) = focused_pane(state) else {
        return Err(BowerError::new(ErrorKind::NotFound, "the pane is gone"));
    };
    if pattern.is_empty() {
        pane.filter = None;
        pane.resort();
        return Ok(());
    }
    let glob = Glob::parse(pattern)?;
    pane.filter = Some(glob);
    pane.resort();
    Ok(())
}

#[derive(Clone, Copy, Debug, Default)]
/// Show or hide the hidden rows of the focused pane (R-35).
pub struct ToggleHidden;

impl Command for ToggleHidden {
    command_meta!(
        "view:toggle-hidden",
        "Hidden files",
        Group::View,
        &[".", ", h"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(pane) = focused_pane(cx.state) else {
            return Outcome::rejected("the pane is gone");
        };
        pane.show_hidden = !pane.show_hidden;
        pane.resort();
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Walk the row columns of every pane (R-35).
pub struct CycleLinemode;

impl Command for CycleLinemode {
    command_meta!("view:cycle-linemode", "Row columns", Group::View, &[]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.linemode = match cx.state.linemode {
            LineMode::Name => LineMode::Permissions,
            LineMode::Permissions => LineMode::Size,
            LineMode::Size => LineMode::Time,
            LineMode::Time => LineMode::Name,
            LineMode::All => LineMode::Name,
        };
        Outcome::Handled
    }
}
