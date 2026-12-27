//! The properties and checksum overlays (R-114, R-117).
//!
//! The properties panel shows one row for each marked entry. The row holds
//! the path, the kind, the size, the mode, the owner, the group, and the
//! three times. The panel stops at 20 rows and counts the rest. The panel
//! also holds the structured key and value fields of the selection.
//!
//! The checksum panel shows one row for each checksum entry. The row holds
//! the path and the digest. A row with no digest shows the failure message.
//! The panel copies the whole list through the clipboard seam.
//!
//! Both panels read `bower_core::AppState` only. Neither panel calls the file
//! system.

use std::collections::HashMap;

use bower_core::register::Clipboard;
use bower_core::state::{AppState, PROPERTIES_CAP};
use bower_shared::format::{size_label, stamp_label};
use bower_shared::{Entry, Kind, Location, OwnerNames, Result, Scheme, SshSession};

use crate::status::UNKNOWN;

/// The text of a checksum row that holds no digest yet.
pub const NO_DIGEST: &str = "no digest yet";

/// The count line of one properties panel (R-114).
///
/// The line counts the entries that the cap drops.
pub fn rest_line(rest: usize) -> Option<String> {
    match rest {
        0 => None,
        1 => Some("1 more entry".to_string()),
        count => Some(format!("{count} more entries")),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
/// The owner and group names for the properties view (R-114).
///
/// The view reads the ids from the cached entry. A name table resolves a name
/// for display only. A missing name shows the number.
pub struct PropertyNames {
    /// The user names by uid.
    pub users: HashMap<u32, String>,
    /// The group names by gid.
    pub groups: HashMap<u32, String>,
}

impl PropertyNames {
    /// Take the owner names of one lookup reply (R-12, D-9).
    pub fn merge(&mut self, names: OwnerNames) {
        self.users.extend(names.users);
        self.groups.extend(names.groups);
    }

    /// The owner text of one uid (R-114).
    pub fn owner(&self, uid: u32) -> String {
        self.users
            .get(&uid)
            .cloned()
            .unwrap_or_else(|| uid.to_string())
    }

    /// The group text of one gid (R-114).
    pub fn group(&self, gid: u32) -> String {
        self.groups
            .get(&gid)
            .cloned()
            .unwrap_or_else(|| gid.to_string())
    }
}

impl From<OwnerNames> for PropertyNames {
    fn from(names: OwnerNames) -> Self {
        Self {
            users: names.users,
            groups: names.groups,
        }
    }
}

/// The SSH session of the entries in the properties overlay (R-12).
///
/// The view picks the first remote item of the list.
pub fn properties_session(state: &AppState) -> Option<SshSession> {
    state.properties.iter().find_map(|at| match &at.scheme {
        Scheme::Ssh { session, .. } => Some(*session),
        Scheme::Local | Scheme::Archive { .. } => None,
    })
}

/// The remote location and owner ids of the properties entries (R-12).
///
/// The call reads the cached listings only. A list with no remote entry, or
/// with no cached owner ids, gives `None`.
pub fn remote_owner_ids(
    state: &AppState,
    items: &[Location],
) -> Option<(Location, Vec<u32>, Vec<u32>)> {
    let at = items
        .iter()
        .find(|at| matches!(at.scheme, Scheme::Ssh { .. }))?
        .clone();
    let mut uids = Vec::new();
    let mut gids = Vec::new();
    for item in items
        .iter()
        .filter(|item| matches!(item.scheme, Scheme::Ssh { .. }))
    {
        let Some(entry) = cached_entry(state, item) else {
            continue;
        };
        if !uids.contains(&entry.uid) {
            uids.push(entry.uid);
        }
        if !gids.contains(&entry.gid) {
            gids.push(entry.gid);
        }
    }
    if uids.is_empty() && gids.is_empty() {
        return None;
    }
    Some((at, uids, gids))
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One drawn row of the properties overlay (R-114).
pub struct PropertyRow {
    /// The path text of the entry.
    pub path: String,
    /// The kind text of the entry.
    pub kind: String,
    /// The size text of the entry.
    pub size: String,
    /// The mode text of the entry.
    pub mode: String,
    /// The owner text of the entry.
    pub owner: String,
    /// The group text of the entry.
    pub group: String,
    /// The access time text of the entry.
    pub accessed: String,
    /// The modification time text of the entry.
    pub modified: String,
    /// The change time text of the entry.
    pub changed: String,
}

impl PropertyRow {
    /// Build one row from a location and its cached entry (R-114).
    ///
    /// A location with no cached entry keeps its path and shows `-` in the
    /// other fields.
    pub fn new(at: &Location, entry: Option<&Entry>, names: &PropertyNames) -> Self {
        let Some(entry) = entry else {
            return Self {
                path: at.to_string(),
                kind: UNKNOWN.to_string(),
                size: UNKNOWN.to_string(),
                mode: UNKNOWN.to_string(),
                owner: UNKNOWN.to_string(),
                group: UNKNOWN.to_string(),
                accessed: UNKNOWN.to_string(),
                modified: UNKNOWN.to_string(),
                changed: UNKNOWN.to_string(),
            };
        };
        Self {
            path: at.to_string(),
            kind: entry.kind.label().to_string(),
            size: size_label(entry.size),
            mode: entry
                .perms
                .map_or_else(|| UNKNOWN.to_string(), |perms| perms.symbols()),
            owner: names.owner(entry.uid),
            group: names.group(entry.gid),
            accessed: time_text(entry.atime),
            modified: time_text(entry.modified),
            changed: time_text(entry.ctime),
        }
    }

    /// The one text line of the row.
    pub fn line(&self) -> String {
        format!(
            "{} {} {} {} {} {} {} {} {}",
            self.path,
            self.kind,
            self.size,
            self.mode,
            self.owner,
            self.group,
            self.accessed,
            self.modified,
            self.changed
        )
    }
}

/// The time text of one properties field (R-114).
///
/// A missing time shows `-`.
fn time_text(time: Option<std::time::SystemTime>) -> String {
    time.map_or_else(|| UNKNOWN.to_string(), |time| stamp_label(Some(time)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One labelled field of the structured properties dialog (R-7).
///
/// The dialog draws the label on the left and the value on the right. A
/// copyable field offers a pointer and keyboard copy action.
pub struct PropertyField {
    /// The field label.
    pub label: &'static str,
    /// The field value text.
    pub value: String,
    /// True when the field value can go to the clipboard.
    pub copyable: bool,
}

/// Build one property field with a copyable value.
fn field(label: &'static str, value: impl Into<String>) -> PropertyField {
    PropertyField {
        label,
        value: value.into(),
        copyable: true,
    }
}

/// The MIME text of one entry for the structured panel (R-7).
///
/// The helper reads the kind and the name only. It makes no file system
/// call. An unknown suffix reads `application/octet-stream`, and a path
/// with no cached entry and no known suffix reads `-`.
fn mime_text(at: &Location, entry: Option<&Entry>) -> String {
    if let Some(entry) = entry
        && entry.kind != Kind::File
    {
        return entry_mime(entry.kind).to_string();
    }
    let name = at
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    if let Some(name) = name
        && let Some(mime) = mime_from_suffix(&name)
    {
        return mime.to_string();
    }
    if entry.is_some() {
        "application/octet-stream".to_string()
    } else {
        UNKNOWN.to_string()
    }
}

/// The MIME type of one non-file entry kind (R-7).
fn entry_mime(kind: Kind) -> &'static str {
    match kind {
        Kind::Dir => "inode/directory",
        Kind::Symlink => "inode/symlink",
        Kind::Fifo => "inode/fifo",
        Kind::Socket => "inode/socket",
        Kind::Char => "inode/chardevice",
        Kind::Block => "inode/blockdevice",
        Kind::File => "application/octet-stream",
    }
}

/// The MIME types of the common file suffixes.
const MIME_SUFFIXES: &[(&str, &str)] = &[
    ("txt", "text/plain"),
    ("text", "text/plain"),
    ("log", "text/plain"),
    ("md", "text/plain"),
    ("rst", "text/plain"),
    ("conf", "text/plain"),
    ("cfg", "text/plain"),
    ("ini", "text/plain"),
    ("toml", "text/plain"),
    ("rs", "text/rust"),
    ("json", "application/json"),
    ("xml", "application/xml"),
    ("html", "text/html"),
    ("htm", "text/html"),
    ("css", "text/css"),
    ("js", "text/javascript"),
    ("sh", "text/x-shellscript"),
    ("pdf", "application/pdf"),
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("svg", "image/svg+xml"),
    ("webp", "image/webp"),
    ("zip", "application/zip"),
    ("tar", "application/x-tar"),
    ("gz", "application/gzip"),
    ("xz", "application/x-xz"),
    ("bz2", "application/x-bzip2"),
    ("7z", "application/x-7z-compressed"),
    ("mp3", "audio/mpeg"),
    ("wav", "audio/x-wav"),
    ("ogg", "audio/ogg"),
    ("mp4", "video/mp4"),
    ("mkv", "video/x-matroska"),
    ("webm", "video/webm"),
];

/// The MIME type of one file suffix.
///
/// The table covers the common suffixes only. The parent wave adds the full
/// freedesktop lookup.
fn mime_from_suffix(name: &str) -> Option<&'static str> {
    let (_, suffix) = name.rsplit_once('.')?;
    let suffix = suffix.to_ascii_lowercase();
    MIME_SUFFIXES
        .iter()
        .find(|(known, _)| *known == suffix.as_str())
        .map(|(_, mime)| *mime)
}

/// The structured fields of one selected entry (R-7).
///
/// A directory shows its computed folder size when the state holds one. A
/// symbolic link adds the `Target` field.
fn single_fields(
    state: &AppState,
    at: &Location,
    entry: Option<&Entry>,
    names: &PropertyNames,
) -> Vec<PropertyField> {
    let name = entry
        .map(|entry| entry.name_lossy().into_owned())
        .or_else(|| {
            at.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| at.to_string());
    let location = at
        .parent()
        .map_or_else(|| at.to_string(), |parent| parent.to_string());
    let mut fields = vec![
        field("Name", name),
        field("Type", mime_text(at, entry)),
        field("Location", location),
    ];
    let Some(entry) = entry else {
        fields.extend(unknown_detail_fields());
        return fields;
    };
    fields.extend(entry_detail_fields(state, at, entry, names));
    fields
}

/// The labels of the detail fields below `Name`, `Type`, and `Location`.
const DETAIL_LABELS: [&str; 7] = [
    "Size",
    "Permissions",
    "Owner",
    "Group",
    "Modified",
    "Accessed",
    "Changed",
];

/// The detail fields of an entry with no cached row (R-7).
fn unknown_detail_fields() -> Vec<PropertyField> {
    DETAIL_LABELS
        .into_iter()
        .map(|label| field(label, UNKNOWN))
        .collect()
}

/// The detail fields of one cached entry (R-7).
fn entry_detail_fields(
    state: &AppState,
    at: &Location,
    entry: &Entry,
    names: &PropertyNames,
) -> Vec<PropertyField> {
    let size = if entry.kind == Kind::Dir {
        state
            .dir_sizes
            .get(at)
            .map_or_else(|| UNKNOWN.to_string(), |bytes| size_label(*bytes))
    } else {
        size_label(entry.size)
    };
    let permissions = entry
        .perms
        .map_or_else(|| UNKNOWN.to_string(), |perms| perms.symbols());
    let target = (entry.kind == Kind::Symlink || entry.link_to.is_some()).then(|| {
        let value = entry
            .link_to
            .as_ref()
            .map_or_else(|| UNKNOWN.to_string(), |target| target.to_string());
        field("Target", value)
    });
    let mut fields = vec![
        field("Size", size),
        field("Permissions", permissions),
        field("Owner", names.owner(entry.uid)),
        field("Group", names.group(entry.gid)),
    ];
    if let Some(target) = target {
        fields.push(target);
    }
    fields.extend([
        field("Modified", time_text(entry.modified)),
        field("Accessed", time_text(entry.atime)),
        field("Changed", time_text(entry.ctime)),
    ]);
    fields
}

/// The structured summary fields of a multi-selection (R-7).
///
/// The summary shows the item count and the combined size. The size reads
/// `-` when an item has no cached entry or when the cap drops an item.
fn summary_fields(state: &AppState) -> Vec<PropertyField> {
    let total = state.properties.len() + state.properties_rest;
    let items = match total {
        1 => "1 item".to_string(),
        count => format!("{count} items"),
    };
    let size = if state.properties_rest > 0 || state.properties.len() > PROPERTIES_CAP {
        UNKNOWN.to_string()
    } else {
        let mut sum = 0_u64;
        let mut known = true;
        for at in &state.properties {
            let Some(entry) = cached_entry(state, at) else {
                known = false;
                break;
            };
            sum = sum.saturating_add(entry.size);
        }
        if known && !state.properties.is_empty() {
            size_label(sum)
        } else {
            UNKNOWN.to_string()
        }
    };
    vec![field("Items", items), field("Size", size)]
}

/// Find the cached entry of one location (R-114).
///
/// The search reads the listings in the app state. The view calls no file
/// system. A location with no cached entry gives `None`.
fn cached_entry<'a>(state: &'a AppState, at: &Location) -> Option<&'a Entry> {
    for tab in &state.tabs {
        for pane in tab.panes.values() {
            let found = pane
                .full
                .iter()
                .chain(pane.listing.entries.iter())
                .find(|entry| pane.listing.at.join(&entry.name) == *at);
            if found.is_some() {
                return found;
            }
        }
    }
    None
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
/// The properties panel (R-114).
pub struct PropertiesPanel {
    /// The drawn rows, at most 20 (R-114).
    pub rows: Vec<PropertyRow>,
    /// The count of the item list past the cap (R-114).
    pub rest: usize,
    /// The structured fields of the selection (R-7).
    pub fields: Vec<PropertyField>,
}

impl PropertiesPanel {
    /// Build the panel of one app state with no name table (R-114).
    pub fn new(state: &AppState) -> Self {
        Self::with_names(state, &PropertyNames::default())
    }

    /// Build the panel of one app state with a name table (R-114).
    ///
    /// The panel reads the entry of each location from the cached listings.
    /// The view makes no file system call.
    pub fn with_names(state: &AppState, names: &PropertyNames) -> Self {
        let total = state.properties.len();
        let rows = state
            .properties
            .iter()
            .take(PROPERTIES_CAP)
            .map(|at| PropertyRow::new(at, cached_entry(state, at), names))
            .collect();
        let rest = state.properties_rest + total.saturating_sub(PROPERTIES_CAP);
        let fields = match total + state.properties_rest {
            0 => Vec::new(),
            1 => {
                let at = &state.properties[0];
                single_fields(state, at, cached_entry(state, at), names)
            }
            _ => summary_fields(state),
        };
        Self { rows, rest, fields }
    }

    /// The count line of the panel, or `None` when the cap drops no entry.
    pub fn rest_line(&self) -> Option<String> {
        rest_line(self.rest)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One drawn row of the checksum overlay (R-117).
pub struct ChecksumLine {
    /// The path text of the checksum entry.
    pub path: String,
    /// The digest text, or the failure message.
    pub result: String,
}

impl ChecksumLine {
    /// The one text line of the row.
    pub fn text(&self) -> String {
        format!("{}  {}", self.path, self.result)
    }
}

/// The result text of one checksum row (R-117).
///
/// A row with a digest shows the digest. A row with no digest shows the
/// failure message of the task when the task failed.
fn checksum_result(digest: &str, failure: Option<&str>) -> String {
    if !digest.is_empty() {
        return digest.to_string();
    }
    match failure {
        Some(message) => message.to_string(),
        None => NO_DIGEST.to_string(),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
/// The checksum panel (R-117).
pub struct ChecksumPanel {
    /// The drawn rows, one for each checksum entry (R-117).
    pub rows: Vec<ChecksumLine>,
}

impl ChecksumPanel {
    /// Build the panel from the last checksum rows (R-117).
    ///
    /// `failure` is the message of a failed checksum task. The panel reads
    /// the app state only.
    pub fn new(state: &AppState, failure: Option<&str>) -> Self {
        let rows = state
            .checksums
            .iter()
            .map(|row| ChecksumLine {
                path: row.at.to_string(),
                result: checksum_result(&row.digest, failure),
            })
            .collect();
        Self { rows }
    }

    /// The text of every row, in order.
    pub fn lines(&self) -> Vec<String> {
        self.rows.iter().map(ChecksumLine::text).collect()
    }

    /// The whole list as one text, one row per line.
    pub fn copy_text(&self) -> String {
        self.lines().join("\n")
    }

    /// Send the whole list through the clipboard seam (R-117).
    pub fn copy(&self, clipboard: &dyn Clipboard) -> Result<Option<()>> {
        clipboard.copy(&self.copy_text())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::Mutex;
    use std::time::{Duration, SystemTime};

    use bower_core::state::ChecksumRow;
    use bower_core::{Pane, Tab};
    use bower_shared::{Kind, Listing, PaneId, Perms, TabId};

    use super::*;

    /// One clipboard stub that records the copied text and starts no child.
    #[derive(Default)]
    struct StubClipboard {
        written: Mutex<Vec<String>>,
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
            Ok(None)
        }
    }

    /// One app state with the given entries under `/tmp/one`.
    fn state_with(entries: Vec<Entry>) -> AppState {
        let at = Location::new_local("/tmp/one");
        let listing = Listing {
            at,
            entries: Arc::from(entries),
            generation: 1,
            readable: true,
            truncated: false,
        };
        AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)))
    }

    /// One app state with one property entry.
    fn one_property_state() -> AppState {
        let mut entry = Entry::file("notes.txt");
        entry.kind = Kind::File;
        entry.size = 2048;
        entry.perms = Some(Perms::new(0o644));
        entry.modified = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_709_210_096));
        entry.atime = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000));
        entry.ctime = Some(SystemTime::UNIX_EPOCH);
        entry.uid = 1000;
        entry.gid = 1001;
        let mut state = state_with(vec![entry]);
        state.properties = vec![Location::new_local("/tmp/one/notes.txt")];
        state
    }

    #[test]
    fn remote_owner_names_show_and_fall_back_to_numeric_ids() {
        let at = Location::from_parts(
            Scheme::Ssh {
                destination: "box".to_string(),
                session: SshSession(7),
            },
            std::path::PathBuf::from("/tmp/one"),
        );
        let mut entry = Entry::file("notes.txt");
        entry.kind = Kind::File;
        entry.uid = 1000;
        entry.gid = 1001;
        let listing = Listing {
            at: at.clone(),
            entries: Arc::from(vec![entry]),
            generation: 1,
            readable: true,
            truncated: false,
        };
        let mut state = AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)));
        state.properties = vec![at.join("notes.txt")];
        let numeric = PropertiesPanel::new(&state);
        assert_eq!(numeric.rows[0].owner, "1000");
        assert_eq!(numeric.rows[0].group, "1001");
        let names = PropertyNames::from(OwnerNames {
            users: HashMap::from([(1000, "alice".to_string())]),
            groups: HashMap::from([(1001, "staff".to_string())]),
        });
        let named = PropertiesPanel::with_names(&state, &names);
        assert_eq!(named.rows[0].owner, "alice");
        assert_eq!(named.rows[0].group, "staff");
        let (owner_at, uids, gids) =
            remote_owner_ids(&state, &state.properties).expect("the remote ids");
        assert_eq!(owner_at, at.join("notes.txt"));
        assert_eq!(properties_session(&state), Some(SshSession(7)));
        assert_eq!(uids, vec![1000]);
        assert_eq!(gids, vec![1001]);
    }

    #[test]
    fn properties_panel_shows_one_entry_with_all_fields() {
        let state = one_property_state();
        let panel = PropertiesPanel::new(&state);
        assert_eq!(panel.rows.len(), 1);
        assert_eq!(panel.rest, 0);
        assert_eq!(panel.rest_line(), None);
        let row = &panel.rows[0];
        assert_eq!(row.path, "/tmp/one/notes.txt");
        assert_eq!(row.kind, "file");
        assert_eq!(row.size, "2.0 KiB");
        assert_eq!(row.mode, "rw-r--r--");
        assert_eq!(row.owner, "1000");
        assert_eq!(row.group, "1001");
        assert_eq!(row.accessed, "2001-09-09 01:46");
        assert_eq!(row.modified, "2024-02-29 12:34");
        assert_eq!(row.changed, "1970-01-01 00:00");
        assert_eq!(
            row.line(),
            "/tmp/one/notes.txt file 2.0 KiB rw-r--r-- 1000 1001 2001-09-09 01:46 2024-02-29 12:34 1970-01-01 00:00"
        );
    }

    /// The value of one labelled field in the panel.
    fn field_value<'a>(panel: &'a PropertiesPanel, label: &str) -> Option<&'a str> {
        panel
            .fields
            .iter()
            .find(|field| field.label == label)
            .map(|field| field.value.as_str())
    }

    /// The field labels of the panel, in order.
    fn field_labels(panel: &PropertiesPanel) -> Vec<&'static str> {
        panel.fields.iter().map(|field| field.label).collect()
    }

    /// The single-entry labels in order.
    fn entry_labels() -> Vec<&'static str> {
        let mut labels = vec!["Name", "Type", "Location"];
        labels.extend(DETAIL_LABELS);
        labels
    }

    /// The single-entry labels with the symlink `Target` field inserted.
    fn labels_with_target() -> Vec<&'static str> {
        let mut labels = entry_labels();
        labels.insert(7, "Target");
        labels
    }

    #[test]
    fn properties_panel_fields_show_the_structured_entry_values() {
        let state = one_property_state();
        let panel = PropertiesPanel::new(&state);
        assert_eq!(field_labels(&panel), entry_labels());
        assert_eq!(field_value(&panel, "Name"), Some("notes.txt"));
        assert_eq!(field_value(&panel, "Type"), Some("text/plain"));
        assert_eq!(field_value(&panel, "Location"), Some("/tmp/one"));
        assert_eq!(field_value(&panel, "Size"), Some("2.0 KiB"));
        assert_eq!(field_value(&panel, "Permissions"), Some("rw-r--r--"));
        assert_eq!(field_value(&panel, "Owner"), Some("1000"));
        assert_eq!(field_value(&panel, "Group"), Some("1001"));
        assert_eq!(field_value(&panel, "Modified"), Some("2024-02-29 12:34"));
        assert_eq!(field_value(&panel, "Accessed"), Some("2001-09-09 01:46"));
        assert_eq!(field_value(&panel, "Changed"), Some("1970-01-01 00:00"));
        assert!(panel.fields.iter().all(|field| field.copyable));
        assert_eq!(field_value(&panel, "Target"), None);
    }

    #[test]
    fn a_symlink_property_row_adds_the_target_field() {
        let mut entry = Entry::file("link");
        entry.kind = Kind::Symlink;
        entry.link_to = Some(Location::new_local("/tmp/one/notes.txt"));
        let mut state = state_with(vec![entry]);
        state.properties = vec![Location::new_local("/tmp/one/link")];
        let panel = PropertiesPanel::new(&state);
        assert_eq!(field_value(&panel, "Type"), Some("inode/symlink"));
        assert_eq!(field_value(&panel, "Target"), Some("/tmp/one/notes.txt"));
        assert_eq!(field_labels(&panel), labels_with_target());
    }

    #[test]
    fn a_directory_property_row_uses_the_cached_folder_size() {
        let mut entry = Entry::file("sub");
        entry.kind = Kind::Dir;
        entry.size = 4096;
        let at = Location::new_local("/tmp/one/sub");
        let mut state = state_with(vec![entry]);
        state.properties = vec![at.clone()];
        let pending = PropertiesPanel::new(&state);
        assert_eq!(field_value(&pending, "Type"), Some("inode/directory"));
        assert_eq!(field_value(&pending, "Size"), Some("-"));
        state.dir_sizes.insert(at, 2048);
        let ready = PropertiesPanel::new(&state);
        assert_eq!(field_value(&ready, "Size"), Some("2.0 KiB"));
    }

    #[test]
    fn a_property_panel_with_no_cached_entry_keeps_the_name_and_dashes() {
        let mut state = state_with(Vec::new());
        state.properties = vec![Location::new_local("/tmp/one/notes.txt")];
        let panel = PropertiesPanel::new(&state);
        assert_eq!(field_value(&panel, "Name"), Some("notes.txt"));
        assert_eq!(field_value(&panel, "Type"), Some("text/plain"));
        assert_eq!(field_value(&panel, "Location"), Some("/tmp/one"));
        assert_eq!(field_value(&panel, "Size"), Some("-"));
        assert_eq!(field_value(&panel, "Permissions"), Some("-"));
        assert_eq!(field_value(&panel, "Owner"), Some("-"));
        assert_eq!(field_value(&panel, "Group"), Some("-"));
        assert_eq!(field_value(&panel, "Modified"), Some("-"));
        assert_eq!(field_value(&panel, "Accessed"), Some("-"));
        assert_eq!(field_value(&panel, "Changed"), Some("-"));
    }

    #[test]
    fn a_multi_selection_panel_shows_the_item_count_and_combined_size() {
        let mut first = Entry::file("a.bin");
        first.size = 2048;
        let mut second = Entry::file("b.bin");
        second.size = 3072;
        let mut state = state_with(vec![first, second]);
        state.properties = vec![
            Location::new_local("/tmp/one/a.bin"),
            Location::new_local("/tmp/one/b.bin"),
        ];
        let panel = PropertiesPanel::new(&state);
        assert_eq!(panel.rows.len(), 2);
        assert_eq!(field_labels(&panel), vec!["Items", "Size"]);
        assert_eq!(field_value(&panel, "Items"), Some("2 items"));
        assert_eq!(field_value(&panel, "Size"), Some("5.0 KiB"));
        assert!(panel.fields.iter().all(|field| field.copyable));
        state
            .properties
            .push(Location::new_local("/tmp/one/missing.bin"));
        let incomplete = PropertiesPanel::new(&state);
        assert_eq!(field_value(&incomplete, "Items"), Some("3 items"));
        assert_eq!(field_value(&incomplete, "Size"), Some("-"));
    }

    #[test]
    fn a_property_row_shows_a_dash_for_a_missing_time() {
        let entry = Entry::file("notes.txt");
        let at = Location::new_local("/tmp/one/notes.txt");
        let row = PropertyRow::new(&at, Some(&entry), &PropertyNames::default());
        assert_eq!(row.accessed, "-");
        assert_eq!(row.modified, "-");
        assert_eq!(row.changed, "-");
    }

    #[test]
    fn properties_names_resolve_for_display_only() {
        let state = one_property_state();
        let mut names = PropertyNames::default();
        names.users.insert(1000, "alice".to_string());
        names.groups.insert(1001, "staff".to_string());
        let panel = PropertiesPanel::with_names(&state, &names);
        assert_eq!(panel.rows[0].owner, "alice");
        assert_eq!(panel.rows[0].group, "staff");
        // A missing name shows the number.
        let mut partial = PropertyNames::default();
        partial.users.insert(1000, "alice".to_string());
        let panel = PropertiesPanel::with_names(&state, &partial);
        assert_eq!(panel.rows[0].owner, "alice");
        assert_eq!(panel.rows[0].group, "1001");
    }

    #[test]
    fn properties_panel_stops_at_twenty_rows_and_counts_the_rest() {
        let mut state = state_with(Vec::new());
        state.properties = (0..25)
            .map(|index| Location::new_local(format!("/tmp/one/item-{index:02}.txt")))
            .collect();
        let panel = PropertiesPanel::new(&state);
        assert_eq!(panel.rows.len(), PROPERTIES_CAP);
        assert_eq!(panel.rest, 5);
        assert_eq!(panel.rest_line().as_deref(), Some("5 more entries"));
        // A core state that already holds the cap and the rest keeps both.
        let mut capped = state.clone();
        capped.properties.truncate(PROPERTIES_CAP);
        capped.properties_rest = 5;
        let panel = PropertiesPanel::new(&capped);
        assert_eq!(panel.rows.len(), 20);
        assert_eq!(panel.rest, 5);
        assert_eq!(panel.rest_line().as_deref(), Some("5 more entries"));
    }

    #[test]
    fn checksum_panel_shows_a_row_with_the_path_and_the_digest() {
        let mut state = state_with(Vec::new());
        let at = Location::new_local("/tmp/one/notes.txt");
        let digest = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        state.checksums = vec![ChecksumRow {
            at,
            digest: digest.to_string(),
        }];
        let panel = ChecksumPanel::new(&state, None);
        assert_eq!(panel.rows.len(), 1);
        assert_eq!(panel.rows[0].path, "/tmp/one/notes.txt");
        assert_eq!(panel.rows[0].result, digest);
        assert_eq!(panel.lines(), vec![format!("/tmp/one/notes.txt  {digest}")]);
    }

    #[test]
    fn a_checksum_row_with_no_digest_shows_the_failure_message() {
        let mut state = state_with(Vec::new());
        state.checksums = vec![ChecksumRow {
            at: Location::new_local("/tmp/one/notes.txt"),
            digest: String::new(),
        }];
        let failed = ChecksumPanel::new(&state, Some("the read fails"));
        assert_eq!(
            failed.lines(),
            vec!["/tmp/one/notes.txt  the read fails".to_string()]
        );
        let waiting = ChecksumPanel::new(&state, None);
        assert_eq!(
            waiting.lines(),
            vec![format!("/tmp/one/notes.txt  {NO_DIGEST}")]
        );
    }

    #[test]
    fn the_copy_action_sends_the_whole_checksum_list() {
        let mut state = state_with(Vec::new());
        state.checksums = vec![
            ChecksumRow {
                at: Location::new_local("/tmp/one/a.txt"),
                digest: "aa".to_string(),
            },
            ChecksumRow {
                at: Location::new_local("/tmp/one/b.txt"),
                digest: "bb".to_string(),
            },
        ];
        let panel = ChecksumPanel::new(&state, None);
        let clipboard = StubClipboard::default();
        assert_eq!(panel.copy(&clipboard), Ok(Some(())));
        let written = clipboard.written.lock().expect("the written lock");
        assert_eq!(written.len(), 1);
        assert_eq!(written[0], "/tmp/one/a.txt  aa\n/tmp/one/b.txt  bb");
    }
}
