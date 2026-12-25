//! SSH add, reconnect, and permanent remote delete commands.

use std::sync::Arc;

use bower_shared::location::validate_ssh_destination;
use bower_shared::{Location, PaneId, Scheme, SshSession, TabId};

use crate::command::PaletteContext;
use crate::io::{IoJob, IoReply};
use crate::plan::PlanKind;
use crate::register::item_list;
use crate::ssh::SshState;
use crate::state::{AppState, PlaceKind};
use crate::{CmdCtx, Command, CommandId, FocusId, Group, Outcome};

use super::common::*;
use super::file_cmds::needs_delete_confirm;

/// The question of the one SSH destination input row (R-1).
pub const SSH_DESTINATION_PROMPT: &str = "SSH destination";

/// The reason of a mark set that mixes scheme classes (D-15).
pub const MIXED_SCHEMES: &str = "the marks hold entries of mixed schemes";

/// The reason of a trash call on a remote entry (R-10, D-5).
pub const REMOTE_TRASH: &str =
    "the trash refuses a remote entry; use the permanent Delete command file:delete";

/// The reason of a permanent delete on a local entry.
pub const REMOTE_DELETE_ONLY: &str = "permanent delete works on remote entries only";

#[derive(Clone, Copy, Debug, Default)]
/// Ask for one SSH destination, save the server row, and connect (R-1, R-4).
///
/// The command has no default chord. The palette row and the sidebar menu row
/// run it (R-14).
pub struct SshAdd;

impl Command for SshAdd {
    command_meta!("ssh:add", "Add SSH server", Group::File, &[]);

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let value = match cx.ask(SSH_DESTINATION_PROMPT, "") {
            Ok(value) => value,
            Err(outcome) => return outcome,
        };
        let destination = value.trim();
        if let Err(error) = validate_ssh_destination(destination) {
            return Outcome::rejected(error.to_string());
        }
        remember_server(cx.state, destination);
        connect_root(cx, destination)
    }
}

/// Add one saved server row when the sidebar does not hold it (R-4).
///
/// The row stays unbound at the remote root and sits before the favorites.
/// A duplicate destination reuses the existing row.
fn remember_server(state: &mut AppState, destination: &str) -> bool {
    let known = state.sidebar.places.iter().any(|place| {
        place.kind == PlaceKind::Server && server_destination(&place.at) == Some(destination)
    });
    if known {
        return false;
    }
    let Some(place) = crate::sidebar::server_places(&[destination.to_string()])
        .into_iter()
        .next()
    else {
        return false;
    };
    let index = state
        .sidebar
        .places
        .iter()
        .position(|place| {
            matches!(
                place.kind,
                PlaceKind::Favorite | PlaceKind::FavoriteFile | PlaceKind::FavoriteFilesMore
            )
        })
        .unwrap_or(state.sidebar.places.len());
    state.sidebar.places.insert(index, place);
    true
}

/// The destination of one SSH location.
fn server_destination(at: &Location) -> Option<&str> {
    match &at.scheme {
        Scheme::Ssh { destination, .. } => Some(destination),
        Scheme::Local | Scheme::Archive { .. } => None,
    }
}

/// Bind the destination root to the active tab and submit its read (R-3,
/// D-14).
fn connect_root(cx: &mut CmdCtx, destination: &str) -> Outcome {
    let (tab_id, pane_id, generation) = match active_target(cx.state) {
        Ok(target) => target,
        Err(outcome) => return outcome,
    };
    let at = Location::parse_stored(&format!("ssh://{destination}"));
    let bound = crate::ssh::rebind(cx.state, &at);
    let Scheme::Ssh { session, .. } = &bound.scheme else {
        return Outcome::rejected("the destination is not a remote place");
    };
    let session = *session;
    submit_read(cx, tab_id, pane_id, session, generation, bound);
    cx.state.focus = FocusId::Pane(pane_id);
    Outcome::Handled
}

#[derive(Clone, Copy, Debug, Default)]
/// Remove one saved server row without a live connection change (R-4).
///
/// The command has no default chord. The sidebar server menu runs it (R-14).
pub struct SshRemove;

impl Command for SshRemove {
    command_meta!("ssh:remove", "Remove saved server", Group::File, &[]);

    fn in_palette(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let cursor = cx.state.sidebar.cursor;
        let Some(place) = cx.state.sidebar.places.get(cursor) else {
            return Outcome::rejected("the sidebar holds no row");
        };
        if place.kind != PlaceKind::Server {
            return Outcome::rejected("the sidebar row is not a saved server");
        }
        cx.state.sidebar.places.remove(cursor);
        cx.state.sidebar.clamp_cursor();
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Reconnect one lost SSH tab session (R-15).
///
/// The command has no default chord. The palette row, the sidebar server menu,
/// and the lost-pane Retry button run it (R-14, R-15).
pub struct SshReconnect;

impl Command for SshReconnect {
    command_meta!("ssh:reconnect", "Reconnect", Group::File, &[]);

    /// The command applies to an SSH pane only.
    fn available(&self, ctx: &PaletteContext) -> bool {
        self.is_ready() && ctx.is_ssh()
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let (tab_id, pane_id, generation, at, session) = match focused_remote(cx.state) {
            Ok(remote) => remote,
            Err(outcome) => return outcome,
        };
        let state = cx
            .state
            .active_tab()
            .and_then(|tab| tab.ssh_sessions.get(&session))
            .map(|entry| entry.state.clone());
        let Some(state) = state else {
            return Outcome::rejected("the SSH session is gone");
        };
        if state == SshState::Ready {
            return Outcome::rejected("the SSH session is ready");
        }
        if let Some(entry) = cx
            .state
            .active_tab_mut()
            .and_then(|tab| tab.ssh_sessions.get_mut(&session))
        {
            entry.state = SshState::Connecting;
        }
        submit_reconnect_read(cx, tab_id, pane_id, session, generation, at);
        Outcome::Handled
    }
}

/// The active tab, focused pane, and listing generation.
fn active_target(state: &AppState) -> std::result::Result<(TabId, PaneId, u64), Outcome> {
    let tab = state
        .active_tab()
        .ok_or_else(|| Outcome::rejected("the tab is gone"))?;
    let pane = tab
        .panes
        .get(&tab.focus)
        .ok_or_else(|| Outcome::rejected("the pane is gone"))?;
    Ok((tab.id, tab.focus, pane.listing.generation))
}

/// The focused pane place and session of the active tab.
fn focused_remote(
    state: &AppState,
) -> std::result::Result<(TabId, PaneId, u64, Location, SshSession), Outcome> {
    let tab = state
        .active_tab()
        .ok_or_else(|| Outcome::rejected("the tab is gone"))?;
    let pane = tab
        .panes
        .get(&tab.focus)
        .ok_or_else(|| Outcome::rejected("the pane is gone"))?;
    let Scheme::Ssh { session, .. } = &pane.at.scheme else {
        return Err(Outcome::rejected("the pane holds no SSH session"));
    };
    Ok((
        tab.id,
        tab.focus,
        pane.listing.generation,
        pane.at.clone(),
        *session,
    ))
}

/// Submit one remote directory read through the IO seam (D-14).
fn submit_read(
    cx: &CmdCtx,
    tab: TabId,
    pane: PaneId,
    session: SshSession,
    generation: u64,
    at: Location,
) {
    let storage = Arc::clone(cx.storage);
    let read_at = at.clone();
    let work = Box::new(move || match storage.read_dir(&read_at) {
        Ok(listing) => {
            let at = listing.at.clone();
            IoReply::Listing {
                tab,
                pane,
                session,
                at,
                listing,
                generation,
            }
        }
        Err(error) => IoReply::Error {
            tab,
            pane,
            session,
            message: error.message,
            generation,
        },
    });
    cx.io.submit(IoJob {
        tab,
        pane,
        session,
        generation,
        work,
    });
}

/// Submit one reconnect and its directory read through the IO seam (D-14).
fn submit_reconnect_read(
    cx: &CmdCtx,
    tab: TabId,
    pane: PaneId,
    session: SshSession,
    generation: u64,
    at: Location,
) {
    let storage = Arc::clone(cx.storage);
    let read_at = at.clone();
    let work = Box::new(move || {
        storage.reconnect_ssh(session);
        match storage.read_dir(&read_at) {
            Ok(listing) => {
                let at = listing.at.clone();
                IoReply::Listing {
                    tab,
                    pane,
                    session,
                    at,
                    listing,
                    generation,
                }
            }
            Err(error) => IoReply::Error {
                tab,
                pane,
                session,
                message: error.message,
                generation,
            },
        }
    });
    cx.io.submit(IoJob {
        tab,
        pane,
        session,
        generation,
        work,
    });
}

#[derive(Clone, Copy, Debug, Default)]
/// Permanently delete the remote item list (R-10, D-5).
///
/// The command has no default chord. Local `d` and `D` stay on `file:trash`.
/// The command applies only on an SSH pane (D-5, R-130).
pub struct FileDelete;

impl Command for FileDelete {
    command_meta!("file:delete", "Delete permanently", Group::File, &[]);

    /// The command applies to an SSH pane only (R-10, D-5).
    fn available(&self, ctx: &PaletteContext) -> bool {
        self.is_ready() && ctx.is_ssh()
    }

    /// An archive rejects delete (R-122, R-132).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let items = item_list(cx.state);
        if items.is_empty() {
            return Outcome::rejected("the pane holds no entry to act on");
        }
        if mixed_scheme(&items) {
            return Outcome::rejected(MIXED_SCHEMES);
        }
        if !all_scheme(&items, crate::command::SchemeClass::Ssh) {
            return Outcome::rejected(REMOTE_DELETE_ONLY);
        }
        if needs_delete_confirm(cx.state, &items) {
            let count = items.len();
            let host = delete_hosts(&items);
            let prompt = delete_prompt(count, &host);
            let answer = match cx.confirm(&prompt, false) {
                Ok(answer) => answer,
                Err(outcome) => return outcome,
            };
            if !answer {
                return Outcome::Handled;
            }
        }
        submit_plan(cx, PlanKind::Delete, false)
    }
}

/// The confirmation of one permanent delete (R-10).
fn delete_prompt(count: usize, host: &str) -> String {
    let items = if count == 1 {
        "1 item".to_string()
    } else {
        format!("{count} items")
    };
    format!("Permanently delete {items} on {host}? Undo is not available.")
}

/// The unique remote host names of the item list (R-10).
fn delete_hosts(items: &[Location]) -> String {
    let mut hosts: Vec<&str> = Vec::new();
    for item in items {
        if let Scheme::Ssh { destination, .. } = &item.scheme
            && !hosts.contains(&destination.as_str())
        {
            hosts.push(destination);
        }
    }
    hosts.join(", ")
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bower_fs::{Local, Storage};
    use bower_shared::{Listing, Location, PaneId, TabId};

    use super::*;
    use crate::io::InlineSubmit;
    use crate::layout::{Pane, Tab};
    use crate::notifier::Notifier;
    use crate::preview::PreviewRules;
    use crate::task::TaskEngine;

    #[test]
    fn ssh_remove_drops_only_the_saved_server_row() {
        let at = Location::new_local("/tmp");
        let mut state = AppState::new(Tab::new(
            TabId(1),
            Pane::new(PaneId(1), Listing::empty(at, 0)),
        ));
        state.sidebar.places = crate::sidebar::server_places(&["box".to_string()]);
        state.sidebar.places.push(crate::state::Place {
            name: "Work".to_string(),
            icon: bower_shared::IconId::new("dir"),
            at: Location::new_local("/work"),
            kind: PlaceKind::Favorite,
        });
        state.sidebar.cursor = 0;
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let tasks = TaskEngine::new(1, Arc::clone(&storage));
        let notify = Notifier::new();
        let preview = PreviewRules::default();
        let io = InlineSubmit::new();
        let mut cx = CmdCtx {
            state: &mut state,
            storage: &storage,
            tasks: &tasks,
            notify: &notify,
            target: FocusId::Sidebar,
            shell_template: "",
            terminal_template: "",
            opener_rules: &[],
            preview: &preview,
            favorite_prompt_dir: false,
            favorite_prompt_file: false,
            answer: None,
            io: &io,
        };
        assert_eq!(SshRemove.run(&mut cx), Outcome::Handled);
        assert_eq!(state.sidebar.places.len(), 1);
        assert_eq!(state.sidebar.places[0].kind, PlaceKind::Favorite);
    }
}
