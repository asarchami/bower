// A test tree needs the file system. The crate ban covers bower-core and
// bower-ui only (design section 2).
#![allow(clippy::disallowed_methods)]

use std::fs;

#[test]
fn a_first_start_writes_three_files_and_a_second_start_keeps_them() {
    let dir = tempfile::tempdir().unwrap();
    let first = bower_config::write_defaults(dir.path()).unwrap();
    assert_eq!(first.len(), 3);

    let config = dir.path().join("config.toml");
    fs::write(&config, "[general]\nshow_hidden = true\n").unwrap();

    let second = bower_config::write_defaults(dir.path()).unwrap();
    assert!(second.is_empty());
    let text = fs::read_to_string(&config).unwrap();
    assert!(text.contains("show_hidden = true"));
}

#[test]
fn the_written_files_load() {
    let dir = tempfile::tempdir().unwrap();
    bower_config::write_defaults(dir.path()).unwrap();
    let loaded = bower_config::load_dir(dir.path()).unwrap();
    assert_eq!(loaded.config, bower_config::Config::default());
    assert!(!loaded.keymap.sections.is_empty());
    assert!(loaded.theme.palette.contains_key("accent"));
}

#[test]
fn the_written_config_has_no_favorites_table() {
    let dir = tempfile::tempdir().unwrap();
    bower_config::write_defaults(dir.path()).unwrap();
    let text = fs::read_to_string(dir.path().join("config.toml")).unwrap();
    assert!(!text.contains("[favorites]"), "{text}");
}

#[test]
fn a_syntax_error_names_the_file_and_the_line() {
    let dir = tempfile::tempdir().unwrap();
    bower_config::write_defaults(dir.path()).unwrap();
    fs::write(dir.path().join("config.toml"), "[general]\nsort = 3\n").unwrap();
    let error = bower_config::load_dir(dir.path()).unwrap_err();
    assert_eq!(error.file_name(), "config.toml");
    assert!(error.line.is_some(), "{error}");
}
