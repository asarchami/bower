//! The default text of the three config files.
//!
//! The text matches `design.md` sections 3.6 and 3.8. A test compares the
//! parsed result with `Config::default()`.

/// The name of the config file.
pub const CONFIG_FILE: &str = "config.toml";
/// The name of the keymap file.
pub const KEYMAP_FILE: &str = "keymap.toml";
/// The name of the theme file.
pub const THEME_FILE: &str = "theme.toml";

/// The default text of `config.toml`.
pub const CONFIG_TEXT: &str = r##"# ~/.config/bower/config.toml
[general]
show_hidden     = false
theme           = "dark"       # dark | light  (R-7)
# preview_delay is accepted and ignored (C-18, D-129)
sort            = "name"       # name | size | mtime | ext  (R-32)
reverse         = false
dirs_first      = true         # directories before files (R-3, A-1)
natural_sort    = true         # file2 before file10 (R-3, A-1)
case_insensitive = true        # compare names without letter case (R-3, A-1)
ratio           = [0.18, 0.82] # sidebar, main; a third part joins main  (R-1)
linemode        = "name"       # name | permissions | size | time | all  (R-35)
details_columns = ["size", "modified"] # Name is always shown  (R-3)
auto_hide_single_tab = false   # hide the tab bar with one tab  (R-10)
follow_symlinks = false
confirm_delete  = "always"     # always | big | never  (R-27)
hint_delay      = 300          # ms, chord hint panel (R-67)
leader          = "\\"         # chord sequence (R-76, D-23)

[preview]
program           = "oxeye"    # the overlay program (R-97, R-100)
enabled           = true       # R-100
overlay_args      = ["--preview"]
archive_max_bytes = 268435456  # 256 MB (R-124, N-22)
# old keys (collapsed, width, scroll_step, text_max_*) parse and do nothing

[elevation]
enabled         = true         # R-102, R-105, R-107
timeout_seconds = 120          # one pkexec wait; 0 gives no limit  (R-105)

[operations]
undo_limit        = 100        # A-23, D-91
undo_max_age_days = 30         # A-23, D-91

[session]
restore = true                 # R-44, D-26

[terminal]
command = ""                   # empty or "auto" resolves $TERMINAL (R-37, D-16)

[shell]
command = "$SHELL -l"          # run by app:shell in the pane directory (R-37)

[search]
recursive_engine = "auto"      # auto | fd | rg | walk  (R-34, D-30)
max_depth        = 8
prewarm          = true        # one warm scan after idle (R-217, D-211)
prewarm_root     = false       # warm scan at / when true (R-217, A-95)

[archive]
extract_beside = true          # false extracts into the pane directory (R-38)

[favorites]
prompt_add_dir  = false        # true asks for a name (R-168, D-164)
prompt_add_file = false        # true asks for a name (R-168, D-164)

[opener]
rules = [
  { mime = "inode/directory", open = "self" },
  { suffix = "rs",  open = "code {path}" },
]
"##;

/// The default text of `keymap.toml`.
pub const KEYMAP_TEXT: &str = r##"# ~/.config/bower/keymap.toml  (R-50)
[mgr]
"j"        = "cursor:down"
"C-d"      = "cursor:page-down"
"Space"    = "select:toggle"
"C-b"      = "sidebar:toggle"
"C-w f"    = "focus:next"
"C-h"      = "focus:left"
"."        = "view:toggle-hidden"
"C-j"      = "focus:down"
"C-k"      = "focus:up"
"C-l"      = "focus:right"
"<leader>t" = "app:terminal"
"gg"       = "cursor:top"
"t"        = "tab:new"
"?"        = "task:list"
"/"        = "find:current"
"<leader>f" = "find:current"
"<leader>/" = "find:recursive"
"<leader>e" = "app:keymap-editor"
"Enter"    = "pane:enter"
"l"        = "preview:open"
"Right"    = "preview:open"
"Ctrl+w r" = "pane:elevate"
"Ctrl+w R" = "pane:drop-elevation"
",l"       = "pane:follow-link"
"y"        = "file:yank"
"x"        = "file:cut"
"p"        = "file:paste"
",k"       = "clipboard:clear"
",d"       = "file:duplicate"
",p"       = "file:chmod"
",o"       = "file:chown"
",t"       = "file:touch"
"Ctrl+i"   = "file:properties"
",C"       = "file:checksum"
",z"       = "file:folder-size"
",R"       = "file:execute"
"Ctrl+a"   = "select:all"
"Ctrl+n"   = "select:none"
",v"       = "select:invert"
",g"       = "select:glob"
",x"       = "select:same-ext"
"Ctrl+Shift+C" = "file:copy-path"
",N"       = "file:copy-name"
"u"        = "file:undo"
"Ctrl+Shift+Z" = "file:redo"
",H"       = "undo:history"
",b"       = "archive:browse"
"d"        = "file:trash"
"D"        = "file:trash"
",M"       = "device:mount"
",U"       = "device:unmount"
",X"       = "device:eject"
",,"       = "input:context-menu"

[sidebar]
"t"       = "sidebar:open-in-new-tab"
"C-Enter" = "sidebar:open-in-new-tab"
"z"       = "sidebar:toggle-section"

[tab]
"1"      = "tab:select 1"
"["      = "tab:prev"
"]"      = "tab:next"
"q"      = "tab:close"
"r"      = "tab:rename"
"x"      = "tab:swap"

"##;

/// The default text of `theme.toml`.
///
/// The file is an optional override layer over the active Dark or Light preset
/// (A-2, D-4). Every value is commented out so no active key shadows a preset.
pub const THEME_TEXT: &str = r##"# ~/.config/bower/theme.toml
# Optional overrides for the active Dark or Light preset.
# Set general.theme = "dark" or "light" in config.toml.
# Uncomment a key to override it. A missing key keeps the preset value.
# Colours accept "#rrggbb" or a "palette.<name>" reference.
# Palette names: bg, surface, fg, muted, accent, danger, hover, active, marked, border

# [palette]
# accent = "#7aa2f7"

# [typography]
# family = "JetBrains Mono"
# size = 13.0
# small_size = 11.0
# heading_size = 11.0

# [metrics]
# border_width = 1.0
# focus_width = 2.0
# radius_panel = 0.0
# radius_control = 0.0
# radius_row = 0.0

# [metrics.shadow]
# color = "#00000080"
# offset_x = 0.0
# offset_y = 2.0
# blur = 6.0
# spread = 0.0

# [icons]
# size = 13.0
# dir = "palette.accent"
# file = "palette.fg"
# symlink = "palette.muted"
# broken = "palette.danger"
# sidebar = "palette.muted"

# [window]
# bg = "palette.bg"

# [sidebar]
# bg = "palette.surface"
# icon_size = 15.0

# [sidebar.heading]
# fg = "palette.muted"

# [main]
# bg = "palette.bg"

# [main.tabbar]
# bg = "palette.bg"

# [main.header]
# fg = "palette.muted"

# [main.pane]
# bg = "palette.bg"

# [main.status]
# fg = "palette.muted"

# [overlay]
# radius = 6.0
# opacity = 0.96

# [overlay.menu]
# bg = "palette.bg"

# [overlay.input]
# bg = "palette.surface"

# [overlay.panel]
# bg = "palette.bg"

# [overlay.tooltip]
# bg = "palette.surface"

# [overlay.notice]
# bg = "palette.surface"

# [picker]
# bg = "palette.bg"
"##;

/// The three files with their names.
pub fn all() -> [(&'static str, &'static str); 3] {
    [
        (CONFIG_FILE, CONFIG_TEXT),
        (KEYMAP_FILE, KEYMAP_TEXT),
        (THEME_FILE, THEME_TEXT),
    ]
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::keymap::Keymap;

    fn default_config_value() -> toml::Value {
        toml::from_str(CONFIG_TEXT).expect("the default config text parses")
    }

    fn default_config_table(name: &str) -> toml::Table {
        default_config_value()
            .get(name)
            .and_then(toml::Value::as_table)
            .cloned()
            .unwrap_or_else(|| panic!("the default config holds the {name} table"))
    }

    /// The default keymap names no command that left the registry (R-96,
    /// R-130, C-18).
    #[test]
    fn the_default_keymap_names_no_removed_command() {
        let keymap = Keymap::from_text(Path::new(KEYMAP_FILE), KEYMAP_TEXT)
            .expect("the default keymap text parses");
        for removed in ["file:copy", "file:move", "preview:toggle"] {
            let named = keymap
                .entries()
                .any(|(_, _, command)| command.split_whitespace().next() == Some(removed));
            assert!(
                !named,
                "the default keymap names the removed command {removed}"
            );
        }
    }

    /// The default config and theme texts parse to valid values (R-100,
    /// R-144).
    #[test]
    fn the_default_config_and_theme_parse() {
        crate::Config::from_text(Path::new(CONFIG_FILE), CONFIG_TEXT)
            .expect("the default config text parses");
        crate::Theme::from_text(Path::new(THEME_FILE), THEME_TEXT)
            .expect("the default theme text parses");
    }

    /// The default theme text holds no active override, so it cannot shadow
    /// either preset (A-2, D-4).
    #[test]
    fn the_default_theme_holds_no_active_override() {
        let value: toml::Value = toml::from_str(THEME_TEXT).expect("the default theme text parses");
        assert!(
            value.as_table().is_some_and(toml::Table::is_empty),
            "the default theme text holds an active table"
        );
        let theme = crate::Theme::from_text(Path::new(THEME_FILE), THEME_TEXT)
            .expect("the default theme text parses");
        assert_eq!(theme, crate::Theme::default());
        for line in THEME_TEXT.lines() {
            let trimmed = line.trim();
            assert!(
                trimmed.is_empty() || trimmed.starts_with('#'),
                "the default theme text holds an active line: {line}"
            );
        }
    }

    /// The commented template parses with both presets when uncommented
    /// (A-2, R-1).
    #[test]
    fn the_default_theme_template_uncomments_to_a_valid_theme() {
        let lines: Vec<&str> = THEME_TEXT.lines().collect();
        let start = lines
            .iter()
            .position(|line| *line == "# [palette]")
            .expect("the default theme holds the commented template");
        let example = lines[start..]
            .iter()
            .map(|line| line.trim())
            .filter(|line| !line.is_empty())
            .map(|line| {
                line.strip_prefix("# ")
                    .or_else(|| line.strip_prefix('#'))
                    .expect("the template example is commented")
            })
            .collect::<Vec<_>>()
            .join("\n");
        let value: toml::Value = toml::from_str(&example).expect("the template example parses");
        for section in [
            "palette",
            "typography",
            "metrics",
            "icons",
            "window",
            "sidebar",
            "main",
            "overlay",
            "picker",
        ] {
            assert!(
                value.get(section).is_some(),
                "the template example misses the [{section}] table"
            );
        }
        for mode in [crate::ThemeMode::Dark, crate::ThemeMode::Light] {
            let theme = crate::Theme::from_text(Path::new(THEME_FILE), &example)
                .expect("the uncommented template parses")
                .with_mode(mode);
            assert_eq!(theme.palette.accent.as_deref(), Some("#7aa2f7"));
            assert_eq!(theme.typography.family.as_deref(), Some("JetBrains Mono"));
            assert_eq!(theme.sidebar.heading.fg.as_deref(), Some("palette.muted"));
        }
    }

    /// The default config text sets `general.theme` to `dark` (R-7).
    #[test]
    fn the_default_config_general_table_holds_the_theme_mode() {
        let general = default_config_table("general");
        assert_eq!(
            general.get("theme").and_then(toml::Value::as_str),
            Some("dark")
        );
        let config = crate::Config::from_text(Path::new(CONFIG_FILE), CONFIG_TEXT)
            .expect("the default config text parses");
        assert_eq!(config.general.theme, crate::ThemeMode::Dark);
    }

    /// The default config text holds the favorite prompt keys and no favorite
    /// rows (R-153, R-168, D-164).
    #[test]
    fn the_default_config_favorites_table_holds_no_rows() {
        let favorites = default_config_table("favorites");
        assert!(!favorites.contains_key("items"), "{CONFIG_TEXT}");
        assert_eq!(
            favorites
                .get("prompt_add_dir")
                .and_then(toml::Value::as_bool),
            Some(false)
        );
        assert_eq!(
            favorites
                .get("prompt_add_file")
                .and_then(toml::Value::as_bool),
            Some(false)
        );
        let config = crate::Config::from_text(Path::new(CONFIG_FILE), CONFIG_TEXT)
            .expect("the default config text parses");
        assert_eq!(
            config.favorites,
            crate::config::Favorites::default(),
            "the legacy default rows serve the migration"
        );
    }

    /// The default config text sets the three sort flags (R-3, A-1).
    #[test]
    fn the_default_config_general_table_holds_the_sort_flags() {
        let general = default_config_table("general");
        assert_eq!(
            general.get("dirs_first").and_then(toml::Value::as_bool),
            Some(true)
        );
        assert_eq!(
            general.get("natural_sort").and_then(toml::Value::as_bool),
            Some(true)
        );
        assert_eq!(
            general
                .get("case_insensitive")
                .and_then(toml::Value::as_bool),
            Some(true)
        );
    }

    /// The default config text holds both search prewarm keys (R-217).
    #[test]
    fn the_default_config_search_table_holds_the_prewarm_keys() {
        let search = default_config_table("search");
        assert_eq!(
            search.get("prewarm").and_then(toml::Value::as_bool),
            Some(true)
        );
        assert_eq!(
            search.get("prewarm_root").and_then(toml::Value::as_bool),
            Some(false)
        );
    }

    /// One chord text in a form that ignores the modifier aliases (D-19).
    fn chord_key(text: &str) -> String {
        text.split_whitespace()
            .map(|token| {
                let token = token.replace('+', "-");
                let parts: Vec<&str> = token.split('-').collect();
                if parts.len() == 1 {
                    return token;
                }
                let (mods, key) = parts.split_at(parts.len() - 1);
                let mut ctrl = false;
                let mut shift = false;
                let mut alt = false;
                let mut sup = false;
                for part in mods {
                    match part.to_ascii_lowercase().as_str() {
                        "c" | "ctrl" | "control" => ctrl = true,
                        "s" | "shift" => shift = true,
                        "a" | "alt" | "m" | "meta" => alt = true,
                        "d" | "super" | "cmd" | "win" => sup = true,
                        _ => {}
                    }
                }
                let mut out = Vec::new();
                if ctrl {
                    out.push("C".to_string());
                }
                if shift {
                    out.push("S".to_string());
                }
                if alt {
                    out.push("A".to_string());
                }
                if sup {
                    out.push("D".to_string());
                }
                out.push(key[0].to_string());
                out.join("-")
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The default keymap holds the double-comma context menu and the sidebar
    /// keys without a bare comma (R-10, R-11, R-15, AG-1, A-5, D-5).
    #[test]
    fn the_default_keymap_holds_the_double_comma_and_sidebar_keys() {
        let keymap = Keymap::from_text(Path::new(KEYMAP_FILE), KEYMAP_TEXT)
            .expect("the default keymap text parses");
        let mgr = keymap
            .section("mgr")
            .expect("the keymap holds the mgr table");
        assert_eq!(
            mgr.get(",,").map(String::as_str),
            Some("input:context-menu")
        );
        assert_eq!(mgr.get(","), None, "the default keymap binds bare comma");
        let comma_cases = [
            (",l", "pane:follow-link"),
            (",M", "device:mount"),
            (",U", "device:unmount"),
            (",X", "device:eject"),
        ];
        for (chord, id) in comma_cases {
            assert_eq!(
                mgr.get(chord).map(String::as_str),
                Some(id),
                "the chord {chord}"
            );
        }
        let sidebar = keymap
            .section("sidebar")
            .expect("the keymap holds the sidebar table");
        let sidebar_cases = [
            ("t", "sidebar:open-in-new-tab"),
            ("C-Enter", "sidebar:open-in-new-tab"),
            ("z", "sidebar:toggle-section"),
        ];
        for (chord, id) in sidebar_cases {
            assert_eq!(
                sidebar.get(chord).map(String::as_str),
                Some(id),
                "the chord {chord}"
            );
        }
    }

    /// No section of the default keymap binds one chord twice (N-19).
    #[test]
    fn the_default_keymap_holds_no_duplicate_chord() {
        let keymap = Keymap::from_text(Path::new(KEYMAP_FILE), KEYMAP_TEXT)
            .expect("the default keymap text parses");
        let mut seen = std::collections::BTreeMap::new();
        for (section, chord, command) in keymap.entries() {
            let key = (section.to_string(), chord_key(chord));
            if let Some(first) = seen.insert(key, command) {
                panic!("section {section} binds {chord} to {first} and {command}");
            }
        }
    }

    /// The default keymap holds every new chord of the design table that the
    /// catalog holds (N-19).
    #[test]
    fn the_default_keymap_holds_every_new_chord() {
        let keymap = Keymap::from_text(Path::new(KEYMAP_FILE), KEYMAP_TEXT)
            .expect("the default keymap text parses");
        let mgr = keymap
            .section("mgr")
            .expect("the keymap holds the mgr table");
        let cases = [
            ("Enter", "pane:enter"),
            ("l", "preview:open"),
            ("Right", "preview:open"),
            ("Ctrl+w r", "pane:elevate"),
            ("Ctrl+w R", "pane:drop-elevation"),
            (",l", "pane:follow-link"),
            ("y", "file:yank"),
            ("x", "file:cut"),
            ("p", "file:paste"),
            (",k", "clipboard:clear"),
            (",d", "file:duplicate"),
            (",p", "file:chmod"),
            (",o", "file:chown"),
            (",t", "file:touch"),
            ("Ctrl+i", "file:properties"),
            (",C", "file:checksum"),
            (",z", "file:folder-size"),
            (",R", "file:execute"),
            ("Ctrl+a", "select:all"),
            ("Ctrl+n", "select:none"),
            (",v", "select:invert"),
            (",g", "select:glob"),
            (",x", "select:same-ext"),
            ("Ctrl+Shift+C", "file:copy-path"),
            (",N", "file:copy-name"),
            ("u", "file:undo"),
            ("Ctrl+Shift+Z", "file:redo"),
            (",H", "undo:history"),
            (",b", "archive:browse"),
            ("/", "find:current"),
            ("d", "file:trash"),
            ("D", "file:trash"),
            (",M", "device:mount"),
            (",U", "device:unmount"),
            (",X", "device:eject"),
        ];
        for (chord, id) in cases {
            assert_eq!(
                mgr.get(chord).map(String::as_str),
                Some(id),
                "the chord {chord}"
            );
        }
    }

    /// True when the text holds the command id as one token.
    fn names_command(text: &str, id: &str) -> bool {
        text.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '_')))
            .any(|token| token == id)
    }

    /// The shipped files name no command that left the registry (R-96,
    /// R-130, C-18).
    #[test]
    fn the_shipped_files_name_no_removed_command() {
        let readme =
            std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../README.md"))
                .expect("the README file");
        let shipped = [
            (CONFIG_FILE, CONFIG_TEXT),
            (KEYMAP_FILE, KEYMAP_TEXT),
            (THEME_FILE, THEME_TEXT),
            ("README.md", readme.as_str()),
        ];
        for (file, text) in shipped {
            for removed in ["file:copy", "file:move", "preview:toggle"] {
                assert!(
                    !names_command(text, removed),
                    "{file} names the removed command {removed}"
                );
            }
        }
    }
}
