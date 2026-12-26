//! Favorite commands.

use bower_shared::Kind;

use crate::sidebar;
use crate::state::{AppState, PlaceKind};
use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::common::*;
use super::nav_cmds::cursor_entry;

/// The kind, index, and name of the favorite row at the sidebar cursor.
///
/// The index counts only the favorite rows of that kind, in draw order. A
/// fixed row or the more row gives `None` (R-7, R-166).
fn favorite_at_cursor(state: &AppState) -> Option<(PlaceKind, usize, String)> {
    let place = state.sidebar.places.get(state.sidebar.cursor)?;
    let kind = match place.kind {
        PlaceKind::Favorite | PlaceKind::FavoriteFile => place.kind,
        PlaceKind::Fixed | PlaceKind::Device | PlaceKind::Server | PlaceKind::FavoriteFilesMore => {
            return None;
        }
    };
    let index = state.sidebar.places[..state.sidebar.cursor]
        .iter()
        .filter(|place| place.kind == kind)
        .count();
    Some((kind, index, place.name.clone()))
}

/// Move the sidebar row at the cursor one place inside its section (R-7).
fn move_row_at_cursor(cx: &mut CmdCtx, step: i32) -> Outcome {
    let from = cx.state.sidebar.cursor;
    let Some(place) = cx.state.sidebar.places.get(from) else {
        return Outcome::rejected("the sidebar row is not a favorite");
    };
    if place.kind == PlaceKind::FavoriteFilesMore {
        return Outcome::rejected("the sidebar row is not a favorite");
    }
    let section = sidebar::section_of(place.kind);
    let target = from as i64 + i64::from(step);
    let to = usize::try_from(target)
        .ok()
        .filter(|&index| index < cx.state.sidebar.places.len())
        .filter(|&index| {
            let next = &cx.state.sidebar.places[index];
            next.kind != PlaceKind::FavoriteFilesMore && sidebar::section_of(next.kind) == section
        })
        .unwrap_or(from);
    if sidebar::move_in_section(&mut cx.state.sidebar, from, to) {
        Outcome::Handled
    } else {
        Outcome::rejected("the sidebar row is not a favorite")
    }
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

#[derive(Clone, Copy, Debug, Default)]
/// Ask for a name and add the focused pane directory as a favorite (R-7).
///
/// The default chord `Ctrl+w a` lives in `keymap.toml` and in design section
/// 9.1.
pub struct FavoriteAdd;

impl Command for FavoriteAdd {
    command_meta!(
        "sidebar:favorite-add",
        "Add current directory to Favorites",
        Group::File,
        &["Ctrl+w a"]
    );

    fn in_palette(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some(default_name) = focused_dir_name(cx.state) else {
            return Outcome::rejected("the tab holds no focused pane");
        };
        let name = if cx.favorite_prompt_dir {
            match cx.ask("Favorite name", &default_name) {
                Ok(name) => name,
                Err(need) => return need,
            }
        } else {
            default_name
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

#[derive(Clone, Copy, Debug, Default)]
/// Ask for a name and add the cursor entry to the matching favorite list
/// (R-220, D-216).
///
/// A directory goes to folder favorites and another entry goes to file
/// favorites. The default chord `Ctrl+w A` lives in `keymap.toml` and in
/// design section 9.1.
pub struct FavoriteFileAdd;

impl Command for FavoriteFileAdd {
    command_meta!(
        "file:favorite-add",
        "Add to Favorites",
        Group::File,
        &["Ctrl+w A"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some((at, kind)) = cursor_entry(cx.state) else {
            return Outcome::rejected("the pane holds no entry to act on");
        };
        if kind == Kind::Dir {
            let default_name = match at.file_name() {
                Some(name) => name.to_string_lossy().into_owned(),
                None => at.to_string(),
            };
            let name = if cx.favorite_prompt_dir {
                match cx.ask("Favorite name", &default_name) {
                    Ok(name) => name,
                    Err(need) => return need,
                }
            } else {
                default_name
            };
            return if sidebar::add_favorite(&mut cx.state.sidebar, &name, &at) {
                Outcome::Handled
            } else {
                Outcome::rejected("the place is already a favorite")
            };
        }
        let Some(file_name) = at.file_name() else {
            return Outcome::rejected("the entry holds no name");
        };
        let default_name = file_name.to_string_lossy().into_owned();
        let name = if cx.favorite_prompt_file {
            match cx.ask("Favorite file name", &default_name) {
                Ok(name) => name,
                Err(need) => return need,
            }
        } else {
            default_name
        };
        if sidebar::add_favorite_file(&mut cx.state.sidebar, &name, &at) {
            Outcome::Handled
        } else {
            Outcome::rejected("the file is already a favorite")
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Drop the favorite row at the sidebar cursor (R-7, R-172).
///
/// The default chords `d` and `Delete` live in `keymap.toml` and in design
/// section 9.1.
pub struct FavoriteRemove;

impl Command for FavoriteRemove {
    command_meta!(
        "sidebar:favorite-remove",
        "Remove a favorite",
        Group::File,
        &["d", "Delete"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some((kind, index, name)) = favorite_at_cursor(cx.state) else {
            return Outcome::rejected("the sidebar row is not a favorite");
        };
        let prompt = format!("Remove favorite {name}? [y/N]");
        let answer = match cx.confirm(&prompt, false) {
            Ok(answer) => answer,
            Err(outcome) => return outcome,
        };
        if !answer {
            return Outcome::Handled;
        }
        let removed = match kind {
            PlaceKind::Favorite => sidebar::remove_favorite(&mut cx.state.sidebar, index).is_some(),
            PlaceKind::FavoriteFile => {
                sidebar::remove_favorite_file(&mut cx.state.sidebar, index).is_some()
            }
            PlaceKind::Fixed
            | PlaceKind::Device
            | PlaceKind::Server
            | PlaceKind::FavoriteFilesMore => false,
        };
        if removed {
            Outcome::Handled
        } else {
            Outcome::rejected("the sidebar row is not a favorite")
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Ask for a new name of the favorite row at the sidebar cursor (R-7).
///
/// The default chord `r` lives in `keymap.toml` and in design section 9.1.
pub struct FavoriteRename;

impl Command for FavoriteRename {
    command_meta!(
        "sidebar:favorite-rename",
        "Rename a favorite",
        Group::File,
        &["r"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some((_, _, name)) = favorite_at_cursor(cx.state) else {
            return Outcome::rejected("the sidebar row is not a favorite");
        };
        let name = match cx.ask("Favorite name", &name) {
            Ok(name) => name,
            Err(need) => return need,
        };
        let Some((kind, index, _)) = favorite_at_cursor(cx.state) else {
            return Outcome::rejected("the sidebar row is not a favorite");
        };
        let renamed = match kind {
            PlaceKind::Favorite => sidebar::rename_favorite(&mut cx.state.sidebar, index, &name),
            PlaceKind::FavoriteFile => {
                sidebar::rename_favorite_file(&mut cx.state.sidebar, index, &name)
            }
            PlaceKind::Fixed
            | PlaceKind::Device
            | PlaceKind::Server
            | PlaceKind::FavoriteFilesMore => false,
        };
        if renamed {
            Outcome::Handled
        } else {
            Outcome::rejected("the sidebar row is not a favorite")
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Move the sidebar row at the cursor one place up (R-7).
///
/// The default chord `K` lives in `keymap.toml` and in design section 9.1.
pub struct FavoriteMoveUp;

impl Command for FavoriteMoveUp {
    command_meta!("sidebar:favorite-move-up", "Move up", Group::File, &["K"]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        move_row_at_cursor(cx, -1)
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Move the sidebar row at the cursor one place down (R-7).
///
/// The default chord `J` lives in `keymap.toml` and in design section 9.1.
pub struct FavoriteMoveDown;

impl Command for FavoriteMoveDown {
    command_meta!(
        "sidebar:favorite-move-down",
        "Move down",
        Group::File,
        &["J"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        move_row_at_cursor(cx, 1)
    }
}
