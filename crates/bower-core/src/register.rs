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

use std::fmt::Write as _;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;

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

/// The items of one paste and a copy or cut flag (R-109, D-83).
///
/// `file:yank` sets a copy register and `file:cut` sets a cut register. A
/// completed move clears a cut register (R-110).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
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
        if item.scheme != Scheme::Local {
            continue;
        }
        out.push_str(FILE_PREFIX);
        push_encoded_path(&mut out, item.path.as_os_str().as_bytes());
        out.push('\n');
    }
    out
}

/// Push one absolute path as a URI path (R-111).
fn push_encoded_path(out: &mut String, bytes: &[u8]) {
    for byte in bytes {
        if is_unreserved(*byte) || *byte == b'/' {
            out.push(*byte as char);
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
}

/// True for a byte of the unreserved set of RFC 3986.
fn is_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
}

/// The items and the messages of one `text/uri-list` text (R-111, R-136).
///
/// A comment line and an empty line give no item and no message. A URI that
/// names no local path, and a line that is no URI, give one message each.
pub fn parse_uri_list(text: &str) -> (Vec<Location>, Vec<String>) {
    let mut items = Vec::new();
    let mut messages = Vec::new();
    for line in text.lines() {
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

/// The bytes of one percent-encoded text (R-111).
///
/// A `%XX` pair gives one byte. A `%` without two hex digits gives `None`.
fn percent_decode(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = hex_value(*bytes.get(index + 1)?)?;
            let low = hex_value(*bytes.get(index + 2)?)?;
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    Some(out)
}

/// The value of one hex digit.
fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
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
}

/// The `wl-copy` and `wl-paste` programs (D-93).
#[derive(Clone, Copy, Debug, Default)]
pub struct WaylandClipboard;

impl Clipboard for WaylandClipboard {
    fn copy(&self, text: &str) -> Result<Option<()>> {
        match process::run_feed(COPY_PROGRAM, &[], text.as_bytes()) {
            Ok(()) => Ok(Some(())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(BowerError::new(
                ErrorKind::Io,
                format!("{COPY_PROGRAM} fails: {error}"),
            )),
        }
    }

    fn paste(&self) -> Result<Option<String>> {
        match process::run_read(PASTE_PROGRAM, &[]) {
            Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(BowerError::new(
                ErrorKind::Io,
                format!("{PASTE_PROGRAM} fails: {error}"),
            )),
        }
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
    let Some(text) = clipboard.paste()? else {
        return Ok(None);
    };
    let (items, messages) = parse_uri_list(&text);
    Ok(Some((items, messages)))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use bower_shared::{Entry, Listing, PaneId, TabId};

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
    }

    impl Clipboard for StubClipboard {
        fn copy(&self, text: &str) -> Result<Option<()>> {
            self.written
                .lock()
                .expect("the written lock")
                .push(text.to_string());
            Ok(Some(()))
        }

        fn paste(&self) -> Result<Option<String>> {
            Ok(self.text.clone())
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
                alias: "host".to_string(),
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
        let written = clipboard.written.lock().expect("the written lock").clone();
        assert_eq!(written, vec!["file:///tmp/a%20file.txt\n".to_string()]);
    }
}
