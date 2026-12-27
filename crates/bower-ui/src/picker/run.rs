//! The picker window boot and request map (R-229, N-46, N-48, C-44, A-110,
//! D-230, D-232).
//!
//! `run` starts the GPUI application for the portal backend and opens one
//! window per request. `PickerRunner` keeps the request-to-window map and
//! sends Cancel when a window closes without an outcome. The runner attaches
//! no parent window and draws no backdrop (A-110, D-232).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use bower_config::Theme;
use bower_core::{PickerOutcome, PickerRequest};
use bower_fs::Storage;
use bower_shared::Location;

use crate::gpui_prelude::{
    AnyWindowHandle, App, AppContext, Bounds, Entity, QuitMode, Subscription, TitlebarOptions,
    WindowBounds, WindowId, WindowOptions, application, init, open_window, point, px, size,
};

use crate::picker::model::PickerPlaces;
use crate::picker::view::PickerView;

/// One message from the portal service to the picker window loop.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum PickerRequestMessage {
    /// Open one picker window for one request.
    Open {
        /// The request id that the D-Bus handle names.
        id: String,
        /// The decoded picker request.
        request: PickerRequest,
    },
    /// Close the picker window of one request.
    Close {
        /// The request id that the frontend closed.
        id: String,
    },
    /// Replace the sidebar places and row cues in every open picker window.
    RefreshPlaces(PickerPlaces),
}

/// One terminal picker outcome with its portal handle id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerOutcomeMessage {
    /// The request id that the D-Bus handle names.
    pub id: String,
    /// The terminal outcome of the request.
    pub outcome: PickerOutcome,
}

/// The shared inputs of every picker window in one portal process.
#[derive(Clone)]
pub struct PickerRunConfig {
    /// The storage backend of the picker.
    pub storage: Arc<dyn Storage>,
    /// The sidebar place rows and cues from the binary adapter (D-235).
    pub places: PickerPlaces,
    /// The home folder of the user.
    pub home: Location,
    /// The theme of the picker windows.
    pub theme: Theme,
}

/// One open window and its one-outcome guard.
struct WindowEntry {
    window: AnyWindowHandle,
    view: Entity<PickerView>,
    delivered: Arc<AtomicBool>,
}

/// The shared state of the request map and the close hook.
struct RunnerShared {
    windows: HashMap<String, WindowEntry>,
    by_window: HashMap<WindowId, String>,
    outcomes: mpsc::Sender<PickerOutcomeMessage>,
}

/// One request to open a picker window.
pub struct OpenRequest {
    /// The request id from the D-Bus handle.
    pub id: String,
    /// The decoded picker request.
    pub request: PickerRequest,
}

/// The request-to-window map of one portal process (R-229, N-46, D-230).
pub struct PickerRunner {
    config: PickerRunConfig,
    shared: Rc<RefCell<RunnerShared>>,
    close_hook: Option<Subscription>,
}

impl PickerRunner {
    /// Build one runner over the shared picker inputs.
    pub fn new(config: PickerRunConfig, outcomes: mpsc::Sender<PickerOutcomeMessage>) -> Self {
        Self {
            config,
            shared: Rc::new(RefCell::new(RunnerShared {
                windows: HashMap::new(),
                by_window: HashMap::new(),
                outcomes,
            })),
            close_hook: None,
        }
    }

    /// Install the window close hook one time.
    fn ensure_close_hook(&mut self, cx: &mut App) {
        if self.close_hook.is_some() {
            return;
        }
        let shared = Rc::clone(&self.shared);
        let hook = cx.on_window_closed(move |_app, window_id| {
            let mut state = shared.borrow_mut();
            let Some(id) = state.by_window.remove(&window_id) else {
                return;
            };
            let Some(entry) = state.windows.remove(&id) else {
                return;
            };
            if !entry.delivered.swap(true, Ordering::SeqCst) {
                let _ = state.outcomes.send(PickerOutcomeMessage {
                    id,
                    outcome: PickerOutcome::Cancelled,
                });
            }
        });
        self.close_hook = Some(hook);
    }

    /// Open one GPUI window for one request (R-229, N-46).
    ///
    /// A duplicate request id answers an error and opens no window. The window
    /// has no parent attach, because Wayland parent handles do not cross
    /// process boundaries (A-110, D-232).
    pub fn open(&mut self, open: OpenRequest, cx: &mut App) -> Result<AnyWindowHandle, String> {
        let OpenRequest { id, request } = open;
        if self.shared.borrow().windows.contains_key(&id) {
            return Err(format!("the picker request {id} is already open"));
        }
        self.ensure_close_hook(cx);
        crate::picker::view::install_key_bindings(cx);
        let delivered = Arc::new(AtomicBool::new(false));
        let outcomes = self.shared.borrow().outcomes.clone();
        let view = PickerView::new(crate::picker::view::PickerViewInit {
            id: id.clone(),
            request,
            config: self.config.clone(),
            outcomes,
            delivered: Arc::clone(&delivered),
        });
        let title = view.window_title();
        let bounds = Bounds {
            origin: point(px(220.0), px(220.0)),
            size: size(px(900.0), px(600.0)),
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(title.into()),
                ..Default::default()
            }),
            app_id: Some("org.bower.Bower.Picker".into()),
            ..Default::default()
        };
        let (window, view) = open_window(options, cx, move |_window, cx| cx.new(|_| view))
            .map_err(|error| error.to_string())?;
        let mut state = self.shared.borrow_mut();
        state.by_window.insert(window.window_id(), id.clone());
        state.windows.insert(
            id,
            WindowEntry {
                window,
                view,
                delivered,
            },
        );
        Ok(window)
    }

    /// Replace the places of the runner and every open window.
    pub fn refresh_places(&mut self, places: PickerPlaces, cx: &mut App) {
        self.config.places = places.clone();
        let shared = self.shared.borrow();
        for entry in shared.windows.values() {
            let _ = entry.window.update(cx, |_root, _window, cx| {
                entry.view.update(cx, |view, cx| {
                    view.update_places(places.clone());
                    cx.notify();
                });
            });
        }
    }

    /// The window of one open request.
    pub fn window_for(&self, id: &str) -> Option<AnyWindowHandle> {
        self.shared
            .borrow()
            .windows
            .get(id)
            .map(|entry| entry.window)
    }

    /// True while the request holds one open window.
    pub fn is_open(&self, id: &str) -> bool {
        self.shared.borrow().windows.contains_key(id)
    }

    /// The number of open picker windows.
    pub fn open_count(&self) -> usize {
        self.shared.borrow().windows.len()
    }

    /// Close the window of one request and send Cancel when no outcome
    /// exists.
    pub fn close(&mut self, id: &str, cx: &mut App) -> bool {
        let Some(window) = self
            .shared
            .borrow()
            .windows
            .get(id)
            .map(|entry| entry.window)
        else {
            return false;
        };
        window
            .update(cx, |_, window, _| window.remove_window())
            .is_ok()
    }
}

/// Drain the request channel and report a closed sender.
fn take_messages(
    requests: &mpsc::Receiver<PickerRequestMessage>,
) -> (Vec<PickerRequestMessage>, bool) {
    let mut messages = Vec::new();
    loop {
        match requests.try_recv() {
            Ok(message) => messages.push(message),
            Err(mpsc::TryRecvError::Empty) => return (messages, false),
            Err(mpsc::TryRecvError::Disconnected) => return (messages, true),
        }
    }
}

/// Apply one batch of portal messages to the picker runner.
fn apply_messages(
    messages: Vec<PickerRequestMessage>,
    runner: &Rc<RefCell<PickerRunner>>,
    cx: &mut App,
) {
    let mut runner = runner.borrow_mut();
    for message in messages {
        match message {
            PickerRequestMessage::Open { id, request } => {
                let _ = runner.open(OpenRequest { id, request }, cx);
            }
            PickerRequestMessage::Close { id } => {
                runner.close(&id, cx);
            }
            PickerRequestMessage::RefreshPlaces(places) => {
                runner.refresh_places(places, cx);
            }
        }
    }
}

/// Run the picker process and open one window per request (R-229, N-46).
///
/// The call blocks in the GPUI application loop. `bower __portal` calls it
/// from the portal boot entry. The window loop polls the request channel and
/// names the request id in every outcome.
pub fn run(
    requests: mpsc::Receiver<PickerRequestMessage>,
    outcomes: mpsc::Sender<PickerOutcomeMessage>,
    config: PickerRunConfig,
) {
    application()
        .with_assets(crate::gpui_prelude::assets::AllAssets)
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            init(cx);
            let runner = Rc::new(RefCell::new(PickerRunner::new(config, outcomes)));
            cx.spawn(async move |cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(10))
                        .await;
                    let (messages, disconnected) = take_messages(&requests);
                    if !messages.is_empty() {
                        cx.update(|cx| apply_messages(messages, &runner, cx));
                    }
                    if disconnected {
                        cx.update(|cx| cx.quit());
                        break;
                    }
                }
            })
            .detach();
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::mpsc;

    use bower_config::Theme;
    use bower_core::{PickerMode, Place, PlaceKind};
    use bower_fs::Local;
    use bower_shared::IconId;

    use crate::gpui_prelude::TestAppContext;
    use crate::picker::view::PickerHover;

    fn place(name: &str, path: &str) -> Place {
        Place {
            name: name.to_string(),
            icon: IconId::new("mount"),
            at: Location::new_local(path),
            kind: PlaceKind::Fixed,
        }
    }

    fn request(folder: &Location) -> PickerRequest {
        PickerRequest {
            mode: PickerMode::Open {
                multiple: false,
                directory: false,
            },
            title: "Open".to_string(),
            accept_label: None,
            modal: true,
            parent_window: None,
            current_folder: Some(folder.clone()),
            filters: Vec::new(),
            current_filter: None,
            choices: Vec::new(),
        }
    }

    #[gpui_kit::test]
    fn picker_refresh_places_updates_every_open_window(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let at = Location::new_local(dir.path());
        let storage: Arc<dyn Storage> = Arc::new(Local::new());
        let (outcomes, _receiver) = mpsc::channel();
        let config = PickerRunConfig {
            storage,
            places: PickerPlaces {
                places: vec![place("Home", "/home/ada"), place("Work", "/work")],
                ..Default::default()
            },
            home: Location::new_local("/home/ada"),
            theme: Theme::default(),
        };
        let runner = Rc::new(RefCell::new(PickerRunner::new(config, outcomes)));
        cx.update(|cx| {
            gpui_kit::init(cx);
            for id in ["one", "two"] {
                runner
                    .borrow_mut()
                    .open(
                        OpenRequest {
                            id: id.to_string(),
                            request: request(&at),
                        },
                        cx,
                    )
                    .unwrap();
            }
            let views: Vec<Entity<PickerView>> = runner
                .borrow()
                .shared
                .borrow()
                .windows
                .values()
                .map(|entry| entry.view.clone())
                .collect();
            for view in &views {
                view.update(cx, |view, _| {
                    view.model.place_cursor = 1;
                    view.hover = Some(PickerHover::Place(1));
                });
            }
            let added = PickerPlaces {
                places: vec![
                    place("Home", "/home/ada"),
                    place("USB", "/media/usb"),
                    place("Work", "/work"),
                ],
                ..Default::default()
            };
            apply_messages(
                vec![PickerRequestMessage::RefreshPlaces(added.clone())],
                &runner,
                cx,
            );
            assert_eq!(runner.borrow().config.places, added);
            for view in &views {
                view.update(cx, |view, _| view.hover = Some(PickerHover::Place(2)));
                view.read_with(cx, |view, _| {
                    assert_eq!(view.model.places, added.places);
                    assert_eq!(view.model.place_cursor, 2);
                    assert_eq!(
                        view.model.current_place().map(|place| place.name.as_str()),
                        Some("Work")
                    );
                });
            }
            let removed = PickerPlaces {
                places: vec![place("Home", "/home/ada"), place("USB", "/media/usb")],
                ..Default::default()
            };
            apply_messages(
                vec![PickerRequestMessage::RefreshPlaces(removed.clone())],
                &runner,
                cx,
            );
            assert_eq!(runner.borrow().config.places, removed);
            for view in &views {
                view.read_with(cx, |view, _| {
                    assert_eq!(view.model.places, removed.places);
                    assert_eq!(view.model.place_cursor, 1);
                    assert_eq!(
                        view.model.current_place().map(|place| place.name.as_str()),
                        Some("USB")
                    );
                    assert_eq!(view.hover, None);
                });
            }
        });
    }
}
