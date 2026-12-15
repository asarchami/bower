//! Sidebar commands.

use crate::FocusId;
use crate::state::{Place, PlaceKind};
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::common::command_meta;

#[derive(Clone, Copy, Debug, Default)]
/// The sidebar commands that wave 5 ships (design section 9.1).
///
/// The full registry table of design section 9.1 joins here in W6.
/// Move the sidebar cursor one row down (R-6).
///
/// The command acts only when the sidebar holds the focus, so the pane `j`
/// and the sidebar `j` stay apart (D-32).
pub struct SidebarCursorDown;

impl Command for SidebarCursorDown {
    command_meta!("sidebar:cursor-down", "Next place", Group::Navigate, &["j"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_sidebar(cx, 1)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Move the sidebar cursor one row up (R-6).
pub struct SidebarCursorUp;

impl Command for SidebarCursorUp {
    command_meta!(
        "sidebar:cursor-up",
        "Previous place",
        Group::Navigate,
        &["k"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_sidebar(cx, -1)
    }
}

fn step_sidebar(cx: &mut CmdCtx, step: i32) -> Outcome {
    if cx.state.focus != FocusId::Sidebar {
        return Outcome::rejected("the sidebar holds no focus");
    }
    let last = cx.state.sidebar.places.len().saturating_sub(1);
    let cursor = cx.state.sidebar.cursor as i32 + step;
    cx.state.sidebar.cursor = cursor.clamp(0, last as i32) as usize;
    Outcome::Handled
}

#[derive(Clone, Copy, Debug, Default)]
/// Open the place under the sidebar cursor in the focused pane (R-8).
pub struct SidebarGoto;

impl Command for SidebarGoto {
    command_meta!(
        "sidebar:goto",
        "Open the place",
        Group::Navigate,
        &["l", "Enter"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(place) = cx.state.sidebar.current().cloned() else {
            return Outcome::rejected("the sidebar holds no row");
        };
        match place.kind {
            PlaceKind::FavoriteFile => goto_file_favorite(cx, &place),
            PlaceKind::FavoriteFilesMore => {
                cx.state.favorite_files_open = true;
                cx.state.favorite_files_cursor = 0;
                cx.state.palette_open = false;
                cx.state.tasks_open = false;
                cx.state.undo_history_open = false;
                cx.state.properties_open = false;
                cx.state.menu_open = false;
                Outcome::Handled
            }
            PlaceKind::Fixed | PlaceKind::Favorite => {
                let at = place.at;
                let listing = match cx.storage.read_dir(&at) {
                    Ok(listing) => listing,
                    Err(error) => return Outcome::rejected(error.message),
                };
                let Some(tab) = cx.state.active_tab_mut() else {
                    return Outcome::rejected("the tab is gone");
                };
                let Some(pane) = tab.panes.get_mut(&tab.focus) else {
                    return Outcome::rejected("the pane is gone");
                };
                pane.move_to(at, listing);
                cx.state.focus = FocusId::Pane(tab.focus);
                Outcome::Handled
            }
        }
    }
}

/// Open the parent folder of a file favorite with the cursor on the file
/// (R-163).
fn goto_file_favorite(cx: &mut CmdCtx, place: &Place) -> Outcome {
    let Some(parent) = place.at.parent() else {
        return Outcome::rejected("the favorite file has no parent folder");
    };
    let Some(name) = place.at.file_name().map(|name| name.to_os_string()) else {
        return Outcome::rejected("the favorite file holds no name");
    };
    let listing = match cx.storage.read_dir(&parent) {
        Ok(listing) => listing,
        Err(error) => return Outcome::rejected(error.message),
    };
    let Some(tab) = cx.state.active_tab_mut() else {
        return Outcome::rejected("the tab is gone");
    };
    let Some(pane) = tab.panes.get_mut(&tab.focus) else {
        return Outcome::rejected("the pane is gone");
    };
    pane.move_to(parent, listing);
    if let Some(index) = pane
        .listing
        .entries
        .iter()
        .position(|entry| entry.name.as_os_str() == name.as_os_str())
    {
        pane.cursor = index;
    }
    cx.state.focus = FocusId::Pane(tab.focus);
    Outcome::Handled
}
