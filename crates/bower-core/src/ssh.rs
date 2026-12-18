//! The tab SSH session state, allocator, and binding helpers (R-5, D-13).
//!
//! One tab owns each live session. A split shares the tab session. A new tab
//! allocates a new session for a remote location. Zero stays reserved for
//! `UNBOUND`.

use bower_shared::{Location, Scheme, SshSession, UNBOUND};

use crate::layout::Tab;
use crate::state::AppState;

#[derive(Clone, Debug, PartialEq, Eq)]
/// The state of one live SSH session (R-15).
pub enum SshState {
    /// The connection starts.
    Connecting,
    /// The connection accepts calls.
    Ready,
    /// The connection closed.
    Disconnected,
    /// The connection failed with one message.
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One entry of the tab session map.
pub struct SshSessionEntry {
    /// The destination token of the session.
    pub destination: String,
    /// The connection state of the session.
    pub state: SshState,
}

/// Give the next nonzero session id and advance the app counter (D-13).
///
/// Zero stays reserved for [`bower_shared::UNBOUND`].
pub fn allocate_session(state: &mut AppState) -> SshSession {
    take_session_id(&mut state.next_ssh_session)
}

/// Give one new nonzero session id from `next`.
fn take_session_id(next: &mut u64) -> SshSession {
    let id = (*next).max(1);
    *next = id + 1;
    SshSession(id)
}

/// Bind one location to `tab`, and reuse or allocate its destination session.
///
/// A local or archive location returns unchanged. An SSH destination that the
/// tab holds reuses its session. A new destination allocates a session and
/// inserts it in the [`SshState::Connecting`] state.
pub fn bind_in_tab(tab: &mut Tab, next: &mut u64, at: &Location) -> Location {
    let Scheme::Ssh { destination, .. } = &at.scheme else {
        return at.clone();
    };
    if let Some(session) = session_for_destination(tab, destination) {
        return with_session(at, session);
    }
    let session = take_session_id(next);
    tab.ssh_sessions.insert(
        session,
        SshSessionEntry {
            destination: destination.clone(),
            state: SshState::Connecting,
        },
    );
    with_session(at, session)
}

/// Bind `at` to the active tab session map (R-11, D-12).
///
/// A state without an active tab returns `at` unchanged.
pub fn bind(state: &mut AppState, at: &Location) -> Location {
    let active = state.active;
    let next = &mut state.next_ssh_session;
    match state.tabs.get_mut(active) {
        Some(tab) => bind_in_tab(tab, next, at),
        None => at.clone(),
    }
}

/// Rebind one live SSH location to the active tab (R-9, D-12).
///
/// The call drops the incoming session id. It keeps the canonical destination
/// and path, then binds that place in the active tab. A local or archive
/// location returns unchanged.
pub fn rebind(state: &mut AppState, at: &Location) -> Location {
    match &at.scheme {
        Scheme::Ssh { destination, .. } => {
            let canonical = Location::from_parts(
                Scheme::Ssh {
                    destination: destination.clone(),
                    session: UNBOUND,
                },
                at.path.clone(),
            );
            bind(state, &canonical)
        }
        Scheme::Local | Scheme::Archive { .. } => at.clone(),
    }
}

/// The tab session of `destination`, if the tab holds one.
fn session_for_destination(tab: &Tab, destination: &str) -> Option<SshSession> {
    tab.ssh_sessions
        .iter()
        .find(|(_, entry)| entry.destination == destination)
        .map(|(session, _)| *session)
}

/// Copy `at` with its SSH session set to `session`.
fn with_session(at: &Location, session: SshSession) -> Location {
    let mut bound = at.clone();
    if let Scheme::Ssh { session: slot, .. } = &mut bound.scheme {
        *slot = session;
    }
    bound
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bower_shared::{Listing, PaneId, TabId};

    use super::*;
    use crate::layout::{Axis, Pane};
    use crate::tabs;

    fn ssh_at(destination: &str, session: SshSession, path: &str) -> Location {
        Location::from_parts(
            Scheme::Ssh {
                destination: destination.to_string(),
                session,
            },
            PathBuf::from(path),
        )
    }

    fn session_of(at: &Location) -> SshSession {
        match &at.scheme {
            Scheme::Ssh { session, .. } => *session,
            other => panic!("expected an SSH scheme, got {other:?}"),
        }
    }

    fn state_at(path: &str) -> AppState {
        let at = Location::new_local(path);
        AppState::new(Tab::new(
            TabId(1),
            Pane::new(PaneId(1), Listing::empty(at, 0)),
        ))
    }

    /// One state with a bound remote pane in tab one.
    fn remote_state(destination: &str, path: &str) -> (AppState, Location) {
        let mut state = state_at("/tmp");
        let bound = bind(&mut state, &ssh_at(destination, UNBOUND, path));
        let tab = state.active_tab_mut().expect("the tab");
        let pane = tab.focused_mut().expect("the pane");
        pane.at = bound.clone();
        pane.listing = Listing::empty(bound.clone(), 0);
        (state, bound)
    }

    #[test]
    fn ssh_session_ids_are_unique_across_tabs() {
        let (mut state, first_at) = remote_state("box", "/home");
        let first = session_of(&first_at);
        assert_ne!(first, UNBOUND);
        let index = tabs::duplicate(&mut state, TabId(2)).expect("a new tab");
        assert_eq!(index, 1);
        let second_at = state
            .active_tab()
            .expect("the new tab")
            .focused()
            .expect("the pane")
            .at
            .clone();
        let second = session_of(&second_at);
        assert_ne!(second, UNBOUND);
        assert_ne!(second, first);
        assert_eq!(second_at.canonical(), first_at.canonical());
        assert_eq!(state.tabs[0].ssh_sessions.len(), 1);
        assert_eq!(state.tabs[1].ssh_sessions.len(), 1);
        assert_ne!(state.tabs[0].focused().expect("the pane").at, second_at);
    }

    #[test]
    fn ssh_session_bind_reuses_the_destination_session() {
        let mut state = state_at("/tmp");
        let first = bind(&mut state, &ssh_at("box", UNBOUND, "/home"));
        let session = session_of(&first);
        assert_ne!(session, UNBOUND);
        let second = bind(&mut state, &ssh_at("box", UNBOUND, "/other"));
        assert_eq!(session_of(&second), session);
        assert_eq!(state.tabs[0].ssh_sessions.len(), 1);
        let entry = state.tabs[0]
            .ssh_sessions
            .get_mut(&session)
            .expect("the entry");
        entry.state = SshState::Ready;
        let third = bind(&mut state, &ssh_at("box", UNBOUND, "/home"));
        assert_eq!(session_of(&third), session);
        assert_eq!(
            state.tabs[0]
                .ssh_sessions
                .get(&session)
                .expect("the entry")
                .state,
            SshState::Ready
        );
        let other = bind(&mut state, &ssh_at("second", UNBOUND, "/home"));
        let other_session = session_of(&other);
        assert_ne!(other_session, session);
        assert_eq!(state.tabs[0].ssh_sessions.len(), 2);
        assert_eq!(
            state.tabs[0]
                .ssh_sessions
                .get(&other_session)
                .expect("the entry")
                .destination,
            "second"
        );
    }

    #[test]
    fn ssh_session_bind_reuse_guard_keeps_zero_and_foreign_ids_out() {
        let mut state = state_at("/tmp");
        state.next_ssh_session = 0;
        let first = bind(&mut state, &ssh_at("box", SshSession(99), "/home"));
        let session = session_of(&first);
        assert_eq!(session, SshSession(1));
        assert_ne!(session, UNBOUND);
        assert!(!state.tabs[0].ssh_sessions.contains_key(&SshSession(99)));
        let wrong = ssh_at("other", session, "/home");
        let bound = bind(&mut state, &wrong);
        let other = session_of(&bound);
        assert_ne!(other, session);
        assert_eq!(
            state.tabs[0]
                .ssh_sessions
                .get(&session)
                .expect("the entry")
                .destination,
            "box"
        );
        assert_eq!(
            state.tabs[0]
                .ssh_sessions
                .get(&other)
                .expect("the entry")
                .destination,
            "other"
        );
    }

    #[test]
    fn ssh_session_split_shares_the_tab_session() {
        let (mut state, bound) = remote_state("box", "/home");
        let session = session_of(&bound);
        let tab = state.active_tab_mut().expect("the tab");
        let new_pane = tab.split(Axis::Horizontal, 0.5).expect("the split");
        let first = tab
            .panes
            .get(&PaneId(1))
            .expect("the first pane")
            .at
            .clone();
        let second = tab
            .panes
            .get(&new_pane)
            .expect("the second pane")
            .at
            .clone();
        assert_eq!(first, bound);
        assert_eq!(second, bound);
        assert_eq!(session_of(&first), session);
        assert_eq!(session_of(&second), session);
        assert_eq!(tab.ssh_sessions.len(), 1);
        assert_eq!(
            tab.ssh_sessions
                .get(&session)
                .expect("the entry")
                .destination,
            "box"
        );
    }

    #[test]
    fn ssh_session_duplicate_allocates_a_new_session() {
        let (mut state, bound) = remote_state("box", "/home");
        let old = session_of(&bound);
        state.tabs[0]
            .ssh_sessions
            .get_mut(&old)
            .expect("the entry")
            .state = SshState::Ready;
        let index = tabs::duplicate(&mut state, TabId(2)).expect("a new tab");
        assert_eq!(index, 1);
        let new_tab = state.active_tab().expect("the new tab");
        let new_at = new_tab.focused().expect("the pane").at.clone();
        let new_session = session_of(&new_at);
        assert_ne!(new_session, UNBOUND);
        assert_ne!(new_session, old);
        assert_eq!(new_at.canonical(), bound.canonical());
        assert_eq!(new_tab.ssh_sessions.len(), 1);
        let entry = new_tab.ssh_sessions.get(&new_session).expect("the entry");
        assert_eq!(entry.destination, "box");
        assert_eq!(entry.state, SshState::Connecting);
        let old_tab = &state.tabs[0];
        assert_eq!(old_tab.ssh_sessions.len(), 1);
        assert_eq!(
            old_tab.ssh_sessions.get(&old).expect("the entry").state,
            SshState::Ready
        );
    }

    #[test]
    fn ssh_session_duplicate_of_a_local_location_keeps_an_empty_map() {
        let mut state = state_at("/tmp");
        let index = tabs::duplicate(&mut state, TabId(2)).expect("a new tab");
        let tab = &state.tabs[index];
        assert!(tab.ssh_sessions.is_empty());
        assert_eq!(
            tab.focused().expect("the pane").at,
            Location::new_local("/tmp")
        );
    }

    #[test]
    fn ssh_session_canonical_rebind_uses_the_active_tab() {
        let mut state = state_at("/tmp");
        let source = bind(&mut state, &ssh_at("box", UNBOUND, "/home/a"));
        let source_session = session_of(&source);
        let second = Tab::new(
            TabId(2),
            Pane::new(PaneId(2), Listing::empty(Location::new_local("/var"), 0)),
        );
        state.tabs.push(second);
        state.active = 1;
        let rebound = rebind(&mut state, &source);
        let rebound_session = session_of(&rebound);
        assert_ne!(rebound_session, UNBOUND);
        assert_ne!(rebound_session, source_session);
        assert_eq!(rebound.canonical(), source.canonical());
        assert_eq!(state.tabs[0].ssh_sessions.len(), 1);
        assert_eq!(state.tabs[1].ssh_sessions.len(), 1);
        assert_eq!(
            state.tabs[1]
                .ssh_sessions
                .get(&rebound_session)
                .expect("the entry")
                .destination,
            "box"
        );
        let again = rebind(&mut state, &rebound);
        assert_eq!(session_of(&again), rebound_session);
        assert_eq!(state.tabs[1].ssh_sessions.len(), 1);
        let local = Location::new_local("/tmp");
        assert_eq!(rebind(&mut state, &local), local);
    }
}
