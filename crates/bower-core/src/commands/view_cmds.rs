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

/// Sort the focused pane by name (R-32).
#[derive(Clone, Copy, Debug, Default)]
pub struct SortName;

impl Command for SortName {
    fn id(&self) -> CommandId {
        CommandId("view:sort-name")
    }

    fn title(&self) -> &'static str {
        "Sort by name"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        set_sort(cx, SortKey::Name)
    }
}

/// Sort the focused pane by size (R-32).
#[derive(Clone, Copy, Debug, Default)]
pub struct SortSize;

impl Command for SortSize {
    fn id(&self) -> CommandId {
        CommandId("view:sort-size")
    }

    fn title(&self) -> &'static str {
        "Sort by size"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        set_sort(cx, SortKey::Size)
    }
}

/// Sort the focused pane by modification time (R-32).
#[derive(Clone, Copy, Debug, Default)]
pub struct SortMtime;

impl Command for SortMtime {
    fn id(&self) -> CommandId {
        CommandId("view:sort-mtime")
    }

    fn title(&self) -> &'static str {
        "Sort by time"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        set_sort(cx, SortKey::Mtime)
    }
}

/// Sort the focused pane by extension (R-32).
#[derive(Clone, Copy, Debug, Default)]
pub struct SortExt;

impl Command for SortExt {
    fn id(&self) -> CommandId {
        CommandId("view:sort-ext")
    }

    fn title(&self) -> &'static str {
        "Sort by extension"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        set_sort(cx, SortKey::Ext)
    }
}

/// Reverse the order of the focused pane (R-32).
#[derive(Clone, Copy, Debug, Default)]
pub struct SortReverse;

impl Command for SortReverse {
    fn id(&self) -> CommandId {
        CommandId("view:sort-reverse")
    }

    fn title(&self) -> &'static str {
        "Reverse the order"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(pane) = focused_pane(cx.state) else {
            return Outcome::rejected("the pane is gone");
        };
        pane.reverse = !pane.reverse;
        pane.resort();
        Outcome::Handled
    }
}

/// Ask for a glob pattern for the focused pane (R-33).
#[derive(Clone, Copy, Debug, Default)]
pub struct ViewFilter;

impl Command for ViewFilter {
    fn id(&self) -> CommandId {
        CommandId("view:filter")
    }

    fn title(&self) -> &'static str {
        "Filter"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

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

/// Show or hide the hidden rows of the focused pane (R-35).
#[derive(Clone, Copy, Debug, Default)]
pub struct ToggleHidden;

impl Command for ToggleHidden {
    fn id(&self) -> CommandId {
        CommandId("view:toggle-hidden")
    }

    fn title(&self) -> &'static str {
        "Hidden files"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[".", ", h"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(pane) = focused_pane(cx.state) else {
            return Outcome::rejected("the pane is gone");
        };
        pane.show_hidden = !pane.show_hidden;
        pane.resort();
        Outcome::Handled
    }
}

/// Walk the row columns of every pane (R-35).
#[derive(Clone, Copy, Debug, Default)]
pub struct CycleLinemode;

impl Command for CycleLinemode {
    fn id(&self) -> CommandId {
        CommandId("view:cycle-linemode")
    }

    fn title(&self) -> &'static str {
        "Row columns"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.linemode = match cx.state.linemode {
            LineMode::Name => LineMode::Permissions,
            LineMode::Permissions => LineMode::Size,
            LineMode::Size => LineMode::Time,
            LineMode::Time => LineMode::Name,
        };
        Outcome::Handled
    }
}
