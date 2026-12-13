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
preview_delay   = 120          # ms
sort            = "name"       # name | size | mtime | ext  (R-32)
reverse         = false
ratio           = [0.18, 0.62, 0.20]   # sidebar, main, preview  (R-1)
linemode        = "name"       # name | permissions | size | time  (R-35)
follow_symlinks = false
confirm_delete  = "always"     # always | big | never  (R-27)
hint_delay      = 300          # ms, chord hint panel (R-67)
leader          = "\\"         # chord sequence (R-76, D-23)

[preview]
collapsed     = false          # R-9
width         = 0.20           # restored value when the panel expands
scroll_step   = 3              # later release (R-24)
text_max_bytes = 8388608       # later release (R-18)
text_max_lines = 2000          # later release (R-18)
image_max_px   = 4096          # later release (R-19)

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
"C-p"      = "preview:toggle"
"C-w v"    = "view:split-v"
"C-w s"    = "view:split-h"
"C-w c"    = "pane:close"
"C-w f"    = "focus:next"
"C-h"      = "focus:left"
"."        = "view:toggle-hidden"
"C-j"      = "focus:down"
"C-k"      = "focus:up"
"C-l"      = "focus:right"
"C-w t"    = "app:terminal"
"C-w z"    = "pane:swap"
"p q"      = "pane:close"
"p s"      = "view:split-h"
"p v"      = "view:split-v"
"p x"      = "pane:swap"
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
preview_bg  = "palette.sidebar"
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
