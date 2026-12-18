//! Decode of one FileChooser method call into a [`PickerRequest`] (R-225 to
//! R-227, R-237, R-238, AG-33, D-221, D-231).
//!
//! The decode reads the options of the selected mode and returns one pure
//! request for the picker UI. It checks every type, cap, and file name before a
//! window opens. An unknown option key and an option of another mode drop.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

use bower_core::{
    Choice, ChoiceKind, Filter, FilterKind, FilterPattern, MAX_LIST_ITEMS, MAX_PATH_BYTES,
    MAX_TEXT_BYTES, PickerMode, PickerRequest, valid_file_name,
};
use bower_shared::{Location, Scheme};
use zbus::zvariant::OwnedValue;

/// The failure of one bad option or one bad result (R-237, AG-33).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestError {
    /// The failure text for the service reply.
    pub reason: String,
}

impl RequestError {
    /// Build one failure with its text.
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl fmt::Display for RequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for RequestError {}

/// Decode one FileChooser call into a pure picker request (R-226, R-227,
/// R-237, R-238).
///
/// `mode` selects the FileChooser method and holds its starting field values.
/// The options fill or override the mode fields:
///
/// - `Open` options `multiple` and `directory` override the two mode flags.
/// - `Save` options `current_name`, `current_folder`, and `current_file`
///   override the three mode fields.
/// - `SaveFiles` option `files` overrides the mode file names.
///
/// An absent mode option keeps the value passed in `mode`. The caller passes
/// the portal defaults: `modal=true`, `multiple=false`, `directory=false`, and
/// empty save fields.
///
/// The `current_folder` option exists in all three methods. The decode keeps
/// it in [`PickerRequest::current_folder`] for every mode (R-238, D-237). An
/// empty or relative folder or file path becomes `None` so the UI starts at
/// home (R-238). An empty `current_name` becomes `None`,
/// and a non-empty invalid name fails the request.
///
/// `parent_window` is a method argument, not an option. The decode leaves
/// `PickerRequest::parent_window` as `None`, and the service fills it from the
/// method argument.
///
/// `current_filter` is one full filter. When `filters` is non-empty and holds
/// no equal filter, the decode drops `current_filter` so the UI starts from
/// the first filter (R-238). Unknown keys and options of another mode drop.
pub fn decode_request(
    mode: PickerMode,
    title: &str,
    options: &HashMap<String, OwnedValue>,
) -> Result<PickerRequest, RequestError> {
    check_text("title", title)?;
    let modal = option_bool(options, "modal")?.unwrap_or(true);
    let accept_label = match option_string(options, "accept_label")? {
        Some(label) => {
            check_text("accept_label", &label)?;
            Some(label)
        }
        None => None,
    };
    let filter_mode = matches!(mode, PickerMode::Open { .. } | PickerMode::Save { .. });
    let filters = if filter_mode {
        option_filters(options, "filters")?.unwrap_or_default()
    } else {
        Vec::new()
    };
    let current_filter = if filter_mode {
        option_filter(options, "current_filter")?
    } else {
        None
    };
    let current_filter = match current_filter {
        Some(filter) if !filters.is_empty() && !filters.contains(&filter) => None,
        other => other,
    };
    let choices = option_choices(options, "choices")?.unwrap_or_default();
    let (mode, current_folder) = decode_mode(mode, options)?;
    Ok(PickerRequest {
        mode,
        title: title.to_string(),
        accept_label,
        modal,
        parent_window: None,
        current_folder,
        filters,
        current_filter,
        choices,
    })
}

/// Decode the mode fields and the start folder of one method.
fn decode_mode(
    mode: PickerMode,
    options: &HashMap<String, OwnedValue>,
) -> Result<(PickerMode, Option<Location>), RequestError> {
    match mode {
        PickerMode::Open {
            multiple,
            directory,
        } => decode_open(options, multiple, directory),
        PickerMode::Save {
            current_name,
            current_folder,
            current_file,
        } => decode_save(options, (current_name, current_folder, current_file)),
        PickerMode::SaveFiles { files } => decode_save_files(options, files),
    }
}

/// Decode one Open mode and its start folder.
fn decode_open(
    options: &HashMap<String, OwnedValue>,
    multiple: bool,
    directory: bool,
) -> Result<(PickerMode, Option<Location>), RequestError> {
    let multiple = option_bool(options, "multiple")?.unwrap_or(multiple);
    let directory = option_bool(options, "directory")?.unwrap_or(directory);
    let current_folder = current_folder_option(options, None)?;
    Ok((
        PickerMode::Open {
            multiple,
            directory,
        },
        current_folder,
    ))
}

/// Decode one Save mode and its start folder.
fn decode_save(
    options: &HashMap<String, OwnedValue>,
    start: (Option<String>, Option<Location>, Option<Location>),
) -> Result<(PickerMode, Option<Location>), RequestError> {
    let (current_name, current_folder, current_file) = start;
    let current_name = match option_string(options, "current_name")? {
        Some(name) => decode_save_name("current_name", Some(name))?,
        None => decode_save_name("current_name", current_name)?,
    };
    let current_folder = current_folder_option(options, current_folder)?;
    let current_file = match option_bytes(options, "current_file")? {
        Some(bytes) => file_of_bytes("current_file", bytes)?,
        None => current_file.and_then(sanitize_file),
    };
    Ok((
        PickerMode::Save {
            current_name,
            current_folder: current_folder.clone(),
            current_file,
        },
        current_folder,
    ))
}

/// Decode one SaveFiles mode and its start folder.
fn decode_save_files(
    options: &HashMap<String, OwnedValue>,
    files: Vec<OsString>,
) -> Result<(PickerMode, Option<Location>), RequestError> {
    let current_folder = current_folder_option(options, None)?;
    let files = match option_files(options, "files")? {
        Some(files) => files,
        None => validate_files("files", files)?,
    };
    Ok((PickerMode::SaveFiles { files }, current_folder))
}

/// Decode the `current_folder` option with its mode fallback.
fn current_folder_option(
    options: &HashMap<String, OwnedValue>,
    fallback: Option<Location>,
) -> Result<Option<Location>, RequestError> {
    match option_bytes(options, "current_folder")? {
        Some(bytes) => folder_of_bytes("current_folder", bytes),
        None => Ok(fallback.and_then(sanitize_folder)),
    }
}

/// The clone of one option value.
fn owned_option(
    options: &HashMap<String, OwnedValue>,
    key: &str,
) -> Result<Option<OwnedValue>, RequestError> {
    match options.get(key) {
        Some(value) => value
            .try_clone()
            .map(Some)
            .map_err(|_| RequestError::new(format!("option {key} is not a supported value"))),
        None => Ok(None),
    }
}

/// Decode one boolean option.
fn option_bool(
    options: &HashMap<String, OwnedValue>,
    key: &str,
) -> Result<Option<bool>, RequestError> {
    let Some(value) = owned_option(options, key)? else {
        return Ok(None);
    };
    bool::try_from(value)
        .map(Some)
        .map_err(|_| bad_type(key, "a boolean"))
}

/// Decode one string option.
fn option_string(
    options: &HashMap<String, OwnedValue>,
    key: &str,
) -> Result<Option<String>, RequestError> {
    let Some(value) = owned_option(options, key)? else {
        return Ok(None);
    };
    String::try_from(value)
        .map(Some)
        .map_err(|_| bad_type(key, "a string"))
}

/// Decode one byte-array option.
fn option_bytes(
    options: &HashMap<String, OwnedValue>,
    key: &str,
) -> Result<Option<Vec<u8>>, RequestError> {
    let Some(value) = owned_option(options, key)? else {
        return Ok(None);
    };
    Vec::<u8>::try_from(value)
        .map(Some)
        .map_err(|_| bad_type(key, "a byte array"))
}

/// Decode the `filters` option.
fn option_filters(
    options: &HashMap<String, OwnedValue>,
    key: &str,
) -> Result<Option<Vec<Filter>>, RequestError> {
    let Some(value) = owned_option(options, key)? else {
        return Ok(None);
    };
    let raw = Vec::<(String, Vec<(u32, String)>)>::try_from(value)
        .map_err(|_| bad_type(key, "a filter list"))?;
    check_list(key, raw.len())?;
    let mut filters = Vec::with_capacity(raw.len());
    for (name, patterns) in raw {
        filters.push(filter_of(key, name, patterns)?);
    }
    Ok(Some(filters))
}

/// Decode the `current_filter` option.
fn option_filter(
    options: &HashMap<String, OwnedValue>,
    key: &str,
) -> Result<Option<Filter>, RequestError> {
    let Some(value) = owned_option(options, key)? else {
        return Ok(None);
    };
    let (name, patterns) =
        <(String, Vec<(u32, String)>)>::try_from(value).map_err(|_| bad_type(key, "a filter"))?;
    filter_of(key, name, patterns).map(Some)
}

/// Build one filter from its decode tuple.
fn filter_of(
    key: &str,
    name: String,
    patterns: Vec<(u32, String)>,
) -> Result<Filter, RequestError> {
    check_text(key, &name)?;
    check_list(key, patterns.len())?;
    let mut out = Vec::with_capacity(patterns.len());
    for (kind, pattern) in patterns {
        let kind = match kind {
            0 => FilterKind::Glob,
            1 => FilterKind::Mime,
            other => {
                return Err(RequestError::new(format!(
                    "option {key} uses the unknown pattern kind {other}"
                )));
            }
        };
        check_text(key, &pattern)?;
        out.push(FilterPattern { kind, pattern });
    }
    Ok(Filter {
        name,
        patterns: out,
    })
}

/// Decode the `choices` option.
fn option_choices(
    options: &HashMap<String, OwnedValue>,
    key: &str,
) -> Result<Option<Vec<Choice>>, RequestError> {
    let Some(value) = owned_option(options, key)? else {
        return Ok(None);
    };
    let raw = Vec::<(String, String, Vec<(String, String)>, String)>::try_from(value)
        .map_err(|_| bad_type(key, "a choice list"))?;
    check_list(key, raw.len())?;
    let mut choices = Vec::with_capacity(raw.len());
    for (id, label, options, initial) in raw {
        check_text(key, &id)?;
        check_text(key, &label)?;
        check_list(key, options.len())?;
        for (value, label) in &options {
            check_text(key, value)?;
            check_text(key, label)?;
        }
        check_text(key, &initial)?;
        let kind = if options.is_empty() {
            ChoiceKind::Bool
        } else {
            ChoiceKind::List(options)
        };
        choices.push(Choice {
            id,
            label,
            kind,
            initial,
        });
    }
    Ok(Some(choices))
}

/// Decode the `files` option of `SaveFiles`.
fn option_files(
    options: &HashMap<String, OwnedValue>,
    key: &str,
) -> Result<Option<Vec<OsString>>, RequestError> {
    let Some(value) = owned_option(options, key)? else {
        return Ok(None);
    };
    let raw = Vec::<Vec<u8>>::try_from(value).map_err(|_| bad_type(key, "a file name list"))?;
    check_list(key, raw.len())?;
    let mut files = Vec::with_capacity(raw.len());
    for bytes in raw {
        let bytes = path_bytes_of(key, bytes)?;
        files.push(OsString::from_vec(bytes));
    }
    validate_files(key, files).map(Some)
}

/// Check one non-empty list of safe file names (R-227, R-237, AG-34).
fn validate_files(key: &str, files: Vec<OsString>) -> Result<Vec<OsString>, RequestError> {
    check_list(key, files.len())?;
    if files.is_empty() {
        return Err(RequestError::new(format!(
            "option {key} holds no file names"
        )));
    }
    for name in &files {
        if !valid_file_name(name) {
            return Err(RequestError::new(format!(
                "option {key} holds an invalid file name"
            )));
        }
    }
    Ok(files)
}

/// Strip one trailing NUL and check the path bytes (R-226, R-227, R-237).
fn path_bytes_of(key: &str, mut bytes: Vec<u8>) -> Result<Vec<u8>, RequestError> {
    if bytes.last() == Some(&0) {
        bytes.pop();
    }
    if bytes.len() > MAX_PATH_BYTES {
        return Err(RequestError::new(format!(
            "option {key} exceeds {MAX_PATH_BYTES} path bytes"
        )));
    }
    if bytes.contains(&0) {
        return Err(RequestError::new(format!(
            "option {key} holds a NUL byte inside the path"
        )));
    }
    Ok(bytes)
}

/// Decode one `current_folder` option. A missing, empty, or relative path
/// becomes `None` so the UI starts at home (R-238).
fn folder_of_bytes(key: &str, bytes: Vec<u8>) -> Result<Option<Location>, RequestError> {
    let raw = path_bytes_of(key, bytes)?;
    if raw.is_empty() {
        return Ok(None);
    }
    let path = PathBuf::from(OsString::from_vec(raw));
    if !path.is_absolute() {
        return Ok(None);
    }
    Ok(Some(Location::new_local(path)))
}

/// Decode one `current_file` option. A missing, empty, relative, or nameless
/// path becomes `None` (R-238).
fn file_of_bytes(key: &str, bytes: Vec<u8>) -> Result<Option<Location>, RequestError> {
    let Some(location) = folder_of_bytes(key, bytes)? else {
        return Ok(None);
    };
    match location.file_name() {
        Some(name) if valid_file_name(name) => Ok(Some(location)),
        _ => Ok(None),
    }
}

/// Keep a mode folder only when it is a usable local absolute path.
fn sanitize_folder(location: Location) -> Option<Location> {
    if location.scheme == Scheme::Local && location.path.is_absolute() {
        Some(location)
    } else {
        None
    }
}

/// Keep a mode file only when it holds a usable folder and file name.
fn sanitize_file(location: Location) -> Option<Location> {
    let location = sanitize_folder(location)?;
    match location.file_name() {
        Some(name) if valid_file_name(name) => Some(location),
        _ => None,
    }
}

/// Check one `current_name` value. An empty name gives `None`. A non-empty
/// unsafe name fails (R-227, R-238).
fn decode_save_name(key: &str, name: Option<String>) -> Result<Option<String>, RequestError> {
    match name {
        None => Ok(None),
        Some(name) if name.is_empty() => Ok(None),
        Some(name) => {
            check_text(key, &name)?;
            if !valid_file_name(OsStr::new(&name)) {
                return Err(RequestError::new(format!(
                    "option {key} holds an invalid file name"
                )));
            }
            Ok(Some(name))
        }
    }
}

/// Check one text field against the text cap (R-237).
fn check_text(key: &str, text: &str) -> Result<(), RequestError> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(RequestError::new(format!(
            "option {key} exceeds {MAX_TEXT_BYTES} bytes"
        )));
    }
    Ok(())
}

/// Check one list field against the item cap (R-237).
fn check_list(key: &str, len: usize) -> Result<(), RequestError> {
    if len > MAX_LIST_ITEMS {
        return Err(RequestError::new(format!(
            "option {key} exceeds {MAX_LIST_ITEMS} items"
        )));
    }
    Ok(())
}

/// Build one wrong-type failure.
fn bad_type(key: &str, expected: &str) -> RequestError {
    RequestError::new(format!("option {key} is not {expected}"))
}

#[cfg(test)]
mod tests {
    use std::os::unix::ffi::OsStrExt;

    use zbus::zvariant::Value;

    use super::*;

    fn owned<T: Into<Value<'static>>>(value: T) -> OwnedValue {
        OwnedValue::try_from(value.into()).unwrap()
    }

    fn opt_map(pairs: Vec<(&str, OwnedValue)>) -> HashMap<String, OwnedValue> {
        pairs
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect()
    }

    fn open_mode() -> PickerMode {
        PickerMode::Open {
            multiple: false,
            directory: false,
        }
    }

    fn save_mode() -> PickerMode {
        PickerMode::Save {
            current_name: None,
            current_folder: None,
            current_file: None,
        }
    }

    fn save_files_mode() -> PickerMode {
        PickerMode::SaveFiles { files: Vec::new() }
    }

    fn save_files_mode_with_files() -> PickerMode {
        PickerMode::SaveFiles {
            files: vec![OsString::from("one.txt")],
        }
    }

    fn raw_filter(name: &str, patterns: &[(u32, &str)]) -> (String, Vec<(u32, String)>) {
        (
            name.to_string(),
            patterns
                .iter()
                .map(|(kind, pattern)| (*kind, pattern.to_string()))
                .collect(),
        )
    }

    fn raw_choice(
        id: &str,
        label: &str,
        options: &[(&str, &str)],
        initial: &str,
    ) -> (String, String, Vec<(String, String)>, String) {
        (
            id.to_string(),
            label.to_string(),
            options
                .iter()
                .map(|(value, label)| (value.to_string(), label.to_string()))
                .collect(),
            initial.to_string(),
        )
    }

    fn expected_filter() -> Filter {
        Filter {
            name: "Text".to_string(),
            patterns: vec![
                FilterPattern {
                    kind: FilterKind::Glob,
                    pattern: "*.txt".to_string(),
                },
                FilterPattern {
                    kind: FilterKind::Mime,
                    pattern: "text/*".to_string(),
                },
            ],
        }
    }

    fn expected_filter_wire() -> (String, Vec<(u32, String)>) {
        raw_filter("Text", &[(0, "*.txt"), (1, "text/*")])
    }

    #[test]
    fn open_defaults_follow_the_portal_contract() {
        let request = decode_request(open_mode(), "Open File", &HashMap::new()).unwrap();
        assert_eq!(request.mode, open_mode());
        assert_eq!(request.title, "Open File");
        assert_eq!(request.accept_label, None);
        assert!(request.modal);
        assert_eq!(request.parent_window, None);
        assert!(request.filters.is_empty());
        assert_eq!(request.current_filter, None);
        assert!(request.choices.is_empty());
    }

    #[test]
    fn open_decodes_every_option() {
        let options = opt_map(vec![
            ("accept_label", owned("Pick".to_string())),
            ("modal", owned(false)),
            ("multiple", owned(true)),
            ("directory", owned(true)),
            ("filters", owned(vec![expected_filter_wire()])),
            ("current_filter", owned(expected_filter_wire())),
            ("current_folder", owned(b"/home/user\0".to_vec())),
            (
                "choices",
                owned(vec![
                    raw_choice("format", "Format", &[("pdf", "PDF")], "pdf"),
                    raw_choice("compress", "Compress", &[], "true"),
                ]),
            ),
        ]);
        let request = decode_request(open_mode(), "Open", &options).unwrap();
        assert_eq!(
            request.mode,
            PickerMode::Open {
                multiple: true,
                directory: true,
            }
        );
        assert_eq!(request.accept_label.as_deref(), Some("Pick"));
        assert!(!request.modal);
        assert_eq!(
            request.current_folder,
            Some(Location::new_local("/home/user"))
        );
        assert_eq!(request.filters, vec![expected_filter()]);
        assert_eq!(request.current_filter, Some(expected_filter()));
        assert_eq!(
            request.choices,
            vec![
                Choice {
                    id: "format".to_string(),
                    label: "Format".to_string(),
                    kind: ChoiceKind::List(vec![("pdf".to_string(), "PDF".to_string())]),
                    initial: "pdf".to_string(),
                },
                Choice {
                    id: "compress".to_string(),
                    label: "Compress".to_string(),
                    kind: ChoiceKind::Bool,
                    initial: "true".to_string(),
                },
            ]
        );
    }

    #[test]
    fn mode_values_stay_when_options_are_absent() {
        let mode = PickerMode::Open {
            multiple: true,
            directory: true,
        };
        let request = decode_request(mode.clone(), "Open", &HashMap::new()).unwrap();
        assert_eq!(request.mode, mode);
        let options = opt_map(vec![("multiple", owned(false))]);
        let request = decode_request(mode, "Open", &options).unwrap();
        assert_eq!(
            request.mode,
            PickerMode::Open {
                multiple: false,
                directory: true,
            }
        );
    }

    #[test]
    fn unknown_keys_and_other_mode_options_drop() {
        let options = opt_map(vec![
            ("bogus", owned("value".to_string())),
            ("handle_token", owned("token".to_string())),
            ("current_name", owned("bad/name".to_string())),
            ("files", owned(vec![b"bad/name\0".to_vec()])),
        ]);
        let request = decode_request(open_mode(), "Open", &options).unwrap();
        assert_eq!(request.mode, open_mode());
        let options = opt_map(vec![
            ("bogus", owned(7u32)),
            ("filters", owned("not a filter list".to_string())),
            ("current_filter", owned("not a filter".to_string())),
            ("current_name", owned("bad/name".to_string())),
        ]);
        let request = decode_request(save_files_mode_with_files(), "Save", &options).unwrap();
        assert_eq!(request.mode, save_files_mode_with_files());
        assert!(request.filters.is_empty());
        assert_eq!(request.current_filter, None);
    }

    #[test]
    fn save_files_keeps_current_folder_for_the_start() {
        let options = opt_map(vec![
            ("current_folder", owned(b"/work/out\0".to_vec())),
            ("files", owned(vec![b"one.txt\0".to_vec()])),
        ]);
        let request = decode_request(save_files_mode(), "Save", &options).unwrap();
        assert_eq!(
            request.current_folder,
            Some(Location::new_local("/work/out"))
        );
        assert_eq!(
            request.mode,
            PickerMode::SaveFiles {
                files: vec![OsString::from("one.txt")]
            }
        );
    }

    #[test]
    fn save_decodes_name_folder_file_and_filter_options() {
        let options = opt_map(vec![
            ("accept_label", owned("Save".to_string())),
            ("modal", owned(false)),
            ("current_name", owned("notes.txt".to_string())),
            ("current_folder", owned(b"/home/user/notes\0".to_vec())),
            ("current_file", owned(b"/home/user/old.txt\0".to_vec())),
            ("filters", owned(vec![expected_filter_wire()])),
            ("current_filter", owned(expected_filter_wire())),
        ]);
        let request = decode_request(save_mode(), "Save File", &options).unwrap();
        assert_eq!(
            request.mode,
            PickerMode::Save {
                current_name: Some("notes.txt".to_string()),
                current_folder: Some(Location::new_local("/home/user/notes")),
                current_file: Some(Location::new_local("/home/user/old.txt")),
            }
        );
        assert_eq!(request.title, "Save File");
        assert_eq!(request.accept_label.as_deref(), Some("Save"));
        assert!(!request.modal);
        assert_eq!(request.filters, vec![expected_filter()]);
        assert_eq!(request.current_filter, Some(expected_filter()));
    }

    #[test]
    fn save_mode_fields_stay_when_options_are_absent() {
        let mode = PickerMode::Save {
            current_name: Some("a.txt".to_string()),
            current_folder: Some(Location::new_local("/tmp")),
            current_file: Some(Location::new_local("/tmp/a.txt")),
        };
        let request = decode_request(mode.clone(), "Save", &HashMap::new()).unwrap();
        assert_eq!(request.mode, mode);
    }

    #[test]
    fn save_options_override_mode_fields() {
        let mode = PickerMode::Save {
            current_name: Some("old.txt".to_string()),
            current_folder: Some(Location::new_local("/tmp")),
            current_file: Some(Location::new_local("/tmp/old.txt")),
        };
        let options = opt_map(vec![
            ("current_name", owned("new.txt".to_string())),
            ("current_folder", owned(b"/var\0".to_vec())),
            ("current_file", owned(b"relative.txt\0".to_vec())),
        ]);
        let request = decode_request(mode, "Save", &options).unwrap();
        assert_eq!(
            request.mode,
            PickerMode::Save {
                current_name: Some("new.txt".to_string()),
                current_folder: Some(Location::new_local("/var")),
                current_file: None,
            }
        );
    }

    #[test]
    fn save_rejects_invalid_current_names() {
        for name in ["..", ".", "a/b", "a\0b"] {
            let options = opt_map(vec![("current_name", owned(name.to_string()))]);
            assert!(
                decode_request(save_mode(), "Save", &options).is_err(),
                "name {name:?} must fail"
            );
        }
        let too_long = "a".repeat(MAX_PATH_BYTES + 1);
        let options = opt_map(vec![("current_name", owned(too_long))]);
        assert!(decode_request(save_mode(), "Save", &options).is_err());
    }

    #[test]
    fn save_treats_an_empty_current_name_as_none() {
        let options = opt_map(vec![("current_name", owned(String::new()))]);
        let request = decode_request(save_mode(), "Save", &options).unwrap();
        assert_eq!(
            request.mode,
            PickerMode::Save {
                current_name: None,
                current_folder: None,
                current_file: None,
            }
        );
        let mode = PickerMode::Save {
            current_name: Some(String::new()),
            current_folder: None,
            current_file: None,
        };
        let request = decode_request(mode, "Save", &HashMap::new()).unwrap();
        assert_eq!(
            request.mode,
            PickerMode::Save {
                current_name: None,
                current_folder: None,
                current_file: None,
            }
        );
    }

    #[test]
    fn relative_and_empty_paths_become_none() {
        let options = opt_map(vec![
            ("current_folder", owned(b"relative\0".to_vec())),
            ("current_file", owned(b"relative.txt\0".to_vec())),
        ]);
        let request = decode_request(save_mode(), "Save", &options).unwrap();
        assert_eq!(
            request.mode,
            PickerMode::Save {
                current_name: None,
                current_folder: None,
                current_file: None,
            }
        );
        let options = opt_map(vec![
            ("current_folder", owned(Vec::<u8>::new())),
            ("current_file", owned(b"/\0".to_vec())),
        ]);
        let request = decode_request(save_mode(), "Save", &options).unwrap();
        assert_eq!(
            request.mode,
            PickerMode::Save {
                current_name: None,
                current_folder: None,
                current_file: None,
            }
        );
    }

    #[test]
    fn path_bytes_keep_non_utf8_names() {
        let options = opt_map(vec![
            ("current_folder", owned(b"/tmp/\xffdir\0".to_vec())),
            ("current_file", owned(b"/tmp/\xffdir/na\xffme\0".to_vec())),
        ]);
        let request = decode_request(save_mode(), "Save", &options).unwrap();
        let PickerMode::Save {
            current_folder,
            current_file,
            ..
        } = request.mode
        else {
            panic!("expected a save mode");
        };
        let folder = current_folder.unwrap();
        assert_eq!(folder.path.as_os_str().as_bytes(), b"/tmp/\xffdir");
        let file = current_file.unwrap();
        assert_eq!(file.path.as_os_str().as_bytes(), b"/tmp/\xffdir/na\xffme");
    }

    #[test]
    fn save_files_decodes_names_in_input_order() {
        let options = opt_map(vec![(
            "files",
            owned(vec![b"one.txt\0".to_vec(), b"two.log\0".to_vec()]),
        )]);
        let request = decode_request(save_files_mode(), "Save Files", &options).unwrap();
        assert_eq!(
            request.mode,
            PickerMode::SaveFiles {
                files: vec![OsString::from("one.txt"), OsString::from("two.log")],
            }
        );
    }

    #[test]
    fn save_files_keeps_non_utf8_bytes() {
        let options = opt_map(vec![("files", owned(vec![b"\xffname\0".to_vec()]))]);
        let request = decode_request(save_files_mode(), "Save Files", &options).unwrap();
        let PickerMode::SaveFiles { files } = request.mode else {
            panic!("expected a save files mode");
        };
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].as_bytes(), b"\xffname");
    }

    #[test]
    fn save_files_options_override_mode_files() {
        let mode = PickerMode::SaveFiles {
            files: vec![OsString::from("old.txt")],
        };
        let options = opt_map(vec![("files", owned(vec![b"new.txt\0".to_vec()]))]);
        let request = decode_request(mode, "Save Files", &options).unwrap();
        assert_eq!(
            request.mode,
            PickerMode::SaveFiles {
                files: vec![OsString::from("new.txt")],
            }
        );
    }

    #[test]
    fn save_files_rejects_bad_names_and_empty_lists() {
        for bytes in [
            Vec::new(),
            b"\0".to_vec(),
            b".\0".to_vec(),
            b"..\0".to_vec(),
            b"a/b\0".to_vec(),
            b"a\0b\0".to_vec(),
            vec![b'a'; MAX_PATH_BYTES + 1],
        ] {
            let options = opt_map(vec![("files", owned(vec![bytes]))]);
            assert!(decode_request(save_files_mode(), "Save", &options).is_err());
        }
        let options = opt_map(vec![("files", owned(Vec::<Vec<u8>>::new()))]);
        assert!(decode_request(save_files_mode(), "Save", &options).is_err());
        assert!(decode_request(save_files_mode(), "Save", &HashMap::new()).is_err());
    }

    #[test]
    fn save_files_accepts_mode_files_when_option_is_absent() {
        let mode = PickerMode::SaveFiles {
            files: vec![OsString::from("one.txt")],
        };
        let request = decode_request(mode.clone(), "Save", &HashMap::new()).unwrap();
        assert_eq!(request.mode, mode);
        let bad = PickerMode::SaveFiles {
            files: vec![OsString::from("bad/name")],
        };
        assert!(decode_request(bad, "Save", &HashMap::new()).is_err());
    }

    #[test]
    fn filters_decode_glob_and_mime_patterns() {
        let options = opt_map(vec![("filters", owned(vec![expected_filter_wire()]))]);
        let request = decode_request(open_mode(), "Open", &options).unwrap();
        assert_eq!(request.filters, vec![expected_filter()]);
    }

    #[test]
    fn filters_reject_an_unknown_pattern_kind() {
        let options = opt_map(vec![(
            "filters",
            owned(vec![raw_filter("Odd", &[(2, "*.txt")])]),
        )]);
        assert!(decode_request(open_mode(), "Open", &options).is_err());
        let options = opt_map(vec![(
            "current_filter",
            owned(raw_filter("Odd", &[(9, "*.txt")])),
        )]);
        assert!(decode_request(open_mode(), "Open", &options).is_err());
    }

    #[test]
    fn current_filter_is_a_full_filter_and_drops_when_it_does_not_match() {
        let options = opt_map(vec![
            ("filters", owned(vec![expected_filter_wire()])),
            ("current_filter", owned(expected_filter_wire())),
        ]);
        let request = decode_request(open_mode(), "Open", &options).unwrap();
        assert_eq!(request.current_filter, Some(expected_filter()));
        let other = raw_filter("Other", &[(0, "*.png")]);
        let options = opt_map(vec![
            ("filters", owned(vec![expected_filter_wire()])),
            ("current_filter", owned(other)),
        ]);
        let request = decode_request(open_mode(), "Open", &options).unwrap();
        assert_eq!(request.current_filter, None);
        let options = opt_map(vec![("current_filter", owned(expected_filter_wire()))]);
        let request = decode_request(open_mode(), "Open", &options).unwrap();
        assert_eq!(request.current_filter, Some(expected_filter()));
    }

    #[test]
    fn choices_decode_lists_and_booleans() {
        let wire = vec![
            raw_choice("mode", "Mode", &[("a", "A"), ("b", "B")], ""),
            raw_choice("flag", "Flag", &[], ""),
        ];
        let options = opt_map(vec![("choices", owned(wire))]);
        let request = decode_request(open_mode(), "Open", &options).unwrap();
        assert_eq!(
            request.choices,
            vec![
                Choice {
                    id: "mode".to_string(),
                    label: "Mode".to_string(),
                    kind: ChoiceKind::List(vec![
                        ("a".to_string(), "A".to_string()),
                        ("b".to_string(), "B".to_string()),
                    ]),
                    initial: String::new(),
                },
                Choice {
                    id: "flag".to_string(),
                    label: "Flag".to_string(),
                    kind: ChoiceKind::Bool,
                    initial: String::new(),
                },
            ]
        );
    }

    #[test]
    fn text_caps_are_enforced() {
        let edge = "a".repeat(MAX_TEXT_BYTES);
        let request = decode_request(open_mode(), &edge, &HashMap::new());
        assert!(request.is_ok());
        let over = "a".repeat(MAX_TEXT_BYTES + 1);
        assert!(decode_request(open_mode(), &over, &HashMap::new()).is_err());
        let options = opt_map(vec![("accept_label", owned(over.clone()))]);
        assert!(decode_request(open_mode(), "Open", &options).is_err());
        let options = opt_map(vec![(
            "filters",
            owned(vec![raw_filter(over.as_str(), &[(0, "*.txt")])]),
        )]);
        assert!(decode_request(open_mode(), "Open", &options).is_err());
        let options = opt_map(vec![(
            "filters",
            owned(vec![raw_filter("F", &[(0, over.as_str())])]),
        )]);
        assert!(decode_request(open_mode(), "Open", &options).is_err());
        let options = opt_map(vec![(
            "choices",
            owned(vec![raw_choice(over.as_str(), "L", &[], "")]),
        )]);
        assert!(decode_request(open_mode(), "Open", &options).is_err());
        let options = opt_map(vec![(
            "choices",
            owned(vec![raw_choice("id", over.as_str(), &[], "")]),
        )]);
        assert!(decode_request(open_mode(), "Open", &options).is_err());
        let options = opt_map(vec![(
            "choices",
            owned(vec![raw_choice("id", "L", &[(over.as_str(), "V")], "")]),
        )]);
        assert!(decode_request(open_mode(), "Open", &options).is_err());
        let options = opt_map(vec![(
            "choices",
            owned(vec![raw_choice("id", "L", &[("v", over.as_str())], "")]),
        )]);
        assert!(decode_request(open_mode(), "Open", &options).is_err());
        let options = opt_map(vec![(
            "choices",
            owned(vec![raw_choice("id", "L", &[], over.as_str())]),
        )]);
        assert!(decode_request(open_mode(), "Open", &options).is_err());
        let options = opt_map(vec![(
            "current_filter",
            owned(raw_filter(over.as_str(), &[(0, "*.txt")])),
        )]);
        assert!(decode_request(open_mode(), "Open", &options).is_err());
    }

    #[test]
    fn path_and_name_caps_are_enforced() {
        let mut exact = vec![b'a'; MAX_PATH_BYTES];
        exact[0] = b'/';
        let options = opt_map(vec![("current_folder", owned(exact))]);
        assert!(decode_request(save_mode(), "Save", &options).is_ok());
        let mut over = vec![b'a'; MAX_PATH_BYTES + 1];
        over[0] = b'/';
        let options = opt_map(vec![("current_folder", owned(over))]);
        assert!(decode_request(save_mode(), "Save", &options).is_err());
        let options = opt_map(vec![(
            "current_file",
            owned(vec![b'a'; MAX_PATH_BYTES + 1]),
        )]);
        assert!(decode_request(save_mode(), "Save", &options).is_err());
    }

    #[test]
    fn list_caps_are_enforced() {
        let filters = vec![raw_filter("F", &[(0, "*.txt")]); MAX_LIST_ITEMS + 1];
        let options = opt_map(vec![("filters", owned(filters))]);
        assert!(decode_request(open_mode(), "Open", &options).is_err());
        let patterns = vec![(0u32, "*.txt".to_string()); MAX_LIST_ITEMS + 1];
        let options = opt_map(vec![("filters", owned(vec![("F".to_string(), patterns)]))]);
        assert!(decode_request(open_mode(), "Open", &options).is_err());
        let choices = vec![raw_choice("id", "L", &[], ""); MAX_LIST_ITEMS + 1];
        let options = opt_map(vec![("choices", owned(choices))]);
        assert!(decode_request(open_mode(), "Open", &options).is_err());
        let options_wire = vec![("v".to_string(), "V".to_string()); MAX_LIST_ITEMS + 1];
        let options = opt_map(vec![(
            "choices",
            owned(vec![(
                "id".to_string(),
                "L".to_string(),
                options_wire,
                String::new(),
            )]),
        )]);
        assert!(decode_request(open_mode(), "Open", &options).is_err());
        let files = vec![b"a\0".to_vec(); MAX_LIST_ITEMS + 1];
        let options = opt_map(vec![("files", owned(files))]);
        assert!(decode_request(save_files_mode_with_files(), "Save", &options).is_err());
    }

    #[test]
    fn bad_option_types_return_an_error() {
        let open_cases = vec![
            ("modal", owned("yes".to_string())),
            ("accept_label", owned(false)),
            ("multiple", owned("yes".to_string())),
            ("directory", owned(1u32)),
            ("filters", owned("no".to_string())),
            ("current_filter", owned(4u32)),
            ("current_folder", owned("not bytes".to_string())),
            ("choices", owned("no".to_string())),
        ];
        for (key, value) in open_cases {
            let options = opt_map(vec![(key, value)]);
            assert!(
                decode_request(open_mode(), "Open", &options).is_err(),
                "key {key} must fail"
            );
        }
        let save_cases = vec![
            ("current_name", owned(3u32)),
            ("current_folder", owned("/tmp".to_string())),
            ("current_file", owned("/tmp/a".to_string())),
        ];
        for (key, value) in save_cases {
            let options = opt_map(vec![(key, value)]);
            assert!(
                decode_request(save_mode(), "Save", &options).is_err(),
                "key {key} must fail"
            );
        }
        let save_files_cases = vec![
            ("files", owned("a.txt".to_string())),
            ("current_folder", owned("/tmp".to_string())),
        ];
        for (key, value) in save_files_cases {
            let options = opt_map(vec![(key, value)]);
            assert!(
                decode_request(save_files_mode_with_files(), "Save", &options).is_err(),
                "key {key} must fail"
            );
        }
    }

    #[test]
    fn current_folder_option_is_validated_for_open_and_save_files() {
        let options = opt_map(vec![("current_folder", owned(b"/tmp/a\0b".to_vec()))]);
        assert!(decode_request(open_mode(), "Open", &options).is_err());
        assert!(decode_request(save_files_mode_with_files(), "Save", &options).is_err());
        let options = opt_map(vec![("current_folder", owned(b"relative\0".to_vec()))]);
        assert!(decode_request(open_mode(), "Open", &options).is_ok());
        assert!(decode_request(save_files_mode_with_files(), "Save", &options).is_ok());
    }

    #[test]
    fn request_error_displays_its_reason() {
        let error = RequestError::new("bad option");
        assert_eq!(error.to_string(), "bad option");
        assert_eq!(
            format!("{error:?}"),
            "RequestError { reason: \"bad option\" }"
        );
    }

    #[test]
    fn save_files_mode_keeps_non_empty_files_and_path_cap() {
        let name = "a".repeat(MAX_PATH_BYTES);
        let options = opt_map(vec![(
            "files",
            owned(vec![format!("{name}\0").into_bytes()]),
        )]);
        let request = decode_request(save_files_mode(), "Save", &options).unwrap();
        let PickerMode::SaveFiles { files } = request.mode else {
            panic!("expected a save files mode");
        };
        assert_eq!(files[0].as_bytes().len(), MAX_PATH_BYTES);
        let over = "a".repeat(MAX_PATH_BYTES + 1);
        let options = opt_map(vec![(
            "files",
            owned(vec![format!("{over}\0").into_bytes()]),
        )]);
        assert!(decode_request(save_files_mode(), "Save", &options).is_err());
        let options = opt_map(vec![("files", owned(vec![b"a\0\0".to_vec()]))]);
        assert!(decode_request(save_files_mode(), "Save", &options).is_err());
        let options = opt_map(vec![("files", owned(vec![b"a".to_vec()]))]);
        assert!(decode_request(save_files_mode(), "Save", &options).is_ok());
    }

    #[test]
    fn save_mode_drops_non_local_paths() {
        let mode = PickerMode::Save {
            current_name: None,
            current_folder: Some(Location::from_parts(
                Scheme::Ssh {
                    destination: "host".to_string(),
                    session: bower_shared::UNBOUND,
                },
                PathBuf::from("/tmp"),
            )),
            current_file: Some(Location::from_parts(
                Scheme::Ssh {
                    destination: "host".to_string(),
                    session: bower_shared::UNBOUND,
                },
                PathBuf::from("/tmp/a.txt"),
            )),
        };
        let request = decode_request(mode, "Save", &HashMap::new()).unwrap();
        assert_eq!(
            request.mode,
            PickerMode::Save {
                current_name: None,
                current_folder: None,
                current_file: None,
            }
        );
    }
}
