//! Sidebar commands.

use crate::FocusId;
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

/// The sidebar commands that wave 5 ships (design section 9.1).
///
/// The full registry table of design section 9.1 joins here in W6.
/// Move the sidebar cursor one row down (R-6).
///
/// The command acts only when the sidebar holds the focus, so the pane `j`
/// and the sidebar `j` stay apart (D-32).
#[derive(Clone, Copy, Debug, Default)]
pub struct SidebarCursorDown;

impl Command for SidebarCursorDown {
    fn id(&self) -> CommandId {
        CommandId("sidebar:cursor-down")
    }

    fn title(&self) -> &'static str {
        "Next place"
    }

    fn group(&self) -> Group {
        Group::Navigate
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["j"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        step_sidebar(cx, 1)
    }
}

/// Move the sidebar cursor one row up (R-6).
#[derive(Clone, Copy, Debug, Default)]
pub struct SidebarCursorUp;

impl Command for SidebarCursorUp {
    fn id(&self) -> CommandId {
        CommandId("sidebar:cursor-up")
    }

    fn title(&self) -> &'static str {
        "Previous place"
    }

    fn group(&self) -> Group {
        Group::Navigate
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["k"]
    }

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

/// Open the place under the sidebar cursor in the focused pane (R-8).
#[derive(Clone, Copy, Debug, Default)]
pub struct SidebarGoto;

impl Command for SidebarGoto {
    fn id(&self) -> CommandId {
        CommandId("sidebar:goto")
    }

    fn title(&self) -> &'static str {
        "Open the place"
    }

    fn group(&self) -> Group {
        Group::Navigate
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["l", "Enter"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(place) = cx.state.sidebar.current() else {
            return Outcome::rejected("the sidebar holds no row");
        };
        let at = place.at.clone();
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
