//! The default text of the three config files.
//!
//! The text matches `design.md` sections 3.6 and 3.8. A test compares the
//! parsed result with `Config::default()`.

pub const CONFIG_FILE: &str = "config.toml";
pub const KEYMAP_FILE: &str = "keymap.toml";
pub const THEME_FILE: &str = "theme.toml";

pub const CONFIG_TEXT: &str = r##"# ~/.config/bower/config.toml
[general]
show_hidden     = false
preview_delay   = 120          # accepted and ignored (C-18, D-129)
sort            = "name"       # name | size | mtime | ext  (R-32)
reverse         = false
ratio           = [0.18, 0.82] # sidebar, main; a third part joins main  (R-1)
linemode        = "name"       # name | permissions | size | time  (R-35)
follow_symlinks = false
confirm_delete  = "always"     # always | big | never  (R-27)
hint_delay      = 300          # ms, chord hint panel (R-67)
leader          = "\\"         # chord sequence (R-76, D-23)

[preview]
program           = "oxeye"    # the overlay program (R-97, R-100)
enabled           = true       # R-100
overlay_args      = ["--preview"]
archive_max_bytes = 268435456  # 256 MB (R-124, N-22)
# The old panel keys load and do nothing (C-18).

[elevation]
enabled         = true         # R-102, R-105, R-107
timeout_seconds = 120          # one pkexec wait; 0 gives no limit  (R-105)

[operations]
undo_limit        = 100        # A-23, D-91
undo_max_age_days = 30         # A-23, D-91

[session]
restore = true                 # R-44, D-26

[terminal]
command = "foot"               # started by app:terminal (R-37, D-16)

[shell]
command = "$SHELL -l"          # run by app:shell in the pane directory (R-37)

[search]
recursive_engine = "auto"      # auto | fd | rg | walk  (R-34, D-30)
max_depth        = 8

[archive]
extract_beside = true          # false extracts into the pane directory (R-38)

[favorites]
items = [
  { name = "Home",      path = "~" },
  { name = "Downloads", path = "~/Downloads" },
]

[opener]
rules = [
  { mime = "inode/directory", open = "self" },
  { suffix = "rs",  open = "code {path}" },
]
"##;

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
"<leader>f" = "find:current"
"<leader>/" = "find:recursive"
"<leader>e" = "app:keymap-editor"

[tab]
"1"      = "tab:select 1"
"["      = "tab:prev"
"]"      = "tab:next"
"q"      = "tab:close"
"r"      = "tab:rename"
"x"      = "tab:swap"

"##;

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
        for removed in ["file:copy", "file:move", "file:delete", "preview:toggle"] {
            let named = keymap
                .entries()
                .any(|(_, _, command)| command.split_whitespace().next() == Some(removed));
            assert!(
                !named,
                "the default keymap names the removed command {removed}"
            );
        }
    }
}
