//! Command tests.

use super::*;

#[test]
fn the_shipped_keymap_binds_the_four_pane_keys() {
    let keymap = bower_config::Keymap::from_text(
        Path::new("keymap.toml"),
        bower_config::defaults::KEYMAP_TEXT,
    )
    .expect("the shipped keymap parses");
    let bindings = crate::build_keymap(&keymap, &crate::full_registry(), "\\")
        .expect("the shipped keymap builds");
    let prefix = crate::parse_sequence("Ctrl+w p").expect("the chord parses");
    let children = bindings.children(crate::Section::Mgr, prefix.chords());
    let ids: Vec<&str> = children
        .iter()
        .filter_map(|(_, id)| id.map(crate::CommandId::as_str))
        .collect();
    assert_eq!(ids.len(), 4, "{children:?}");
    for id in ["pane:close", "view:split-h", "view:split-v", "pane:swap"] {
        assert!(ids.contains(&id), "{id}");
    }
}

#[test]
fn the_shipped_keymap_binds_the_tab_group() {
    let keymap = bower_config::Keymap::from_text(
        Path::new("keymap.toml"),
        bower_config::defaults::KEYMAP_TEXT,
    )
    .expect("the shipped keymap parses");
    let bindings = crate::build_keymap(&keymap, &crate::full_registry(), "\\")
        .expect("the shipped keymap builds");
    let prefix = crate::parse_sequence("Ctrl+w t").expect("the chord parses");
    let children = bindings.children(crate::Section::Mgr, prefix.chords());
    let ids: Vec<&str> = children
        .iter()
        .filter_map(|(_, id)| id.map(crate::CommandId::as_str))
        .collect();
    assert_eq!(ids.len(), 4, "{children:?}");
    for id in ["tab:new", "tab:close", "tab:close-others", "tab:rename"] {
        assert!(ids.contains(&id), "{id}");
    }
}

#[test]
fn the_shipped_keymap_still_binds_the_navigation_chords() {
    let keymap = bower_config::Keymap::from_text(
        Path::new("keymap.toml"),
        bower_config::defaults::KEYMAP_TEXT,
    )
    .expect("the shipped keymap parses");
    let bindings = crate::build_keymap(&keymap, &crate::full_registry(), "\\")
        .expect("the shipped keymap builds");
    let cases = [
        ("j", "cursor:down"),
        ("k", "cursor:up"),
        ("Ctrl+w h", "focus:left"),
        ("Ctrl+h", "focus:left"),
        ("Ctrl+l", "focus:right"),
        ("Ctrl+k", "focus:up"),
        ("Ctrl+j", "focus:down"),
        ("H", "pane:history-back"),
    ];
    for (text, id) in cases {
        let sequence = crate::parse_sequence(text).expect("the chord parses");
        assert_eq!(
            bindings.lookup(crate::Section::Mgr, &sequence),
            Some(CommandId(id)),
            "{text}"
        );
    }
}

#[test]
fn d_and_d_shift_d_reach_file_trash() {
    let keymap = bower_config::Keymap::default();
    let bindings = crate::build_keymap(&keymap, &crate::full_registry(), "\\")
        .expect("the default chords build");
    for text in ["d", "D"] {
        let sequence = crate::parse_sequence(text).expect("the chord parses");
        assert_eq!(
            bindings.lookup(crate::Section::Mgr, &sequence),
            Some(CommandId("file:trash")),
            "{text}"
        );
    }
}

#[test]
fn the_shipped_keymap_holds_one_ctrl_h_row() {
    let keymap = bower_config::Keymap::from_text(
        Path::new("keymap.toml"),
        bower_config::defaults::KEYMAP_TEXT,
    )
    .expect("the shipped keymap parses");
    let wanted = crate::parse_sequence("C-h").expect("the chord parses");
    let rows: Vec<(&str, &str)> = keymap
        .entries()
        .filter(|(_, chord, _)| {
            crate::parse_sequence(chord).is_ok_and(|sequence| sequence == wanted)
        })
        .map(|(section, _, command)| (section, command))
        .collect();
    assert_eq!(rows, vec![("mgr", "focus:left")]);
}
