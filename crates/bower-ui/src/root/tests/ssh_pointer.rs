use super::overlays::live_window;
use super::*;

use bower_core::{CommandId, Place, PlaceKind, SshSessionEntry, SshState};
use bower_shared::{Scheme, SshSession, UNBOUND};

use crate::gpui_prelude::test::TestWindowExt;
use crate::gpui_prelude::{AppContext, TestAppContext};
use crate::menu::MenuTarget;
use crate::sidebar::SSH_BADGE;

fn remote_at(destination: &str, session: SshSession, dir: &Path) -> Location {
    Location::from_parts(
        Scheme::Ssh {
            destination: destination.to_string(),
            session,
        },
        dir.to_path_buf(),
    )
}

fn remote_state(
    at: &Location,
    entries: Vec<Entry>,
    ssh_state: SshState,
    generation: u64,
) -> AppState {
    let Scheme::Ssh {
        destination,
        session,
    } = &at.scheme
    else {
        panic!("expected a remote location");
    };
    let listing = Listing {
        at: at.clone(),
        entries: Arc::from(entries),
        generation,
        readable: true,
        truncated: false,
    };
    let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
    state.tabs[0].ssh_sessions.insert(
        *session,
        SshSessionEntry {
            destination: destination.clone(),
            state: ssh_state,
        },
    );
    state.focus = FocusId::Pane(PaneId(1));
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

fn open_query(root: &mut Root, query: &str) {
    root.state.palette_open = true;
    root.state.palette_query = query.to_string();
    root.palette_context = palette_context_of(&root.state);
    root.refresh_overlays();
}

#[test]
fn ssh_pointer_remote_pane_target_keeps_plain_file_menus() {
    let dir = tempfile::tempdir().unwrap();
    let remote = remote_at("box", SshSession(7), dir.path()).join("bundle.zip");
    let local = Location::new_local(dir.path()).join("bundle.zip");
    let entry = Entry::file("bundle.zip");
    assert_eq!(
        super::super::list::target_of_entry(&entry, &remote),
        MenuTarget::PaneFile
    );
    assert_eq!(
        super::super::list::target_of_entry(&entry, &local),
        MenuTarget::PaneArchive
    );
}

#[gpui_kit::test]
fn ssh_pointer_server_row_hover_click_and_badge(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = Location::new_local(dir.path());
    let mut state = AppState::new(Tab::new(
        TabId(1),
        Pane::new(PaneId(1), Listing::empty(home.clone(), 0)),
    ));
    state.sidebar.places = vec![
        place("Home", "home", home, PlaceKind::Fixed),
        place(
            "box",
            "server",
            Location::parse_stored("ssh://box"),
            PlaceKind::Server,
        ),
    ];
    let root = Root::new(state, Theme::default(), handles());
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(
            window.find(("sidebar-badge", 1usize)).label(),
            Some(SSH_BADGE)
        );
        window.hover(("sidebar-row", 1usize), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.sidebar.hover, Some(1));
        });
        window.click(("sidebar-row", 1usize), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.state.sidebar.cursor, 1);
            let entry = root.state.tabs[0]
                .ssh_sessions
                .values()
                .next()
                .expect("the server connects in the active tab");
            assert_eq!(entry.destination, "box");
            assert!(root.io_pending);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn ssh_pointer_server_row_menu_offers_four_pointer_rows(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = Location::new_local(dir.path());
    let remote = place(
        "box",
        "server",
        Location::parse_stored("ssh://box"),
        PlaceKind::Server,
    );
    let favorite = place(
        "Work",
        "dir",
        Location::new_local(dir.path()),
        PlaceKind::Favorite,
    );
    let mut state = AppState::new(Tab::new(
        TabId(1),
        Pane::new(PaneId(1), Listing::empty(home, 0)),
    ));
    state.sidebar.places = vec![favorite, remote];
    state.tabs[0].ssh_sessions.insert(
        SshSession(5),
        SshSessionEntry {
            destination: "box".to_string(),
            state: SshState::Ready,
        },
    );
    let root = Root::new(state, Theme::default(), handles());
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.right_click(("sidebar-row", 1usize), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.menu_target, MenuTarget::SidebarServer);
            let rows = root.menu_rows();
            let ids: Vec<&str> = rows.iter().map(|row| row.id).collect();
            assert_eq!(
                ids,
                vec![
                    "sidebar:goto",
                    "sidebar:open-in-new-tab",
                    "ssh:reconnect",
                    "ssh:remove",
                    "ssh:add",
                    "sidebar:favorite-move-up",
                    "sidebar:favorite-move-down"
                ]
            );
            let titles: Vec<&str> = rows.iter().map(|row| row.title.as_str()).collect();
            assert_eq!(
                titles,
                vec![
                    "Connect",
                    "Open in new tab",
                    "Reconnect",
                    "Remove",
                    "Add SSH server",
                    "Move up",
                    "Move down"
                ]
            );
        });
        window.render_frame(cx);
        window.hover(("menu-row", 3usize), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.menu_hover, Some(3));
            assert_eq!(root.state.menu_cursor, 3);
        });
        window.click(("menu-row", 3usize), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.state.sidebar.places.len(), 1);
            assert_eq!(root.state.sidebar.places[0].kind, PlaceKind::Favorite);
            assert!(root.state.tabs[0].ssh_sessions.contains_key(&SshSession(5)));
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn ssh_pointer_server_menu_add_row_has_hover_and_click(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let home = Location::new_local(dir.path());
    let mut state = AppState::new(Tab::new(
        TabId(1),
        Pane::new(PaneId(1), Listing::empty(home.clone(), 0)),
    ));
    state.sidebar.places = vec![
        place("Home", "home", home, PlaceKind::Fixed),
        place(
            "box",
            "server",
            Location::parse_stored("ssh://box"),
            PlaceKind::Server,
        ),
    ];
    let root = Root::new(state, Theme::default(), handles());
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.right_click(("sidebar-row", 1usize), cx);
        window.render_frame(cx);
        window.render_frame(cx);
        window.hover(("menu-row", 4usize), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.menu_hover, Some(4));
            assert_eq!(root.state.menu_cursor, 4);
        });
        window.click(("menu-row", 4usize), cx);
        view.read_with(cx, |root, _| {
            assert!(!root.state.menu_open);
            assert_eq!(
                root.input.as_ref().map(|spec| spec.prompt.as_str()),
                Some("SSH destination")
            );
            assert_eq!(root.input_origin.map(|id| id.as_str()), Some("ssh:add"));
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn ssh_pointer_remote_favorite_row_click_binds_to_the_active_tab(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let remote = Location::from_parts(
        Scheme::Ssh {
            destination: "box".to_string(),
            session: UNBOUND,
        },
        dir.path().to_path_buf(),
    );
    let home = Location::new_local(dir.path());
    let mut state = AppState::new(Tab::new(
        TabId(1),
        Pane::new(PaneId(1), Listing::empty(home.clone(), 0)),
    ));
    state.sidebar.places = vec![
        place("Home", "home", home, PlaceKind::Fixed),
        place("Remote", "dir", remote, PlaceKind::Favorite),
    ];
    let root = Root::new(state, Theme::default(), handles());
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(
            window.find(("sidebar-badge", 1usize)).label(),
            Some(SSH_BADGE)
        );
        window.hover(("sidebar-row", 1usize), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.sidebar.hover, Some(1));
        });
        window.click(("sidebar-row", 1usize), cx);
        view.read_with(cx, |root, _| {
            let (session, entry) = root.state.tabs[0]
                .ssh_sessions
                .iter()
                .next()
                .expect("the favorite binds a tab session");
            assert_ne!(*session, UNBOUND);
            assert_eq!(entry.destination, "box");
            assert!(root.io_pending);
            assert_eq!(
                root.state.sidebar.places[1].at.scheme,
                Scheme::Ssh {
                    destination: "box".to_string(),
                    session: UNBOUND
                }
            );
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn ssh_pointer_palette_add_server_row_runs_by_click_and_hover(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let at = remote_at("box", SshSession(7), dir.path());
    let fake = Arc::new(TestRemote::new(&at, vec![Entry::file("remote.txt")]));
    let mut root = root_with_storage(
        remote_state(&at, vec![Entry::file("remote.txt")], SshState::Ready, 3),
        fake,
    );
    open_query(&mut root, "Add SSH server");
    assert_eq!(root.palette.selected().map(|row| row.id), Some("ssh:add"));
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.hover(("palette-row", 0usize), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.palette.hover, Some(0));
        });
        window.click(("palette-row", 0usize), cx);
        view.read_with(cx, |root, _| {
            assert!(!root.state.palette_open);
            assert_eq!(
                root.input.as_ref().map(|spec| spec.prompt.as_str()),
                Some("SSH destination")
            );
            assert_eq!(root.input_origin.map(|id| id.as_str()), Some("ssh:add"));
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn ssh_pointer_palette_reconnect_row_runs_by_click_and_hover(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let at = remote_at("box", SshSession(7), dir.path());
    let fake = Arc::new(TestRemote::new(&at, vec![Entry::file("remote.txt")]));
    let mut root = root_with_storage(
        remote_state(
            &at,
            vec![Entry::file("remote.txt")],
            SshState::Disconnected,
            3,
        ),
        fake,
    );
    open_query(&mut root, "Reconnect");
    assert_eq!(
        root.palette.selected().map(|row| row.id),
        Some("ssh:reconnect")
    );
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.hover(("palette-row", 0usize), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.palette.hover, Some(0));
        });
        window.click(("palette-row", 0usize), cx);
        view.read_with(cx, |root, _| {
            assert!(!root.state.palette_open);
            assert_eq!(
                root.state.tabs[0]
                    .ssh_sessions
                    .get(&SshSession(7))
                    .expect("the session")
                    .state,
                SshState::Connecting
            );
            assert!(root.io_pending);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn ssh_pointer_palette_delete_row_runs_by_click_and_hover(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let at = remote_at("box", SshSession(7), dir.path());
    let fake = Arc::new(TestRemote::new(&at, vec![Entry::file("remote.txt")]));
    let mut root = root_with_storage(
        remote_state(&at, vec![Entry::file("remote.txt")], SshState::Ready, 3),
        fake,
    );
    open_query(&mut root, "Delete permanently");
    assert_eq!(
        root.palette.selected().map(|row| row.id),
        Some("file:delete")
    );
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        window.hover(("palette-row", 0usize), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.palette.hover, Some(0));
        });
        window.click(("palette-row", 0usize), cx);
        view.read_with(cx, |root, _| {
            assert!(!root.state.palette_open);
            assert_eq!(
                root.input.as_ref().map(|spec| spec.prompt.as_str()),
                Some("Permanently delete 1 item on box? Undo is not available.")
            );
            assert_eq!(root.input_origin.map(|id| id.as_str()), Some("file:delete"));
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn ssh_pointer_lost_pane_retry_button_has_hover_and_click(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let at = remote_at("box", SshSession(7), dir.path());
    let fake = Arc::new(TestRemote::new(&at, vec![Entry::file("keep.txt")]));
    let root = root_with_storage(
        remote_state(
            &at,
            vec![Entry::file("keep.txt")],
            SshState::Disconnected,
            3,
        ),
        fake,
    );
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(window.find(("pane-retry", 1u64)).label(), Some(RETRY_LABEL));
        window.hover(("pane-retry", 1u64), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.pane_retry_hover, Some(PaneId(1)));
        });
        window.click(("pane-retry", 1u64), cx);
        view.read_with(cx, |root, _| {
            assert_eq!(
                root.state.tabs[0]
                    .ssh_sessions
                    .get(&SshSession(7))
                    .expect("the session")
                    .state,
                SshState::Connecting
            );
            assert!(root.io_pending);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn ssh_pointer_delete_buttons_have_hover_and_click(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let at = remote_at("box", SshSession(7), dir.path());
    let fake = Arc::new(TestRemote::new(&at, vec![Entry::file("drop.txt")]));
    let mut root = root_with_storage(
        remote_state(&at, vec![Entry::file("drop.txt")], SshState::Ready, 3),
        fake,
    );
    assert!(root.run_command(CommandId("file:delete"), None));
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(window.find("confirm-yes").label(), Some("OK"));
        assert_eq!(window.find("confirm-no").label(), Some("Cancel"));
        window.hover("confirm-yes", cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.input_hover, Some("confirm-yes"));
        });
        window.hover("confirm-no", cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.input_hover, Some("confirm-no"));
        });
        window.click("confirm-no", cx);
        view.read_with(cx, |root, _| {
            assert!(root.input.is_none());
            assert!(root.tasks.snapshot().is_empty());
        });
        view.update(cx, |root, _| {
            root.state.focus = FocusId::Pane(PaneId(1));
            assert!(root.run_command(CommandId("file:delete"), None));
        });
        window.render_frame(cx);
        window.render_frame(cx);
        window.click("confirm-yes", cx);
        view.read_with(cx, |root, _| {
            assert!(root.input.is_none());
            let views = root.tasks.snapshot();
            assert_eq!(views.len(), 1);
            assert_eq!(views[0].kind, bower_core::PlanKind::Delete);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn ssh_pointer_input_paste_button_has_hover_and_click(cx: &mut TestAppContext) {
    let mut root = root();
    root.input = Some(bower_core::InputSpec::with_initial("SSH destination", ""));
    root.input_origin = Some(CommandId("ssh:add"));
    root.overlay = Overlay::Input;
    root.clipboard = Arc::new(StubClipboard {
        text: Some("ada@192.0.2.10".to_string()),
    });
    let (window, view) = live_window(root, cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(window.find("input-paste").label(), Some("Paste"));
        window.hover("input-paste", cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.input_hover, Some("input-paste"));
        });
        window.click("input-paste", cx);
        view.read_with(cx, |root, _| {
            assert_eq!(root.input_text, "ada@192.0.2.10");
            assert_eq!(root.input_cursor, 14);
            assert!(root.input.is_some());
        });
    })
    .unwrap();
}

struct TestRemote {
    inner: Local,
    listing: Listing,
}

impl TestRemote {
    fn new(at: &Location, entries: Vec<Entry>) -> Self {
        Self {
            inner: Local::new(),
            listing: Listing {
                at: at.clone(),
                entries: Arc::from(entries),
                generation: 0,
                readable: true,
                truncated: false,
            },
        }
    }
}

fn local_of(at: &Location) -> Location {
    Location::new_local(&at.path)
}

impl Storage for TestRemote {
    fn read_dir(&self, at: &Location) -> bower_shared::Result<Listing> {
        if matches!(at.scheme, Scheme::Ssh { .. }) {
            let mut listing = self.listing.clone();
            listing.at = at.clone();
            return Ok(listing);
        }
        self.inner.read_dir(at)
    }

    fn stat(&self, at: &Location) -> bower_shared::Result<Entry> {
        self.inner.stat(&local_of(at))
    }

    fn read_prefix(&self, at: &Location, max: u64) -> bower_shared::Result<Vec<u8>> {
        self.inner.read_prefix(&local_of(at), max)
    }

    fn read(&self, at: &Location, range: Range<u64>) -> bower_shared::Result<BoxReader> {
        self.inner.read(&local_of(at), range)
    }

    fn write(&self, at: &Location, data: &[u8]) -> bower_shared::Result<()> {
        self.inner.write(&local_of(at), data)
    }

    fn create_dir(&self, at: &Location) -> bower_shared::Result<()> {
        self.inner.create_dir(&local_of(at))
    }

    fn create_file(&self, at: &Location) -> bower_shared::Result<()> {
        self.inner.create_file(&local_of(at))
    }

    fn remove(&self, at: &Location) -> bower_shared::Result<()> {
        if matches!(at.scheme, Scheme::Ssh { .. }) {
            return Ok(());
        }
        self.inner.remove(at)
    }

    fn trash(&self, at: &Location) -> bower_shared::Result<()> {
        self.inner.trash(&local_of(at))
    }

    fn rename(&self, from: &Location, to: &Location) -> bower_shared::Result<()> {
        self.inner.rename(&local_of(from), &local_of(to))
    }

    fn copy(
        &self,
        from: &Location,
        to: &Location,
        watch: Progress,
        cancel: &CancelToken,
    ) -> bower_shared::Result<()> {
        self.inner.copy(from, to, watch, cancel)
    }

    fn symlink(&self, target: &Location, at: &Location) -> bower_shared::Result<()> {
        self.inner.symlink(&local_of(target), &local_of(at))
    }

    fn hard_link(&self, from: &Location, to: &Location) -> bower_shared::Result<()> {
        self.inner.hard_link(&local_of(from), &local_of(to))
    }

    fn free_space(&self, at: &Location) -> bower_shared::Result<Option<u64>> {
        self.inner.free_space(&local_of(at))
    }

    fn mounts(&self) -> bower_shared::Result<Vec<Mount>> {
        self.inner.mounts()
    }

    fn watch(&self, at: &Location, sink: WatchSink) -> bower_shared::Result<WatcherHandle> {
        self.inner.watch(&local_of(at), sink)
    }
}

fn root_with_storage(state: AppState, storage: Arc<dyn Storage>) -> Root {
    let mut window_handles = handles();
    window_handles.storage = Arc::clone(&storage);
    window_handles.tasks = TaskEngine::new(1, Arc::clone(&storage));
    Root::new(state, Theme::default(), window_handles)
}
