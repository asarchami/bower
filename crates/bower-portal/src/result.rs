//! Build the `a{sv}` result map of one FileChooser method (R-225 to R-227,
//! R-238, AG-34, AG-38, D-227, D-231).
//!
//! The map holds host `file://` URIs and no sandbox export (D-223). A
//! non-local accepted path drops. Save modes return paths only and create no
//! file (D-227).

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};

use bower_core::{
    Filter, FilterKind, MAX_LIST_ITEMS, MAX_TEXT_BYTES, PickerMode, PickerOutcome,
    unique_file_name, valid_file_name,
};
use bower_fs::{Local, Storage};
use bower_shared::Location;
use bower_shared::uri::file_uri;
use zbus::zvariant::{OwnedValue, Value};

use crate::request::RequestError;

/// Build the result vardict of one picker outcome (R-226, R-227, R-238).
///
/// An accepted result fills the map for the selected mode:
///
/// - `Open` returns `uris`, `choices`, the selected `current_filter` when it
///   is present, and `writable` from the write permission of every accepted
///   path.
/// - `Save` returns exactly one URI, `choices`, and the selected
///   `current_filter` when it is present.
/// - `SaveFiles` expects exactly one selected folder in the accepted paths. It
///   returns one URI per input file name in input order and `choices`. It
///   omits `current_filter`.
///
/// A non-local accepted path drops before the mode shape check. An accepted
/// result with no local path fails. A `SaveFiles` name that exists in the
/// folder, or that an earlier name in the call took, gets a free name from
/// [`unique_file_name`]. A cancelled outcome gives an empty map. A failed
/// outcome gives a [`RequestError`] with the failure reason.
pub fn result_map(
    outcome: PickerOutcome,
    mode: &PickerMode,
) -> Result<HashMap<String, OwnedValue>, RequestError> {
    match outcome {
        accepted @ PickerOutcome::Accepted { .. } => accepted_map(accepted, mode),
        PickerOutcome::Cancelled => Ok(HashMap::new()),
        PickerOutcome::Failed(reason) => Err(RequestError::new(reason)),
    }
}

/// Build the map of one accepted selection.
fn accepted_map(
    outcome: PickerOutcome,
    mode: &PickerMode,
) -> Result<HashMap<String, OwnedValue>, RequestError> {
    let PickerOutcome::Accepted {
        paths,
        choices,
        current_filter,
    } = outcome
    else {
        return Ok(HashMap::new());
    };
    let locals: Vec<Location> = paths
        .into_iter()
        .filter(|at| file_uri(at).is_some())
        .collect();
    match mode {
        PickerMode::Open { .. } => open_map(&locals, choices, current_filter),
        PickerMode::Save { .. } => save_map(&locals, choices, current_filter),
        PickerMode::SaveFiles { files } => save_files_map(&locals, choices, files),
    }
}

/// Build the map of one accepted `Open` selection.
fn open_map(
    locals: &[Location],
    choices: Vec<(String, String)>,
    current_filter: Option<Filter>,
) -> Result<HashMap<String, OwnedValue>, RequestError> {
    let uris = open_uris(locals)?;
    let mut map = HashMap::new();
    insert_uris_and_choices(&mut map, uris, choices)?;
    insert_current_filter(&mut map, current_filter)?;
    let writable = locals.iter().all(|at| bower_fs::is_writable(&at.path));
    map.insert("writable".to_string(), OwnedValue::from(writable));
    Ok(map)
}

/// Build the map of one accepted `Save` selection.
fn save_map(
    locals: &[Location],
    choices: Vec<(String, String)>,
    current_filter: Option<Filter>,
) -> Result<HashMap<String, OwnedValue>, RequestError> {
    let uris = save_uri(locals)?;
    let mut map = HashMap::new();
    insert_uris_and_choices(&mut map, uris, choices)?;
    insert_current_filter(&mut map, current_filter)?;
    Ok(map)
}

/// Build the map of one accepted `SaveFiles` selection.
fn save_files_map(
    locals: &[Location],
    choices: Vec<(String, String)>,
    files: &[OsString],
) -> Result<HashMap<String, OwnedValue>, RequestError> {
    validate_result_files(files)?;
    if locals.is_empty() {
        return Err(RequestError::new("the accepted result holds no local URI"));
    }
    if locals.len() != 1 {
        return Err(RequestError::new("SaveFiles expects one selected folder"));
    }
    let uris = save_files_uris(&locals[0], files)?;
    let mut map = HashMap::new();
    insert_uris_and_choices(&mut map, uris, choices)?;
    Ok(map)
}

/// Insert the `uris` and `choices` result keys.
fn insert_uris_and_choices(
    map: &mut HashMap<String, OwnedValue>,
    uris: Vec<String>,
    choices: Vec<(String, String)>,
) -> Result<(), RequestError> {
    map.insert("uris".to_string(), owned(Value::from(uris))?);
    map.insert("choices".to_string(), choices_owned(choices)?);
    Ok(())
}

/// Insert the `current_filter` result key when one filter is selected.
fn insert_current_filter(
    map: &mut HashMap<String, OwnedValue>,
    current_filter: Option<Filter>,
) -> Result<(), RequestError> {
    if let Some(filter) = current_filter {
        map.insert("current_filter".to_string(), filter_owned(&filter)?);
    }
    Ok(())
}

/// The URIs of an accepted `OpenFile` result.
fn open_uris(locals: &[Location]) -> Result<Vec<String>, RequestError> {
    if locals.is_empty() {
        return Err(RequestError::new("the accepted result holds no local URI"));
    }
    locals
        .iter()
        .map(|at| file_uri(at).ok_or_else(|| RequestError::new("an accepted path is not local")))
        .collect()
}

/// The one URI of an accepted `SaveFile` result.
fn save_uri(locals: &[Location]) -> Result<Vec<String>, RequestError> {
    if locals.is_empty() {
        return Err(RequestError::new("the accepted result holds no local URI"));
    }
    if locals.len() != 1 {
        return Err(RequestError::new("SaveFile expects exactly one path"));
    }
    let uri =
        file_uri(&locals[0]).ok_or_else(|| RequestError::new("the accepted path is not local"))?;
    Ok(vec![uri])
}

/// Check one `SaveFiles` file name list before it becomes URIs.
fn validate_result_files(files: &[OsString]) -> Result<(), RequestError> {
    if files.is_empty() {
        return Err(RequestError::new(
            "SaveFiles expects at least one file name",
        ));
    }
    if files.len() > MAX_LIST_ITEMS {
        return Err(RequestError::new(format!(
            "SaveFiles exceeds {MAX_LIST_ITEMS} file names"
        )));
    }
    if !files.iter().all(|name| valid_file_name(name)) {
        return Err(RequestError::new(
            "SaveFiles input holds an invalid file name",
        ));
    }
    Ok(())
}

/// Build one URI per `SaveFiles` input name in input order (R-227, AG-34).
///
/// A name that exists in the selected folder, or that an earlier name in this
/// call took, gets a free name from [`unique_file_name`]. The call reads the
/// target paths and creates no file (D-227).
fn save_files_uris(folder: &Location, files: &[OsString]) -> Result<Vec<String>, RequestError> {
    let storage = Local::new();
    let mut chosen: HashSet<OsString> = HashSet::with_capacity(files.len());
    let mut uris = Vec::with_capacity(files.len());
    for name in files {
        let unique = unique_file_name(name, &|candidate: &OsStr| {
            chosen.contains(candidate) || storage.stat(&folder.join(candidate)).is_ok()
        });
        let target = folder.join(&unique);
        let uri = file_uri(&target)
            .ok_or_else(|| RequestError::new("a SaveFiles target is not local"))?;
        chosen.insert(unique);
        uris.push(uri);
    }
    Ok(uris)
}

/// Encode one list of choice pairs and check its caps.
fn choices_owned(choices: Vec<(String, String)>) -> Result<OwnedValue, RequestError> {
    if choices.len() > MAX_LIST_ITEMS {
        return Err(RequestError::new(format!(
            "result choices exceeds {MAX_LIST_ITEMS} items"
        )));
    }
    for (id, value) in &choices {
        check_result_text("choices", id)?;
        check_result_text("choices", value)?;
    }
    owned(Value::from(choices))
}

/// Encode one full `current_filter` as `(sa(us))`.
fn filter_owned(filter: &Filter) -> Result<OwnedValue, RequestError> {
    check_result_text("current_filter", &filter.name)?;
    if filter.patterns.len() > MAX_LIST_ITEMS {
        return Err(RequestError::new(format!(
            "result current_filter exceeds {MAX_LIST_ITEMS} patterns"
        )));
    }
    let mut patterns = Vec::with_capacity(filter.patterns.len());
    for pattern in &filter.patterns {
        check_result_text("current_filter", &pattern.pattern)?;
        let kind: u32 = match pattern.kind {
            FilterKind::Glob => 0,
            FilterKind::Mime => 1,
        };
        patterns.push((kind, pattern.pattern.clone()));
    }
    owned(Value::from((filter.name.clone(), patterns)))
}

/// Turn one constructed value into an owned variant value.
fn owned(value: Value<'static>) -> Result<OwnedValue, RequestError> {
    OwnedValue::try_from(value)
        .map_err(|error| RequestError::new(format!("result value does not encode: {error}")))
}

/// Check one result text field against the text cap.
fn check_result_text(field: &str, text: &str) -> Result<(), RequestError> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(RequestError::new(format!(
            "result {field} exceeds {MAX_TEXT_BYTES} bytes"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use bower_core::FilterPattern;
    use bower_shared::Scheme;
    use bower_shared::uri::percent_encode_path;

    use super::*;
    use crate::test_support::take;

    fn filter_of(name: &str, pattern: &str) -> Filter {
        Filter {
            name: name.to_string(),
            patterns: vec![FilterPattern {
                kind: FilterKind::Glob,
                pattern: pattern.to_string(),
            }],
        }
    }

    fn remote(path: &str) -> Location {
        Location::from_parts(
            Scheme::Ssh {
                destination: "host".to_string(),
                session: bower_shared::UNBOUND,
            },
            PathBuf::from(path),
        )
    }

    fn accepted(
        paths: Vec<Location>,
        choices: Vec<(String, String)>,
        current_filter: Option<Filter>,
    ) -> PickerOutcome {
        PickerOutcome::Accepted {
            paths,
            choices,
            current_filter,
        }
    }

    /// One temporary folder with a drop cleanup. The path holds only
    /// unreserved URI bytes so a test can write the expected URI.
    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new(label: &str) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "bower-portal-{label}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self { path }
        }

        fn at(&self) -> Location {
            Location::new_local(&self.path)
        }

        fn encoded(&self) -> String {
            percent_encode_path(self.path.as_os_str().as_bytes())
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    /// Build the map of one accepted `Open` result for one local path.
    fn open_result(
        path: &Path,
        directory: bool,
    ) -> Result<HashMap<String, OwnedValue>, RequestError> {
        let mode = PickerMode::Open {
            multiple: false,
            directory,
        };
        result_map(
            accepted(vec![Location::new_local(path)], Vec::new(), None),
            &mode,
        )
    }

    #[test]
    fn open_result_has_uris_choices_filter_and_writable() -> Result<(), Box<dyn std::error::Error>>
    {
        let temp = TestDir::new("open");
        let first = temp.path.join("a.txt");
        let second = temp.path.join("b c.txt");
        std::fs::write(&first, b"a")?;
        std::fs::write(&second, b"b")?;
        let mode = PickerMode::Open {
            multiple: true,
            directory: false,
        };
        let filter = filter_of("Text", "*.txt");
        let outcome = accepted(
            vec![Location::new_local(&first), Location::new_local(&second)],
            vec![("format".to_string(), "pdf".to_string())],
            Some(filter),
        );
        let base = temp.encoded();
        let mut map = result_map(outcome, &mode)?;
        assert_eq!(
            take::<Vec<String>>(&mut map, "uris"),
            vec![
                format!("file://{base}/a.txt"),
                format!("file://{base}/b%20c.txt"),
            ]
        );
        assert!(take::<bool>(&mut map, "writable"));
        assert_eq!(
            take::<Vec<(String, String)>>(&mut map, "choices"),
            vec![("format".to_string(), "pdf".to_string())]
        );
        assert_eq!(
            take::<(String, Vec<(u32, String)>)>(&mut map, "current_filter"),
            ("Text".to_string(), vec![(0u32, "*.txt".to_string())])
        );
        assert!(map.is_empty());
        Ok(())
    }

    #[test]
    fn open_result_omits_an_absent_current_filter() -> Result<(), Box<dyn std::error::Error>> {
        let temp = TestDir::new("filter");
        let file = temp.path.join("a.txt");
        std::fs::write(&file, b"a")?;
        let base = temp.encoded();
        let mut map = open_result(&file, false)?;
        assert_eq!(
            take::<Vec<String>>(&mut map, "uris"),
            vec![format!("file://{base}/a.txt")]
        );
        assert!(take::<Vec<(String, String)>>(&mut map, "choices").is_empty());
        assert!(!map.contains_key("current_filter"));
        assert!(take::<bool>(&mut map, "writable"));
        assert!(map.is_empty());
        Ok(())
    }

    #[test]
    fn open_result_drops_non_local_paths() {
        let mode = PickerMode::Open {
            multiple: true,
            directory: false,
        };
        let outcome = accepted(
            vec![remote("/far/a.txt"), Location::new_local("/tmp/b.txt")],
            Vec::new(),
            None,
        );
        let mut map = result_map(outcome, &mode).unwrap();
        assert_eq!(
            take::<Vec<String>>(&mut map, "uris"),
            vec!["file:///tmp/b.txt"]
        );
        let outcome = accepted(vec![remote("/far/a.txt")], Vec::new(), None);
        assert!(result_map(outcome, &mode).is_err());
    }

    #[test]
    fn open_result_encodes_non_utf8_path_bytes() {
        let mode = PickerMode::Open {
            multiple: false,
            directory: false,
        };
        let path = PathBuf::from(OsString::from_vec(b"/tmp/\xffa".to_vec()));
        let outcome = accepted(vec![Location::new_local(path)], Vec::new(), None);
        let mut map = result_map(outcome, &mode).unwrap();
        assert_eq!(
            take::<Vec<String>>(&mut map, "uris"),
            vec!["file:///tmp/%FFa"]
        );
    }

    fn effective_uid_is_root() -> bool {
        std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|status| {
                status.lines().find_map(|line| {
                    let rest = line.strip_prefix("Uid:")?;
                    rest.split_whitespace()
                        .nth(1)
                        .map(|effective| effective == "0")
                })
            })
            .unwrap_or(false)
    }

    #[test]
    fn open_result_sets_writable_true_for_a_writable_temp_file()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = TestDir::new("writable");
        let file = temp.path.join("file.txt");
        std::fs::write(&file, b"data")?;
        let base = temp.encoded();
        let mut map = open_result(&file, false)?;
        assert_eq!(
            take::<Vec<String>>(&mut map, "uris"),
            vec![format!("file://{base}/file.txt")]
        );
        assert!(take::<bool>(&mut map, "writable"));
        assert!(take::<Vec<(String, String)>>(&mut map, "choices").is_empty());
        assert!(map.is_empty());
        Ok(())
    }

    #[test]
    fn open_result_sets_writable_false_for_a_read_only_file_or_directory()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = TestDir::new("readonly");
        let file = temp.path.join("readonly.txt");
        std::fs::write(&file, b"data")?;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444))?;
        let mut map = open_result(&file, false)?;
        let writable = take::<bool>(&mut map, "writable");
        if !effective_uid_is_root() {
            assert!(!writable, "a read-only file gives writable false");
        }
        let directory = temp.path.join("readonly");
        std::fs::create_dir(&directory)?;
        std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o555))?;
        let mut map = open_result(&directory, true)?;
        let writable = take::<bool>(&mut map, "writable");
        std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o755))?;
        if !effective_uid_is_root() {
            assert!(!writable, "a read-only directory gives writable false");
        }
        Ok(())
    }

    #[test]
    fn save_result_returns_exactly_one_uri() {
        let mode = PickerMode::Save {
            current_name: None,
            current_folder: None,
            current_file: None,
        };
        let filter = filter_of("Text", "*.txt");
        let outcome = accepted(
            vec![Location::new_local("/tmp/out.txt")],
            vec![("id".to_string(), "value".to_string())],
            Some(filter),
        );
        let mut map = result_map(outcome, &mode).unwrap();
        assert_eq!(
            take::<Vec<String>>(&mut map, "uris"),
            vec!["file:///tmp/out.txt"]
        );
        assert_eq!(
            take::<Vec<(String, String)>>(&mut map, "choices"),
            vec![("id".to_string(), "value".to_string())]
        );
        assert_eq!(
            take::<(String, Vec<(u32, String)>)>(&mut map, "current_filter"),
            ("Text".to_string(), vec![(0u32, "*.txt".to_string())])
        );
        assert!(map.is_empty());
    }

    #[test]
    fn save_result_drops_non_local_paths_and_requires_one() {
        let mode = PickerMode::Save {
            current_name: None,
            current_folder: None,
            current_file: None,
        };
        let outcome = accepted(
            vec![remote("/far/out.txt"), Location::new_local("/tmp/out.txt")],
            Vec::new(),
            None,
        );
        let mut map = result_map(outcome, &mode).unwrap();
        assert_eq!(
            take::<Vec<String>>(&mut map, "uris"),
            vec!["file:///tmp/out.txt"]
        );
        let second = accepted(
            vec![
                Location::new_local("/tmp/a.txt"),
                Location::new_local("/tmp/b.txt"),
            ],
            Vec::new(),
            None,
        );
        assert!(result_map(second, &mode).is_err());
        let none = accepted(vec![remote("/far/out.txt")], Vec::new(), None);
        assert!(result_map(none, &mode).is_err());
        let omitted = accepted(vec![Location::new_local("/tmp/out.txt")], Vec::new(), None);
        let map = result_map(omitted, &mode).unwrap();
        assert!(!map.contains_key("current_filter"));
        assert!(!map.contains_key("writable"));
    }

    #[test]
    fn save_files_result_uses_input_order_and_keep_both_name() {
        let temp = TestDir::new("order");
        std::fs::write(temp.path.join("notes.txt"), b"old").unwrap();
        std::fs::write(temp.path.join("notes (1).txt"), b"old").unwrap();
        let mode = PickerMode::SaveFiles {
            files: vec![
                OsString::from("notes.txt"),
                OsString::from("tree.txt"),
                OsString::from("notes.txt"),
            ],
        };
        let outcome = accepted(
            vec![temp.at()],
            Vec::new(),
            Some(filter_of("Text", "*.txt")),
        );
        let mut map = result_map(outcome, &mode).unwrap();
        let base = temp.encoded();
        assert_eq!(
            take::<Vec<String>>(&mut map, "uris"),
            vec![
                format!("file://{base}/notes%20%282%29.txt"),
                format!("file://{base}/tree.txt"),
                format!("file://{base}/notes%20%283%29.txt"),
            ]
        );
        assert_eq!(
            take::<Vec<(String, String)>>(&mut map, "choices"),
            Vec::new()
        );
        assert!(!map.contains_key("current_filter"));
        assert!(!map.contains_key("writable"));
        assert!(std::fs::symlink_metadata(temp.path.join("notes (2).txt")).is_err());
        assert!(std::fs::symlink_metadata(temp.path.join("tree.txt")).is_err());
        assert!(std::fs::symlink_metadata(temp.path.join("notes (3).txt")).is_err());
        assert_eq!(std::fs::read(temp.path.join("notes.txt")).unwrap(), b"old");
    }

    #[test]
    fn save_files_duplicate_names_get_unique_uris() {
        let temp = TestDir::new("duplicate");
        let mode = PickerMode::SaveFiles {
            files: vec![OsString::from("a.txt"), OsString::from("a.txt")],
        };
        let outcome = accepted(vec![temp.at()], Vec::new(), None);
        let mut map = result_map(outcome, &mode).unwrap();
        let base = temp.encoded();
        assert_eq!(
            take::<Vec<String>>(&mut map, "uris"),
            vec![
                format!("file://{base}/a.txt"),
                format!("file://{base}/a%20%281%29.txt"),
            ]
        );
        assert!(std::fs::symlink_metadata(temp.path.join("a.txt")).is_err());
        assert!(std::fs::symlink_metadata(temp.path.join("a (1).txt")).is_err());
    }

    #[test]
    fn save_files_keeps_non_utf8_name_bytes_in_the_uri() {
        let temp = TestDir::new("nonutf8");
        let mode = PickerMode::SaveFiles {
            files: vec![OsString::from_vec(b"na\xffme".to_vec())],
        };
        let outcome = accepted(vec![temp.at()], Vec::new(), None);
        let mut map = result_map(outcome, &mode).unwrap();
        let base = temp.encoded();
        assert_eq!(
            take::<Vec<String>>(&mut map, "uris"),
            vec![format!("file://{base}/na%FFme")]
        );
    }

    #[test]
    fn save_files_result_requires_one_local_folder() {
        let temp = TestDir::new("folder");
        let mode = PickerMode::SaveFiles {
            files: vec![OsString::from("a.txt")],
        };
        assert!(result_map(accepted(Vec::new(), Vec::new(), None), &mode).is_err());
        assert!(result_map(accepted(vec![remote("/far")], Vec::new(), None), &mode).is_err());
        let two = accepted(
            vec![temp.at(), Location::new_local("/tmp")],
            Vec::new(),
            None,
        );
        assert!(result_map(two, &mode).is_err());
        let mixed = accepted(vec![remote("/far"), temp.at()], Vec::new(), None);
        let mut map = result_map(mixed, &mode).unwrap();
        let base = temp.encoded();
        assert_eq!(
            take::<Vec<String>>(&mut map, "uris"),
            vec![format!("file://{base}/a.txt")]
        );
    }

    #[test]
    fn save_files_result_rejects_bad_mode_files() {
        let temp = TestDir::new("badfiles");
        let empty = PickerMode::SaveFiles { files: Vec::new() };
        assert!(result_map(accepted(vec![temp.at()], Vec::new(), None), &empty).is_err());
        let bad = PickerMode::SaveFiles {
            files: vec![OsString::from("../a.txt")],
        };
        assert!(result_map(accepted(vec![temp.at()], Vec::new(), None), &bad).is_err());
        let many = PickerMode::SaveFiles {
            files: vec![OsString::from("a.txt"); MAX_LIST_ITEMS + 1],
        };
        assert!(result_map(accepted(vec![temp.at()], Vec::new(), None), &many).is_err());
    }

    #[test]
    fn cancelled_gives_empty_map_and_failed_gives_error() {
        let mode = PickerMode::Open {
            multiple: false,
            directory: false,
        };
        let map = result_map(PickerOutcome::Cancelled, &mode).unwrap();
        assert!(map.is_empty());
        let error = result_map(PickerOutcome::Failed("disk error".to_string()), &mode).unwrap_err();
        assert_eq!(error.reason, "disk error");
    }
}
