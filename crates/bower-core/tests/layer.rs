// The layer test reads the tree, so it needs the file system. The ban covers
// the crate source, not this test (design section 2).
#![allow(clippy::disallowed_methods)]

use std::path::{Path, PathBuf};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn manifest(name: &str) -> String {
    read(&Path::new(ROOT).join("crates").join(name).join("Cargo.toml"))
}

/// Every source file below one directory, with its text.
fn sources(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(next) = stack.pop() {
        let Ok(rows) = std::fs::read_dir(&next) else {
            continue;
        };
        for row in rows.flatten() {
            let path = row.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                out.push((path.clone(), read(&path)));
            }
        }
    }
    out
}

/// The lines that name `std::fs`, without a comment line.
fn fs_lines(source: &str) -> Vec<&str> {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .filter(|line| line.contains("std::fs"))
        .collect()
}

#[test]
fn no_crate_outside_the_ui_layer_holds_gpui() {
    for name in [
        "bower-core",
        "bower-fs",
        "bower-preview",
        "bower-config",
        "bower-shared",
    ] {
        let text = manifest(name);
        assert!(!text.is_empty(), "{name} has no manifest");
        assert!(
            !text.contains("gpui"),
            "{name} must not depend on gpui (design section 2)"
        );
    }
}

#[test]
fn the_workspace_pins_one_window_layer() {
    let text = read(&Path::new(ROOT).join("Cargo.toml"));
    assert!(
        text.contains("gpui-kit = \"=0.12.0\""),
        "C-7 pin is missing"
    );
    assert!(
        !text.contains("gpui = \""),
        "the workspace names a second gpui pin, and gpui-kit holds the real one (C-7)"
    );
}

#[test]
fn core_and_ui_hold_no_file_system_call() {
    for name in ["bower-core", "bower-ui"] {
        let dir = Path::new(ROOT).join("crates").join(name).join("src");
        for (path, text) in sources(&dir) {
            let lines = fs_lines(&text);
            assert!(
                lines.is_empty(),
                "{} names std::fs: {:?}",
                path.display(),
                lines
            );
        }
    }
}

#[test]
fn one_file_names_gpui() {
    let dir = Path::new(ROOT).join("crates/bower-ui/src");
    let prelude = dir.join("gpui_prelude.rs");
    for (path, text) in sources(&dir) {
        if path == prelude {
            continue;
        }
        for line in text.lines() {
            let line = line.trim_start();
            assert!(
                !line.starts_with("use gpui") && !line.starts_with("pub use gpui"),
                "{} names gpui outside the prelude",
                path.display()
            );
        }
    }
}

#[test]
fn the_ban_list_survives() {
    let text = read(&Path::new(ROOT).join("clippy.toml"));
    for call in ["std::fs::read_dir", "std::fs::File::open", "std::fs::write"] {
        assert!(text.contains(call), "clippy.toml lost {call}");
    }
}

#[test]
fn the_checker_catches_a_planted_call() {
    let planted = "fn bad() { let _ = std::fs::read_dir(\".\"); }";
    assert_eq!(fs_lines(planted).len(), 1);

    let planted_gpui = "[dependencies]\ngpui = \"0.2\"\n";
    assert!(planted_gpui.contains("gpui"));

    let comment = "// a comment may name std::fs";
    assert!(fs_lines(comment).is_empty());

    let clean = "fn good() { let _ = bower_fs::Local::new(); }";
    assert!(fs_lines(clean).is_empty());
}
