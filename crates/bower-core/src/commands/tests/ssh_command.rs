//! SSH add and reconnect command tests.

use std::sync::Arc;

use bower_fs::{Local, Storage};
use bower_shared::{Listing, Location, PaneId, Scheme, SshSession, TabId, UNBOUND};

use super::*;
use crate::CmdCtx;
use crate::command::{PaletteContext, SchemeClass};
use crate::io::{InlineSubmit, IoReply};
use crate::layout::{Pane, Tab};
use crate::notifier::Notifier;
use crate::preview::PreviewRules;
use crate::ssh::SshState;
use crate::state::{AppState, PlaceKind};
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

    fn run(&mut self, command: &dyn Command, answer: Option<&Answer>) -> Outcome {
        let target = self.state.focus;
        let mut cx = CmdCtx {
            state: &mut self.state,
            storage: &self.storage,
            tasks: &self.tasks,
            notify: &self.notify,
            target,
            shell_template: "",
            terminal_template: "",
            opener_rules: &[],
            preview: &self.preview,
            favorite_prompt_dir: false,
            favorite_prompt_file: false,
            answer,
            io: &self.io,
        };
        command.run(&mut cx)
    }
}

fn state_with_remote(
    destination: &str,
    session: SshSession,
    path: &str,
    session_state: SshState,
) -> AppState {
    let at = Location::from_parts(
        Scheme::Ssh {
            destination: destination.to_string(),
            session,
        },
        path.into(),
    );
    let mut state = AppState::new(Tab::new(
        TabId(1),
        Pane::new(PaneId(1), Listing::empty(at.clone(), 1)),
    ));
    let pane = state
        .active_tab_mut()
        .expect("the active tab")
        .focused_mut()
        .expect("the focused pane");
    pane.at = at;
    state.tabs[0].ssh_sessions.insert(
        session,
        crate::ssh::SshSessionEntry {
            destination: destination.to_string(),
            state: session_state,
        },
    );
    state
}

#[test]
fn ssh_command_add_asks_for_one_destination_text() {
    let mut fixture = Fixture::new(state());
    assert_eq!(
        fixture.run(&SshAdd, None),
        Outcome::NeedsInput(InputSpec::with_initial("SSH destination", ""))
    );
    assert!(fixture.state.sidebar.places.is_empty());
}

#[test]
fn ssh_command_add_rejects_a_bad_destination_before_a_row_or_job() {
    let mut fixture = Fixture::new(state());
    for text in ["", "user host", "-oProxy", "host/path", "user\t@host"] {
        let answer = Answer::new("SSH destination", text);
        assert!(
            matches!(fixture.run(&SshAdd, Some(&answer)), Outcome::Rejected(_)),
            "{text:?}"
        );
        assert!(fixture.state.sidebar.places.is_empty(), "{text:?}");
        assert!(fixture.state.tabs[0].ssh_sessions.is_empty(), "{text:?}");
        assert!(fixture.io.take().is_empty(), "{text:?}");
    }
}

#[test]
fn ssh_command_add_saves_one_row_and_submits_the_connect_read() {
    let mut fixture = Fixture::new(state());
    let answer = Answer::new("SSH destination", "ada@box");
    assert_eq!(fixture.run(&SshAdd, Some(&answer)), Outcome::Handled);
    let servers: Vec<&Place> = fixture
        .state
        .sidebar
        .places
        .iter()
        .filter(|place| place.kind == PlaceKind::Server)
        .collect();
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].name, "ada@box");
    assert_eq!(
        servers[0].at.canonical(),
        Some("ssh://ada@box/".to_string())
    );
    assert_eq!(fixture.state.tabs[0].ssh_sessions.len(), 1);
    let (session, entry) = fixture.state.tabs[0]
        .ssh_sessions
        .iter()
        .next()
        .expect("the tab session");
    assert_eq!(entry.destination, "ada@box");
    assert_eq!(entry.state, SshState::Connecting);
    let replies = fixture.io.take();
    assert_eq!(replies.len(), 1);
    match &replies[0] {
        IoReply::Listing {
            tab,
            pane,
            session: reply_session,
            at,
            ..
        } => {
            assert_eq!(*tab, TabId(1));
            assert_eq!(*pane, PaneId(1));
            assert_eq!(reply_session, session);
            assert_eq!(at.canonical(), Some("ssh://ada@box/".to_string()));
        }
        other => panic!("expected a listing reply, got {other:?}"),
    }
    assert_eq!(fixture.state.focus, FocusId::Pane(PaneId(1)));
}

#[test]
fn ssh_command_add_reuses_a_saved_server_row() {
    let mut fixture = Fixture::new(state());
    let answer = Answer::new("SSH destination", "box");
    assert_eq!(fixture.run(&SshAdd, Some(&answer)), Outcome::Handled);
    assert_eq!(fixture.run(&SshAdd, Some(&answer)), Outcome::Handled);
    let servers: Vec<&Place> = fixture
        .state
        .sidebar
        .places
        .iter()
        .filter(|place| place.kind == PlaceKind::Server)
        .collect();
    assert_eq!(servers.len(), 1);
    assert_eq!(fixture.state.tabs[0].ssh_sessions.len(), 1);
}

#[test]
fn ssh_command_reconnect_rejects_a_ready_session() {
    let mut state = state_with_remote("box", SshSession(3), "/home/ada", SshState::Ready);
    state.focus = FocusId::Pane(PaneId(1));
    let mut fixture = Fixture::new(state);
    let outcome = fixture.run(&SshReconnect, None);
    assert!(matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("ready")));
    assert_eq!(
        fixture.state.tabs[0]
            .ssh_sessions
            .get(&SshSession(3))
            .expect("the session")
            .state,
        SshState::Ready
    );
    assert!(fixture.io.take().is_empty());
}

#[test]
fn ssh_command_reconnect_starts_a_lost_session_again() {
    let dir = tempfile::tempdir().expect("the remote folder");
    let remote_text = format!("ssh://box{}", dir.path().display());
    let state = state_with_remote(
        "box",
        SshSession(3),
        &dir.path().to_string_lossy(),
        SshState::Disconnected,
    );
    let mut fixture = Fixture::new(state);
    assert_eq!(fixture.run(&SshReconnect, None), Outcome::Handled);
    assert_eq!(
        fixture.state.tabs[0]
            .ssh_sessions
            .get(&SshSession(3))
            .expect("the session")
            .state,
        SshState::Connecting
    );
    let replies = fixture.io.take();
    assert_eq!(replies.len(), 1);
    match &replies[0] {
        IoReply::Listing { session, at, .. } => {
            assert_eq!(*session, SshSession(3));
            assert_eq!(at.canonical(), Some(remote_text));
        }
        other => panic!("expected a listing reply, got {other:?}"),
    }
}

#[test]
fn ssh_command_reconnect_rejects_a_local_pane() {
    let mut fixture = Fixture::new(state());
    assert!(matches!(
        fixture.run(&SshReconnect, None),
        Outcome::Rejected(_)
    ));
}

#[test]
fn ssh_command_availability_follows_the_scheme_class() {
    let local = PaletteContext::local();
    let archive = PaletteContext::archive();
    let ssh = PaletteContext::ssh();
    assert_eq!(local.scheme, SchemeClass::Local);
    assert!(SshAdd.available(&local));
    assert!(SshAdd.available(&archive));
    assert!(SshAdd.available(&ssh));
    assert!(SshReconnect.available(&ssh));
    assert!(!SshReconnect.available(&local));
    assert!(!SshReconnect.available(&archive));
    assert!(!FileDelete.available(&local));
    assert!(!FileDelete.available(&archive));
    assert!(FileDelete.available(&ssh));
}

#[test]
fn ssh_command_rows_hold_no_default_chord() {
    let rows = crate::rows();
    for id in ["ssh:add", "ssh:reconnect", "file:delete"] {
        let row = rows
            .iter()
            .find(|row| row.id == id)
            .unwrap_or_else(|| panic!("the table holds no row for {id}"));
        assert!(row.chords.is_empty(), "{id}");
    }
    let trash = rows
        .iter()
        .find(|row| row.id == "file:trash")
        .expect("the table holds the trash row");
    assert_eq!(trash.chords, &["d", "D"]);
}

#[test]
fn ssh_command_remote_only_rows_are_hidden_on_ssh() {
    let registry = crate::full_registry();
    let hidden = [
        "file:trash",
        "trash:browse",
        "trash:restore",
        "trash:empty",
        "file:compress",
        "file:extract",
        "file:open-with",
        "app:terminal",
        "app:shell",
        "find:recursive",
        "preview:open",
        "pane:elevate",
        "pane:drop-elevation",
        "device:mount",
        "device:unmount",
        "device:eject",
    ];
    for id in hidden {
        let command = registry
            .get(CommandId(id))
            .unwrap_or_else(|| panic!("the registry holds {id}"));
        assert!(!command.available(&PaletteContext::ssh()), "{id}");
    }
    let yank = registry.get(CommandId("file:yank")).expect("file:yank");
    assert!(yank.available(&PaletteContext::ssh()));
    let find = registry
        .get(CommandId("find:current"))
        .expect("find:current");
    assert!(find.available(&PaletteContext::ssh()));
    let _ = UNBOUND;
}
