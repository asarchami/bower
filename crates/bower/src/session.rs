//! The session file at `$XDG_STATE_HOME/bower/session.toml` (R-44, D-26,
//! design section 6).
//!
//! The file holds one record per tab. A tab record holds the title, the active
//! flag, the focused directory, the split, and one record per pane. The loader
//! falls back to the home directory when a directory no longer exists.

use std::io;
use std::path::{Path, PathBuf};

use bower_core::layout::{PaneDefaults, RATIO};
use bower_core::{AppState, Axis, FocusId, Node, Pane, Tab};
use bower_shared::{Listing, Location, PaneId, Scheme, TabId};
use serde::{Deserialize, Serialize};

/// The direction of a stored split.
///
/// `bower-core` holds no serde derive, so the session file names the axis
/// itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionAxis {
    /// The split divides the tab into left and right panes.
    #[default]
    Horizontal,
    /// The split divides the tab into top and bottom panes.
    Vertical,
}

/// The whole session file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Session {
    /// The tab records.
    pub tabs: Vec<SessionTab>,
}

/// One tab record.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SessionTab {
    /// The title of the tab.
    pub title: String,
    /// True for the tab that the window shows.
    pub active: bool,
    /// The directory of the focused pane.
    pub root: String,
    /// The axis of the split. A tab with one pane keeps the default.
    pub axis: SessionAxis,
    /// The share of the first pane. A tab with one pane keeps the default.
    pub ratio: f32,
    /// The pane records.
    pub panes: Vec<SessionPane>,
}

impl Default for SessionTab {
    fn default() -> Self {
        Self {
            title: String::new(),
            active: false,
            root: String::new(),
            axis: SessionAxis::Horizontal,
            ratio: 0.5,
            panes: Vec::new(),
        }
    }
}

/// One pane record: the directory and the cursor.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SessionPane {
    /// The directory path.
    pub path: String,
    /// The cursor index.
    pub cursor: usize,
}

/// The session file path: `<state_home>/bower/session.toml` (D-26).
///
/// A `None` value reads `$XDG_STATE_HOME`. A missing value falls back to
/// `$HOME/.local/state`.
pub fn session_path(state_home: Option<PathBuf>) -> PathBuf {
    bower_shared::paths::state_home(state_home)
        .join("bower")
        .join("session.toml")
}

/// The fields needed to build one tab from one stored record.
struct RestoreTab<'a, F> {
    stored: &'a SessionTab,
    id: TabId,
    next_pane: &'a mut u64,
    exists: &'a F,
    home: &'a Location,
    defaults: PaneDefaults,
}

/// Take the session of the app (R-44, R-5, D-3).
///
/// A remote pane stores the local home path, so the file holds no destination
/// or session id. A restart starts at local home.
pub fn from_state(state: &AppState, home: &Location) -> Session {
    let tabs = state
        .tabs
        .iter()
        .enumerate()
        .map(|(index, tab)| SessionTab {
            title: tab.title.clone(),
            active: index == state.active,
            root: tab
                .focused()
                .map(|pane| stored_path(&pane.at, home))
                .unwrap_or_default(),
            axis: stored_axis(tab),
            ratio: stored_ratio(tab),
            panes: tab
                .panes
                .values()
                .map(|pane| SessionPane {
                    path: stored_path(&pane.at, home),
                    cursor: pane.cursor,
                })
                .collect(),
        })
        .collect();
    Session { tabs }
}

/// The stored path of one pane. A remote pane stores the local home (R-5,
/// D-3).
fn stored_path(at: &Location, home: &Location) -> String {
    match at.scheme {
        Scheme::Ssh { .. } => home.to_string(),
        Scheme::Local | Scheme::Archive { .. } => at.to_string(),
    }
}

/// The axis of the split of one tab. A tab with one pane gives the default.
fn stored_axis(tab: &Tab) -> SessionAxis {
    match &tab.root {
        Node::Split { axis, .. } => match axis {
            Axis::Horizontal => SessionAxis::Horizontal,
            Axis::Vertical => SessionAxis::Vertical,
        },
        Node::Leaf(_) => SessionAxis::Horizontal,
    }
}

/// The ratio of the split of one tab. A tab with one pane gives the default.
fn stored_ratio(tab: &Tab) -> f32 {
    match &tab.root {
        Node::Split { ratio, .. } => *ratio,
        Node::Leaf(_) => 0.5,
    }
}

/// Build the app state of one session (R-44).
///
/// A pane whose directory no longer exists falls back to `home` (design
/// section 6). A session with no tab gives one tab at `home`.
pub fn to_state(session: &Session, exists: impl Fn(&Path) -> bool, home: &Location) -> AppState {
    to_state_with_defaults(session, exists, home, PaneDefaults::default())
}

/// Build the app state of one session with the configured pane defaults
/// (R-44, R-6).
pub fn to_state_with_defaults(
    session: &Session,
    exists: impl Fn(&Path) -> bool,
    home: &Location,
    defaults: PaneDefaults,
) -> AppState {
    if session.tabs.is_empty() {
        return AppState::new(one_pane_tab(TabId(1), home.clone(), 0, defaults));
    }
    let active = session.tabs.iter().position(|tab| tab.active).unwrap_or(0);
    let mut tabs = Vec::with_capacity(session.tabs.len());
    let mut next_pane = 1;
    for (index, stored) in session.tabs.iter().enumerate() {
        let id = TabId(index as u64 + 1);
        tabs.push(restore_tab(RestoreTab {
            stored,
            id,
            next_pane: &mut next_pane,
            exists: &exists,
            home,
            defaults: defaults.clone(),
        }));
    }
    let mut state = AppState::new(tabs.remove(0));
    state.tabs.extend(tabs);
    state.active = active.min(state.tabs.len() - 1);
    if let Some(focus) = state.active_tab().map(|tab| tab.focus) {
        state.focus = FocusId::Pane(focus);
    }
    state
}

/// Build one tab from one record.
fn restore_tab<F: Fn(&Path) -> bool>(restore: RestoreTab<'_, F>) -> Tab {
    let RestoreTab {
        stored,
        id,
        next_pane,
        exists,
        home,
        defaults,
    } = restore;
    // `root` names the focused pane, so the pane records hold the same path.
    // Read `root` only when the tab holds no pane record.
    let at = match stored.panes.first() {
        Some(pane) => resolve(Some(pane.path.as_str()), exists, home),
        None => resolve(Some(stored.root.as_str()), exists, home),
    };
    let mut tab = one_pane_tab(id, at, *next_pane, defaults);
    *next_pane += 1;
    if !stored.title.is_empty() {
        tab.title = stored.title.clone();
    }
    if stored.panes.len() >= 2 {
        // The first release gives one split room per tab (R-15, D-9).
        let axis = match stored.axis {
            SessionAxis::Horizontal => Axis::Horizontal,
            SessionAxis::Vertical => Axis::Vertical,
        };
        let ratio = stored.ratio.clamp(*RATIO.start(), *RATIO.end());
        if tab.split(axis, ratio).is_ok() {
            *next_pane += 1;
        }
    }
    for (leaf, record) in tab.root.leaves().iter().zip(stored.panes.iter()) {
        let Some(pane) = tab.panes.get_mut(leaf) else {
            continue;
        };
        let at = resolve(Some(record.path.as_str()), exists, home);
        pane.listing = Listing::empty(at.clone(), 0);
        pane.at = at;
        pane.cursor = record.cursor;
    }
    tab
}

/// One tab with one empty pane at `at`.
fn one_pane_tab(id: TabId, at: Location, pane_id: u64, defaults: PaneDefaults) -> Tab {
    let pane = Pane::with_defaults(PaneId(pane_id), Listing::empty(at, 0), defaults);
    Tab::new(id, pane)
}

/// One directory from a record. A path that does not exist gives `home`.
///
/// A stored remote path text gives `home`, because a restart never restores
/// SSH (R-5, D-3).
fn resolve(path: Option<&str>, exists: &impl Fn(&Path) -> bool, home: &Location) -> Location {
    match path {
        Some(path) if !path.is_empty() && !path.starts_with("ssh://") => {
            let at = Location::new_local(path);
            if exists(&at.path) { at } else { home.clone() }
        }
        _ => home.clone(),
    }
}

/// Write the session of the app (R-44).
///
/// The call writes through a sibling temporary file and a rename, so a failure
/// keeps the old file (R-152, N-30). A remote pane writes the local home
/// (R-5, D-3).
pub fn save(state: &AppState, path: &Path, home: &Location) -> io::Result<()> {
    let session = from_state(state, home);
    let text = toml::to_string(&session)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    crate::atomic::write_atomic(path, &text)
}

/// Read the session file (R-44).
///
/// A missing file gives `(None, None)`. A bad file gives `(None, Some(reason))`,
/// so the caller starts one tab and logs the reason (design section 6).
pub fn load(path: &Path) -> (Option<Session>, Option<String>) {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return (None, None),
        Err(error) => {
            return (
                None,
                Some(format!("cannot read {}: {error}", path.display())),
            );
        }
    };
    match toml::from_str(&text) {
        Ok(session) => (Some(session), None),
        Err(error) => (
            None,
            Some(format!("cannot read {}: {error}", path.display())),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    use bower_core::Node;

    /// Make one directory for the test.
    fn make_dir(dir: &Path) -> PathBuf {
        fs::create_dir_all(dir).expect("the test directory");
        dir.to_path_buf()
    }

    /// Two tabs. The first holds a split at 0.6 and two cursors.
    fn sample_state(root: &Path) -> AppState {
        let left = make_dir(&root.join("left"));
        let right = make_dir(&root.join("right"));
        let other = make_dir(&root.join("other"));
        let mut first = Tab::new(
            TabId(1),
            Pane::new(PaneId(1), Listing::empty(Location::new_local(&left), 0)),
        );
        let second = first.split(Axis::Horizontal, 0.6).expect("one split");
        for (id, at, cursor) in [(PaneId(1), &left, 2), (second, &right, 1)] {
            let pane = first.panes.get_mut(&id).expect("the pane");
            pane.at = Location::new_local(at);
            pane.listing = Listing::empty(pane.at.clone(), 0);
            pane.cursor = cursor;
        }
        let mut state = AppState::new(first);
        let last = Pane::new(PaneId(3), Listing::empty(Location::new_local(&other), 0));
        state.tabs.push(Tab::new(TabId(2), last));
        state.active = 1;
        state
    }

    #[test]
    fn a_save_then_a_load_restores_the_tabs_the_split_and_the_cursors() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let state = sample_state(dir.path());
        let home = Location::new_local(dir.path());
        let path = dir.path().join("session.toml");
        save(&state, &path, &home).expect("the session write");
        let text = fs::read_to_string(&path).expect("the session text");
        assert!(text.contains("[[tabs]]"));
        assert!(text.contains("[[tabs.panes]]"));
        let (session, reason) = load(&path);
        assert!(reason.is_none(), "{reason:?}");
        let session = session.expect("the session file");
        assert_eq!(session, from_state(&state, &home));

        let restored = to_state(&session, |path| path.is_dir(), &home);
        assert_eq!(restored.tabs.len(), 2);
        assert_eq!(restored.active, 1);
        assert_eq!(restored.tabs[0].title, "left");
        assert_eq!(restored.tabs[1].title, "other");
        assert_eq!(restored.tabs[1].len(), 1);
        assert_eq!(restored.tabs[0].root.leaves().len(), 2);
        assert!((restored.tabs[0].ratio() - 0.6).abs() < 0.001);
        let cursors: Vec<usize> = restored.tabs[0]
            .root
            .leaves()
            .iter()
            .map(|id| restored.tabs[0].panes[id].cursor)
            .collect();
        assert_eq!(cursors, vec![2, 1]);
        assert_eq!(
            restored.tabs[0].focused().expect("the pane").at,
            Location::new_local(dir.path().join("left"))
        );
        assert_eq!(
            restored.tabs[1].focused().expect("the pane").at,
            Location::new_local(dir.path().join("other"))
        );
        let active_pane = restored.active_tab().expect("the active tab").focus;
        assert_eq!(restored.focus, FocusId::Pane(active_pane));
    }

    #[test]
    fn session_restore_applies_the_pane_defaults() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let at = make_dir(&dir.path().join("defaults"));
        let session = Session {
            tabs: vec![SessionTab {
                title: "defaults".to_string(),
                active: true,
                root: at.to_string_lossy().into_owned(),
                panes: vec![SessionPane {
                    path: at.to_string_lossy().into_owned(),
                    cursor: 0,
                }],
                ..SessionTab::default()
            }],
        };
        let home = Location::new_local(dir.path());
        let defaults = PaneDefaults {
            show_hidden: true,
            sort: bower_fs::SortKey::Size,
            reverse: true,
            sort_options: bower_fs::SortOptions::default(),
            view_mode: bower_config::ViewMode::Columns,
            details_columns: vec![
                bower_config::DetailsColumn::Permissions,
                bower_config::DetailsColumn::Owner,
            ],
        };
        let state = to_state_with_defaults(&session, |path| path.is_dir(), &home, defaults);
        let pane = state.tabs[0].focused().expect("the pane");
        assert!(pane.show_hidden);
        assert_eq!(pane.sort, bower_fs::SortKey::Size);
        assert!(pane.reverse);
        assert_eq!(pane.view_mode, bower_config::ViewMode::Columns);
        assert_eq!(
            pane.details_columns,
            vec![
                bower_config::DetailsColumn::Permissions,
                bower_config::DetailsColumn::Owner,
            ]
        );
    }

    #[test]
    fn a_vertical_split_comes_back_as_vertical() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let at = make_dir(&dir.path().join("only"));
        let mut tab = Tab::new(
            TabId(1),
            Pane::new(PaneId(1), Listing::empty(Location::new_local(&at), 0)),
        );
        tab.split(Axis::Vertical, 0.35).expect("one split");
        let state = AppState::new(tab);
        let home = Location::new_local(dir.path());
        let path = dir.path().join("session.toml");
        save(&state, &path, &home).expect("the session write");
        let session = load(&path).0.expect("the session file");
        assert_eq!(session.tabs[0].axis, SessionAxis::Vertical);
        let restored = to_state(&session, |path| path.is_dir(), &home);
        match &restored.tabs[0].root {
            Node::Split { axis, ratio, .. } => {
                assert_eq!(*axis, Axis::Vertical);
                assert!((ratio - 0.35).abs() < 0.001);
            }
            Node::Leaf(_) => panic!("the split is gone"),
        }
    }

    #[test]
    fn a_dead_path_falls_back_to_the_home_directory() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let session = Session {
            tabs: vec![SessionTab {
                title: "gone".to_string(),
                active: true,
                root: "/nowhere/at/all".to_string(),
                panes: vec![SessionPane {
                    path: "/nowhere/at/all".to_string(),
                    cursor: 3,
                }],
                ..SessionTab::default()
            }],
        };
        let home = Location::new_local(dir.path());
        let state = to_state(&session, |path| path.is_dir(), &home);
        assert_eq!(state.tabs.len(), 1);
        assert_eq!(state.active, 0);
        let tab = state.active_tab().expect("the tab");
        assert_eq!(tab.title, "gone");
        assert_eq!(tab.focused().expect("the pane").at, home);
    }

    #[test]
    fn a_session_without_a_tab_gives_one_tab_at_home() {
        let home = Location::new_local("/home/test");
        let state = to_state(&Session::default(), |_| false, &home);
        assert_eq!(state.tabs.len(), 1);
        assert_eq!(state.active, 0);
        assert_eq!(
            state
                .active_tab()
                .expect("the tab")
                .focused()
                .expect("the pane")
                .at,
            home
        );
    }

    #[test]
    fn a_bad_file_gives_a_reason() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("session.toml");
        fs::write(&path, "[[tabs]]\nactive = \"yes\"\n").expect("the test file");
        let (session, reason) = load(&path);
        assert!(session.is_none());
        assert!(reason.is_some_and(|text| !text.is_empty()));
    }

    #[test]
    fn a_missing_file_gives_no_session_and_no_reason() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let path = dir.path().join("absent.toml");
        assert_eq!(load(&path), (None, None));
    }

    #[test]
    fn a_session_round_trip_gives_every_pane_root_false() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let mut state = sample_state(dir.path());
        for tab in &mut state.tabs {
            for pane in tab.panes.values_mut() {
                pane.root = true;
            }
        }
        let home = Location::new_local(dir.path());
        let path = dir.path().join("session.toml");
        save(&state, &path, &home).expect("the session write");
        let text = fs::read_to_string(&path).expect("the session text");
        assert!(
            !text.contains("root = true"),
            "the file stores no root flag"
        );
        let session = load(&path).0.expect("the session file");
        let restored = to_state(&session, |path| path.is_dir(), &home);
        for tab in &restored.tabs {
            for pane in tab.panes.values() {
                assert!(!pane.root, "a restart starts every flag false");
            }
        }
    }

    #[test]
    fn a_state_home_gives_its_session_file() {
        let path = session_path(Some(PathBuf::from("/state")));
        assert_eq!(path, PathBuf::from("/state/bower/session.toml"));
    }

    #[test]
    fn a_failed_save_keeps_the_old_session_file() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().expect("a temp directory");
        let state = sample_state(dir.path());
        let parent = dir.path().join("state").join("bower");
        fs::create_dir_all(&parent).expect("the session parent");
        let path = parent.join("session.toml");
        fs::write(&path, "old session").expect("the old session");
        let mode = fs::metadata(&parent)
            .expect("the directory metadata")
            .permissions()
            .mode()
            & 0o7777;
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o555))
            .expect("the read-only parent");
        let home = Location::new_local(dir.path());
        let result = save(&state, &path, &home);
        fs::set_permissions(&parent, fs::Permissions::from_mode(mode))
            .expect("the old parent mode");
        assert!(result.is_err(), "the save must fail");
        assert_eq!(
            fs::read_to_string(&path).expect("the old session"),
            "old session"
        );
        let names: Vec<String> = fs::read_dir(&parent)
            .expect("the directory")
            .map(|entry| {
                entry
                    .expect("the entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(names, vec!["session.toml".to_string()]);
    }

    #[test]
    fn a_save_creates_the_parent_directory_of_the_session_file() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let state = sample_state(dir.path());
        let home = Location::new_local(dir.path());
        let path = dir.path().join("state").join("bower").join("session.toml");
        save(&state, &path, &home).expect("the session write");
        let (session, reason) = load(&path);
        assert!(reason.is_none(), "{reason:?}");
        assert_eq!(
            session.expect("the session file"),
            from_state(&state, &home)
        );
    }

    #[test]
    fn session_ssh_remote_pane_saves_local_home_and_no_session_id() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let local_home = make_dir(&dir.path().join("home"));
        let home = Location::new_local(&local_home);
        let remote = Location::from_parts(
            Scheme::Ssh {
                destination: "ada@box".to_string(),
                session: bower_shared::SshSession(7),
            },
            PathBuf::from("/srv/data"),
        );
        let mut first = Tab::new(
            TabId(1),
            Pane::new(PaneId(1), Listing::empty(remote.clone(), 0)),
        );
        let second = first.split(Axis::Horizontal, 0.5).expect("one split");
        for (id, path) in [(PaneId(1), "/srv/data"), (second, "/srv/other")] {
            let pane = first.panes.get_mut(&id).expect("the pane");
            pane.at = Location::from_parts(remote.scheme.clone(), PathBuf::from(path));
            pane.listing = Listing::empty(pane.at.clone(), 0);
        }
        let state = AppState::new(first);
        let path = dir.path().join("session.toml");
        save(&state, &path, &home).expect("the session write");
        let text = fs::read_to_string(&path).expect("the session text");
        assert!(!text.contains("ada@box"), "{text}");
        assert!(!text.contains("ssh://"), "{text}");
        let (session, reason) = load(&path);
        assert!(reason.is_none(), "{reason:?}");
        let session = session.expect("the session file");
        let stored = home.to_string();
        assert_eq!(session.tabs[0].root, stored);
        assert!(session.tabs[0].panes.iter().all(|pane| pane.path == stored));
        let mut restored = to_state(&session, |path| path.is_dir(), &home);
        assert!(restored.tabs.iter().all(|tab| tab.ssh_sessions.is_empty()));
        let pane = restored.tabs[0].focused_mut().expect("the pane");
        assert_eq!(pane.at, home);
        assert_eq!(pane.at.scheme, Scheme::Local);
        assert!(
            stored_path(&remote, &home) == stored,
            "a live remote path strips to local home"
        );
    }

    #[test]
    fn session_ssh_stored_remote_text_falls_back_to_local_home() {
        let dir = tempfile::tempdir().expect("a temp directory");
        let local_home = make_dir(&dir.path().join("home"));
        let home = Location::new_local(&local_home);
        let session = Session {
            tabs: vec![SessionTab {
                title: "remote".to_string(),
                active: true,
                root: "ssh://ada@box/srv/data".to_string(),
                panes: vec![SessionPane {
                    path: "ssh://ada@box/srv/data".to_string(),
                    cursor: 4,
                }],
                ..SessionTab::default()
            }],
        };
        let state = to_state(&session, |path| path.is_dir(), &home);
        assert!(state.tabs.iter().all(|tab| tab.ssh_sessions.is_empty()));
        let pane = state.tabs[0].focused().expect("the pane");
        assert_eq!(pane.at, home);
        assert_eq!(pane.at.scheme, Scheme::Local);
        assert_eq!(pane.cursor, 4);
    }
}
