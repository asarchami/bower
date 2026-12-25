//! The overlay preview (R-97, R-100, R-101, D-80, D-103).
//!
//! `preview:open` reads the cursor entry. A directory enters the directory, as
//! `pane:enter` does. An archive file enters the archive at its root. A file
//! stores one waiting request for the preview program, and the app starts the
//! child and keeps the handle (D-81).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use bower_fs::Storage;
use bower_shared::{BowerError, ErrorKind, Kind, Location, Result, Scheme};

use crate::command::{CmdCtx, Command, CommandId, Group, Outcome};
use crate::commands::{cursor_entry, in_archive, move_pane, root_mode_pane, user_can_read};
use crate::process::{ProcessSpec, SpawnMode};

#[derive(Clone, Debug, PartialEq, Eq)]
/// The `[preview]` values of `config.toml` (R-100, R-124).
pub struct PreviewRules {
    /// The overlay program. The default is `oxeye` (R-100).
    pub program: String,
    /// The arguments before the path. The default is `--preview`.
    pub overlay_args: Vec<String>,
    /// False rejects `preview:open` and starts no child (R-100).
    pub enabled: bool,
    /// The size cap of one archive preview (R-124).
    pub archive_max_bytes: u64,
}

impl Default for PreviewRules {
    fn default() -> Self {
        Self {
            program: "oxeye".to_string(),
            overlay_args: vec!["--preview".to_string()],
            enabled: true,
            archive_max_bytes: 268_435_456,
        }
    }
}

impl From<&bower_config::config::Preview> for PreviewRules {
    fn from(preview: &bower_config::config::Preview) -> Self {
        Self {
            program: preview.program.clone(),
            overlay_args: preview.overlay_args.clone(),
            enabled: preview.enabled,
            archive_max_bytes: preview.archive_max_bytes,
        }
    }
}

/// The waiting child of one file preview (R-100, R-101).
///
/// The program comes from `[preview] program`, the arguments are the overlay
/// arguments and then the path, and the working directory is the folder of
/// the file. The call starts no child, so a test reads the request. A missing
/// program gives the same request, and the app reports the error of the start
/// (R-101).
pub fn preview_spec(rules: &PreviewRules, at: &Location) -> ProcessSpec {
    let mut args = rules.overlay_args.clone();
    args.push(at.to_string());
    ProcessSpec {
        program: rules.program.clone(),
        args,
        cwd: at.parent().unwrap_or_else(|| at.clone()).path,
        mode: SpawnMode::Wait,
        temp_path: None,
    }
}

/// The waiting child of one archive entry preview (R-124, D-118).
///
/// The program reads the runtime temp file `temp`, and the request names that
/// file, so the app removes it when the preview exits.
pub fn preview_temp_spec(rules: &PreviewRules, temp: &Location) -> ProcessSpec {
    ProcessSpec {
        temp_path: Some(temp.path.clone()),
        ..preview_spec(rules, temp)
    }
}

/// True when the file `at` holds an archive of the supported suffixes.
pub fn is_archive(at: &Location) -> bool {
    bower_fs::format_of(&at.path).is_some()
}

/// The archive root of the container file `at` (R-121, D-90).
pub fn archive_root(at: &Location) -> Location {
    Location::from_parts(
        Scheme::Archive {
            container: at.path.clone(),
        },
        PathBuf::from("/"),
    )
}

/// The runtime root folder that holds one folder for each process (R-12, AG-3, D-5).
///
/// The call reads `$XDG_RUNTIME_DIR`. An unset or empty value falls back to
/// the system temp folder.
pub fn runtime_root_dir() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR").filter(|base| !base.is_empty()) {
        Some(base) => PathBuf::from(base).join("bower"),
        None => std::env::temp_dir().join("bower"),
    }
}

/// The runtime folder that holds the archive temps of this process (R-124, C-21, C-23, R-12).
///
/// The folder is below `runtime_root_dir()` and carries the process id.
pub fn runtime_dir() -> PathBuf {
    runtime_root_dir().join(std::process::id().to_string())
}

/// True when `path` names a file below the runtime folder (R-124, D-118).
pub fn is_runtime_temp(path: &Path) -> bool {
    path.starts_with(runtime_dir())
}

/// Write one archive entry to a runtime temp file and give its local place
/// (R-124, N-22, D-98).
///
/// The call reads the entry through the storage seam and stops at `cap`
/// bytes, because an archive header can understate the size (D-122). An entry
/// above the cap gives an error and writes no file.
pub fn extract_temp(storage: &dyn Storage, at: &Location, cap: u64) -> Result<Location> {
    let root = runtime_root_dir();
    extract_temp_in(
        storage,
        PreviewTarget {
            at,
            cap,
            root: &root,
        },
    )
}

/// The input of one archive temp extraction.
struct PreviewTarget<'a> {
    at: &'a Location,
    cap: u64,
    root: &'a Path,
}

/// Write one archive entry below `target.root` and give its local place.
///
/// The call makes sure `root` exists before the process folder below it,
/// because `Local::create_dir` is not recursive.
fn extract_temp_in(storage: &dyn Storage, target: PreviewTarget<'_>) -> Result<Location> {
    let PreviewTarget { at, cap, root } = target;
    let bytes = storage.read_prefix(at, cap.saturating_add(1))?;
    if bytes.len() as u64 > cap {
        return Err(BowerError::at(
            ErrorKind::NotSupported,
            format!("the entry is above the {cap} byte preview cap"),
            at.clone(),
        ));
    }
    let root_folder = Location::new_local(root);
    if storage.stat(&root_folder).is_err() {
        storage.create_dir(&root_folder)?;
    }
    let folder = root.join(std::process::id().to_string());
    let folder_at = Location::new_local(&folder);
    if storage.stat(&folder_at).is_err() {
        storage.create_dir(&folder_at)?;
    }
    let temp = temp_path(at, &folder);
    storage.write(&temp, &bytes)?;
    Ok(temp)
}

/// The runtime temp place of one archive entry (R-124, C-21).
///
/// The name holds the process id and a counter, so two entries of one name
/// never share a file. The entry name keeps safe characters only, so the
/// opener template reads the path without a quote.
fn temp_path(at: &Location, folder: &Path) -> Location {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let counter = NEXT.fetch_add(1, Ordering::Relaxed);
    let name: String = at
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .map(|letter| {
            if letter.is_ascii_alphanumeric() || "._-".contains(letter) {
                letter
            } else {
                '_'
            }
        })
        .collect();
    let name = if name.is_empty() {
        "entry".to_string()
    } else {
        name
    };
    let file = format!("{}-{counter}-{name}", std::process::id());
    Location::new_local(folder.join(file))
}

#[derive(Clone, Copy, Debug, Default)]
/// Open the preview of the cursor entry (R-97, D-80).
///
/// `l` and `Right` call the command, and `pane:enter` keeps `Enter` (D-80).
pub struct PreviewOpen;

impl Command for PreviewOpen {
    fn id(&self) -> CommandId {
        CommandId("preview:open")
    }

    fn title(&self) -> &'static str {
        "Preview"
    }

    fn group(&self) -> Group {
        Group::View
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &["l", "Right"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some((at, kind)) = cursor_entry(cx.state) else {
            return Outcome::rejected("the pane holds no entry at the cursor");
        };
        let inside = in_archive(cx.state);
        // Root mode stays local, and it makes no temp copy of an archive
        // entry (R-139, D-119).
        if root_mode_pane(cx.state) && (inside || is_archive(&at)) {
            return Outcome::rejected("root mode refuses an archive preview");
        }
        if matches!(kind, Kind::Dir | Kind::Symlink) {
            return move_pane(cx, at);
        }
        // An archive file enters the archive root and starts no preview
        // (R-97, D-103). A pane inside an archive previews one entry through
        // a runtime temp file (R-124).
        if !inside && is_archive(&at) {
            return enter_archive(cx, &at);
        }
        if !cx.preview.enabled {
            return Outcome::rejected("the preview is disabled");
        }
        // The command refuses a root-only entry before a child starts or a
        // temp copy exists (R-139, D-119).
        if root_mode_pane(cx.state) && !user_can_read(cx.storage.as_ref(), &at) {
            return Outcome::rejected(
                "root mode refuses a preview of an entry that the user cannot read",
            );
        }
        if inside {
            return preview_archive_entry(cx, &at);
        }
        cx.state.open_request = Some(preview_spec(cx.preview, &at));
        Outcome::Handled
    }
}

/// Enter the archive file `at` at its root (R-121, R-97, D-103).
fn enter_archive(cx: &mut CmdCtx, at: &Location) -> Outcome {
    move_pane(cx, archive_root(at))
}

/// Preview one entry inside an archive (R-124, N-22).
///
/// The call writes the entry to a runtime temp file and starts the preview on
/// that file. The request names the temp, so the app removes it when the
/// preview exits (D-118).
fn preview_archive_entry(cx: &mut CmdCtx, at: &Location) -> Outcome {
    let temp = match extract_temp(cx.storage.as_ref(), at, cx.preview.archive_max_bytes) {
        Ok(temp) => temp,
        Err(error) => return Outcome::rejected(error.to_string()),
    };
    cx.state.open_request = Some(preview_temp_spec(cx.preview, &temp));
    Outcome::Handled
}

#[derive(Clone, Copy, Debug, Default)]
/// Enter the cursor archive at its root (R-121, NG-15, D-103).
///
/// The pane lists the directories and files inside. A nested archive stays a
/// file, because one archive level opens (NG-15).
///
/// The default chord `,b` lives in `keymap.toml` and in design section 9.1.
pub struct ArchiveBrowse;

impl Command for ArchiveBrowse {
    fn id(&self) -> CommandId {
        CommandId("archive:browse")
    }

    fn title(&self) -> &'static str {
        "Browse the archive"
    }

    fn group(&self) -> Group {
        Group::File
    }

    fn default_keys(&self) -> &'static [&'static str] {
        &[",b"]
    }

    fn run(&self, cx: &mut CmdCtx) -> Outcome {
        let Some((at, kind)) = cursor_entry(cx.state) else {
            return Outcome::rejected("the pane holds no entry at the cursor");
        };
        if kind != Kind::File || !is_archive(&at) {
            return Outcome::rejected("the entry is no archive");
        }
        if in_archive(cx.state) {
            return Outcome::rejected("a nested archive opens from a local folder");
        }
        enter_archive(cx, &at)
    }
}

/// The archive command that wave 5 ships (R-121).
pub fn archive_commands() -> Vec<Box<dyn Command>> {
    vec![Box::new(ArchiveBrowse)]
}

/// Shared test support for the preview and archive tests (R-147).
#[doc(hidden)]
pub mod test_support {
    use std::path::Path;
    use std::sync::Arc;

    use bower_fs::Storage;
    use bower_shared::{Location, PaneId, TabId};

    use super::{PreviewRules, ProcessSpec};
    use crate::command::Command;
    use crate::notifier::Notifier;
    use crate::state::AppState;
    use crate::task::TaskEngine;
    use crate::{CmdCtx, Outcome, Pane, Tab};

    /// The layout of one test archive.
    pub enum ArchiveLayout {
        /// One `sub` folder holds `inner.txt`, `big.bin`, and `nested.zip`.
        Folder,
        /// The root holds `big.bin` and `note.txt`.
        Flat,
    }

    /// Write `one.zip` with the sources of `layout` in `dir` and give it.
    pub fn archive_fixture(
        dir: &Path,
        storage: &Arc<dyn Storage>,
        layout: ArchiveLayout,
    ) -> Location {
        match layout {
            ArchiveLayout::Folder => folder_archive(dir, storage),
            ArchiveLayout::Flat => flat_archive(dir, storage),
        }
    }

    /// Write one plain file and the folder archive of a preview test.
    fn folder_archive(dir: &Path, storage: &Arc<dyn Storage>) -> Location {
        storage
            .write(&Location::new_local(dir.join("a.txt")), b"text")
            .expect("write the plain file");
        let sub = Location::new_local(dir.join("sub"));
        storage.create_dir(&sub).expect("the test folder");
        storage
            .write(&sub.join("inner.txt"), b"the inner file")
            .expect("write the inner file");
        storage
            .write(&sub.join("big.bin"), &[7u8; 64])
            .expect("write the large file");
        storage
            .write(&sub.join("nested.zip"), b"")
            .expect("write the nested archive");
        let archive = Location::new_local(dir.join("one.zip"));
        bower_fs::compress(&archive, &[sub]).expect("the test archive");
        archive
    }

    /// Write two plain files and the flat archive of an archive test.
    fn flat_archive(dir: &Path, storage: &Arc<dyn Storage>) -> Location {
        let note = Location::new_local(dir.join("note.txt"));
        let big = Location::new_local(dir.join("big.bin"));
        storage.write(&note, b"hello").expect("write the note file");
        storage.write(&big, &[7u8; 64]).expect("write the big file");
        let archive = Location::new_local(dir.join("one.zip"));
        bower_fs::compress(&archive, &[note, big]).expect("make the test archive");
        archive
    }

    /// One state with one pane at `at` and the real rows of that place.
    fn place_state(at: &Location, storage: &Arc<dyn Storage>) -> AppState {
        let listing = storage.read_dir(at).expect("the test read");
        AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)))
    }

    /// One preview command run over the state, storage, and tasks (R-148).
    pub struct PreviewRun {
        /// The app state of the test.
        pub state: AppState,
        /// The storage backend of the test.
        pub storage: Arc<dyn Storage>,
        /// The task engine of the test.
        pub tasks: TaskEngine,
        /// The preview rules of the test.
        pub rules: PreviewRules,
    }

    impl PreviewRun {
        /// Build one run for the pane at `at`.
        pub fn at(at: &Location, storage: Arc<dyn Storage>) -> Self {
            let state = place_state(at, &storage);
            Self::with_state(state, storage)
        }

        /// Build one run over `state` and `storage`.
        pub fn with_state(state: AppState, storage: Arc<dyn Storage>) -> Self {
            let tasks = TaskEngine::new(1, Arc::clone(&storage));
            Self {
                state,
                storage,
                tasks,
                rules: PreviewRules::default(),
            }
        }

        /// Use `rules` for the next run.
        pub fn with_rules(mut self, rules: &PreviewRules) -> Self {
            self.rules = rules.clone();
            self
        }

        /// Put the cursor of the focused pane on `name`.
        pub fn cursor_on(&mut self, name: &str) {
            let pane = self
                .state
                .active_tab_mut()
                .and_then(Tab::focused_mut)
                .expect("the pane");
            pane.cursor = pane
                .listing
                .entries
                .iter()
                .position(|entry| entry.name_lossy().as_ref() == name)
                .unwrap_or_else(|| panic!("the pane holds no row {name}"));
        }

        /// The name of the row under the cursor of the focused pane.
        pub fn cursor_name(&self) -> Option<String> {
            let pane = self.state.active_tab().and_then(Tab::focused)?;
            Some(pane.current()?.name_lossy().to_string())
        }

        /// The focused pane of the active tab.
        pub fn pane(&self) -> &Pane {
            self.state
                .active_tab()
                .and_then(Tab::focused)
                .expect("the pane")
        }

        /// The names of the rows in the focused pane.
        pub fn names(&self) -> Vec<String> {
            self.pane()
                .listing
                .entries
                .iter()
                .map(|entry| entry.name_lossy().into_owned())
                .collect()
        }

        /// The open request of the last command, if any.
        pub fn request(&self) -> Option<&ProcessSpec> {
            self.state.open_request.as_ref()
        }

        /// Run `command` and give the outcome.
        pub fn run(&mut self, command: &dyn Command) -> Outcome {
            let target = self.state.focus;
            let notify = Notifier::new();
            let io = crate::io::InlineSubmit::new();
            let mut cx = CmdCtx {
                state: &mut self.state,
                storage: &self.storage,
                tasks: &self.tasks,
                preview: &self.rules,
                notify: &notify,
                target,
                shell_template: "",
                terminal_template: "",
                opener_rules: &[],
                favorite_prompt_dir: false,
                favorite_prompt_file: false,
                answer: None,
                io: &io,
            };
            command.run(&mut cx)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;
    use std::sync::Arc;

    use bower_fs::{BoxReader, Local, Mount, Progress, Router, Storage, WatchSink, WatcherHandle};
    use bower_shared::{CancelToken, Entry, Listing, Location, PaneId, TabId};

    use super::test_support::{ArchiveLayout, PreviewRun, archive_fixture};
    use super::*;
    use crate::plan::PlanKind;
    use crate::state::AppState;
    use crate::{Answer, Notifier, Pane, Tab, commands};

    /// Run one command over a preview run and give the outcome.
    fn run_with_preview(app: &mut PreviewRun, command: &dyn Command) -> Outcome {
        app.run(command)
    }

    /// Run `command` and assert that it handles the request.
    fn assert_handled(app: &mut PreviewRun, command: &dyn Command) {
        assert_eq!(run_with_preview(app, command), Outcome::Handled);
    }

    /// One state with one pane at `at` and one file row for each name.
    fn local_pane(dir: &std::path::Path, names: &[&str]) -> PreviewRun {
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        for name in names {
            storage
                .write(&Location::new_local(dir.join(name)), b"")
                .expect("write the test row");
        }
        PreviewRun::at(&Location::new_local(dir), storage)
    }

    /// One preview run at `dir` with a `sub` folder that holds `inner.txt`.
    fn sub_pane(dir: &std::path::Path) -> PreviewRun {
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let sub = Location::new_local(dir.join("sub"));
        storage.create_dir(&sub).expect("make the test directory");
        storage
            .write(&sub.join("inner.txt"), b"")
            .expect("write the inner row");
        PreviewRun::at(&Location::new_local(dir), storage)
    }

    /// One folder archive and its storage for a preview test.
    fn folder_storage(dir: &std::path::Path) -> (Arc<dyn Storage>, Location) {
        let storage: Arc<dyn Storage> = Arc::new(Router::new());
        let archive = archive_fixture(dir, &storage, ArchiveLayout::Folder);
        (storage, archive)
    }

    /// One preview run at `dir` with the folder archive beside it.
    fn folder_pane(dir: &std::path::Path) -> (PreviewRun, Location) {
        let (storage, archive) = folder_storage(dir);
        let app = PreviewRun::at(&Location::new_local(dir), storage);
        (app, archive)
    }

    /// One preview run at the root of the folder archive.
    fn archive_root_pane(dir: &std::path::Path) -> (PreviewRun, Location) {
        let (storage, archive) = folder_storage(dir);
        let app = PreviewRun::at(&archive_root(&archive), storage);
        (app, archive)
    }

    /// One preview run in the `sub` folder of the folder archive.
    fn archive_sub_pane(dir: &std::path::Path) -> (PreviewRun, Location) {
        let (storage, archive) = folder_storage(dir);
        let app = PreviewRun::at(&archive_root(&archive).join("sub"), storage);
        (app, archive)
    }

    /// Set the root flag of the focused pane.
    fn mark_root(state: &mut AppState) {
        let tab = state.active_tab_mut().expect("the active tab");
        tab.focused_mut().expect("the focused pane").root = true;
    }

    #[test]
    fn a_file_gives_one_waiting_request_for_the_preview_program() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let at = Location::new_local(dir.path().join("a.txt"));
        let mut app = local_pane(dir.path(), &["a.txt"]);
        assert_handled(&mut app, &PreviewOpen);
        let request = app.request().expect("the preview request");
        assert_eq!(request.program, "oxeye");
        assert_eq!(request.args, vec!["--preview".to_string(), at.to_string()]);
        assert_eq!(request.cwd, dir.path());
        assert_eq!(request.mode, SpawnMode::Wait);
    }

    #[test]
    fn the_config_names_another_program_and_arguments() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let at = Location::new_local(dir.path().join("a.png"));
        let rules = PreviewRules {
            program: "my-preview".to_string(),
            overlay_args: vec!["-p".to_string(), "--one".to_string()],
            ..PreviewRules::default()
        };
        let mut app = local_pane(dir.path(), &["a.png"]).with_rules(&rules);
        assert_handled(&mut app, &PreviewOpen);
        let request = app.request().expect("the preview request");
        assert_eq!(request.program, "my-preview");
        assert_eq!(
            request.args,
            vec!["-p".to_string(), "--one".to_string(), at.to_string()]
        );
    }

    #[test]
    fn a_directory_enters_and_starts_no_preview() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let sub = dir.path().join("sub");
        let mut app = sub_pane(dir.path());
        assert_handled(&mut app, &PreviewOpen);
        assert_eq!(app.pane().at, Location::new_local(&sub));
        assert!(app.request().is_none());
    }

    #[test]
    fn a_disabled_preview_is_rejected_and_starts_nothing() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let rules = PreviewRules {
            enabled: false,
            ..PreviewRules::default()
        };
        let mut app = local_pane(dir.path(), &["a.txt"]).with_rules(&rules);
        assert_eq!(
            run_with_preview(&mut app, &PreviewOpen),
            Outcome::rejected("the preview is disabled")
        );
        assert!(app.request().is_none());
    }

    #[test]
    fn a_missing_program_keeps_the_request_and_names_the_program() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let rules = PreviewRules {
            program: "bower-no-such-program".to_string(),
            ..PreviewRules::default()
        };
        let mut app = local_pane(dir.path(), &["a.txt"]).with_rules(&rules);
        assert_handled(&mut app, &PreviewOpen);
        let request = app.request().expect("the preview request");
        assert_eq!(request.program, "bower-no-such-program");
        assert_eq!(request.mode, SpawnMode::Wait);
    }

    #[test]
    fn an_archive_file_holds_the_format_of_its_suffix() {
        assert!(is_archive(&Location::new_local("/tmp/one.zip")));
        assert!(is_archive(&Location::new_local("/tmp/one.tar.gz")));
        assert!(!is_archive(&Location::new_local("/tmp/one.txt")));
    }

    #[test]
    fn enter_on_an_archive_submits_one_extract_plan() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let mut app = local_pane(dir.path(), &["one.zip"]);
        assert_handled(&mut app, &commands::PaneEnter);
        let views = app.tasks.snapshot();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].kind, PlanKind::Extract);
        assert!(app.request().is_none());
    }

    #[test]
    fn the_extract_folder_sits_beside_the_archive() {
        let at = Location::new_local("/tmp/one.zip");
        assert_eq!(
            commands::extract_target(&at),
            Location::new_local("/tmp/one")
        );
        let at = Location::new_local("/tmp/two.tar.gz");
        assert_eq!(
            commands::extract_target(&at),
            Location::new_local("/tmp/two")
        );
        let at = Location::new_local("/tmp/three.tar");
        assert_eq!(
            commands::extract_target(&at),
            Location::new_local("/tmp/three")
        );
    }

    #[test]
    fn enter_on_a_text_file_keeps_the_opener_rule() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let mut app = local_pane(dir.path(), &["a.txt"]);
        assert_handled(&mut app, &commands::PaneEnter);
        let request = app.request().expect("the open request");
        assert_eq!(request.program, "sh");
        assert_eq!(request.mode, SpawnMode::Detached);
    }

    #[test]
    fn the_catalog_holds_one_preview_row_and_no_toggle_row() {
        let rows = crate::rows();
        let row = rows
            .iter()
            .find(|row| row.id == "preview:open")
            .expect("the table holds the preview row");
        assert_eq!(row.chords, &["l", "Right"]);
        assert_eq!(row.section, "mgr");
        assert!(row.requirement.contains("R-97"));
        assert!(
            !rows.iter().any(|row| row.id == "preview:toggle"),
            "the table holds no preview:toggle row"
        );
    }

    #[test]
    fn the_manager_section_routes_l_and_enter_to_the_two_commands() {
        let keymap = bower_config::Keymap::default();
        let bindings = crate::build_keymap(&keymap, &crate::full_registry(), "\\")
            .expect("the default keymap builds");
        let sequence = crate::parse_sequence("l").expect("the chord parses");
        assert_eq!(
            bindings.lookup(crate::Section::Mgr, &sequence),
            Some(CommandId("preview:open"))
        );
        let sequence = crate::parse_sequence("Enter").expect("the chord parses");
        assert_eq!(
            bindings.lookup(crate::Section::Mgr, &sequence),
            Some(CommandId("pane:enter"))
        );
    }

    #[test]
    fn pane_enter_holds_the_enter_chord_only() {
        let row = crate::rows()
            .iter()
            .find(|row| row.id == "pane:enter")
            .expect("the table holds the enter row");
        assert_eq!(row.chords, &["Enter"]);
        assert_eq!(commands::PaneEnter.default_keys(), &["Enter"]);
    }

    /// Check the runtime temp bytes of `temp` and remove the temp file.
    fn take_temp_bytes(app: &PreviewRun, temp: &std::path::Path) {
        let at = Location::new_local(temp);
        assert_eq!(
            app.storage.read_prefix(&at, 64).expect("the temp bytes"),
            b"the inner file"
        );
        app.storage.remove(&at).expect("remove the temp");
    }

    /// The names in the runtime temp folder, or none.
    fn runtime_names(storage: &Arc<dyn Storage>) -> Vec<String> {
        let folder = Location::new_local(runtime_dir());
        match storage.read_dir(&folder) {
            Ok(listing) => listing
                .entries
                .iter()
                .map(|entry| entry.name_lossy().to_string())
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    /// The shipped commands that R-122 and R-138 reject inside an archive.
    ///
    /// A command of a later wave joins here with its override: file:rename,
    /// file:chmod, file:chown, file:touch, file:compress, file:extract,
    /// file:copy-uri, file:execute, and find:recursive.
    fn archive_write_commands() -> Vec<Box<dyn Command>> {
        vec![
            Box::new(commands::FilePaste),
            Box::new(commands::FileCreateDir),
            Box::new(commands::FileCreateFile),
            Box::new(commands::FileCreateSymlink),
            Box::new(commands::FileCreateHardlink),
            Box::new(commands::FileTrash),
            Box::new(commands::FileCut),
            Box::new(commands::FileOpenWith),
        ]
    }

    #[test]
    fn archive_browse_enters_the_root_of_the_cursor_archive() {
        let dir = tempfile::tempdir().expect("the pane folder");
        let (mut app, archive) = folder_pane(dir.path());
        app.cursor_on("one.zip");
        assert_handled(&mut app, &ArchiveBrowse);
        let pane = app.pane();
        assert_eq!(pane.at, archive_root(&archive));
        assert_eq!(pane.at.path, PathBuf::from("/"));
        assert_eq!(app.names(), vec!["sub".to_string()]);
        assert!(app.request().is_none());
    }

    #[test]
    fn archive_preview_key_enters_the_root_and_starts_no_preview() {
        let dir = tempfile::tempdir().expect("the pane folder");
        let (mut app, archive) = folder_pane(dir.path());
        app.cursor_on("one.zip");
        assert_handled(&mut app, &PreviewOpen);
        assert_eq!(app.pane().at, archive_root(&archive));
        assert!(app.request().is_none());
    }

    #[test]
    fn archive_browse_rejects_a_file_and_a_folder() {
        let dir = tempfile::tempdir().expect("the pane folder");
        let (mut app, _archive) = folder_pane(dir.path());
        for name in ["a.txt", "sub"] {
            app.cursor_on(name);
            assert_eq!(
                run_with_preview(&mut app, &ArchiveBrowse),
                Outcome::rejected("the entry is no archive"),
                "{name}"
            );
        }
    }

    #[test]
    fn archive_browse_rejects_a_nested_archive() {
        let dir = tempfile::tempdir().expect("the pane folder");
        let (mut app, _archive) = archive_root_pane(dir.path());
        app.cursor_on("sub");
        assert_handled(&mut app, &commands::PaneEnter);
        app.cursor_on("nested.zip");
        assert_eq!(
            run_with_preview(&mut app, &ArchiveBrowse),
            Outcome::rejected("a nested archive opens from a local folder")
        );
    }

    #[test]
    fn archive_enter_moves_into_a_directory_inside() {
        let dir = tempfile::tempdir().expect("the pane folder");
        let (mut app, archive) = archive_root_pane(dir.path());
        let root = archive_root(&archive);
        assert_handled(&mut app, &commands::PaneEnter);
        assert_eq!(app.pane().at, root.join("sub"));
        assert_eq!(
            app.names(),
            vec![
                "big.bin".to_string(),
                "inner.txt".to_string(),
                "nested.zip".to_string()
            ]
        );
        assert!(app.request().is_none());
    }

    #[test]
    fn archive_parent_at_the_root_returns_to_the_container_file() {
        let dir = tempfile::tempdir().expect("the pane folder");
        let (mut app, _archive) = archive_root_pane(dir.path());
        assert_handled(&mut app, &commands::PaneParent);
        assert_eq!(app.pane().at, Location::new_local(dir.path()));
        assert_eq!(app.cursor_name(), Some("one.zip".to_string()));
    }

    #[test]
    fn archive_parent_below_the_root_moves_to_the_folder_inside() {
        let dir = tempfile::tempdir().expect("the pane folder");
        let (mut app, archive) = archive_sub_pane(dir.path());
        let root = archive_root(&archive);
        assert_handled(&mut app, &commands::PaneParent);
        assert_eq!(app.pane().at, root);
    }

    #[test]
    fn runtime_dir_ends_with_the_current_pid_under_the_runtime_root() {
        let pid = std::process::id().to_string();
        assert_eq!(
            runtime_dir(),
            runtime_root_dir().join(std::process::id().to_string())
        );
        assert_eq!(
            runtime_dir().file_name(),
            Some(std::ffi::OsStr::new(pid.as_str()))
        );
    }

    #[test]
    fn extract_temp_creates_the_runtime_root_and_pid_dirs() {
        let dir = tempfile::tempdir().expect("the test folder");
        let root = dir.path().join("bower");
        let pid_dir = root.join(std::process::id().to_string());
        assert!(
            storage_stat(&root).is_none(),
            "the runtime root exists before the call"
        );
        assert!(
            storage_stat(&pid_dir).is_none(),
            "the runtime pid folder exists before the call"
        );
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let entry = Location::new_local(dir.path().join("entry.txt"));
        storage
            .write(&entry, b"the entry")
            .expect("write the entry");
        let temp = extract_temp_in(
            storage.as_ref(),
            PreviewTarget {
                at: &entry,
                cap: 64,
                root: &root,
            },
        )
        .expect("the temp file extracts below a missing runtime root");
        assert_eq!(temp.path.parent(), Some(pid_dir.as_path()));
        assert!(
            storage_stat(&root).is_some(),
            "the call creates the runtime root"
        );
        assert_eq!(
            storage.read_prefix(&temp, 64).expect("the temp bytes"),
            b"the entry"
        );
        storage.remove(&temp).expect("remove the temp");
    }

    /// The entry metadata of `path` on the local storage, or none.
    fn storage_stat(path: &std::path::Path) -> Option<Entry> {
        let storage = Local::new();
        storage.stat(&Location::new_local(path)).ok()
    }

    #[test]
    fn archive_entry_preview_carries_the_temp_path() {
        let dir = tempfile::tempdir().expect("the pane folder");
        let (mut app, _archive) = archive_sub_pane(dir.path());
        app.cursor_on("inner.txt");
        assert_handled(&mut app, &PreviewOpen);
        let request = app.request().expect("the preview request");
        assert_eq!(request.mode, SpawnMode::Wait);
        assert_eq!(request.program, "oxeye");
        let temp = request.temp_path.clone().expect("the temp path");
        assert!(is_runtime_temp(&temp));
        assert_eq!(request.args.last(), Some(&temp.display().to_string()));
        assert_eq!(request.cwd, temp.parent().expect("the temp folder"));
        take_temp_bytes(&app, &temp);
    }

    #[test]
    fn archive_entry_open_carries_the_temp_path() {
        let dir = tempfile::tempdir().expect("the pane folder");
        let (mut app, _archive) = archive_sub_pane(dir.path());
        app.cursor_on("inner.txt");
        assert_handled(&mut app, &commands::PaneEnter);
        let request = app.request().expect("the open request");
        assert_eq!(request.program, "sh");
        assert_eq!(request.mode, SpawnMode::Detached);
        let temp = request.temp_path.clone().expect("the temp path");
        assert!(is_runtime_temp(&temp));
        assert_eq!(request.args.last(), Some(&temp.display().to_string()));
        take_temp_bytes(&app, &temp);
    }

    #[test]
    fn archive_entry_over_the_cap_is_rejected_without_a_temp() {
        let dir = tempfile::tempdir().expect("the pane folder");
        let (app, _archive) = archive_sub_pane(dir.path());
        let rules = PreviewRules {
            archive_max_bytes: 8,
            ..PreviewRules::default()
        };
        let mut app = app.with_rules(&rules);
        app.cursor_on("big.bin");
        let outcome = run_with_preview(&mut app, &PreviewOpen);
        assert!(
            matches!(&outcome, Outcome::Rejected(reason) if reason.contains("preview cap")),
            "{outcome:?}"
        );
        assert!(app.request().is_none());
        assert!(
            !runtime_names(&app.storage)
                .iter()
                .any(|name| name.ends_with("-big.bin")),
            "the call wrote a temp file"
        );
    }

    #[test]
    fn archive_local_requests_carry_no_temp_path() {
        let dir = tempfile::tempdir().expect("the pane folder");
        let mut app = local_pane(dir.path(), &["a.txt"]);
        assert_handled(&mut app, &PreviewOpen);
        assert_eq!(app.request().expect("the preview request").temp_path, None);
        assert_handled(&mut app, &commands::PaneEnter);
        assert_eq!(app.request().expect("the open request").temp_path, None);
    }

    #[test]
    fn archive_write_commands_are_hidden_and_rejected() {
        let dir = tempfile::tempdir().expect("the pane folder");
        let (storage, archive) = folder_storage(dir.path());
        let root = archive_root(&archive);
        for command in archive_write_commands() {
            let id = command.id();
            assert!(!command.archive_ok(), "{id} keeps the archive");
            assert!(
                !command.available(&crate::command::PaletteContext::archive()),
                "{id} keeps a palette row"
            );
            let mut app = PreviewRun::at(&root, Arc::clone(&storage));
            assert_eq!(
                run_with_preview(&mut app, command.as_ref()),
                Outcome::rejected("not supported inside an archive"),
                "{id}"
            );
        }
    }

    #[test]
    fn archive_a_local_pane_keeps_the_write_commands() {
        let dir = tempfile::tempdir().expect("the pane folder");
        let (storage, _archive) = folder_storage(dir.path());
        let local = Location::new_local(dir.path());
        for command in archive_write_commands() {
            let id = command.id();
            assert!(
                command.available(&crate::command::PaletteContext::local()),
                "{id} hides a local row"
            );
            let mut app = PreviewRun::at(&local, Arc::clone(&storage));
            let outcome = run_with_preview(&mut app, command.as_ref());
            assert!(
                !matches!(&outcome, Outcome::Rejected(reason) if reason.contains("archive")),
                "{id} rejected a local pane: {outcome:?}"
            );
        }
    }

    #[test]
    fn archive_the_shell_starts_in_the_container_folder() {
        let dir = tempfile::tempdir().expect("the pane folder");
        let (mut app, _archive) = archive_root_pane(dir.path());
        let answer = Answer::new("Shell command", "ls");
        let notify = Notifier::new();
        let target = app.state.focus;
        let io = crate::io::InlineSubmit::new();
        let mut cx = CmdCtx {
            state: &mut app.state,
            storage: &app.storage,
            tasks: &app.tasks,
            notify: &notify,
            target,
            shell_template: "ls",
            terminal_template: "",
            opener_rules: &[],
            preview: &app.rules,
            favorite_prompt_dir: false,
            favorite_prompt_file: false,
            answer: Some(&answer),
            io: &io,
        };
        assert_eq!(commands::AppShell.run(&mut cx), Outcome::Handled);
        let request = cx.state.open_request.as_ref().expect("the shell request");
        assert_eq!(request.cwd, dir.path());
        assert_eq!(request.temp_path, None);
    }

    #[test]
    fn archive_the_catalog_holds_the_archive_browse_row() {
        let row = crate::rows()
            .iter()
            .find(|row| row.id == "archive:browse")
            .expect("the table holds the archive row");
        assert_eq!(row.chords, &[",b"]);
        assert_eq!(row.section, "mgr");
        assert!(row.requirement.contains("R-121"));
        assert_eq!(ArchiveBrowse.default_keys(), &[",b"]);
    }

    #[test]
    fn archive_the_manager_section_binds_the_archive_key() {
        let keymap = bower_config::Keymap::default();
        let bindings = crate::build_keymap(&keymap, &crate::full_registry(), "\\")
            .expect("the default keymap builds");
        let sequence = crate::parse_sequence(",b").expect("the chord parses");
        assert_eq!(
            bindings.lookup(crate::Section::Mgr, &sequence),
            Some(CommandId("archive:browse"))
        );
    }

    /// One backend that denies every read to the user (R-139).
    struct DeniedStorage;

    impl Storage for DeniedStorage {
        fn read_dir(&self, at: &Location) -> Result<Listing> {
            Err(BowerError::at(ErrorKind::Denied, "denied", at.clone()))
        }

        fn stat(&self, at: &Location) -> Result<Entry> {
            Err(BowerError::at(ErrorKind::Denied, "denied", at.clone()))
        }

        fn read_prefix(&self, at: &Location, _max: u64) -> Result<Vec<u8>> {
            Err(BowerError::at(ErrorKind::Denied, "denied", at.clone()))
        }

        fn read(&self, at: &Location, _range: Range<u64>) -> Result<BoxReader> {
            Err(BowerError::at(ErrorKind::Denied, "denied", at.clone()))
        }

        fn write(&self, at: &Location, _data: &[u8]) -> Result<()> {
            Err(BowerError::at(ErrorKind::NotSupported, "test", at.clone()))
        }

        fn create_dir(&self, at: &Location) -> Result<()> {
            Err(BowerError::at(ErrorKind::NotSupported, "test", at.clone()))
        }

        fn create_file(&self, at: &Location) -> Result<()> {
            Err(BowerError::at(ErrorKind::NotSupported, "test", at.clone()))
        }

        fn remove(&self, at: &Location) -> Result<()> {
            Err(BowerError::at(ErrorKind::NotSupported, "test", at.clone()))
        }

        fn trash(&self, at: &Location) -> Result<()> {
            Err(BowerError::at(ErrorKind::NotSupported, "test", at.clone()))
        }

        fn rename(&self, from: &Location, _to: &Location) -> Result<()> {
            Err(BowerError::at(
                ErrorKind::NotSupported,
                "test",
                from.clone(),
            ))
        }

        fn copy(
            &self,
            from: &Location,
            _to: &Location,
            _watch: Progress,
            _cancel: &CancelToken,
        ) -> Result<()> {
            Err(BowerError::at(
                ErrorKind::NotSupported,
                "test",
                from.clone(),
            ))
        }

        fn symlink(&self, _target: &Location, at: &Location) -> Result<()> {
            Err(BowerError::at(ErrorKind::NotSupported, "test", at.clone()))
        }

        fn hard_link(&self, from: &Location, _to: &Location) -> Result<()> {
            Err(BowerError::at(
                ErrorKind::NotSupported,
                "test",
                from.clone(),
            ))
        }

        fn free_space(&self, at: &Location) -> Result<Option<u64>> {
            Err(BowerError::at(ErrorKind::NotSupported, "test", at.clone()))
        }

        fn mounts(&self) -> Result<Vec<Mount>> {
            Err(BowerError::new(ErrorKind::NotSupported, "test"))
        }

        fn watch(&self, at: &Location, _sink: WatchSink) -> Result<WatcherHandle> {
            Err(BowerError::at(ErrorKind::NotSupported, "test", at.clone()))
        }
    }

    /// One root-mode pane with the rows `names` at `at`.
    fn root_state(at: &std::path::Path, names: &[&str]) -> AppState {
        let listing = Listing {
            at: Location::new_local(at),
            entries: Arc::from(
                names
                    .iter()
                    .map(|name| Entry::file(*name))
                    .collect::<Vec<_>>(),
            ),
            generation: 1,
            readable: true,
            truncated: false,
        };
        let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
        mark_root(&mut state);
        state
    }

    #[test]
    fn root_mode_preview_refuses_a_root_only_entry() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let storage: Arc<dyn Storage> = Arc::new(DeniedStorage);
        let state = root_state(dir.path(), &["secret.txt"]);
        let mut app = PreviewRun::with_state(state, storage);
        let outcome = run_with_preview(&mut app, &PreviewOpen);
        assert!(matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("root mode")));
        assert!(app.request().is_none(), "no child starts");
    }

    #[test]
    fn root_mode_preview_allows_a_user_readable_entry() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let at = Location::new_local(dir.path().join("a.txt"));
        storage.write(&at, b"hello").expect("write the test row");
        let state = root_state(dir.path(), &["a.txt"]);
        let mut app = PreviewRun::with_state(state, storage);
        assert_handled(&mut app, &PreviewOpen);
        assert!(app.request().is_some());
    }

    #[test]
    fn root_mode_preview_refuses_an_archive_entry() {
        let dir = tempfile::tempdir().expect("the pane directory");
        let (mut app, _archive) = archive_root_pane(dir.path());
        mark_root(&mut app.state);
        let outcome = run_with_preview(&mut app, &PreviewOpen);
        assert!(matches!(outcome, Outcome::Rejected(ref reason) if reason.contains("root mode")));
        assert!(app.request().is_none());
    }
}
