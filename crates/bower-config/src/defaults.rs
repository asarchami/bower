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
# preview_delay is accepted and ignored (C-18, D-129)
sort            = "name"       # name | size | mtime | ext  (R-32)
reverse         = false
dirs_first      = true         # directories before files (R-3, A-1)
natural_sort    = true         # file2 before file10 (R-3, A-1)
case_insensitive = true        # compare names without letter case (R-3, A-1)
ratio           = [0.18, 0.82] # sidebar, main; a third part joins main  (R-1)
linemode        = "name"       # name | permissions | size | time | all  (R-35)
view_mode       = "details"    # icons | details | columns  (R-2)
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
pub const THEME_TEXT: &str = r##"# ~/.config/bower/theme.toml
[palette]
bg          = "#14161a"
sidebar     = "#0f1115"
fg          = "#e8e6e3"
muted       = "#9aa0a6"
accent      = "#d7a86e"
marked      = "#2a2f37"
cursor      = "#382f24"
hover       = "#1b1e24"
rejected    = "#e06c75"
transparent = "#00000000"

[region]
sidebar_bg  = "palette.sidebar"
pane_bg     = "palette.bg"
preview_bg  = "palette.sidebar"  # old panel key, ignored (D-131)
status_bg   = "palette.sidebar"
border      = "palette.muted"

[row]
name        = "palette.fg"
meta        = "palette.muted"
hidden      = "palette.muted"
marked_bg   = "palette.marked"
hover_bg    = "palette.hover"
cursor_bg   = "palette.cursor"

[icon]
dir         = "palette.accent"
file        = "palette.fg"
symlink     = "palette.muted"
broken      = "palette.rejected"

[text]
family      = "monospace"
size        = 13.0

[border]
width       = 1.0
focus_width = 2.0

[radius]
panel       = 0.0
control     = 0.0
row         = 0.0

[shadow]
color       = "#00000000"
offset_x    = 0.0
offset_y    = 0.0
blur        = 0.0
spread      = 0.0

# Commented example for one surface (R-262, D-265). Uncomment to override.
# Every key is optional. A missing key uses its shared token or built-in value.
# [surface.palette]
# bg = "palette.bg"
# fg = "palette.fg"
# muted_fg = "palette.muted"
# accent = "palette.accent"
# rejected = "palette.rejected"
# hidden_fg = "palette.muted"
# hover_bg = "palette.hover"
# active_bg = "palette.cursor"
# marked_bg = "palette.marked"
# opacity = 1.0
# icon.dir = "palette.accent"
# font.family = "monospace"
# font.size = 12.0
# font.weight = 400.0
# heading.size = 11.0
# heading.color = "palette.muted"
# heading.margin_top = 4.0
# heading.padding_top = 6.0
# heading.border_color = "palette.muted"
# heading.border_width = 1.0
# border.color = "palette.muted"
# border.width = 1.0
# border.focus_color = "palette.accent"
# border.focus_width = 2.0
# radius = 0.0
# shape.padding_x = 8.0
# shape.padding_y = 6.0
# shape.item_padding_x = 6.0
# shape.item_padding_y = 2.0
# shape.gap = 2.0
# shape.item_gap = 8.0
# shape.control_padding_x = 6.0
# shape.control_padding_y = 2.0
# shape.option_padding_x = 12.0
# shape.option_padding_y = 2.0
# shape.button_padding_x = 12.0
# shape.button_padding_y = 4.0
# shape.control_gap = 8.0
# shape.option_gap = 1.0
# shape.margin_x = 0.0
# shape.margin_y = 0.0
# shape.margin_top = 0.0
# shape.height = 0.0
# shape.min_width = 0.0
# shape.min_height = 0.0
# shape.row_height = 21.0
# shape.icon_width = 16.0
# shape.key_width = 60.0
# shape.width_share = 0.55
# caret.color = "palette.accent"
# caret.width = 2.0
# caret.height = 16.0
# separator.color = "palette.muted"
# separator.height = 1.0
# separator.margin_x = 4.0
# separator.margin_y = 2.0
# shadow.color = "#00000000"
# shadow.offset_x = 0.0
# shadow.offset_y = 0.0
# shadow.blur = 0.0
# shadow.spread = 0.0

# Known surface names:
# window, sidebar, pane, pane_empty, pane_header, prompt, tabbar, status,
# notices, hint, palette, favorite_files, tasks, history, properties, checksum,
# menu, input, input_field, search_bar, search_field, search_modal, drag,
# picker_window, picker_path, picker_places, picker_entries, picker_filter,
# picker_choices, picker_save, picker_new_folder, picker_dialog, picker_messages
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

    /// The default theme text holds every shape key with the current look
    /// (R-246, R-250, D-247).
    #[test]
    fn the_default_theme_holds_the_shape_keys() {
        let value: toml::Value = toml::from_str(THEME_TEXT).expect("the default theme text parses");
        let palette = value
            .get("palette")
            .and_then(toml::Value::as_table)
            .expect("the default theme holds the palette table");
        assert_eq!(
            palette.get("transparent").and_then(toml::Value::as_str),
            Some("#00000000")
        );
        let border = value
            .get("border")
            .and_then(toml::Value::as_table)
            .expect("the default theme holds the border table");
        assert_eq!(
            border.get("width").and_then(toml::Value::as_float),
            Some(1.0)
        );
        assert_eq!(
            border.get("focus_width").and_then(toml::Value::as_float),
            Some(2.0)
        );
        let radius = value
            .get("radius")
            .and_then(toml::Value::as_table)
            .expect("the default theme holds the radius table");
        assert_eq!(
            radius.get("panel").and_then(toml::Value::as_float),
            Some(0.0)
        );
        assert_eq!(
            radius.get("control").and_then(toml::Value::as_float),
            Some(0.0)
        );
        assert_eq!(radius.get("row").and_then(toml::Value::as_float), Some(0.0));
        let shadow = value
            .get("shadow")
            .and_then(toml::Value::as_table)
            .expect("the default theme holds the shadow table");
        assert_eq!(
            shadow.get("color").and_then(toml::Value::as_str),
            Some("#00000000")
        );
        assert_eq!(
            shadow.get("offset_x").and_then(toml::Value::as_float),
            Some(0.0)
        );
        assert_eq!(
            shadow.get("offset_y").and_then(toml::Value::as_float),
            Some(0.0)
        );
        assert_eq!(
            shadow.get("blur").and_then(toml::Value::as_float),
            Some(0.0)
        );
        assert_eq!(
            shadow.get("spread").and_then(toml::Value::as_float),
            Some(0.0)
        );
    }

    /// True when the TOML value holds one dotted key path.
    fn holds_key_path(value: &toml::Value, path: &[&str]) -> bool {
        let Some(table) = value.as_table() else {
            return false;
        };
        match path {
            [] => true,
            [name] => table.contains_key(*name),
            [name, rest @ ..] => table
                .get(*name)
                .is_some_and(|child| holds_key_path(child, rest)),
        }
    }

    /// The default theme text holds one commented full surface example
    /// (R-262, D-265).
    #[test]
    fn the_default_theme_comments_a_full_surface_example() {
        let lines: Vec<&str> = THEME_TEXT.lines().collect();
        let start = lines
            .iter()
            .position(|line| *line == "# [surface.palette]")
            .expect("the default theme holds the commented surface example");
        let example_lines: Vec<&str> = lines[start..]
            .iter()
            .copied()
            .take_while(|line| line.starts_with('#'))
            .collect();
        assert_eq!(example_lines.first().copied(), Some("# [surface.palette]"));
        let example = example_lines
            .iter()
            .copied()
            .map(|line| line.strip_prefix("# ").unwrap_or(line))
            .collect::<Vec<_>>()
            .join("\n");
        let value: toml::Value = toml::from_str(&example).expect("the commented example parses");
        let surface = value
            .get("surface")
            .and_then(|surface| surface.get("palette"))
            .expect("the commented example holds the palette surface");
        let keys = [
            "bg",
            "fg",
            "muted_fg",
            "accent",
            "rejected",
            "hidden_fg",
            "hover_bg",
            "active_bg",
            "marked_bg",
            "opacity",
            "icon.dir",
            "font.family",
            "font.size",
            "font.weight",
            "heading.size",
            "heading.color",
            "heading.margin_top",
            "heading.padding_top",
            "heading.border_color",
            "heading.border_width",
            "border.color",
            "border.width",
            "border.focus_color",
            "border.focus_width",
            "radius",
            "shape.padding_x",
            "shape.padding_y",
            "shape.item_padding_x",
            "shape.item_padding_y",
            "shape.control_padding_x",
            "shape.control_padding_y",
            "shape.option_padding_x",
            "shape.option_padding_y",
            "shape.button_padding_x",
            "shape.button_padding_y",
            "shape.gap",
            "shape.item_gap",
            "shape.control_gap",
            "shape.option_gap",
            "shape.margin_x",
            "shape.margin_y",
            "shape.margin_top",
            "shape.height",
            "shape.min_width",
            "shape.min_height",
            "shape.row_height",
            "shape.icon_width",
            "shape.key_width",
            "shape.width_share",
            "caret.color",
            "caret.width",
            "caret.height",
            "separator.color",
            "separator.height",
            "separator.margin_x",
            "separator.margin_y",
            "shadow.color",
            "shadow.offset_x",
            "shadow.offset_y",
            "shadow.blur",
            "shadow.spread",
        ];
        for key in keys {
            let path: Vec<&str> = key.split('.').collect();
            assert!(
                holds_key_path(surface, &path),
                "the commented example misses the key {key}"
            );
        }
        let combined = format!("{THEME_TEXT}\n{example}\n");
        let theme = crate::Theme::from_text(Path::new(THEME_FILE), &combined)
            .expect("the uncommented example parses with the default theme");
        assert!(theme.surface.contains_key("palette"));
    }

    /// The default theme text names every known surface in a comment (R-262,
    /// D-265).
    #[test]
    fn the_default_theme_lists_every_known_surface_name() {
        let lines: Vec<&str> = THEME_TEXT.lines().collect();
        let start = lines
            .iter()
            .position(|line| *line == "# Known surface names:")
            .expect("the default theme holds the surface name comment");
        let names: Vec<&str> = lines[start + 1..]
            .iter()
            .copied()
            .take_while(|line| line.starts_with("# "))
            .flat_map(|line| line.strip_prefix("# ").unwrap_or(line).split(','))
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .collect();
        assert_eq!(names.len(), 33);
        assert_eq!(names.as_slice(), crate::theme::KNOWN_SURFACES);
        for name in crate::theme::KNOWN_SURFACES {
            assert!(
                names.contains(name),
                "the surface name comment misses {name}"
            );
        }
    }

    /// The default theme text holds no active surface key (R-262, D-265).
    #[test]
    fn the_default_theme_has_no_active_surface_override() {
        let value: toml::Value = toml::from_str(THEME_TEXT).expect("the default theme text parses");
        assert!(
            value.get("surface").is_none(),
            "the default theme text holds an active surface table"
        );
        let theme = crate::Theme::from_text(Path::new(THEME_FILE), THEME_TEXT)
            .expect("the default theme text parses");
        assert!(
            theme.surface.is_empty(),
            "the default theme text resolves a surface override"
        );
    }

    /// The default config text holds the favorite prompt keys and no favorite
    /// rows (R-153, R-168, D-164).
    #[test]
    fn the_default_config_favorites_table_holds_no_rows() {
        let value: toml::Value =
            toml::from_str(CONFIG_TEXT).expect("the default config text parses");
        let favorites = value
            .get("favorites")
            .and_then(toml::Value::as_table)
            .expect("the default config holds the favorites table");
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
        let value: toml::Value =
            toml::from_str(CONFIG_TEXT).expect("the default config text parses");
        let general = value
            .get("general")
            .and_then(toml::Value::as_table)
            .expect("the default config holds the general table");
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
        let value: toml::Value =
            toml::from_str(CONFIG_TEXT).expect("the default config text parses");
        let search = value
            .get("search")
            .and_then(toml::Value::as_table)
            .expect("the default config holds the search table");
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
