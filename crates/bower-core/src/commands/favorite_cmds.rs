//! Favorite commands.

use crate::sidebar;
use crate::state::{AppState, PlaceKind};
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::common::*;

/// The index of the favorite row at the sidebar cursor and its name.
///
/// The index counts only the favorite rows, in draw order. A fixed row gives
/// `None` (R-7).
fn favorite_at_cursor(state: &AppState) -> Option<(usize, String)> {
    let place = state.sidebar.places.get(state.sidebar.cursor)?;
    if place.kind != PlaceKind::Favorite {
        return None;
    }
    let index = state.sidebar.places[..state.sidebar.cursor]
        .iter()
        .filter(|place| place.kind == PlaceKind::Favorite)
        .count();
    Some((index, place.name.clone()))
}

/// The number of favorite rows in the sidebar.
fn favorite_count(state: &AppState) -> usize {
    state
        .sidebar
        .places
        .iter()
        .filter(|place| place.kind == PlaceKind::Favorite)
        .count()
}

/// The directory name of the focused pane (R-7).
fn focused_dir_name(state: &AppState) -> Option<String> {
    let id = state.focused_pane()?;
    let pane = state.active_tab()?.panes.get(&id)?;
    Some(match pane.at.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => pane.at.to_string(),
    })
}

/// Ask for a name and add the focused pane directory as a favorite (R-7).
///
/// The default chord `Ctrl+w a` lives in `keymap.toml` and in design section
/// 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FavoriteAdd;

impl Command for FavoriteAdd {
    fn id(&self) -> CommandId {
        CommandId("sidebar:favorite-add")
    }

    fn title(&self) -> &'static str {
        "Add a favorite"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["Ctrl+w a"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(name) = focused_dir_name(cx.state) else {
            return Outcome::rejected("the tab holds no focused pane");
        };
        let name = match cx.ask("Favorite name", &name) {
            Ok(name) => name,
            Err(need) => return need,
        };
        let Some(at) = target_dir(cx.state, false) else {
            return Outcome::rejected("the tab holds no focused pane");
        };
        if sidebar::add_favorite(&mut cx.state.sidebar, &name, &at) {
            Outcome::Handled
        } else {
            Outcome::rejected("the place is already a favorite")
        }
    }
}

/// Drop the favorite row at the sidebar cursor (R-7).
///
/// The default chord `d` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FavoriteRemove;

impl Command for FavoriteRemove {
    fn id(&self) -> CommandId {
        CommandId("sidebar:favorite-remove")
    }

    fn title(&self) -> &'static str {
        "Remove a favorite"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["d"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some((index, _)) = favorite_at_cursor(cx.state) else {
            return Outcome::rejected("the sidebar row is not a favorite");
        };
        if sidebar::remove_favorite(&mut cx.state.sidebar, index).is_some() {
            Outcome::Handled
        } else {
            Outcome::rejected("the sidebar row is not a favorite")
        }
    }
}

/// Ask for a new name of the favorite row at the sidebar cursor (R-7).
///
/// The default chord `r` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FavoriteRename;

impl Command for FavoriteRename {
    fn id(&self) -> CommandId {
        CommandId("sidebar:favorite-rename")
    }

    fn title(&self) -> &'static str {
        "Rename a favorite"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["r"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some((_, name)) = favorite_at_cursor(cx.state) else {
            return Outcome::rejected("the sidebar row is not a favorite");
        };
        let name = match cx.ask("Favorite name", &name) {
            Ok(name) => name,
            Err(need) => return need,
        };
        let Some((index, _)) = favorite_at_cursor(cx.state) else {
            return Outcome::rejected("the sidebar row is not a favorite");
        };
        if sidebar::rename_favorite(&mut cx.state.sidebar, index, &name) {
            Outcome::Handled
        } else {
            Outcome::rejected("the sidebar row is not a favorite")
        }
    }
}

/// Move the favorite row at the sidebar cursor one place up (R-7).
///
/// The default chord `K` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FavoriteMoveUp;

impl Command for FavoriteMoveUp {
    fn id(&self) -> CommandId {
        CommandId("sidebar:favorite-move-up")
    }

    fn title(&self) -> &'static str {
        "Move up"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["K"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some((index, _)) = favorite_at_cursor(cx.state) else {
            return Outcome::rejected("the sidebar row is not a favorite");
        };
        let to = index.saturating_sub(1);
        if sidebar::move_favorite(&mut cx.state.sidebar, index, to) {
            Outcome::Handled
        } else {
            Outcome::rejected("the sidebar row is not a favorite")
        }
    }
}

/// Move the favorite row at the sidebar cursor one place down (R-7).
///
/// The default chord `J` lives in `keymap.toml` and in design section 9.1.
#[derive(Clone, Copy, Debug, Default)]
pub struct FavoriteMoveDown;

impl Command for FavoriteMoveDown {
    fn id(&self) -> CommandId {
        CommandId("sidebar:favorite-move-down")
    }

    fn title(&self) -> &'static str {
        "Move down"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["J"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some((index, _)) = favorite_at_cursor(cx.state) else {
            return Outcome::rejected("the sidebar row is not a favorite");
        };
        let last = favorite_count(cx.state).saturating_sub(1);
        let to = (index + 1).min(last);
        if sidebar::move_favorite(&mut cx.state.sidebar, index, to) {
            Outcome::Handled
        } else {
            Outcome::rejected("the sidebar row is not a favorite")
        }
    }
}
