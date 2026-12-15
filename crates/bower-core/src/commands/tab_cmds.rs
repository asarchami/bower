//! Tab commands.

use crate::tabs;
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::nav_cmds::read_pane;

/// Open a tab at the directory of the active pane (R-43).
///
/// The default chord `t` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TabNew;

impl Command for TabNew {
    fn id(&self) -> CommandId {
        CommandId("tab:new")
    }

    fn title(&self) -> &'static str {
        "New tab"
    }

    fn group(&self) -> Group {
        Group::Tab
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["t", "Ctrl+w t n"]
    }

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

/// Close the active tab (R-43).
///
/// The default chord `q` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TabClose;

impl Command for TabClose {
    fn id(&self) -> CommandId {
        CommandId("tab:close")
    }

    fn title(&self) -> &'static str {
        "Close tab"
    }

    fn group(&self) -> Group {
        Group::Tab
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["q", "Ctrl+w t q"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let active = cx.state.active;
        if tabs::close(cx.state, active) {
            Outcome::Handled
        } else {
            Outcome::rejected("the last tab stays open")
        }
    }
}

/// Close every tab except the active one (R-94).
#[derive(Clone, Copy, Debug, Default)]
pub struct TabCloseOthers;

impl Command for TabCloseOthers {
    fn id(&self) -> CommandId {
        CommandId("tab:close-others")
    }

    fn title(&self) -> &'static str {
        "Close other tabs"
    }

    fn group(&self) -> Group {
        Group::Tab
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+w t Q"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        tabs::close_others(cx.state);
        Outcome::Handled
    }
}

/// Ask for a new title of the active tab (R-43, R-56).
///
/// The default chord `r` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TabRename;

impl Command for TabRename {
    fn id(&self) -> CommandId {
        CommandId("tab:rename")
    }

    fn title(&self) -> &'static str {
        "Rename tab"
    }

    fn group(&self) -> Group {
        Group::Tab
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["r", "Ctrl+w t r"]
    }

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

/// Swap the active tab with the next tab (R-43).
///
/// The default chord `x` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TabSwap;

impl Command for TabSwap {
    fn id(&self) -> CommandId {
        CommandId("tab:swap")
    }

    fn title(&self) -> &'static str {
        "Swap tabs"
    }

    fn group(&self) -> Group {
        Group::Tab
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["x", "Ctrl+w x"]
    }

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

/// Make the tab after the active tab active (R-43).
///
/// The default chord `]` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TabNext;

impl Command for TabNext {
    fn id(&self) -> CommandId {
        CommandId("tab:next")
    }

    fn title(&self) -> &'static str {
        "Next tab"
    }

    fn group(&self) -> Group {
        Group::Tab
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["]", "Ctrl+Shift+L"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        tabs::next(cx.state);
        Outcome::Handled
    }
}

/// Make the tab before the active tab active (R-43).
///
/// The default chord `[` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TabPrev;

impl Command for TabPrev {
    fn id(&self) -> CommandId {
        CommandId("tab:prev")
    }

    fn title(&self) -> &'static str {
        "Previous tab"
    }

    fn group(&self) -> Group {
        Group::Tab
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["[", "Ctrl+Shift+H"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        tabs::prev(cx.state);
        Outcome::Handled
    }
}

/// Make the tab at the select index active (R-43, R-56).
///
/// The default chords `1` to `9` live in `keymap.toml` and in design section
/// 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct TabSelect;

impl Command for TabSelect {
    fn id(&self) -> CommandId {
        CommandId("tab:select")
    }

    fn title(&self) -> &'static str {
        "Select a tab"
    }

    fn group(&self) -> Group {
        Group::Tab
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[
            "1", "2", "3", "4", "5", "6", "7", "8", "9", "Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4",
            "Ctrl+5", "Ctrl+6", "Ctrl+7", "Ctrl+8", "Ctrl+9",
        ]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let index = cx.state.tab_select;
        if tabs::activate(cx.state, index) {
            Outcome::Handled
        } else {
            Outcome::rejected("the tab list holds no tab at the index")
        }
    }
}
