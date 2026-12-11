//! The window root: the sidebar, the tab bar, the pane list, and the preview
//! in one view tree (design sections 1, 6, 7, and 8).
//!
//! The root holds one app state and one theme. A caller attaches the pane list
//! that the window builds, so the middle region draws a real list. The root
//! also holds the key dispatch, so one chord runs one command and the next
//! frame shows the result (design section 3.3, R-42).

use std::sync::Arc;

use bower_config::{LineMode, Theme};
use bower_core::{
    AppState, Chord, CmdCtx, FocusId, Mods, Notice, NoticeKind, Notifier, Outcome, Pane, Tab,
    TaskEngine,
};
use bower_fs::Storage;
use bower_preview::PreviewBody;
use bower_shared::PlatformKey;

use crate::colour::hex;
use crate::dispatch::{self, Dispatcher, Step};
use crate::gpui_prelude::component::list::ListState;
// An explicit list, because the prelude glob also brings gpui's `test` name.
use crate::gpui_prelude::{
    Context, Div, Entity, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render,
    Rgba, Styled, Window, div, px, relative,
};
use crate::pane::{PaneDelegate, PaneView, RowSource};
use crate::preview::PreviewView;
use crate::sidebar::SidebarView;
use crate::tabbar::{TabBar, chips};

/// The width share of the sidebar (R-1).
const SIDEBAR_SHARE: f32 = 0.18;

/// The width share of the preview panel (R-1).
const PREVIEW_SHARE: f32 = 0.20;

/// The preview text before the first hover (design section 8).
pub const SELECT_ENTRY: &str = "Select an entry";

/// The row text of the focused pane of the active tab (design section 5).
///
/// The helper reads the state only, so a test proves the row set with no
/// window.
pub fn boot_rows(state: &AppState) -> Vec<String> {
    let Some(pane) = focus_pane(state) else {
        return Vec::new();
    };
    let marked = vec![false; pane.listing.entries.len()];
    let rows = RowSource::new(pane, LineMode::Name, marked);
    (0..rows.count()).map(|index| rows.label(index)).collect()
}

/// The focused pane of the active tab.
fn focus_pane(state: &AppState) -> Option<&Pane> {
    state.active_tab().and_then(Tab::focused)
}

/// The handles that one window gives to the root (design section 3.3).
///
/// The dispatcher holds the keymap and the registry. The task engine and the
/// notifier serve the `CmdCtx` of each command run.
pub struct WindowHandles {
    pub dispatcher: Dispatcher,
    pub tasks: TaskEngine,
    pub notifier: Notifier,
    pub storage: Arc<dyn Storage>,
    pub shell_template: String,
    pub terminal_template: String,
}

/// The view tree of one window (design section 1).
pub struct Root {
    pub state: AppState,
    pub theme: Theme,
    /// The pane list of the active tab. `None` before the window builds it.
    pub list: Option<Entity<ListState<PaneDelegate>>>,
    pub sidebar: SidebarView,
    pub tabbar: TabBar,
    pub preview: PreviewView,
    pub dispatcher: Dispatcher,
    pub tasks: TaskEngine,
    pub notifier: Notifier,
    /// The prompt of the bottom bar. A waiting prefix and a command that needs
    /// input set it (design section 18, R-70).
    pub prompt: Option<String>,
    storage: Arc<dyn Storage>,
    shell_template: String,
    terminal_template: String,
}

impl Root {
    /// Build the three regions of one app state.
    pub fn new(state: AppState, theme: Theme, handles: WindowHandles) -> Self {
        let focused = state.focus == FocusId::Sidebar;
        let sidebar = SidebarView::new(state.sidebar.clone(), focused, theme.clone());
        let tabbar = TabBar::new(chips(&state.tabs, state.active, &[]), theme.clone());
        let mut preview = PreviewView::new(theme.clone());
        preview.state.body = PreviewBody::Message(SELECT_ENTRY.to_string());
        Self {
            state,
            theme,
            list: None,
            sidebar,
            tabbar,
            preview,
            dispatcher: handles.dispatcher,
            tasks: handles.tasks,
            notifier: handles.notifier,
            prompt: None,
            storage: handles.storage,
            shell_template: handles.shell_template,
            terminal_template: handles.terminal_template,
        }
    }

    /// Walk one key through the keymap and run the command that the key names.
    ///
    /// The answer is true when the key reached a command or a waiting prefix.
    /// The caller redraws the frame either way (design section 9, R-42).
    pub fn on_key(&mut self, key: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        let Ok(key) = PlatformKey::parse(key) else {
            return false;
        };
        let chord = Chord {
            mods: Mods {
                ctrl,
                alt,
                shift,
                sup: false,
            },
            key,
        };
        match self.dispatcher.press(chord) {
            Step::Prefix => {
                self.prompt = Some(self.pending_text());
                true
            }
            Step::Run(id) => {
                self.prompt = None;
                let target = self.state.focus;
                let outcome = {
                    let mut cx = CmdCtx {
                        state: &mut self.state,
                        storage: &self.storage,
                        tasks: &self.tasks,
                        notify: &self.notifier,
                        target,
                        shell_template: &self.shell_template,
                        terminal_template: &self.terminal_template,
                    };
                    dispatch::run(&self.dispatcher.registry, id, &mut cx)
                };
                match outcome {
                    Outcome::Handled => true,
                    Outcome::Rejected(reason) => {
                        self.notifier.push(Notice {
                            kind: NoticeKind::Error,
                            text: reason,
                            action: None,
                        });
                        // The command took the key, and the notice holds the
                        // reason.
                        true
                    }
                    Outcome::NeedsInput(spec) => {
                        self.prompt = Some(spec.prompt);
                        true
                    }
                }
            }
            Step::Miss => {
                self.prompt = None;
                false
            }
        }
    }

    /// The pending chords as the text of the bottom bar.
    fn pending_text(&self) -> String {
        self.dispatcher
            .pending
            .iter()
            .map(|chord| chord.to_string())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The prompt of the bottom bar. A waiting prefix shows its chords.
    pub fn prompt_text(&self) -> Option<String> {
        if !self.dispatcher.pending.is_empty() {
            return Some(self.pending_text());
        }
        self.prompt.clone()
    }

    /// Attach the pane list that the window builds (design section 5).
    pub fn with_pane_list(mut self, list: Entity<ListState<PaneDelegate>>) -> Self {
        self.list = Some(list);
        self
    }

    fn colour(&self, group: &str, name: &str, fallback: &str) -> Rgba {
        let value = self.theme.color(group, name).unwrap_or(fallback);
        hex(value)
    }

    /// The middle column: the tab bar over the pane list.
    fn main_column(&self, text_colour: Rgba) -> Div {
        let body = match &self.list {
            Some(list) => div()
                .flex()
                .flex_col()
                .flex_1()
                .child(PaneView::element(list)),
            None => {
                let at = focus_pane(&self.state)
                    .map(|pane| pane.at.to_string())
                    .unwrap_or_default();
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .px(px(8.0))
                    .py(px(4.0))
                    .text_size(px(12.0))
                    .text_color(text_colour)
                    .child(at)
            }
        };
        let mut column = div()
            .flex()
            .flex_col()
            .flex_1()
            .child(self.tabbar.element())
            .child(body);
        if let Some(prompt) = self.prompt_text() {
            let accent = self.colour("palette", "accent", "#c8a15a");
            column = column.child(
                div()
                    .h(px(20.0))
                    .px(px(8.0))
                    .text_size(px(12.0))
                    .text_color(accent)
                    .child(prompt),
            );
        }
        column
    }
}

/// Read one gpui key name as a `PlatformKey` name and a shift flag.
///
/// gpui names the named keys in lower case. It reports a shifted letter as a
/// lower-case letter with the shift flag. `PlatformKey` holds `Esc`, `PageUp`,
/// and an upper-case letter (design section 3.7).
pub fn key_name(key: &str, shift: bool) -> (String, bool) {
    let named = match key {
        "escape" => "Esc",
        "space" => "Space",
        "enter" => "Enter",
        "tab" => "Tab",
        "backspace" => "Backspace",
        "delete" => "Delete",
        "insert" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" | "page_up" => "PageUp",
        "pagedown" | "page_down" => "PageDown",
        "up" => "Up",
        "down" => "Down",
        "left" => "Left",
        "right" => "Right",
        other => other,
    };
    let letter = named.chars().count() == 1
        && named
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic());
    if shift && letter {
        (named.to_ascii_uppercase(), false)
    } else {
        (named.to_string(), shift)
    }
}

/// One region of the row: a width share, a background, and a left border.
fn region(share: f32, background: Rgba, border: Rgba, body: Div) -> Div {
    div()
        .flex()
        .flex_col()
        .h_full()
        .w(relative(share))
        .bg(background)
        .border_l_1()
        .border_color(border)
        .child(body)
}

impl Render for Root {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let background = self.colour("region", "pane_bg", "#1b1b1f");
        let border = self.colour("region", "border", "#8a8a8a");
        let text_colour = self.colour("row", "name", "#e6e6e6");
        let sidebar = self.sidebar.element();
        let preview = self.preview.element();
        let main = self.main_column(text_colour);
        // gpui binds a key listener to an element, so the root element holds
        // the handler. A prefix waits and a command run redraws the frame.
        let keys = cx.listener(|root, event: &KeyDownEvent, _window, cx| {
            let keystroke = &event.keystroke;
            let (key, shift) = key_name(&keystroke.key, keystroke.modifiers.shift);
            let handled = root.on_key(
                &key,
                keystroke.modifiers.control,
                shift,
                keystroke.modifiers.alt,
            );
            cx.notify();
            if handled {
                cx.stop_propagation();
            }
        });
        div()
            .flex()
            .flex_row()
            .size_full()
            .bg(background)
            .on_key_down(keys)
            .child(region(SIDEBAR_SHARE, background, border, sidebar))
            .child(main)
            .child(region(PREVIEW_SHARE, background, border, preview))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bower_shared::{Entry, Listing, Location, PaneId, TabId};

    use super::*;

    /// One tab with three entries.
    fn state() -> AppState {
        let at = Location::new_local("/tmp/one");
        let listing = Listing {
            at,
            entries: Arc::from(vec![
                Entry::file("alpha.txt"),
                Entry::file("beta.txt"),
                Entry::file("gamma.txt"),
            ]),
            generation: 0,
            readable: true,
            truncated: false,
        };
        AppState::new(Tab::new(TabId(1), Pane::new(PaneId(1), listing)))
    }

    #[test]
    fn the_boot_rows_hold_the_three_names_of_the_focused_pane() {
        let state = state();
        assert_eq!(boot_rows(&state), ["alpha.txt", "beta.txt", "gamma.txt"]);
    }

    /// The handles of one test window: the shipped keymap, one worker, and the
    /// local storage.
    fn handles() -> WindowHandles {
        let keymap = bower_config::Keymap::from_text(
            std::path::Path::new("keymap.toml"),
            bower_config::defaults::KEYMAP_TEXT,
        )
        .unwrap();
        let registry = bower_core::full_registry();
        let bindings = bower_core::build_keymap(&keymap, &registry, "\\").unwrap();
        let storage: Arc<dyn Storage> = Arc::new(bower_fs::Local::new());
        WindowHandles {
            dispatcher: Dispatcher::new(bindings, registry),
            tasks: TaskEngine::new(1, Arc::clone(&storage)),
            notifier: Notifier::new(),
            storage,
            shell_template: String::new(),
            terminal_template: String::new(),
        }
    }

    fn root() -> Root {
        Root::new(state(), Theme::default(), handles())
    }

    #[test]
    fn one_tab_gives_one_chip_one_pane_and_the_same_rows() {
        let root = root();
        assert_eq!(root.state.tabs.len(), 1);
        assert_eq!(root.state.active_tab().map(|tab| tab.panes.len()), Some(1));
        assert_eq!(root.tabbar.chips.len(), 1);
        assert_eq!(root.tabbar.chips[0].title, "one");
        assert!(root.sidebar.rows().is_empty());
        assert!(root.list.is_none());
        assert_eq!(root.preview.rows()[0].1, SELECT_ENTRY);
        assert_eq!(
            boot_rows(&root.state),
            ["alpha.txt", "beta.txt", "gamma.txt"]
        );
    }

    #[test]
    fn a_state_without_a_tab_gives_no_rows() {
        let empty = AppState::default();
        assert!(boot_rows(&empty).is_empty());
    }

    #[test]
    fn one_chord_runs_one_command() {
        let mut root = root();
        assert_eq!(root.state.tabs.len(), 1);
        assert!(root.on_key("t", false, false, false));
        assert_eq!(root.state.tabs.len(), 2);
        assert!(root.notifier.is_empty());
        assert!(!root.state.preview.collapsed);
        assert!(root.on_key("p", true, false, false));
        assert!(root.state.preview.collapsed);
    }

    #[test]
    fn an_unbound_key_gives_no_command_and_no_notice() {
        let mut root = root();
        assert!(!root.on_key("z", false, false, false));
        assert!(root.notifier.is_empty());
        assert_eq!(root.prompt_text(), None);
    }

    #[test]
    fn a_waiting_prefix_shows_its_chords() {
        let mut root = root();
        assert!(root.on_key("g", false, false, false));
        assert_eq!(root.prompt_text(), Some("g".to_string()));
        assert!(root.on_key("g", false, false, false));
        assert_eq!(root.prompt_text(), None);
    }

    #[test]
    fn a_stub_command_pushes_one_error_notice() {
        let mut root = root();
        assert!(root.on_key("b", true, false, false));
        let notices = root.notifier.snapshot();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind, NoticeKind::Error);
        assert!(notices[0].text.contains("sidebar:toggle"));
    }

    #[test]
    fn a_shifted_letter_gives_the_upper_case_key() {
        assert_eq!(key_name("g", true), ("G".to_string(), false));
        assert_eq!(key_name("j", false), ("j".to_string(), false));
        assert_eq!(key_name("escape", false), ("Esc".to_string(), false));
        assert_eq!(key_name("space", true), ("Space".to_string(), true));
    }
}
