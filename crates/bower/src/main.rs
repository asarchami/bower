//! bower: the binary.

// This crate tests a path with `std::fs::metadata`, so it opts out of the
// workspace lint that keeps `bower-core` and `bower-ui` free of file calls.
#![allow(clippy::disallowed_methods)]

use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

#[cfg(feature = "portal")]
use bower::portal;
use bower::{cli, file_manager, instance};
use bower_config::{Config, Keymap, LineMode, Theme, defaults};
use bower_core::{
    AppState, Bindings, Notifier, Pane, Registry, Tab, TaskEngine, build_keymap, full_registry,
};
use bower_fs::{Local, Storage};
use bower_shared::{Listing, PaneId, TabId};
use bower_ui::dispatch::Dispatcher;
use bower_ui::gpui_prelude::{
    AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, application, init,
    open_window, point, px, size,
};
use bower_ui::pane::PaneView;
use bower_ui::root::{Root, WindowHandles};

/// The time that the app waits for the file manager service (R-55).
const SERVICE_START_TIMEOUT: Duration = Duration::from_secs(2);

/// The bindings of an empty keymap. No command row exists, so the build cannot
/// fail.
fn empty_bindings() -> Bindings {
    build_keymap(&Keymap::default(), &Registry::new(), "").expect("the empty keymap builds")
}

fn main() -> ExitCode {
    let args = match cli::parse(std::env::args_os().skip(1)) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("{error}\n\n{}", cli::USAGE);
            return ExitCode::from(2);
        }
    };
    if args.help {
        println!("{}", cli::USAGE);
        return ExitCode::SUCCESS;
    }
    if args.version {
        println!("bower {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let Ok(cwd) = std::env::current_dir() else {
        eprintln!("cannot read the current directory");
        return ExitCode::from(1);
    };
    let (at, _cursor) = cli::first_tab(args.path.as_deref(), &cwd, |path| {
        std::fs::metadata(path).is_ok_and(|meta| meta.is_dir())
    });
    // The boot reads the first tab directory (R-77, D-24). A failed read keeps
    // the window with an empty listing.
    let storage: Arc<dyn Storage> = Arc::new(Local::new());
    let listing = match storage.read_dir(&at) {
        Ok(listing) => listing,
        Err(error) => {
            eprintln!("cannot read {at}: {error}");
            Listing::unreadable(at.clone(), 0)
        }
    };
    // The bound socket stays in scope until the exit, because the drop closes
    // it. The window loop calls `instance.accept_one()` in W9 and adds one tab
    // for every path that arrives.
    let bound = instance::Instance::bind();
    if let Err(error) = &bound {
        let target = args
            .path
            .clone()
            .map_or_else(|| cwd.clone(), |path| cwd.join(path));
        let name = instance::socket_name();
        if instance::Instance::send(&name, &target.to_string_lossy()).is_ok() {
            return ExitCode::SUCCESS;
        }
        println!("the socket {name} is not free ({error}), so a second window starts");
    }
    // The desktop calls `ShowItems` and `ShowItemProperties` (R-55). The
    // channel carries each request to the window loop of W9.
    let (requests, _received) = mpsc::channel();
    let (report, started) = mpsc::channel();
    std::thread::spawn(move || match file_manager::serve(requests) {
        // The parked thread holds the connection open until the exit.
        Ok(_connection) => {
            let _ = report.send(Ok(()));
            loop {
                std::thread::park();
            }
        }
        Err(error) => {
            let _ = report.send(Err(error));
        }
    });
    // A failed bus prints one line, and the app keeps running.
    match started.recv_timeout(SERVICE_START_TIMEOUT) {
        Ok(Err(error)) => eprintln!("the file manager service is off: {error}"),
        Ok(Ok(())) => {}
        Err(error) => eprintln!("the file manager service gives no answer: {error}"),
    }
    // The desktop starts the app through `org.freedesktop.Application` (R-53).
    // The channel carries each request to the window loop of W9. The receiver
    // stays in scope until the exit, because the drop closes the channel.
    #[cfg(feature = "portal")]
    let (portal_requests, _portal_received) = mpsc::channel();
    // A failed bus prints one line, and the app keeps running.
    #[cfg(feature = "portal")]
    {
        let (report, started) = mpsc::channel();
        std::thread::spawn(move || match portal::serve(portal_requests) {
            // The parked thread holds the connection open until the exit.
            Ok(_connection) => {
                let _ = report.send(Ok(()));
                loop {
                    std::thread::park();
                }
            }
            Err(error) => {
                let _ = report.send(Err(error));
            }
        });
        match started.recv_timeout(SERVICE_START_TIMEOUT) {
            Ok(Err(error)) => eprintln!("the desktop service is off: {error}"),
            Ok(Ok(())) => {}
            Err(error) => eprintln!("the desktop service gives no answer: {error}"),
        }
    }
    // The window runs the event loop until the user closes it. The theme falls
    // back to the default values when the file is absent.
    let theme = Theme::from_text(Path::new(defaults::THEME_FILE), defaults::THEME_TEXT)
        .unwrap_or_else(|_| Theme::default());
    let config = Config::from_text(Path::new(defaults::CONFIG_FILE), defaults::CONFIG_TEXT)
        .unwrap_or_else(|error| {
            eprintln!("the config does not load: {error}");
            Config::default()
        });
    let keymap = Keymap::from_text(Path::new(defaults::KEYMAP_FILE), defaults::KEYMAP_TEXT)
        .unwrap_or_else(|error| {
            eprintln!("the keymap file does not load: {error}");
            Keymap::default()
        });
    // The registry holds every command of design section 9.1. A keymap fault
    // prints one line, and the window opens with no binding.
    let registry = full_registry();
    let bindings = match build_keymap(&keymap, &registry, &config.general.leader) {
        Ok(bindings) => bindings,
        Err(error) => {
            eprintln!("the keymap does not load: {error}");
            empty_bindings()
        }
    };
    let handles = WindowHandles {
        dispatcher: Dispatcher::new(bindings, registry),
        tasks: TaskEngine::new(2, Arc::clone(&storage)),
        notifier: Notifier::new(),
        storage,
        shell_template: config.shell.command.clone(),
        terminal_template: config.terminal.command.clone(),
    };
    let pane = Pane::new(PaneId(1), listing);
    let state = AppState::new(Tab::new(TabId(1), pane));
    application().run(move |cx| {
        init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(200.0), px(200.0)),
                size: size(px(1000.0), px(700.0)),
            })),
            titlebar: Some(TitlebarOptions {
                title: Some("bower".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        open_window(options, cx, move |window, cx| {
            let list = state
                .active_tab()
                .and_then(|tab| tab.focused())
                .map(|pane| {
                    // The row mode comes from the config file in a later wave.
                    let marked = vec![false; pane.listing.entries.len()];
                    PaneView::new(pane, LineMode::Name, marked).state(window, cx)
                });
            let root = Root::new(state, theme, handles);
            let root = match list {
                Some(list) => root.with_pane_list(list),
                None => root,
            };
            cx.new(|_| root)
        })
        .expect("the window opens");
    });
    ExitCode::SUCCESS
}
