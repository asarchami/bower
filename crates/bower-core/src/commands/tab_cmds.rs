//! Tab commands.

use crate::tabs;
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::common::command_meta;
use super::nav_cmds::read_pane;

#[derive(Clone, Copy, Debug, Default)]
/// Open a tab at the directory of the active pane (R-43).
///
/// The default chord `t` lives in `keymap.toml` and in design section 9.1.
pub struct TabNew;

impl Command for TabNew {
    command_meta!("tab:new", "New tab", Group::Tab, &["t", "Ctrl+w t n"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let id = tabs::next_id(cx.state);
        let Some(index) = tabs::duplicate(cx.state, id) else {
            return Outcome::rejected("the tab list holds no tab");
        };
        // The new tab reads the directory of the tab that it copies, so it
        // draws real rows (R-95).
        let pane = cx.state.tabs[index].focus;
        read_pane(cx, pane);
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Close the active tab (R-43).
///
/// The default chord `q` lives in `keymap.toml` and in design section 9.1.
pub struct TabClose;

impl Command for TabClose {
    command_meta!("tab:close", "Close tab", Group::Tab, &["q", "Ctrl+w t q"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let active = cx.state.active;
        if tabs::close(cx.state, active) {
            Outcome::Handled
        } else {
            Outcome::rejected("the last tab stays open")
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Close every tab except the active one (R-94).
pub struct TabCloseOthers;

impl Command for TabCloseOthers {
    command_meta!(
        "tab:close-others",
        "Close other tabs",
        Group::Tab,
        &["Ctrl+w t Q"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        tabs::close_others(cx.state);
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Ask for a new title of the active tab (R-43, R-56).
///
/// The default chord `r` lives in `keymap.toml` and in design section 9.1.
pub struct TabRename;

impl Command for TabRename {
    command_meta!("tab:rename", "Rename tab", Group::Tab, &["r", "Ctrl+w t r"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let title = cx
            .state
            .active_tab()
            .map(|tab| tab.title.clone())
            .unwrap_or_default();
        let name = match cx.ask("Tab name", &title) {
            Ok(name) => name,
            Err(need) => return need,
        };
        let index = cx.state.active;
        if tabs::rename(cx.state, index, &name) {
            Outcome::Handled
        } else {
            Outcome::rejected("the tab is gone")
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Swap the active tab with the next tab (R-43).
///
/// The default chord `x` lives in `keymap.toml` and in design section 9.1.
pub struct TabSwap;

impl Command for TabSwap {
    command_meta!("tab:swap", "Swap tabs", Group::Tab, &["x", "Ctrl+w x"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let len = cx.state.tabs.len();
        if len < 2 {
            return Outcome::rejected("the tab list holds no second tab");
        }
        let active = cx.state.active;
        let other = (active + 1) % len;
        tabs::swap(cx.state, active, other);
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Make the tab after the active tab active (R-43).
///
/// The default chord `]` lives in `keymap.toml` and in design section 9.1.
pub struct TabNext;

impl Command for TabNext {
    command_meta!("tab:next", "Next tab", Group::Tab, &["]", "Ctrl+Shift+L"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        tabs::next(cx.state);
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Make the tab before the active tab active (R-43).
///
/// The default chord `[` lives in `keymap.toml` and in design section 9.1.
pub struct TabPrev;

impl Command for TabPrev {
    command_meta!(
        "tab:prev",
        "Previous tab",
        Group::Tab,
        &["[", "Ctrl+Shift+H"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        tabs::prev(cx.state);
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Make the tab at the select index active (R-43, R-56).
///
/// The default chords `1` to `9` live in `keymap.toml` and in design section
/// 9.1.
pub struct TabSelect;

impl Command for TabSelect {
    command_meta!(
        "tab:select",
        "Select a tab",
        Group::Tab,
        &[
            "1", "2", "3", "4", "5", "6", "7", "8", "9", "Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4",
            "Ctrl+5", "Ctrl+6", "Ctrl+7", "Ctrl+8", "Ctrl+9",
        ]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let index = cx.state.tab_select;
        if tabs::activate(cx.state, index) {
            Outcome::Handled
        } else {
            Outcome::rejected("the tab list holds no tab at the index")
        }
    }
}
