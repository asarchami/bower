//! The portal picker process boot (R-225, R-228, N-46, D-220).
//!
//! The hidden `bower __portal` mode calls [`run`]. The call opens the session
//! bus, serves the FileChooser backend on a worker thread, and runs the GPUI
//! picker window loop on the main thread. Two bridge threads translate between
//! the `bower-portal` channels and the `bower-ui` picker channels.

use std::fmt;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;

use bower_core::{Place, PlaceKind};
use bower_fs::device;
use bower_fs::{Mount, WatcherHandle};
use bower_ui::picker::{PickerOutcomeMessage, PickerRequestMessage, PickerRunConfig};
use zbus::Connection;

use crate::channel::{
    OutcomeSender, RequestMessage, RequestReceiver, outcome_channel, request_channel,
};
use crate::service::serve;

/// The failure of one portal picker boot (R-225, D-220).
#[derive(Debug)]
pub enum BootError {
    /// The session bus does not open.
    Bus(zbus::Error),
    /// A worker thread does not start.
    Thread(std::io::Error),
    /// The Wayland display variable is missing (R-3, A-8, D-4).
    NoWaylandDisplay,
}

impl fmt::Display for BootError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bus(error) => write!(f, "the session bus does not open: {error}"),
            Self::Thread(error) => write!(f, "a portal worker does not start: {error}"),
            Self::NoWaylandDisplay => write!(
                f,
                "WAYLAND_DISPLAY is not set; the portal picker needs a Wayland display"
            ),
        }
    }
}

impl std::error::Error for BootError {}

/// The inputs of one portal picker boot (D-235).
pub struct PickerBoot {
    config: PickerRunConfig,
    refresh_places: Arc<dyn Fn() -> Vec<Place> + Send + Sync>,
}

impl PickerBoot {
    /// Build the boot inputs from the picker config and the place refresh.
    pub fn new(
        config: PickerRunConfig,
        refresh_places: impl Fn() -> Vec<Place> + Send + Sync + 'static,
    ) -> Self {
        Self {
            config,
            refresh_places: Arc::new(refresh_places),
        }
    }
}

impl From<PickerRunConfig> for PickerBoot {
    fn from(config: PickerRunConfig) -> Self {
        let base = config.places.clone();
        let storage = Arc::clone(&config.storage);
        Self {
            config,
            refresh_places: Arc::new(move || {
                let mounts = storage.mounts().unwrap_or_default();
                refresh_places_with_mounts(&base, &mounts)
            }),
        }
    }
}

/// Replace the fixed mount rows while the other place rows stay.
fn refresh_places_with_mounts(base: &[Place], mounts: &[Mount]) -> Vec<Place> {
    let mut places: Vec<Place> = base
        .iter()
        .filter(|place| {
            !(place.kind == PlaceKind::Fixed
                && place.icon.as_str() == "mount"
                && place.name != "Root")
        })
        .cloned()
        .collect();
    let additions: Vec<Place> = bower_core::sidebar::mount_places(mounts)
        .into_iter()
        .filter(|mount| !places.iter().any(|place| place.at == mount.at))
        .collect();
    let insert = places
        .iter()
        .position(|place| place.kind != PlaceKind::Fixed)
        .unwrap_or(places.len());
    places.splice(insert..insert, additions);
    places
}

/// Translate one portal request message into one picker window message
/// (R-228, N-46).
///
/// `Open` opens one window for the request id. `Close` names the request id
/// whose window closes.
pub fn translate_request(message: RequestMessage) -> PickerRequestMessage {
    match message {
        RequestMessage::Open { id, request } => PickerRequestMessage::Open { id, request },
        RequestMessage::Close { id } => PickerRequestMessage::Close { id },
    }
}

/// Send each portal request message to the picker window loop.
///
/// The call returns when the channel closes or the picker loop is absent.
pub fn forward_requests(receiver: RequestReceiver, sender: mpsc::Sender<PickerRequestMessage>) {
    while let Ok(message) = receiver.recv() {
        if sender.send(translate_request(message)).is_err() {
            break;
        }
    }
}

/// Send each picker outcome to its waiting portal method call (R-228).
///
/// A late outcome drops in [`OutcomeSender::send`].
pub fn forward_outcomes(receiver: mpsc::Receiver<PickerOutcomeMessage>, sender: OutcomeSender) {
    while let Ok(message) = receiver.recv() {
        let _ = sender.send(&message.id, message.outcome);
    }
}

/// Serve the FileChooser backend and run the picker window loop (R-225,
/// R-228, N-46).
///
/// The call connects to the session bus, starts the D-Bus service and the two
/// channel bridges, and blocks in the GPUI window loop. Each `Open` message
/// opens one picker window. Each `Close` message closes the window of that
/// request id. Each outcome answers the pending method call. A UDisks2 mount
/// signal rebuilds the places and sends one `RefreshPlaces` message.
pub fn run(config: impl Into<PickerBoot>) -> Result<(), BootError> {
    let PickerBoot {
        config,
        refresh_places,
    } = config.into();
    let connection = zbus::block_on(Connection::session()).map_err(BootError::Bus)?;
    if std::env::var_os("WAYLAND_DISPLAY")
        .filter(|value| !value.is_empty())
        .is_none()
    {
        return Err(BootError::NoWaylandDisplay);
    }
    let (requests, request_receiver) = request_channel();
    let (outcomes, outcomes_receiver) = outcome_channel();
    let (ui_requests_tx, ui_requests_rx) = mpsc::channel::<PickerRequestMessage>();
    let (ui_outcomes_tx, ui_outcomes_rx) = mpsc::channel::<PickerOutcomeMessage>();
    let mount_requests = Arc::new(Mutex::new(Some(ui_requests_tx.clone())));
    let dbus_mount_requests = Arc::clone(&mount_requests);
    let forward_mount_requests = Arc::clone(&mount_requests);
    spawn("bower-portal-dbus", move || {
        if let Err(error) = serve(connection, requests, outcomes_receiver) {
            eprintln!("the portal service stops: {error}");
        }
        drop_mount_sender(&dbus_mount_requests);
    })?;
    spawn("bower-portal-requests", move || {
        forward_requests(request_receiver, ui_requests_tx);
        drop_mount_sender(&forward_mount_requests);
    })?;
    spawn("bower-portal-outcomes", move || {
        forward_outcomes(ui_outcomes_rx, outcomes);
    })?;
    let _mount_watcher = start_mount_watch(refresh_places, mount_requests);
    bower_ui::picker::run::run(ui_requests_rx, ui_outcomes_tx, config);
    Ok(())
}

/// Start the UDisks2 mount watch and send one refresh for each signal.
///
/// An absent UDisks2 service gives `None`. The picker still runs with the
/// mount list of the boot.
fn start_mount_watch(
    refresh_places: Arc<dyn Fn() -> Vec<Place> + Send + Sync>,
    sender: Arc<Mutex<Option<mpsc::Sender<PickerRequestMessage>>>>,
) -> Option<WatcherHandle> {
    match device::watch_mounts(move || {
        let places = refresh_places();
        if let Ok(slot) = sender.lock()
            && let Some(sender) = slot.as_ref()
        {
            let _ = sender.send(PickerRequestMessage::RefreshPlaces(places));
        }
    }) {
        Ok(watcher) => Some(watcher),
        Err(error) => {
            eprintln!("the mount watch does not start: {error}");
            None
        }
    }
}

/// Drop the mount watch copy of the picker request sender (R-2, N-2).
fn drop_mount_sender(slot: &Mutex<Option<mpsc::Sender<PickerRequestMessage>>>) {
    if let Ok(mut slot) = slot.lock() {
        *slot = None;
    }
}

/// Spawn one named worker thread and give its spawn error.
fn spawn(
    name: &str,
    work: impl FnOnce() + Send + 'static,
) -> Result<thread::JoinHandle<()>, BootError> {
    thread::Builder::new()
        .name(name.to_string())
        .spawn(work)
        .map_err(BootError::Thread)
}

#[cfg(test)]
mod tests {
    use super::*;

    use bower_shared::{IconId, Location};

    fn place(name: &str, path: &str, kind: PlaceKind) -> Place {
        let icon = if kind == PlaceKind::Fixed && name == "Root" {
            "mount"
        } else if kind == PlaceKind::Fixed {
            "home"
        } else {
            "folder"
        };
        Place {
            name: name.to_string(),
            icon: IconId::new(icon),
            at: Location::new_local(path),
            kind,
        }
    }

    #[test]
    fn refreshing_mounts_does_not_duplicate_the_root_row() {
        let base = vec![
            place("Home", "/home/ada", PlaceKind::Fixed),
            place("Root", "/", PlaceKind::Fixed),
            place("Work", "/work", PlaceKind::Favorite),
        ];
        let mounts = vec![
            Mount {
                at: Location::new_local("/"),
                name: "/".to_string(),
                free: None,
            },
            Mount {
                at: Location::new_local("/media/usb"),
                name: "USB".to_string(),
                free: None,
            },
        ];
        let places = refresh_places_with_mounts(&base, &mounts);
        assert_eq!(
            places
                .iter()
                .filter(|place| place.at == Location::new_local("/"))
                .count(),
            1
        );
        let names: Vec<&str> = places.iter().map(|place| place.name.as_str()).collect();
        assert_eq!(names, ["Home", "Root", "USB", "Work"]);
    }

    #[test]
    fn clearing_the_mount_sender_closes_the_request_channel() {
        let (sender, receiver) = mpsc::channel();
        let slot = Arc::new(Mutex::new(Some(sender)));
        drop_mount_sender(&slot);
        assert!(matches!(
            receiver.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
    }
}
