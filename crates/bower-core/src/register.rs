//! The register and the system clipboard `text/uri-list` adapter (R-109 to
//! R-112, R-136).
//!
//! A command acts on the item list. The list is the sorted mark set when it
//! holds an entry. Otherwise it is the cursor entry of the focused pane
//! (R-133, A-30). The register holds that list and a cut flag (D-83).
//!
//! `file:paste` reads the register first. An empty register reads
//! `text/uri-list` from `wl-paste` (D-113, R-136). The system clipboard is
//! optional, so a missing program changes nothing (R-111). This module builds
//! no plan and starts no child outside `WaylandClipboard`.

use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

use bower_shared::uri::{file_uri, percent_decode};
use bower_shared::{BowerError, ErrorKind, Location, Result, Scheme};

use crate::process;
use crate::state::AppState;

/// The program that writes the system clipboard (D-93).
pub const COPY_PROGRAM: &str = "wl-copy";

/// The program that reads the system clipboard (D-93).
pub const PASTE_PROGRAM: &str = "wl-paste";

/// The scheme prefix of one local URI (R-111).
const FILE_PREFIX: &str = "file://";

/// The authority of one local URI (R-111).
const LOCAL_AUTHORITY: &str = "localhost";

/// The GNOME copied-files clipboard MIME type (D-2).
const GNOME_COPIED_FILES_MIME: &str = "x-special/gnome-copied-files";

/// The RFC 2483 URI-list clipboard MIME type (D-2).
const URI_LIST_MIME: &str = "text/uri-list";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
/// The items of one paste and a copy or cut flag (R-109, D-83).
///
/// `file:yank` sets a copy register and `file:cut` sets a cut register. A
/// completed move clears a cut register (R-110).
pub struct Register {
    pub items: Vec<Location>,
    pub cut: bool,
}

impl Register {
    /// A register with no item.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Fill the register for a copy (R-109).
    pub fn set_yank(&mut self, items: Vec<Location>) {
        self.items = items;
        self.cut = false;
    }

    /// Fill the register for a move (R-109).
    pub fn set_cut(&mut self, items: Vec<Location>) {
        self.items = items;
        self.cut = true;
    }

    /// Empty the register and drop the cut flag (R-109).
    pub fn clear(&mut self) {
        self.items.clear();
        self.cut = false;
    }

    /// Clear a cut register after the task reports done (R-110).
    ///
    /// A yank register keeps its items, because a copy leaves the sources in
    /// place. The result is true when the call cleared the register.
    pub fn take_after_move(&mut self) -> bool {
        if !self.cut {
            return false;
        }
        self.clear();
        true
    }
}

/// Rebind every remote location in `items` to the active tab session (R-9,
/// D-12).
///
/// A local or archive location stays unchanged. A remote location drops the
/// session id of another tab and binds its destination in the active tab.
pub fn rebind_items(state: &mut AppState, items: &mut [Location]) {
    for item in items {
        if matches!(item.scheme, Scheme::Ssh { .. }) {
            let bound = crate::ssh::rebind(state, item);
            *item = bound;
        }
    }
}

/// Rebind the remote items of the register to the active tab session (R-9,
/// D-12).
pub fn rebind_register(state: &mut AppState) {
    let mut items = std::mem::take(&mut state.register.items);
    rebind_items(state, &mut items);
    state.register.items = items;
}

/// The items that one file command acts on (R-133, A-30).
///
/// The sorted mark set wins when it holds an entry. A command without a mark
/// acts on the entry under the cursor of the focused pane. A pane without a
/// cursor entry gives an empty list.
pub fn item_list(state: &AppState) -> Vec<Location> {
    if !state.marks.is_empty() {
        return state.marks.sorted();
    }
    let Some(id) = state.focused_pane() else {
        return Vec::new();
    };
    let Some(pane) = state.active_tab().and_then(|tab| tab.panes.get(&id)) else {
        return Vec::new();
    };
    match pane.current() {
        Some(entry) => vec![pane.at.join(&entry.name)],
        None => Vec::new(),
    }
}

/// The `text/uri-list` text of one item list (R-111).
///
/// Each local item gives one `file://` URI and one line. An item of a remote
/// or archive scheme holds no local URI, so it gives no line. A byte outside
/// the unreserved set becomes `%XX`. The `/` byte stays, so `file:///home`
/// keeps an empty authority and a path.
pub fn uri_list(items: &[Location]) -> String {
    let mut out = String::new();
    for item in items {
        if let Some(uri) = file_uri(item) {
            out.push_str(&uri);
            out.push('\n');
        }
    }
    out
}

/// The RFC 2483 `text/uri-list` text of one item list (D-2).
///
/// The text is [`uri_list`] with CRLF line endings.
pub fn uri_list_crlf(items: &[Location]) -> String {
    uri_list(items).replace('\n', "\r\n")
}

/// The `x-special/gnome-copied-files` text of one item list (D-2).
///
/// The first line is `cut` or `copy`. Each local item then gives one
/// `file://` URI line. An item of a remote or archive scheme gives no line.
pub fn gnome_copied_files(items: &[Location], cut: bool) -> String {
    let mut out = String::from(if cut { "cut\n" } else { "copy\n" });
    out.push_str(&uri_list(items));
    out
}

/// The items and the messages of one `text/uri-list` text (R-111, R-136).
///
/// A comment line and an empty line give no item and no message. A URI that
/// names no local path, and a line that is no URI, give one message each.
pub fn parse_uri_list(text: &str) -> (Vec<Location>, Vec<String>) {
    parse_uri_lines(text.lines())
}

/// The items and the messages of one URI line iterator (R-111, R-136).
fn parse_uri_lines<'a>(lines: impl Iterator<Item = &'a str>) -> (Vec<Location>, Vec<String>) {
    let mut items = Vec::new();
    let mut messages = Vec::new();
    for line in lines {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match local_path_of(line) {
            Ok(Some(path)) => items.push(Location::new_local(path)),
            Ok(None) => messages.push(format!(
                "the system clipboard holds a URI that is not local: {line}"
            )),
            Err(message) => messages.push(message),
        }
    }
    (items, messages)
}

/// The cut flag, items, and skipped messages of one GNOME copied-files text
/// (D-2).
///
/// The first line is `cut` or `copy`. Another first line gives `None`.
pub fn parse_gnome_copied_files(text: &str) -> Option<(bool, Vec<Location>, Vec<String>)> {
    let mut lines = text.lines();
    let cut = match lines.next()?.trim() {
        "cut" => true,
        "copy" => false,
        _ => return None,
    };
    let (items, skipped) = parse_uri_lines(lines);
    Some((cut, items, skipped))
}

/// The local path of one URI line.
///
/// `Ok(None)` marks a URI of another scheme or another host. `Err` marks a
/// line that is no `file://` URI, or holds a bad percent escape.
fn local_path_of(line: &str) -> std::result::Result<Option<PathBuf>, String> {
    let Some(rest) = line.strip_prefix(FILE_PREFIX) else {
        if line.contains("://") {
            return Ok(None);
        }
        return Err(format!(
            "the system clipboard holds a line that is no file URI: {line}"
        ));
    };
    let (authority, path) = split_authority(rest);
    if !authority.is_empty() && authority != LOCAL_AUTHORITY {
        return Ok(None);
    }
    if path.is_empty() {
        return Err(format!(
            "the system clipboard holds a file URI with no path: {line}"
        ));
    }
    let bytes = percent_decode(path)
        .ok_or_else(|| format!("the system clipboard holds a bad percent escape: {line}"))?;
    Ok(Some(PathBuf::from(std::ffi::OsString::from_vec(bytes))))
}

/// Split the authority and the path of one URI after `file://`.
///
/// `rest` of `/home/a` gives an empty authority and `/home/a`. A value of
/// `localhost/home/a` gives `localhost` and `/home/a`.
fn split_authority(rest: &str) -> (&str, &str) {
    match rest.find('/') {
        Some(0) => ("", rest),
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, ""),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// The items of one file paste from the system clipboard (R-111, R-136).
///
/// `skipped` holds one message per URI line that names no local path. `cut`
/// marks a move from `x-special/gnome-copied-files` (D-2).
pub struct ClipboardFiles {
    pub items: Vec<Location>,
    pub skipped: Vec<String>,
    pub cut: bool,
}

/// The file paste of one plain `text/uri-list` text.
fn files_from_text(text: &str) -> ClipboardFiles {
    let (items, skipped) = parse_uri_list(text);
    ClipboardFiles {
        items,
        skipped,
        cut: false,
    }
}

/// The system clipboard of the desktop (D-93).
///
/// The trait lets a test use a stub, so no test starts a child.
pub trait Clipboard {
    /// Put one text on the system clipboard. `Ok(None)` means no program.
    fn copy(&self, text: &str) -> Result<Option<()>>;
    /// Read the text of the system clipboard. `Ok(None)` means no program.
    fn paste(&self) -> Result<Option<String>>;

    /// Put the local items of one item list on the system clipboard (D-2).
    ///
    /// `cut` marks a move. The default writes a plain `text/uri-list` and
    /// ignores the flag, so a clipboard without MIME support keeps working.
    fn copy_files(&self, items: &[Location], cut: bool) -> Result<Option<()>> {
        default_copy_files(self, items, cut)
    }

    /// Read the local items of the system clipboard (D-2, R-136).
    ///
    /// `Ok(None)` means no program. The default reads plain text and parses
    /// it as a `text/uri-list` without a cut flag.
    fn paste_files(&self) -> Result<Option<ClipboardFiles>> {
        default_paste_files(self)
    }
}

/// Write one item list through the plain-text clipboard method.
fn default_copy_files<C: Clipboard + ?Sized>(
    clipboard: &C,
    items: &[Location],
    cut: bool,
) -> Result<Option<()>> {
    let _ = cut;
    clipboard.copy(&uri_list(items))
}

/// Read one file paste through the plain-text clipboard method.
fn default_paste_files<C: Clipboard + ?Sized>(clipboard: &C) -> Result<Option<ClipboardFiles>> {
    let Some(text) = clipboard.paste()? else {
        return Ok(None);
    };
    Ok(Some(files_from_text(&text)))
}

/// True when `wl-paste --list-types` exits with status 1 (D-2).
///
/// The command exits with status 1 when the clipboard is empty.
fn is_empty_clipboard_exit(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::Other && error.to_string().contains(" exits with ")
}

/// True when a clipboard program is absent or the clipboard is empty (D-2).
fn is_absent_or_empty_clipboard(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::NotFound || is_empty_clipboard_exit(error)
}

/// True when one `--list-types` text holds a text MIME type.
fn has_text_type(types: &str) -> bool {
    types.lines().any(|line| {
        let name = line.trim().split(';').next().unwrap_or("").trim();
        name.to_ascii_lowercase().starts_with("text/")
    })
}

/// The probe answer of one `wl-paste --list-types` call.
enum ClipboardProbe {
    /// The clipboard holds these MIME types.
    Types(String),
    /// The clipboard is empty.
    Empty,
}

/// True when one `--list-types` text holds the wanted MIME type.
fn has_mime_type(types: &str, wanted: &str) -> bool {
    types.lines().any(|line| {
        let name = line.trim().split(';').next().unwrap_or("").trim();
        name.eq_ignore_ascii_case(wanted)
    })
}

/// Write one file item list through `feed` (D-2).
///
/// A list with no local item writes nothing. A cut list writes the
/// `x-special/gnome-copied-files` MIME type. A copy list writes the RFC 2483
/// `text/uri-list` MIME type with CRLF line endings. `Ok(None)` means that
/// `wl-copy` is absent.
fn copy_files_with(
    feed: impl FnOnce(&str, &[u8]) -> std::io::Result<()>,
    items: &[Location],
    cut: bool,
) -> Result<Option<()>> {
    if !items.iter().any(|item| file_uri(item).is_some()) {
        return Ok(Some(()));
    }
    let (mime, text) = if cut {
        (GNOME_COPIED_FILES_MIME, gnome_copied_files(items, true))
    } else {
        (URI_LIST_MIME, uri_list_crlf(items))
    };
    match feed(mime, text.as_bytes()) {
        Ok(()) => Ok(Some(())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(BowerError::new(
            ErrorKind::Io,
            format!("{COPY_PROGRAM} fails: {error}"),
        )),
    }
}

/// Read one MIME type from the system clipboard.
fn read_clipboard_type(
    read_type: &mut impl FnMut(&str) -> std::io::Result<Vec<u8>>,
    mime: &str,
) -> Result<Option<String>> {
    match read_type(mime) {
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(error) if is_absent_or_empty_clipboard(&error) => Ok(None),
        Err(error) => Err(BowerError::new(
            ErrorKind::Io,
            format!("{PASTE_PROGRAM} fails: {error}"),
        )),
    }
}

/// Read one file paste from the system clipboard (D-2, R-136).
///
/// `probe` lists the offered MIME types. `read_type` reads one MIME type.
/// `fallback` reads the plain text clipboard. The result is `None` when
/// `wl-paste` is absent. An empty clipboard gives an empty file paste.
fn paste_files_with(
    probe: impl FnOnce() -> std::io::Result<Vec<u8>>,
    mut read_type: impl FnMut(&str) -> std::io::Result<Vec<u8>>,
    fallback: impl FnOnce() -> Result<Option<String>>,
) -> Result<Option<ClipboardFiles>> {
    let Some(probe) = probe_clipboard_types(probe)? else {
        return Ok(None);
    };
    let ClipboardProbe::Types(types) = probe else {
        return Ok(Some(files_from_text("")));
    };
    if has_mime_type(&types, GNOME_COPIED_FILES_MIME) {
        return read_gnome_files(&mut read_type);
    }
    if has_mime_type(&types, URI_LIST_MIME) {
        return read_uri_list_files(&mut read_type);
    }
    if !has_text_type(&types) {
        return Ok(Some(files_from_text("")));
    }
    let Some(text) = fallback()? else {
        return Ok(None);
    };
    Ok(Some(files_from_text(&text)))
}

/// List the clipboard MIME types, or `None` for a missing program.
fn probe_clipboard_types(
    probe: impl FnOnce() -> std::io::Result<Vec<u8>>,
) -> Result<Option<ClipboardProbe>> {
    match probe() {
        Ok(bytes) => Ok(Some(ClipboardProbe::Types(
            String::from_utf8_lossy(&bytes).into_owned(),
        ))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) if is_empty_clipboard_exit(&error) => Ok(Some(ClipboardProbe::Empty)),
        Err(error) => Err(BowerError::new(
            ErrorKind::Io,
            format!("{PASTE_PROGRAM} fails: {error}"),
        )),
    }
}

/// Read one GNOME copied-files MIME payload.
fn read_gnome_files(
    read_type: &mut impl FnMut(&str) -> std::io::Result<Vec<u8>>,
) -> Result<Option<ClipboardFiles>> {
    let Some(text) = read_clipboard_type(read_type, GNOME_COPIED_FILES_MIME)? else {
        return Ok(None);
    };
    Ok(Some(match parse_gnome_copied_files(&text) {
        Some((cut, items, skipped)) => ClipboardFiles {
            items,
            skipped,
            cut,
        },
        None => files_from_text(&text),
    }))
}

/// Read one URI-list MIME payload without a cut flag.
fn read_uri_list_files(
    read_type: &mut impl FnMut(&str) -> std::io::Result<Vec<u8>>,
) -> Result<Option<ClipboardFiles>> {
    let Some(text) = read_clipboard_type(read_type, URI_LIST_MIME)? else {
        return Ok(None);
    };
    Ok(Some(files_from_text(&text)))
}

#[derive(Clone, Copy, Debug, Default)]
/// The `wl-copy` and `wl-paste` programs (D-93).
pub struct WaylandClipboard;

impl Clipboard for WaylandClipboard {
    fn copy(&self, text: &str) -> Result<Option<()>> {
        wayland_copy(text)
    }

    fn paste(&self) -> Result<Option<String>> {
        wayland_paste()
    }

    fn copy_files(&self, items: &[Location], cut: bool) -> Result<Option<()>> {
        copy_files_with(
            |mime, input| process::run_feed(COPY_PROGRAM, &["--type", mime], input),
            items,
            cut,
        )
    }

    fn paste_files(&self) -> Result<Option<ClipboardFiles>> {
        paste_files_with(
            || process::run_read(PASTE_PROGRAM, &["--list-types"]),
            |mime| process::run_read(PASTE_PROGRAM, &["--type", mime]),
            || self.paste(),
        )
    }
}

/// Write one text through `wl-copy`.
fn wayland_copy(text: &str) -> Result<Option<()>> {
    match process::run_feed(COPY_PROGRAM, &[], text.as_bytes()) {
        Ok(()) => Ok(Some(())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(BowerError::new(
            ErrorKind::Io,
            format!("{COPY_PROGRAM} fails: {error}"),
        )),
    }
}

/// Read one text through `wl-paste`.
fn wayland_paste() -> Result<Option<String>> {
    match process::run_read(PASTE_PROGRAM, &[]) {
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(BowerError::new(
            ErrorKind::Io,
            format!("{PASTE_PROGRAM} fails: {error}"),
        )),
    }
}

/// Write one text to the system clipboard (R-111).
///
/// `Ok(None)` means that the desktop holds no `wl-copy` program, so the
/// register stays the only source.
pub fn wl_copy(text: &str) -> Result<Option<()>> {
    WaylandClipboard.copy(text)
}

/// Read the text of the system clipboard (R-136).
///
/// `Ok(None)` means that the desktop holds no `wl-paste` program.
pub fn wl_paste() -> Result<Option<String>> {
    WaylandClipboard.paste()
}

/// The items of one system paste (R-136, D-113).
///
/// The result holds the local items and one message per skipped line.
/// `Ok(None)` means that the desktop holds no `wl-paste` program, so the
/// caller shows one message and builds no plan.
pub fn system_paste(clipboard: &dyn Clipboard) -> Result<Option<(Vec<Location>, Vec<String>)>> {
    let Some(files) = clipboard.paste_files()? else {
        return Ok(None);
    };
    Ok(Some((files.items, files.skipped)))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use bower_shared::{Entry, Listing, PaneId, Scheme, TabId};

    use super::*;
    use crate::FocusId;
    use crate::layout::{Pane, Tab};

    /// One app state with a pane over `/tmp` and one row.
    fn state_with_one_row() -> AppState {
        let at = Location::new_local("/tmp");
        let listing = Listing {
            at: at.clone(),
            entries: std::sync::Arc::from(vec![Entry::file("a.txt")]),
            generation: 1,
            readable: true,
            truncated: false,
        };
        let pane = Pane::new(PaneId(1), listing);
        let mut state = AppState::new(Tab::new(TabId(1), pane));
        state.focus = FocusId::Pane(PaneId(1));
        state
    }

    /// One clipboard stub with a fixed text and no child process.
    struct StubClipboard {
        text: Option<String>,
        written: Mutex<Vec<String>>,
    }

    impl StubClipboard {
        fn with_text(text: &str) -> Self {
            Self {
                text: Some(text.to_string()),
                written: Mutex::new(Vec::new()),
            }
        }

        fn absent() -> Self {
            Self {
                text: None,
                written: Mutex::new(Vec::new()),
            }
        }

        fn push_written(&self, text: &str) {
            self.written
                .lock()
                .expect("the written lock")
                .push(text.to_string());
        }

        fn written(&self) -> Vec<String> {
            self.written.lock().expect("the written lock").clone()
        }

        fn paste_text(&self) -> Option<String> {
            self.text.clone()
        }
    }

    impl Clipboard for StubClipboard {
        fn copy(&self, text: &str) -> Result<Option<()>> {
            self.push_written(text);
            Ok(Some(()))
        }

        fn paste(&self) -> Result<Option<String>> {
            Ok(self.paste_text())
        }
    }

    #[test]
    fn register_starts_empty_with_no_cut() {
        let register = Register::default();
        assert!(register.is_empty());
        assert!(!register.cut);
        assert!(register.items.is_empty());
    }

    #[test]
    fn register_yank_and_cut_set_the_flag() {
        let one = Location::new_local("/tmp/a");
        let mut register = Register::default();

        register.set_yank(vec![one.clone()]);
        assert_eq!(register.items, vec![one.clone()]);
        assert!(!register.cut);
        assert!(!register.take_after_move());
        assert_eq!(register.items, vec![one.clone()]);

        register.set_cut(vec![one.clone()]);
        assert!(register.cut);
        assert!(register.take_after_move());
        assert!(register.is_empty());
        assert!(!register.cut);
    }

    #[test]
    fn register_item_list_reads_two_marks() {
        let mut state = state_with_one_row();
        let first = Location::new_local("/tmp/a.txt");
        let second = Location::new_local("/tmp/b.txt");
        state.marks.insert(second.clone());
        state.marks.insert(first.clone());

        assert_eq!(item_list(&state), vec![first, second]);
    }

    #[test]
    fn register_item_list_reads_the_cursor_entry() {
        let state = state_with_one_row();
        assert_eq!(item_list(&state), vec![Location::new_local("/tmp/a.txt")]);
    }

    #[test]
    fn register_item_list_of_an_empty_pane_is_empty() {
        let at = Location::new_local("/tmp");
        let pane = Pane::new(PaneId(1), Listing::empty(at, 0));
        let mut state = AppState::new(Tab::new(TabId(1), pane));
        state.focus = FocusId::Pane(PaneId(1));
        assert!(item_list(&state).is_empty());
    }

    #[test]
    fn register_uri_list_encodes_a_space_and_a_non_ascii_byte() {
        let items = vec![
            Location::new_local("/tmp/a file.txt"),
            Location::new_local("/tmp/naïve.txt"),
        ];
        assert_eq!(
            uri_list(&items),
            "file:///tmp/a%20file.txt\nfile:///tmp/na%C3%AFve.txt\n"
        );
    }

    #[test]
    fn register_uri_list_skips_a_remote_item() {
        let items = vec![Location::from_parts(
            Scheme::Ssh {
                destination: "host".to_string(),
                session: bower_shared::UNBOUND,
            },
            PathBuf::from("/home/a"),
        )];
        assert_eq!(uri_list(&items), "");
    }

    #[test]
    fn register_paste_reads_a_local_uri_and_skips_a_comment() {
        let text = "# one comment\n\nfile:///tmp/a%20file.txt\n";
        let (items, messages) = parse_uri_list(text);
        assert_eq!(items, vec![Location::new_local("/tmp/a file.txt")]);
        assert!(messages.is_empty());
    }

    #[test]
    fn register_paste_skips_a_remote_uri() {
        let text = "https://example.com/a\nfile://localhost/tmp/b\nfile://other/tmp/c\n";
        let (items, messages) = parse_uri_list(text);
        assert_eq!(items, vec![Location::new_local("/tmp/b")]);
        assert_eq!(messages.len(), 2);
        assert!(messages[0].contains("not local"));
        assert!(messages[1].contains("not local"));
    }

    #[test]
    fn register_paste_reports_a_bad_line() {
        let (items, messages) = parse_uri_list("not a uri\nfile:///tmp/a%zz\nfile:///tmp/b\n");
        assert_eq!(items, vec![Location::new_local("/tmp/b")]);
        assert_eq!(messages.len(), 2);
        assert!(messages[0].contains("no file URI"));
        assert!(messages[1].contains("bad percent escape"));
    }

    #[test]
    fn register_system_paste_answers_the_items() {
        let clipboard = StubClipboard::with_text("file:///tmp/a.txt\n");
        let (items, messages) = system_paste(&clipboard)
            .expect("the paste")
            .expect("one program");
        assert_eq!(items, vec![Location::new_local("/tmp/a.txt")]);
        assert!(messages.is_empty());
    }

    #[test]
    fn register_system_paste_without_a_program_answers_none() {
        let clipboard = StubClipboard::absent();
        assert!(system_paste(&clipboard).expect("the paste").is_none());
    }

    #[test]
    fn register_copy_writes_the_uri_list() {
        let clipboard = StubClipboard::with_text("");
        let text = uri_list(&[Location::new_local("/tmp/a file.txt")]);
        assert_eq!(clipboard.copy(&text).expect("the write"), Some(()));
        let written = clipboard.written();
        assert_eq!(written, vec!["file:///tmp/a%20file.txt\n".to_string()]);
    }

    #[test]
    fn register_gnome_copied_files_formats_copy_and_cut() {
        let items = vec![
            Location::new_local("/tmp/a file.txt"),
            Location::new_local("/tmp/b.txt"),
        ];
        assert_eq!(
            gnome_copied_files(&items, false),
            "copy\nfile:///tmp/a%20file.txt\nfile:///tmp/b.txt\n"
        );
        assert_eq!(
            gnome_copied_files(&items, true),
            "cut\nfile:///tmp/a%20file.txt\nfile:///tmp/b.txt\n"
        );
    }

    #[test]
    fn register_parse_gnome_copied_files_reads_copy_and_cut() {
        let copy = parse_gnome_copied_files(
            "copy\r\nfile:///tmp/a%20file.txt\r\nhttps://example.com/a\r\n",
        )
        .expect("one gnome copy");
        assert!(!copy.0);
        assert_eq!(copy.1, vec![Location::new_local("/tmp/a file.txt")]);
        assert_eq!(copy.2.len(), 1);
        assert!(copy.2[0].contains("not local"));

        let cut = parse_gnome_copied_files("cut\nfile:///tmp/b.txt\n").expect("one gnome cut");
        assert!(cut.0);
        assert_eq!(cut.1, vec![Location::new_local("/tmp/b.txt")]);
        assert!(cut.2.is_empty());
        assert!(parse_gnome_copied_files("file:///tmp/b.txt\n").is_none());
    }

    #[test]
    fn register_uri_list_crlf_uses_crlf_line_endings() {
        let items = vec![
            Location::new_local("/tmp/a file.txt"),
            Location::new_local("/tmp/b.txt"),
        ];
        assert_eq!(
            uri_list_crlf(&items),
            "file:///tmp/a%20file.txt\r\nfile:///tmp/b.txt\r\n"
        );
    }

    /// Run one copy call and record each MIME type and payload.
    fn record_copy_files(
        items: &[Location],
        cut: bool,
    ) -> (Result<Option<()>>, Vec<(String, String)>) {
        let mut calls = Vec::new();
        let result = copy_files_with(
            |mime, input| {
                calls.push((
                    mime.to_string(),
                    String::from_utf8(input.to_vec()).expect("utf8"),
                ));
                Ok(())
            },
            items,
            cut,
        );
        (result, calls)
    }

    /// A plain-text fallback that must never run.
    fn no_plain_fallback() -> Result<Option<String>> {
        panic!("the plain fallback must not run")
    }

    /// Unwrap one successful file paste result.
    fn one_file_paste(result: Result<Option<ClipboardFiles>>) -> ClipboardFiles {
        result.expect("the paste").expect("one file paste")
    }

    #[test]
    fn register_copy_files_uses_the_mime_type_of_the_cut_flag() {
        let items = vec![Location::new_local("/tmp/a file.txt")];
        let (result, calls) = record_copy_files(&items, true);
        assert_eq!(result.expect("the cut write"), Some(()));
        assert_eq!(
            calls,
            vec![(
                GNOME_COPIED_FILES_MIME.to_string(),
                "cut\nfile:///tmp/a%20file.txt\n".to_string()
            )]
        );

        let (result, calls) = record_copy_files(&items, false);
        assert_eq!(result.expect("the copy write"), Some(()));
        assert_eq!(
            calls,
            vec![(
                URI_LIST_MIME.to_string(),
                "file:///tmp/a%20file.txt\r\n".to_string()
            )]
        );
    }

    #[test]
    fn register_copy_files_skips_a_list_with_no_local_item() {
        let items = vec![Location::from_parts(
            Scheme::Ssh {
                destination: "host".to_string(),
                session: bower_shared::UNBOUND,
            },
            PathBuf::from("/home/a"),
        )];
        let mut called = false;
        let result = copy_files_with(
            |_, _| {
                called = true;
                Ok(())
            },
            &items,
            true,
        )
        .expect("the skipped write");
        assert_eq!(result, Some(()));
        assert!(!called);
    }

    #[test]
    fn register_copy_files_maps_a_missing_program_to_none() {
        let items = vec![Location::new_local("/tmp/a.txt")];
        let result = copy_files_with(
            |_, _| Err(std::io::Error::new(std::io::ErrorKind::NotFound, "missing")),
            &items,
            false,
        )
        .expect("the missing program");
        assert!(result.is_none());
    }

    #[test]
    fn register_paste_files_prefers_gnome_over_uri_list() {
        let result = one_file_paste(paste_files_with(
            || Ok(b"text/uri-list\nx-special/gnome-copied-files\n".to_vec()),
            |mime| {
                assert_eq!(mime, GNOME_COPIED_FILES_MIME);
                Ok(b"cut\nfile:///tmp/a%20file.txt\n".to_vec())
            },
            no_plain_fallback,
        ));
        assert_eq!(
            result,
            ClipboardFiles {
                items: vec![Location::new_local("/tmp/a file.txt")],
                skipped: Vec::new(),
                cut: true,
            }
        );
    }

    #[test]
    fn register_paste_files_reads_a_uri_list_without_cut() {
        let items = vec![Location::new_local("/tmp/a file.txt")];
        let result = one_file_paste(paste_files_with(
            || Ok(b"text/plain\ntext/uri-list\n".to_vec()),
            |mime| {
                assert_eq!(mime, URI_LIST_MIME);
                Ok(uri_list_crlf(&items).into_bytes())
            },
            no_plain_fallback,
        ));
        assert_eq!(
            result,
            ClipboardFiles {
                items,
                skipped: Vec::new(),
                cut: false,
            }
        );
    }

    #[test]
    fn register_paste_files_falls_back_to_plain_text() {
        let result = paste_files_with(
            || Ok(b"text/plain;charset=utf-8\n".to_vec()),
            |_| -> std::io::Result<Vec<u8>> { panic!("no MIME type read") },
            || Ok(Some("file:///tmp/plain.txt\n".to_string())),
        )
        .expect("the paste")
        .expect("one file paste");
        assert_eq!(
            result,
            ClipboardFiles {
                items: vec![Location::new_local("/tmp/plain.txt")],
                skipped: Vec::new(),
                cut: false,
            }
        );
    }

    /// Assert one empty file paste answer.
    fn assert_empty_file_paste(result: Option<ClipboardFiles>) {
        let shape = result
            .as_ref()
            .map(|files| (files.items.len(), files.skipped.len(), files.cut));
        assert_eq!(shape, Some((0, 0, false)));
    }

    #[test]
    fn register_paste_files_returns_empty_for_non_text_mime()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let result = paste_files_with(
            || Ok(b"image/png\n".to_vec()),
            |_| -> std::io::Result<Vec<u8>> { Ok(Vec::new()) },
            || Ok(Some("file:///tmp/should-not-run\n".to_string())),
        )?;
        assert_empty_file_paste(result);
        Ok(())
    }

    #[test]
    fn register_paste_files_treats_a_missing_program_as_none() {
        let result = paste_files_with(
            || Err(std::io::Error::new(std::io::ErrorKind::NotFound, "missing")),
            |_| -> std::io::Result<Vec<u8>> { panic!("no MIME type read") },
            no_plain_fallback,
        )
        .expect("the missing program");
        assert!(result.is_none());
    }

    #[test]
    fn register_paste_files_treats_exit_status_one_as_an_empty_clipboard()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let result = paste_files_with(
            || {
                crate::process::run_read_timeout(
                    "sh",
                    &["-c", "exit 1"],
                    std::time::Duration::from_secs(1),
                )
            },
            |_| -> std::io::Result<Vec<u8>> { Ok(Vec::new()) },
            no_plain_fallback,
        )?;
        assert_empty_file_paste(result);
        Ok(())
    }

    #[test]
    fn register_default_file_clipboard_uses_the_uri_list() {
        let clipboard = StubClipboard::with_text("file:///tmp/a.txt\n");
        let items = vec![Location::new_local("/tmp/a.txt")];
        assert_eq!(
            clipboard.copy_files(&items, false).expect("the write"),
            Some(())
        );
        let files = clipboard
            .paste_files()
            .expect("the paste")
            .expect("one file paste");
        assert_eq!(
            files,
            ClipboardFiles {
                items,
                skipped: Vec::new(),
                cut: false,
            }
        );
        assert_eq!(clipboard.written(), vec!["file:///tmp/a.txt\n".to_string()]);
    }
}
