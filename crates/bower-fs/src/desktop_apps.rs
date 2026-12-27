//! The XDG desktop application lookup for one MIME type (R-6, N-1, C-1, D-3).
//!
//! The module reads `.desktop` files and `mimeapps.list` files from the XDG
//! directories. It parses the files directly, so the lookup needs no child
//! process. The launch call starts the selected application without a wait.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use bower_shared::paths::data_home;
use bower_shared::{BowerError, Result};

/// One desktop application that can open a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopApp {
    /// The desktop file ID, for example `org.gnome.TextEditor.desktop`.
    pub id: String,
    /// The display name from the `Name=` key.
    pub name: String,
    /// The command line from the `Exec=` key.
    pub exec: String,
}

/// One parsed `.desktop` entry that can open at least one MIME type.
#[derive(Clone, Debug, PartialEq, Eq)]
struct DesktopEntry {
    /// The desktop file ID.
    id: String,
    /// The display name.
    name: String,
    /// The command line.
    exec: String,
    /// The MIME types and wildcard patterns of the entry.
    mime_types: Vec<String>,
}

impl DesktopEntry {
    /// Convert one entry to the public application value.
    fn to_app(&self) -> DesktopApp {
        DesktopApp {
            id: self.id.clone(),
            name: self.name.clone(),
            exec: self.exec.clone(),
        }
    }

    /// True when one MIME pattern of the entry matches the MIME type.
    fn matches_mime(&self, mime: &str) -> bool {
        self.mime_types
            .iter()
            .any(|pattern| mime_matches(pattern, mime))
    }
}

/// The section name of one `mimeapps.list` row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MimeSection {
    /// `[Default Applications]`.
    Default,
    /// `[Added Associations]`.
    Added,
    /// `[Removed Associations]`.
    Removed,
}

/// One parsed row of a `mimeapps.list` file.
#[derive(Clone, Debug, PartialEq, Eq)]
struct MimeRow {
    /// The section of the row.
    section: MimeSection,
    /// The MIME type or wildcard key.
    mime: String,
    /// The desktop file IDs of the row.
    apps: Vec<String>,
}

/// The temporary fields of one `.desktop` file parse.
#[derive(Clone, Debug, Default)]
struct EntryFields {
    /// The `Type=` value when the file has one.
    entry_type: Option<String>,
    /// The `Name=` value.
    name: Option<String>,
    /// The `Exec=` value.
    exec: Option<String>,
    /// The `MimeType=` values.
    mime_types: Vec<String>,
    /// True when `NoDisplay=true`.
    no_display: bool,
    /// True when `Hidden=true`.
    hidden: bool,
}

/// Find the desktop applications that can open one MIME type in fixture paths.
///
/// `app_dirs` lists the application folders in precedence order. `mimeapps_paths`
/// lists the association files in precedence order. The result puts the
/// `[Default Applications]` entries first, then the `[Added Associations]`
/// entries, then the remaining `MimeType=` matches. A desktop ID appears one
/// time. `[Removed Associations]` excludes a desktop ID.
pub fn apps_for_mime_in(
    mime: &str,
    app_dirs: &[PathBuf],
    mimeapps_paths: &[PathBuf],
) -> Vec<DesktopApp> {
    let mime = mime.trim();
    if mime.is_empty() {
        return Vec::new();
    }
    let entries = scan_entries(app_dirs);
    let by_id: HashMap<&str, &DesktopEntry> = entries
        .iter()
        .map(|entry| (entry.id.as_str(), entry))
        .collect();
    let rows = collect_mimeapps(mimeapps_paths);
    let defaults = collect_ids(&rows, MimeSection::Default, mime);
    let added = collect_ids(&rows, MimeSection::Added, mime);
    let removed: HashSet<String> = collect_ids(&rows, MimeSection::Removed, mime)
        .into_iter()
        .collect();

    let mut order = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |id: String| {
        if !removed.contains(&id) && seen.insert(id.clone()) {
            order.push(id);
        }
    };
    for id in defaults {
        push(id);
    }
    for id in added {
        push(id);
    }
    for entry in &entries {
        if entry.matches_mime(mime) {
            push(entry.id.clone());
        }
    }
    order
        .into_iter()
        .filter_map(|id| by_id.get(id.as_str()).map(|entry| entry.to_app()))
        .collect()
}

/// Find the desktop applications that can open one MIME type from the XDG paths.
///
/// The lookup scans `$XDG_DATA_HOME/applications`,
/// `/usr/local/share/applications`, and `/usr/share/applications`. It reads
/// `mimeapps.list` from the XDG config and data directories.
pub fn apps_for_mime(mime: &str) -> Vec<DesktopApp> {
    let data = data_home(None);
    let app_dirs = vec![
        data.join("applications"),
        PathBuf::from("/usr/local/share/applications"),
        PathBuf::from("/usr/share/applications"),
    ];
    let mimeapps_paths = vec![
        config_home().join("mimeapps.list"),
        data.join("applications").join("mimeapps.list"),
        PathBuf::from("/usr/local/share/applications/mimeapps.list"),
        PathBuf::from("/usr/share/applications/mimeapps.list"),
    ];
    apps_for_mime_in(mime, &app_dirs, &mimeapps_paths)
}

/// The XDG config directory: `$XDG_CONFIG_HOME` or `$HOME/.config`.
fn config_home() -> PathBuf {
    if let Some(value) = std::env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
        return PathBuf::from(value);
    }
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    home.join(".config")
}

/// Read every application folder and keep one entry for each desktop ID.
///
/// A higher precedence folder wins over a lower precedence folder for the
/// same desktop ID.
fn scan_entries(app_dirs: &[PathBuf]) -> Vec<DesktopEntry> {
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    for dir in app_dirs {
        let mut files = Vec::new();
        collect_desktop_files(dir, dir, &mut files);
        for (id, path) in files {
            if seen.contains(&id) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            if let Some(entry) = parse_desktop_entry(&id, &text)
                && seen.insert(id)
            {
                entries.push(entry);
            }
        }
    }
    entries
}

/// Gather the `.desktop` files below one application folder in sorted order.
fn collect_desktop_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(rows) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = rows
        .filter_map(|row| row.ok().map(|row| row.path()))
        .collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_desktop_files(root, &path, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("desktop")
            && let Some(id) = desktop_id(root, &path)
        {
            out.push((id, path));
        }
    }
}

/// Build the desktop file ID of one file below an application folder.
fn desktop_id(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for component in relative.components() {
        let text = component.as_os_str().to_str()?;
        if !text.is_empty() {
            parts.push(text);
        }
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("-"))
}

/// Parse one `.desktop` file text into one entry.
fn parse_desktop_entry(id: &str, text: &str) -> Option<DesktopEntry> {
    let fields = parse_entry_fields(text);
    if fields.no_display || fields.hidden {
        return None;
    }
    if let Some(entry_type) = fields.entry_type.as_deref()
        && entry_type != "Application"
    {
        return None;
    }
    let name = fields.name.filter(|value| !value.is_empty())?;
    let exec = fields.exec.filter(|value| !value.is_empty())?;
    Some(DesktopEntry {
        id: id.to_string(),
        name,
        exec,
        mime_types: fields.mime_types,
    })
}

/// Parse the keys of the `[Desktop Entry]` group.
fn parse_entry_fields(text: &str) -> EntryFields {
    let mut fields = EntryFields::default();
    let mut in_entry = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            apply_entry_field(&mut fields, key.trim(), value.trim());
        }
    }
    fields
}

/// Apply one `key=value` row of a `[Desktop Entry]` group.
fn apply_entry_field(fields: &mut EntryFields, key: &str, value: &str) {
    match key {
        "Type" => fields.entry_type = Some(value.to_string()),
        "Name" => fields.name = Some(value.to_string()),
        "Exec" => fields.exec = Some(value.to_string()),
        "MimeType" => fields.mime_types = split_list(value),
        "NoDisplay" => fields.no_display = value.eq_ignore_ascii_case("true"),
        "Hidden" => fields.hidden = value.eq_ignore_ascii_case("true"),
        _ => {}
    }
}

/// Split one semicolon list value and drop empty items.
fn split_list(value: &str) -> Vec<String> {
    value
        .split(';')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

/// Read and parse every existing `mimeapps.list` file in precedence order.
fn collect_mimeapps(mimeapps_paths: &[PathBuf]) -> Vec<MimeRow> {
    let mut rows = Vec::new();
    for path in mimeapps_paths {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        rows.extend(parse_mimeapps(&text));
    }
    rows
}

/// Parse the default, added, and removed sections of one `mimeapps.list` file.
fn parse_mimeapps(text: &str) -> Vec<MimeRow> {
    let mut rows = Vec::new();
    let mut section = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(next) = parse_mimeapps_section(line) {
            section = next;
            continue;
        }
        if let Some(section) = section
            && let Some(row) = parse_mimeapps_row(line, section)
        {
            rows.push(row);
        }
    }
    rows
}

/// Parse one `[Section]` line. `None` means the line is not a section header.
fn parse_mimeapps_section(line: &str) -> Option<Option<MimeSection>> {
    if !line.starts_with('[') || !line.ends_with(']') {
        return None;
    }
    let section = match &line[1..line.len() - 1] {
        "Default Applications" => Some(MimeSection::Default),
        "Added Associations" => Some(MimeSection::Added),
        "Removed Associations" => Some(MimeSection::Removed),
        _ => None,
    };
    Some(section)
}

/// Parse one `mime=app;app;` row inside one section.
fn parse_mimeapps_row(line: &str, section: MimeSection) -> Option<MimeRow> {
    let (mime, value) = line.split_once('=')?;
    let mime = mime.trim();
    let apps = split_list(value);
    if mime.is_empty() || apps.is_empty() {
        return None;
    }
    Some(MimeRow {
        section,
        mime: mime.to_string(),
        apps,
    })
}

/// Collect the desktop IDs of one section for one MIME type.
///
/// An exact MIME key comes before a wildcard key.
fn collect_ids(rows: &[MimeRow], section: MimeSection, mime: &str) -> Vec<String> {
    let mut exact = Vec::new();
    let mut wildcard = Vec::new();
    for row in rows.iter().filter(|row| row.section == section) {
        if row.mime.eq_ignore_ascii_case(mime) {
            exact.extend(row.apps.iter().cloned());
        } else if mime_matches(&row.mime, mime) {
            wildcard.extend(row.apps.iter().cloned());
        }
    }
    exact.extend(wildcard);
    exact
}

/// True when one MIME pattern matches one MIME type.
///
/// The pattern matches an exact type or a `type/*` wildcard.
fn mime_matches(pattern: &str, mime: &str) -> bool {
    let pattern = pattern.trim();
    let mime = mime.trim();
    if pattern.eq_ignore_ascii_case(mime) || pattern == "*/*" {
        return true;
    }
    if let Some(kind) = pattern.strip_suffix("/*") {
        return mime
            .split('/')
            .next()
            .is_some_and(|candidate| candidate.eq_ignore_ascii_case(kind));
    }
    if let Some(kind) = mime.strip_suffix("/*") {
        return pattern
            .split('/')
            .next()
            .is_some_and(|candidate| candidate.eq_ignore_ascii_case(kind));
    }
    false
}

/// Split one `Exec=` value into raw arguments and respect quotes.
///
/// The splitter accepts double quotes, single quotes, and backslash escapes.
fn split_exec(exec: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut chars = exec.chars();
    while let Some(ch) = chars.next() {
        match ch {
            ' ' | '\t' | '\n' => {
                if in_token {
                    tokens.push(std::mem::take(&mut current));
                    in_token = false;
                }
            }
            '"' => {
                in_token = true;
                read_double_quoted(&mut chars, &mut current);
            }
            '\'' => {
                in_token = true;
                read_single_quoted(&mut chars, &mut current);
            }
            '\\' => {
                in_token = true;
                current.push(chars.next().unwrap_or('\\'));
            }
            _ => {
                in_token = true;
                current.push(ch);
            }
        }
    }
    if in_token {
        tokens.push(current);
    }
    tokens
}

/// Read the body of one double-quoted argument token.
fn read_double_quoted(chars: &mut std::str::Chars<'_>, current: &mut String) {
    while let Some(inner) = chars.next() {
        match inner {
            '"' => break,
            '\\' => current.push(chars.next().unwrap_or('\\')),
            _ => current.push(inner),
        }
    }
}

/// Read the body of one single-quoted argument token.
fn read_single_quoted(chars: &mut std::str::Chars<'_>, current: &mut String) {
    for inner in chars.by_ref() {
        if inner == '\'' {
            break;
        }
        current.push(inner);
    }
}

/// Expand the field codes of one `Exec=` value for one path.
///
/// `%f`, `%F`, `%u`, and `%U` become the path. `%%` becomes one `%`. The
/// expansion drops other field codes such as `%i`, `%c`, and `%k`.
pub fn expand_exec(exec: &str, path: &Path) -> Vec<String> {
    let path_text = path.to_string_lossy();
    let mut args = Vec::new();
    for token in split_exec(exec) {
        let expanded = expand_token(&token, &path_text);
        if expanded.is_empty() && !token.is_empty() {
            continue;
        }
        args.push(expanded);
    }
    args
}

/// Expand the field codes of one argument token.
fn expand_token(token: &str, path: &str) -> String {
    let mut expanded = String::new();
    let mut chars = token.chars();
    while let Some(ch) = chars.next() {
        if ch != '%' {
            expanded.push(ch);
            continue;
        }
        match chars.next() {
            Some('f' | 'F' | 'u' | 'U') => expanded.push_str(path),
            Some('%') => expanded.push('%'),
            Some(_) => {}
            None => expanded.push('%'),
        }
    }
    expanded
}

/// Launch one desktop application for one path without a wait.
///
/// The call starts the program with detached standard streams. It returns
/// after the program starts and does not wait for the program to exit.
pub fn launch_desktop_app(app: &DesktopApp, path: &Path) -> Result<()> {
    let mut args = expand_exec(&app.exec, path);
    if args.is_empty() {
        return Err(BowerError::parse(format!(
            "the desktop entry {} has no command",
            app.id
        )));
    }
    let program = args.remove(0);
    let child = Command::new(&program)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| {
            let mut mapped = BowerError::from(error);
            mapped.message = format!("cannot start {program}: {}", mapped.message);
            mapped
        })?;
    let child = Arc::new(Mutex::new(Some(child)));
    let reaper_child = Arc::clone(&child);
    let spawned = std::thread::Builder::new()
        .name("bower-desktop-reaper".to_string())
        .spawn(move || reap_child(reaper_child));
    if spawned.is_err() {
        // A failed reaper start waits here instead of leaving a zombie.
        reap_child(child);
    }
    Ok(())
}

/// Wait for one detached child in the reaper thread (R-6).
fn reap_child(child: Arc<Mutex<Option<Child>>>) {
    if let Ok(mut slot) = child.lock()
        && let Some(mut process) = slot.take()
    {
        let _ = process.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bower_shared::ErrorKind;
    use std::time::{Duration, Instant};

    fn write_file(path: &Path, text: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("the parent folder creation succeeds");
        }
        std::fs::write(path, text).expect("the fixture write succeeds");
    }

    fn app(id: &str, name: &str, exec: &str) -> DesktopApp {
        DesktopApp {
            id: id.to_string(),
            name: name.to_string(),
            exec: exec.to_string(),
        }
    }

    #[test]
    fn apps_for_mime_in_matches_exact_and_wildcard_types() {
        let dir = tempfile::tempdir().expect("the tempdir call succeeds");
        let apps = dir.path().join("apps");
        write_file(
            &apps.join("editor.desktop"),
            "[Desktop Entry]\nType=Application\nName=Editor\nExec=editor %f\nMimeType=text/plain;text/x-rust;\n",
        );
        write_file(
            &apps.join("image.desktop"),
            "[Desktop Entry]\nName=Image View\nExec=viewer %f\nMimeType=image/*;\n",
        );
        write_file(
            &apps.join("pdf.desktop"),
            "[Desktop Entry]\nName=PDF View\nExec=pdf %f\nMimeType=application/pdf;\n",
        );
        let app_dirs = vec![apps];
        assert_eq!(
            apps_for_mime_in("text/plain", &app_dirs, &[]),
            vec![app("editor.desktop", "Editor", "editor %f")]
        );
        assert_eq!(
            apps_for_mime_in("image/png", &app_dirs, &[]),
            vec![app("image.desktop", "Image View", "viewer %f")]
        );
        assert_eq!(
            apps_for_mime_in("application/pdf", &app_dirs, &[]),
            vec![app("pdf.desktop", "PDF View", "pdf %f")]
        );
        assert!(apps_for_mime_in("video/mp4", &app_dirs, &[]).is_empty());
    }

    #[test]
    fn apps_for_mime_in_skips_no_display_and_hidden_entries() {
        let dir = tempfile::tempdir().expect("the tempdir call succeeds");
        let apps = dir.path().join("apps");
        write_file(
            &apps.join("hidden.desktop"),
            "[Desktop Entry]\nName=Hidden\nExec=hidden %f\nMimeType=text/plain;\nNoDisplay=true\n",
        );
        write_file(
            &apps.join("hidden-two.desktop"),
            "[Desktop Entry]\nName=Hidden Two\nExec=hidden-two %f\nMimeType=text/plain;\nHidden=true\n",
        );
        write_file(
            &apps.join("shown.desktop"),
            "[Desktop Entry]\nName=Shown\nExec=shown %f\nMimeType=text/plain;\nNoDisplay=false\n",
        );
        assert_eq!(
            apps_for_mime_in("text/plain", &[apps], &[]),
            vec![app("shown.desktop", "Shown", "shown %f")]
        );
    }

    #[test]
    fn apps_for_mime_in_orders_defaults_then_added_then_matches() {
        let dir = tempfile::tempdir().expect("the tempdir call succeeds");
        let apps = dir.path().join("apps");
        for name in ["a", "b", "c", "d"] {
            write_file(
                &apps.join(format!("{name}.desktop")),
                &format!("[Desktop Entry]\nName={name}\nExec={name} %f\nMimeType=text/plain;\n"),
            );
        }
        let mimeapps = dir.path().join("mimeapps.list");
        write_file(
            &mimeapps,
            "[Default Applications]\ntext/plain=b.desktop;\n\n[Added Associations]\ntext/plain=a.desktop;\n\n[Removed Associations]\ntext/plain=d.desktop;\n",
        );
        let result = apps_for_mime_in("text/plain", &[apps], &[mimeapps]);
        let ids: Vec<&str> = result.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, vec!["b.desktop", "a.desktop", "c.desktop"]);
    }

    #[test]
    fn apps_for_mime_in_reads_a_default_entry_without_a_mime_type() {
        let dir = tempfile::tempdir().expect("the tempdir call succeeds");
        let apps = dir.path().join("apps");
        write_file(
            &apps.join("browser.desktop"),
            "[Desktop Entry]\nName=Browser\nExec=browser %u\n",
        );
        let mimeapps = dir.path().join("mimeapps.list");
        write_file(
            &mimeapps,
            "[Default Applications]\ntext/html=browser.desktop;\n",
        );
        assert_eq!(
            apps_for_mime_in("text/html", &[apps], &[mimeapps]),
            vec![app("browser.desktop", "Browser", "browser %u")]
        );
    }

    #[test]
    fn a_malformed_high_precedence_file_does_not_hide_a_valid_lower_one() {
        let high = tempfile::tempdir().unwrap();
        let low = tempfile::tempdir().unwrap();
        std::fs::write(
            high.path().join("editor.desktop"),
            "[Desktop Entry]\nName=\nExec=\n",
        )
        .unwrap();
        std::fs::write(
            low.path().join("editor.desktop"),
            "[Desktop Entry]\nType=Application\nName=Editor\nExec=editor %f\nMimeType=text/plain;\n",
        )
        .unwrap();
        let apps = apps_for_mime_in(
            "text/plain",
            &[high.path().to_path_buf(), low.path().to_path_buf()],
            &[],
        );
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].name, "Editor");
    }

    #[test]
    fn apps_for_mime_in_deduplicates_ids_and_prefers_the_first_app_dir() {
        let dir = tempfile::tempdir().expect("the tempdir call succeeds");
        let high = dir.path().join("high");
        let low = dir.path().join("low");
        write_file(
            &high.join("editor.desktop"),
            "[Desktop Entry]\nName=High Editor\nExec=high %f\nMimeType=text/plain;\n",
        );
        write_file(
            &low.join("editor.desktop"),
            "[Desktop Entry]\nName=Low Editor\nExec=low %f\nMimeType=text/plain;\n",
        );
        write_file(
            &low.join("other.desktop"),
            "[Desktop Entry]\nName=Other\nExec=other %f\nMimeType=text/plain;\n",
        );
        let mimeapps = dir.path().join("mimeapps.list");
        write_file(
            &mimeapps,
            "[Default Applications]\ntext/plain=editor.desktop;editor.desktop;\n[Added Associations]\ntext/plain=editor.desktop;other.desktop;\n",
        );
        let result = apps_for_mime_in("text/plain", &[high, low], &[mimeapps]);
        assert_eq!(
            result,
            vec![
                app("editor.desktop", "High Editor", "high %f"),
                app("other.desktop", "Other", "other %f"),
            ]
        );
    }

    #[test]
    fn apps_for_mime_in_reads_nested_desktop_files_by_desktop_id() {
        let dir = tempfile::tempdir().expect("the tempdir call succeeds");
        let apps = dir.path().join("apps");
        write_file(
            &apps.join("vendor").join("tool.desktop"),
            "[Desktop Entry]\nName=Tool\nExec=tool %f\nMimeType=text/plain;\n",
        );
        let mimeapps = dir.path().join("mimeapps.list");
        write_file(
            &mimeapps,
            "[Default Applications]\ntext/plain=vendor-tool.desktop;\n",
        );
        assert_eq!(
            apps_for_mime_in("text/plain", &[apps], &[mimeapps]),
            vec![app("vendor-tool.desktop", "Tool", "tool %f")]
        );
    }

    #[test]
    fn apps_for_mime_in_ignores_missing_fixture_paths() {
        let dir = tempfile::tempdir().expect("the tempdir call succeeds");
        let missing_apps = dir.path().join("missing-apps");
        let missing_mimeapps = dir.path().join("missing-mimeapps.list");
        assert!(apps_for_mime_in("text/plain", &[missing_apps], &[missing_mimeapps]).is_empty());
    }

    #[test]
    fn apps_for_mime_rejects_an_empty_type() {
        assert!(apps_for_mime("  ").is_empty());
    }

    #[test]
    fn expand_exec_respects_quotes_and_expands_field_codes() {
        let path = Path::new("/tmp/a file.txt");
        let args = expand_exec(
            "\"/opt/my app/run\" --title \"My App\" %f %i %c %k %U %% %F",
            path,
        );
        assert_eq!(
            args,
            vec![
                "/opt/my app/run",
                "--title",
                "My App",
                "/tmp/a file.txt",
                "/tmp/a file.txt",
                "%",
                "/tmp/a file.txt",
            ]
        );
    }

    #[test]
    fn expand_exec_handles_single_quotes_and_embedded_codes() {
        let path = Path::new("/tmp/note.md");
        let args = expand_exec("editor 'my notes' --file=%f %u", path);
        assert_eq!(
            args,
            vec!["editor", "my notes", "--file=/tmp/note.md", "/tmp/note.md"]
        );
    }

    #[test]
    fn expand_exec_removes_a_token_that_holds_only_stripped_codes() {
        let path = Path::new("/tmp/note.md");
        assert_eq!(
            expand_exec("editor %i %k --open", path),
            vec!["editor", "--open"]
        );
    }

    #[test]
    fn launch_desktop_app_runs_the_command_without_a_wait() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().expect("the tempdir call succeeds");
        let script = dir.path().join("launch.sh");
        let marker = dir.path().join("marker.txt");
        let target = dir.path().join("note.txt");
        write_file(&script, "#!/bin/sh\nprintf '%s' \"$2\" > \"$1\"\n");
        let mut permissions = std::fs::metadata(&script)
            .expect("the script metadata read succeeds")
            .permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&script, permissions).expect("the chmod call succeeds");
        write_file(&target, "data");
        let exec = format!("\"{}\" \"{}\" %f", script.display(), marker.display());
        let application = app("launch.desktop", "Launch", &exec);
        launch_desktop_app(&application, &target).expect("the launch call succeeds");
        let expected = target.to_string_lossy().into_owned();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let matches = std::fs::read_to_string(&marker).is_ok_and(|text| text == expected);
            if matches {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the launched script did not write the marker"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn launch_desktop_app_reports_a_missing_program() {
        let dir = tempfile::tempdir().expect("the tempdir call succeeds");
        let target = dir.path().join("note.txt");
        let application = app(
            "missing.desktop",
            "Missing",
            "/nonexistent/bower-desktop-program %f",
        );
        let error = launch_desktop_app(&application, &target).expect_err("the launch call fails");
        assert_eq!(error.kind, ErrorKind::NotFound);
    }

    #[test]
    fn launch_desktop_app_reports_an_empty_command() {
        let dir = tempfile::tempdir().expect("the tempdir call succeeds");
        let target = dir.path().join("note.txt");
        let application = app("empty.desktop", "Empty", "   ");
        let error = launch_desktop_app(&application, &target).expect_err("the launch call fails");
        assert_eq!(error.kind, ErrorKind::Parse);
    }
}
