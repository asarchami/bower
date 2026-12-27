//! Sort, filter, hidden, and line mode commands.

use bower_config::{DetailsColumn, LineMode, ViewMode};
use bower_fs::{Glob, SortKey, SortOptions};
use bower_shared::{BowerError, ErrorKind};

use crate::FocusId;
use crate::state::AppState;
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::common::*;

/// The pane for a view command, including a focused breadcrumb line (R-12).
fn view_pane(state: &mut AppState) -> Option<&mut crate::layout::Pane> {
    let (FocusId::Pane(id) | FocusId::Breadcrumb(id)) = state.focus else {
        return None;
    };
    state.active_tab_mut()?.panes.get_mut(&id)
}

/// Sort the focused pane on one key and build its rows (R-32).
fn set_sort(cx: &mut CmdCtx, key: SortKey) -> Outcome {
    let Some(pane) = view_pane(cx.state) else {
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
        let Some(pane) = view_pane(cx.state) else {
            return Outcome::rejected("the pane is gone");
        };
        pane.reverse = !pane.reverse;
        pane.resort();
        Outcome::Handled
    }
}

/// Toggle one sort behaviour of the focused pane and sort again (R-3).
fn toggle_sort_option(cx: &mut CmdCtx, flip: impl FnOnce(&mut SortOptions)) -> Outcome {
    let Some(pane) = view_pane(cx.state) else {
        return Outcome::rejected("the pane is gone");
    };
    flip(&mut pane.sort_options);
    pane.resort();
    Outcome::Handled
}

#[derive(Clone, Copy, Debug, Default)]
/// Toggle the directories-first sort of the focused pane (R-3).
pub struct ToggleDirsFirst;

impl Command for ToggleDirsFirst {
    command_meta!(
        "view:toggle-dirs-first",
        "Directories first",
        Group::View,
        &[]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        toggle_sort_option(cx, |options| options.dirs_first = !options.dirs_first)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Toggle the natural sort of the focused pane (R-3).
pub struct ToggleNaturalSort;

impl Command for ToggleNaturalSort {
    command_meta!("view:toggle-natural-sort", "Natural sort", Group::View, &[]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        toggle_sort_option(cx, |options| options.natural = !options.natural)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Toggle the case-insensitive sort of the focused pane (R-3).
pub struct ToggleCaseInsensitive;

impl Command for ToggleCaseInsensitive {
    command_meta!(
        "view:toggle-case-insensitive",
        "Case-insensitive sort",
        Group::View,
        &[]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        toggle_sort_option(cx, |options| {
            options.case_insensitive = !options.case_insensitive
        })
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
    let Some(pane) = view_pane(state) else {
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
        let Some(pane) = view_pane(cx.state) else {
            if cx.state.focus == FocusId::Sidebar {
                return Outcome::Handled;
            }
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
            LineMode::Time => LineMode::All,
            LineMode::All => LineMode::Name,
        };
        Outcome::Handled
    }
}

/// Set the directory view mode of the focused pane (R-2, D-2).
fn set_view_mode(cx: &mut CmdCtx, mode: ViewMode) -> Outcome {
    let Some(pane) = view_pane(cx.state) else {
        return Outcome::rejected("the pane is gone");
    };
    pane.view_mode = mode;
    Outcome::Handled
}

#[derive(Clone, Copy, Debug, Default)]
/// Switch the focused pane to the `Icons` view (R-2).
pub struct ViewModeIcons;

impl Command for ViewModeIcons {
    command_meta!("view:mode-icons", "Icons view", Group::View, &[]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        set_view_mode(cx, ViewMode::Icons)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Switch the focused pane to the `Details` view (R-2).
pub struct ViewModeDetails;

impl Command for ViewModeDetails {
    command_meta!("view:mode-details", "Details view", Group::View, &[]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        set_view_mode(cx, ViewMode::Details)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Switch the focused pane to the `Columns` view (R-2).
pub struct ViewModeColumns;

impl Command for ViewModeColumns {
    command_meta!("view:mode-columns", "Columns view", Group::View, &[]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        set_view_mode(cx, ViewMode::Columns)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Toggle one `Details` column of the focused pane (R-3, D-2).
pub struct ViewToggleColumn {
    /// The column to show or hide.
    pub column: DetailsColumn,
}

impl ViewToggleColumn {
    /// One toggle for the given column.
    pub fn new(column: DetailsColumn) -> Self {
        Self { column }
    }
}

impl Default for ViewToggleColumn {
    fn default() -> Self {
        Self::new(DetailsColumn::Size)
    }
}

impl Command for ViewToggleColumn {
    command_meta!("view:toggle-column", "Toggle column", Group::View, &[]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(pane) = view_pane(cx.state) else {
            return Outcome::rejected("the pane is gone");
        };
        pane.toggle_details_column(self.column);
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Toggle the single-tab bar hide option (R-10).
pub struct ViewToggleAutoHideTabs;

impl Command for ViewToggleAutoHideTabs {
    command_meta!(
        "view:toggle-auto-hide-tabs",
        "Auto-hide single tab",
        Group::View,
        &[]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        cx.state.auto_hide_single_tab = !cx.state.auto_hide_single_tab;
        Outcome::Handled
    }
}
