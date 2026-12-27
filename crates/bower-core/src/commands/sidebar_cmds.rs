//! Sidebar commands.

use std::sync::Arc;

use bower_shared::{Location, Scheme};

use crate::FocusId;
use crate::io::{IoJob, IoReply};
use crate::sidebar;
use crate::state::{Place, PlaceKind, SidebarSection};
use crate::tabs;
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
    let visible = sidebar::visible_indices(&cx.state.sidebar);
    let Some(first) = visible.first().copied() else {
        cx.state.sidebar.clamp_cursor();
        return Outcome::Handled;
    };
    let cursor = cx.state.sidebar.cursor;
    let target = if step > 0 {
        visible
            .iter()
            .copied()
            .find(|index| *index > cursor)
            .unwrap_or_else(|| visible.last().copied().unwrap_or(first))
    } else {
        visible
            .iter()
            .rev()
            .copied()
            .find(|index| *index < cursor)
            .unwrap_or(first)
    };
    cx.state.sidebar.cursor = target;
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
            PlaceKind::Fixed | PlaceKind::Device | PlaceKind::Server | PlaceKind::Favorite => {
                goto_folder_place(cx, &place.at)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Open the place under the sidebar cursor in a new tab (R-11).
pub struct SidebarOpenInNewTab;

impl Command for SidebarOpenInNewTab {
    command_meta!(
        "sidebar:open-in-new-tab",
        "Open in new tab",
        Group::Navigate,
        &["t", "Ctrl+Enter"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        open_in_new_tab(cx)
    }
}

/// Open the place under the sidebar cursor in a new tab (R-11).
fn open_in_new_tab(cx: &mut CmdCtx) -> Outcome {
    let Some(place) = cx.state.sidebar.current().cloned() else {
        return Outcome::rejected("the sidebar holds no row");
    };
    match place.kind {
        PlaceKind::FavoriteFilesMore => Outcome::rejected("the sidebar row holds no place"),
        PlaceKind::FavoriteFile => {
            let Some(parent) = place.at.parent() else {
                return Outcome::rejected("the favorite file has no parent folder");
            };
            let name = place.at.file_name().map(|name| name.to_os_string());
            open_target_in_new_tab(cx, &parent, name.as_deref())
        }
        PlaceKind::Fixed | PlaceKind::Device | PlaceKind::Server | PlaceKind::Favorite => {
            open_target_in_new_tab(cx, &place.at, None)
        }
    }
}

/// Create a new tab and move its focused pane to one target (R-11).
fn open_target_in_new_tab(
    cx: &mut CmdCtx,
    at: &Location,
    file: Option<&std::ffi::OsStr>,
) -> Outcome {
    if matches!(at.scheme, Scheme::Ssh { .. }) {
        return open_remote_in_new_tab(cx, at);
    }
    let listing = match cx.storage.read_dir(at) {
        Ok(listing) => listing,
        Err(error) => return Outcome::rejected(error.message),
    };
    let id = tabs::next_id(cx.state);
    let Some(index) = tabs::duplicate(cx.state, id) else {
        return Outcome::rejected("the tab list holds no tab");
    };
    let Some(tab) = cx.state.tabs.get_mut(index) else {
        return Outcome::rejected("the tab is gone");
    };
    let pane_id = tab.focus;
    let Some(pane) = tab.panes.get_mut(&pane_id) else {
        return Outcome::rejected("the pane is gone");
    };
    pane.move_to(at.clone(), listing);
    if let Some(name) = file
        && let Some(cursor) = pane
            .listing
            .entries
            .iter()
            .position(|entry| entry.name.as_os_str() == name)
    {
        pane.cursor = cursor;
    }
    cx.state.focus = FocusId::Pane(pane_id);
    Outcome::Handled
}

/// Create a new tab and submit the remote listing read of one target (R-11).
fn open_remote_in_new_tab(cx: &mut CmdCtx, at: &Location) -> Outcome {
    let id = tabs::next_id(cx.state);
    if tabs::duplicate(cx.state, id).is_none() {
        return Outcome::rejected("the tab list holds no tab");
    }
    goto_remote_folder(cx, at)
}

#[derive(Clone, Copy, Debug, Default)]
/// Collapse or expand the sidebar section under the cursor (R-15, A-7).
pub struct SidebarToggleSection;

impl Command for SidebarToggleSection {
    command_meta!(
        "sidebar:toggle-section",
        "Toggle section",
        Group::Navigate,
        &["z"]
    );

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        toggle_sidebar_section(cx)
    }
}

/// All sidebar sections, for the expand-all rule (R-15, A-7).
const ALL_SECTIONS: [SidebarSection; 4] = [
    SidebarSection::Places,
    SidebarSection::Devices,
    SidebarSection::Remote,
    SidebarSection::FavoriteFiles,
];

/// Toggle the cursor section. Expand all sections when the collapsed set
/// holds every section (R-15, A-7).
fn toggle_sidebar_section(cx: &mut CmdCtx) -> Outcome {
    let Some(kind) = cx.state.sidebar.current().map(|place| place.kind) else {
        return Outcome::rejected("the sidebar holds no row");
    };
    let all_collapsed = ALL_SECTIONS
        .iter()
        .all(|section| cx.state.sidebar.collapsed_sections.contains(section));
    if all_collapsed {
        cx.state.sidebar.collapsed_sections.clear();
    } else {
        sidebar::toggle_section(&mut cx.state.sidebar, sidebar::section_of(kind));
    }
    let visible = sidebar::visible_indices(&cx.state.sidebar);
    if !visible.is_empty() && !visible.contains(&cx.state.sidebar.cursor) {
        cx.state.sidebar.cursor = visible[0];
    }
    Outcome::Handled
}

/// Open one folder place in the focused pane.
fn goto_folder_place(cx: &mut CmdCtx, at: &Location) -> Outcome {
    if matches!(at.scheme, Scheme::Ssh { .. }) {
        return goto_remote_folder(cx, at);
    }
    let listing = match cx.storage.read_dir(at) {
        Ok(listing) => listing,
        Err(error) => return Outcome::rejected(error.message),
    };
    let Some(tab) = cx.state.active_tab_mut() else {
        return Outcome::rejected("the tab is gone");
    };
    let Some(pane) = tab.panes.get_mut(&tab.focus) else {
        return Outcome::rejected("the pane is gone");
    };
    pane.move_to(at.clone(), listing);
    cx.state.focus = FocusId::Pane(tab.focus);
    Outcome::Handled
}

/// Bind one remote folder to the active tab and submit its read (R-11, D-12,
/// D-14).
fn goto_remote_folder(cx: &mut CmdCtx, at: &Location) -> Outcome {
    let Some((tab_id, pane_id, generation)) = cx.state.active_tab().map(|tab| {
        let generation = tab
            .panes
            .get(&tab.focus)
            .map(|pane| pane.listing.generation)
            .unwrap_or(0);
        (tab.id, tab.focus, generation)
    }) else {
        return Outcome::rejected("the tab is gone");
    };
    let bound = crate::ssh::rebind(cx.state, at);
    let Scheme::Ssh { session, .. } = &bound.scheme else {
        return Outcome::rejected("the place is not a remote folder");
    };
    let session = *session;
    let storage = Arc::clone(cx.storage);
    let read_at = bound.clone();
    let work = Box::new(move || match storage.read_dir(&read_at) {
        Ok(listing) => {
            let at = listing.at.clone();
            IoReply::Listing {
                tab: tab_id,
                pane: pane_id,
                session,
                at,
                listing,
                generation,
            }
        }
        Err(error) => IoReply::Error {
            tab: tab_id,
            pane: pane_id,
            session,
            message: error.message,
            generation,
        },
    });
    cx.io.submit(IoJob {
        tab: tab_id,
        pane: pane_id,
        session,
        generation,
        work,
    });
    cx.state.focus = FocusId::Pane(pane_id);
    Outcome::Handled
}

/// Open the parent folder of a file favorite with the cursor on the file
/// (R-163).
fn goto_file_favorite(cx: &mut CmdCtx, place: &Place) -> Outcome {
    let Some(parent) = place.at.parent() else {
        return Outcome::rejected("the favorite file has no parent folder");
    };
    if matches!(parent.scheme, Scheme::Ssh { .. }) {
        return goto_remote_folder(cx, &parent);
    }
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use bower_fs::{Local, Storage};
    use bower_shared::{IconId, Listing, PaneId, TabId, UNBOUND};

    use super::*;
    use crate::FocusId;
    use crate::io::{InlineSubmit, IoReply};
    use crate::layout::{Pane, Tab};
    use crate::notifier::Notifier;
    use crate::preview::PreviewRules;
    use crate::ssh::SshState;
    use crate::state::{AppState, Place, PlaceKind};
    use crate::task::TaskEngine;

    struct Fixture {
        state: AppState,
        storage: Arc<dyn Storage>,
        tasks: TaskEngine,
        notify: Notifier,
        preview: PreviewRules,
        io: InlineSubmit,
    }

    impl Fixture {
        fn new(state: AppState) -> Self {
            let storage: Arc<dyn Storage> = Arc::new(Local::new());
            Self::with_storage(state, storage)
        }

        fn with_storage(state: AppState, storage: Arc<dyn Storage>) -> Self {
            let tasks = TaskEngine::new(1, Arc::clone(&storage));
            Self {
                state,
                storage,
                tasks,
                notify: Notifier::new(),
                preview: PreviewRules::default(),
                io: InlineSubmit::new(),
            }
        }

        fn goto(&mut self) -> Outcome {
            self.run_command(&SidebarGoto)
        }

        fn run_command(&mut self, command: &dyn Command) -> Outcome {
            let mut cx = CmdCtx {
                state: &mut self.state,
                storage: &self.storage,
                tasks: &self.tasks,
                notify: &self.notify,
                target: FocusId::Sidebar,
                shell_template: "",
                terminal_template: "",
                opener_rules: &[],
                preview: &self.preview,
                favorite_prompt_dir: false,
                favorite_prompt_file: false,
                answer: None,
                io: &self.io,
            };
            command.run(&mut cx)
        }
    }

    fn tab_at(id: u64, pane: u64, path: &str) -> Tab {
        let at = Location::new_local(path);
        Tab::new(TabId(id), Pane::new(PaneId(pane), Listing::empty(at, 0)))
    }

    fn sidebar_state(places: Vec<Place>) -> AppState {
        let mut state = AppState::new(tab_at(1, 1, "/tmp"));
        state.focus = FocusId::Sidebar;
        state.sidebar.places = places;
        state
    }

    fn place(name: &str, icon: &str, at: Location, kind: PlaceKind) -> Place {
        Place {
            name: name.to_string(),
            icon: IconId::new(icon),
            at,
            kind,
        }
    }

    fn session_of(at: &Location) -> bower_shared::SshSession {
        match &at.scheme {
            Scheme::Ssh { session, .. } => *session,
            other => panic!("expected an SSH location, got {other:?}"),
        }
    }

    #[test]
    fn ssh_sidebar_goto_binds_remote_row_to_active_tab_and_not_other_tab() {
        let dir = tempfile::tempdir().expect("the remote folder");
        let remote_text = format!("ssh://box{}", dir.path().display());
        let remote = Location::parse_stored(&remote_text);
        let mut state = sidebar_state(vec![
            place(
                "Home",
                "home",
                Location::new_local("/tmp"),
                PlaceKind::Fixed,
            ),
            place("Work", "dir", remote.clone(), PlaceKind::Favorite),
        ]);
        let first = crate::ssh::bind(&mut state, &remote);
        let first_session = session_of(&first);
        assert_ne!(first_session, UNBOUND);
        state.tabs[0]
            .ssh_sessions
            .get_mut(&first_session)
            .expect("the first tab session")
            .state = SshState::Ready;
        state.tabs.push(tab_at(2, 2, "/var"));
        state.active = 1;
        state.focus = FocusId::Sidebar;
        state.sidebar.cursor = 1;

        let mut fixture = Fixture::new(state);
        assert_eq!(fixture.goto(), Outcome::Handled);
        assert_eq!(session_of(&fixture.state.sidebar.places[1].at), UNBOUND);
        assert_eq!(fixture.state.tabs[0].ssh_sessions.len(), 1);
        assert_eq!(
            fixture.state.tabs[0]
                .ssh_sessions
                .get(&first_session)
                .expect("the first tab session")
                .state,
            SshState::Ready
        );
        assert_eq!(
            fixture.state.tabs[0]
                .focused()
                .expect("the first tab pane")
                .at,
            Location::new_local("/tmp")
        );
        assert_eq!(fixture.state.tabs[1].ssh_sessions.len(), 1);
        let (second_session, entry) = fixture.state.tabs[1]
            .ssh_sessions
            .iter()
            .next()
            .expect("the second tab session");
        assert_ne!(*second_session, first_session);
        assert_ne!(*second_session, UNBOUND);
        assert_eq!(entry.destination, "box");
        assert_eq!(entry.state, SshState::Connecting);
        assert_eq!(fixture.state.active, 1);
        assert_eq!(fixture.state.focus, FocusId::Pane(PaneId(2)));
        assert_eq!(
            fixture.state.tabs[1]
                .focused()
                .expect("the second tab pane")
                .at,
            Location::new_local("/var")
        );
        let replies = fixture.io.take();
        assert_eq!(replies.len(), 1);
        match &replies[0] {
            IoReply::Listing {
                tab,
                pane,
                session,
                at,
                listing,
                generation,
            } => {
                assert_eq!(*tab, TabId(2));
                assert_eq!(*pane, PaneId(2));
                assert_eq!(*session, *second_session);
                assert_eq!(*generation, 0);
                assert_eq!(at.canonical(), Some(remote_text));
                assert_eq!(listing.at, *at);
                assert!(listing.readable);
            }
            other => panic!("expected a listing reply, got {other:?}"),
        }
    }

    #[test]
    fn ssh_sidebar_goto_file_favorite_binds_parent_to_active_tab() {
        let dir = tempfile::tempdir().expect("the remote folder");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let local_file = Location::new_local(dir.path().join("notes.txt"));
        storage.write(&local_file, b"x").expect("write the file");
        let file_text = format!("ssh://box{}/notes.txt", dir.path().display());
        let parent_text = format!("ssh://box{}", dir.path().display());
        let mut state = sidebar_state(vec![place(
            "Home",
            "home",
            Location::new_local("/tmp"),
            PlaceKind::Fixed,
        )]);
        crate::sidebar::set_favorite_files(
            &mut state.sidebar,
            &[("Notes".to_string(), file_text)],
            Path::new("/home/ada"),
        );
        assert_eq!(state.sidebar.places.len(), 2);
        assert_eq!(state.sidebar.places[1].kind, PlaceKind::FavoriteFile);
        assert_eq!(session_of(&state.sidebar.places[1].at), UNBOUND);
        state.focus = FocusId::Sidebar;
        state.sidebar.cursor = 1;

        let mut fixture = Fixture::with_storage(state, storage);
        assert_eq!(fixture.goto(), Outcome::Handled);
        assert_eq!(fixture.state.tabs[0].ssh_sessions.len(), 1);
        let (session, entry) = fixture.state.tabs[0]
            .ssh_sessions
            .iter()
            .next()
            .expect("the active tab session");
        assert_eq!(entry.destination, "box");
        assert_eq!(entry.state, SshState::Connecting);
        let replies = fixture.io.take();
        assert_eq!(replies.len(), 1);
        match &replies[0] {
            IoReply::Listing {
                tab,
                pane,
                session: reply_session,
                at,
                listing,
                ..
            } => {
                assert_eq!(*tab, TabId(1));
                assert_eq!(*pane, PaneId(1));
                assert_eq!(reply_session, session);
                assert_eq!(at.canonical(), Some(parent_text));
                assert_eq!(listing.at, *at);
                assert!(
                    listing
                        .entries
                        .iter()
                        .any(|entry| entry.name_lossy() == "notes.txt")
                );
            }
            other => panic!("expected a listing reply, got {other:?}"),
        }
        assert_eq!(
            fixture.state.tabs[0]
                .focused()
                .expect("the active tab pane")
                .at,
            Location::new_local("/tmp")
        );
    }

    #[test]
    fn ssh_sidebar_goto_server_row_binds_to_active_tab() {
        let dir = tempfile::tempdir().expect("the remote folder");
        let remote_text = format!("ssh://box{}", dir.path().display());
        let mut state = sidebar_state(vec![place(
            "box",
            "server",
            Location::parse_stored(&remote_text),
            PlaceKind::Server,
        )]);
        state.focus = FocusId::Sidebar;
        state.sidebar.cursor = 0;

        let mut fixture = Fixture::new(state);
        assert_eq!(fixture.goto(), Outcome::Handled);
        assert_eq!(fixture.state.tabs[0].ssh_sessions.len(), 1);
        let (session, entry) = fixture.state.tabs[0]
            .ssh_sessions
            .iter()
            .next()
            .expect("the active tab session");
        assert_eq!(entry.destination, "box");
        assert_eq!(entry.state, SshState::Connecting);
        let replies = fixture.io.take();
        assert_eq!(replies.len(), 1);
        match &replies[0] {
            IoReply::Listing {
                session: reply_session,
                at,
                ..
            } => {
                assert_eq!(reply_session, session);
                assert_eq!(at.canonical(), Some(remote_text));
            }
            other => panic!("expected a listing reply, got {other:?}"),
        }
    }

    #[test]
    fn sidebar_open_in_new_tab_server_creates_tab_and_submits_remote_read() {
        let dir = tempfile::tempdir().expect("the remote folder");
        let remote_text = format!("ssh://box{}", dir.path().display());
        let mut state = sidebar_state(vec![
            place(
                "Home",
                "home",
                Location::new_local("/tmp"),
                PlaceKind::Fixed,
            ),
            place(
                "box",
                "server",
                Location::parse_stored(&remote_text),
                PlaceKind::Server,
            ),
        ]);
        state.focus = FocusId::Sidebar;
        state.sidebar.cursor = 1;

        let mut fixture = Fixture::new(state);
        assert_eq!(fixture.run_command(&SidebarOpenInNewTab), Outcome::Handled);
        assert_eq!(fixture.state.tabs.len(), 2);
        assert_eq!(fixture.state.active, 1);
        assert_eq!(fixture.state.tabs[0].ssh_sessions.len(), 0);
        assert_eq!(fixture.state.tabs[1].ssh_sessions.len(), 1);
        let (session, entry) = fixture.state.tabs[1]
            .ssh_sessions
            .iter()
            .next()
            .expect("the new tab session");
        assert_eq!(entry.destination, "box");
        assert_eq!(entry.state, SshState::Connecting);
        assert_eq!(fixture.state.focus, FocusId::Pane(PaneId(2)));
        let replies = fixture.io.take();
        assert_eq!(replies.len(), 1);
        match &replies[0] {
            IoReply::Listing {
                tab,
                pane,
                session: reply_session,
                at,
                listing,
                generation,
            } => {
                assert_eq!(*tab, TabId(2));
                assert_eq!(*pane, PaneId(2));
                assert_eq!(reply_session, session);
                assert_eq!(*generation, 0);
                assert_eq!(at.canonical(), Some(remote_text));
                assert_eq!(listing.at, *at);
                assert!(listing.readable);
            }
            other => panic!("expected a listing reply, got {other:?}"),
        }
    }
}
