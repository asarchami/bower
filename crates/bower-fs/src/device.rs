//! The UDisks2 device calls (R-116, D-89, D-114).
//!
//! The module reads the block device list from `org.freedesktop.UDisks2` on
//! the system bus. A mount point finds its block device through the
//! `Filesystem.MountPoints` property. A device path finds its block device
//! through the `Block.Device` property.
//!
//! Every call runs on the caller thread. The caller is a task worker, and
//! every D-Bus call has a short timeout.

use std::collections::HashMap;
use std::os::unix::ffi::OsStrExt;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use bower_shared::{BowerError, ErrorKind, Location, Result};
use zbus::names::OwnedInterfaceName;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

use crate::storage::WatcherHandle;

/// The well-known bus name of UDisks2.
pub const UDISKS2_SERVICE: &str = "org.freedesktop.UDisks2";

/// The object path of the UDisks2 object manager.
const UDISKS2_PATH: &str = "/org/freedesktop/UDisks2";

/// The object path prefix of one block device.
const BLOCK_PREFIX: &str = "/org/freedesktop/UDisks2/block_devices/";

const DBUS_SERVICE: &str = "org.freedesktop.DBus";
const DBUS_PATH: &str = "/org/freedesktop/DBus";
const OBJECT_MANAGER_IFACE: &str = "org.freedesktop.DBus.ObjectManager";
const PROPERTIES_IFACE: &str = "org.freedesktop.DBus.Properties";
const INTERFACES_ADDED: &str = "InterfacesAdded";
const INTERFACES_REMOVED: &str = "InterfacesRemoved";
const PROPERTIES_CHANGED: &str = "PropertiesChanged";
const FILESYSTEM_IFACE: &str = "org.freedesktop.UDisks2.Filesystem";
const BLOCK_IFACE: &str = "org.freedesktop.UDisks2.Block";
const DRIVE_IFACE: &str = "org.freedesktop.UDisks2.Drive";

const MOUNT_POINTS: &str = "MountPoints";
const DEVICE: &str = "Device";
const DRIVE: &str = "Drive";

/// The timeout of one D-Bus call.
const CALL_TIMEOUT: Duration = Duration::from_secs(2);

/// Mount the file system of the block device at `point` (R-116).
///
/// The call finds the block device by its mount point or by its device path.
pub fn mount(point: &Location) -> Result<()> {
    let connection = system_connection()?;
    mount_on(&connection, point)
}

/// Unmount the file system of the block device at `point` (R-116).
///
/// The call finds the block device by its mount point or by its device path.
pub fn unmount(point: &Location) -> Result<()> {
    let connection = system_connection()?;
    unmount_on(&connection, point)
}

/// Eject the drive that holds the block device at `point` (R-116).
///
/// The call unmounts a mounted file system first. Then it calls
/// `Drive.Eject` on the drive object.
pub fn eject(point: &Location) -> Result<()> {
    let connection = system_connection()?;
    eject_on(&connection, point)
}

/// Watch UDisks2 mount changes in the background (R-2, N-2).
///
/// The call returns `NotSupported` when the system bus or UDisks2 is absent.
/// The sink runs on the watch thread for each mount signal.
pub fn watch_mounts(sink: impl Fn() + Send + Sync + 'static) -> Result<WatcherHandle> {
    let connection = system_connection()?;
    ensure_udisks2(&connection)?;
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .path_namespace(UDISKS2_PATH)
        .map_err(unavailable)?
        .sender(UDISKS2_SERVICE)
        .map_err(unavailable)?
        .build();
    let messages = zbus::blocking::MessageIterator::for_match_rule(rule, &connection, None)
        .map_err(unavailable)?;
    let thread = thread::Builder::new()
        .name("bower-udisks-watch".to_string())
        .spawn(move || {
            for message in messages {
                let Ok(message) = message else {
                    break;
                };
                let header = message.header();
                if is_mount_signal(
                    header.interface().map(|name| name.as_str()),
                    header.member().map(|name| name.as_str()),
                ) {
                    sink();
                }
            }
        })
        .map_err(|error| {
            BowerError::new(
                ErrorKind::Io,
                format!("cannot start the UDisks2 watch thread: {error}"),
            )
        })?;
    let guard = MountWatchGuard {
        connection: Some(connection),
        thread: Some(thread),
    };
    Ok(WatcherHandle::new(guard))
}

/// One block device of the UDisks2 object list.
#[derive(Debug)]
struct BlockDevice {
    path: String,
    mount_points: Vec<Vec<u8>>,
    device: Option<Vec<u8>>,
    drive: Option<String>,
}

fn system_connection() -> Result<zbus::blocking::Connection> {
    let builder = zbus::blocking::connection::Builder::system().map_err(unavailable)?;
    builder
        .method_timeout(CALL_TIMEOUT)
        .build()
        .map_err(unavailable)
}

fn ensure_udisks2(connection: &zbus::blocking::Connection) -> Result<()> {
    let reply = connection
        .call_method(
            Some(DBUS_SERVICE),
            DBUS_PATH,
            Some(DBUS_SERVICE),
            "NameHasOwner",
            &(UDISKS2_SERVICE,),
        )
        .map_err(unavailable)?;
    let owned: bool = reply.body().deserialize().map_err(|error| {
        BowerError::new(
            ErrorKind::NotSupported,
            format!("UDisks2 is not available: {error}"),
        )
    })?;
    if owned {
        Ok(())
    } else {
        Err(BowerError::new(
            ErrorKind::NotSupported,
            "UDisks2 is not available on the system bus",
        ))
    }
}

fn is_mount_signal(interface: Option<&str>, member: Option<&str>) -> bool {
    let (Some(interface), Some(member)) = (interface, member) else {
        return false;
    };
    match interface {
        OBJECT_MANAGER_IFACE => member == INTERFACES_ADDED || member == INTERFACES_REMOVED,
        PROPERTIES_IFACE => member == PROPERTIES_CHANGED,
        _ => false,
    }
}

/// Stop the background thread when the handle drops.
struct MountWatchGuard {
    connection: Option<zbus::blocking::Connection>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for MountWatchGuard {
    fn drop(&mut self) {
        if let Some(connection) = self.connection.take() {
            let _ = connection.close();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn mount_on(connection: &zbus::blocking::Connection, point: &Location) -> Result<()> {
    let blocks = block_devices(connection, point)?;
    let block = find_block(&blocks, point).ok_or_else(|| no_device(point))?;
    let proxy = filesystem_proxy(connection, &block.path, point)?;
    let options: HashMap<String, OwnedValue> = HashMap::new();
    let _mount_path: String = proxy
        .call("Mount", &options)
        .map_err(|error| call_error("Mount", point, error))?;
    Ok(())
}

fn unmount_on(connection: &zbus::blocking::Connection, point: &Location) -> Result<()> {
    let blocks = block_devices(connection, point)?;
    let block = find_block(&blocks, point).ok_or_else(|| no_device(point))?;
    unmount_block(connection, &block.path, point)
}

fn eject_on(connection: &zbus::blocking::Connection, point: &Location) -> Result<()> {
    let blocks = block_devices(connection, point)?;
    let block = find_block(&blocks, point).ok_or_else(|| no_device(point))?;
    if !block.mount_points.is_empty() {
        unmount_block(connection, &block.path, point)?;
    }
    let drive = block.drive.as_deref().ok_or_else(|| {
        BowerError::at(
            ErrorKind::NotSupported,
            "UDisks2 names no drive for this block device",
            point.clone(),
        )
    })?;
    let proxy = zbus::blocking::Proxy::new(connection, UDISKS2_SERVICE, drive, DRIVE_IFACE)
        .map_err(|error| call_error("a Drive proxy", point, error))?;
    let options: HashMap<String, OwnedValue> = HashMap::new();
    let _: () = proxy
        .call("Eject", &options)
        .map_err(|error| call_error("Eject", point, error))?;
    Ok(())
}

fn unmount_block(
    connection: &zbus::blocking::Connection,
    block_path: &str,
    point: &Location,
) -> Result<()> {
    let proxy = filesystem_proxy(connection, block_path, point)?;
    let options: HashMap<String, OwnedValue> = HashMap::new();
    let _: () = proxy
        .call("Unmount", &options)
        .map_err(|error| call_error("Unmount", point, error))?;
    Ok(())
}

fn filesystem_proxy<'a>(
    connection: &zbus::blocking::Connection,
    block_path: &'a str,
    point: &Location,
) -> Result<zbus::blocking::Proxy<'a>> {
    zbus::blocking::Proxy::new(connection, UDISKS2_SERVICE, block_path, FILESYSTEM_IFACE)
        .map_err(|error| call_error("a Filesystem proxy", point, error))
}

fn block_devices(
    connection: &zbus::blocking::Connection,
    point: &Location,
) -> Result<Vec<BlockDevice>> {
    let objects = managed_objects(connection, point)?;
    let mut blocks = Vec::new();
    for (path, interfaces) in objects {
        let text = path.as_str();
        if !text.starts_with(BLOCK_PREFIX) {
            continue;
        }
        blocks.push(block_device(text.to_string(), interfaces));
    }
    Ok(blocks)
}

fn managed_objects(
    connection: &zbus::blocking::Connection,
    point: &Location,
) -> Result<zbus::fdo::ManagedObjects> {
    let reply = connection
        .call_method(
            Some(UDISKS2_SERVICE),
            UDISKS2_PATH,
            Some(OBJECT_MANAGER_IFACE),
            "GetManagedObjects",
            &(),
        )
        .map_err(|error| call_error("GetManagedObjects", point, error))?;
    reply.body().deserialize().map_err(|error| {
        BowerError::at(
            ErrorKind::Io,
            format!("UDisks2 holds an unreadable object list: {error}"),
            point.clone(),
        )
    })
}

fn block_device(
    path: String,
    mut interfaces: HashMap<OwnedInterfaceName, HashMap<String, OwnedValue>>,
) -> BlockDevice {
    let mut filesystem = interfaces.remove(FILESYSTEM_IFACE).unwrap_or_default();
    let mut block = interfaces.remove(BLOCK_IFACE).unwrap_or_default();
    BlockDevice {
        path,
        mount_points: filesystem
            .remove(MOUNT_POINTS)
            .map(decode_mount_points)
            .unwrap_or_default(),
        device: block.remove(DEVICE).and_then(decode_device),
        drive: block.remove(DRIVE).and_then(decode_drive),
    }
}

fn find_block<'a>(blocks: &'a [BlockDevice], point: &Location) -> Option<&'a BlockDevice> {
    let path = point.path.as_os_str().as_bytes();
    blocks
        .iter()
        .find(|block| {
            block
                .mount_points
                .iter()
                .any(|mount_point| mount_point.as_slice() == path)
        })
        .or_else(|| {
            blocks
                .iter()
                .find(|block| block.device.as_deref() == Some(path))
        })
}

fn decode_mount_points(value: OwnedValue) -> Vec<Vec<u8>> {
    match Vec::<Vec<u8>>::try_from(value) {
        Ok(rows) => rows.into_iter().filter_map(trim_nul).collect(),
        Err(_) => Vec::new(),
    }
}

fn decode_device(value: OwnedValue) -> Option<Vec<u8>> {
    Vec::<u8>::try_from(value).ok().and_then(trim_nul)
}

fn decode_drive(value: OwnedValue) -> Option<String> {
    let path = OwnedObjectPath::try_from(value).ok()?;
    if path.as_str() == "/" {
        None
    } else {
        Some(path.as_str().to_string())
    }
}

/// Drop the final NUL byte of one path value.
fn trim_nul(mut bytes: Vec<u8>) -> Option<Vec<u8>> {
    if bytes.last() == Some(&0) {
        bytes.pop();
    }
    if bytes.is_empty() { None } else { Some(bytes) }
}

fn unavailable(error: zbus::Error) -> BowerError {
    BowerError::new(
        ErrorKind::NotSupported,
        format!("UDisks2 is not available: {error}"),
    )
}

fn call_error(what: &str, point: &Location, error: zbus::Error) -> BowerError {
    if missing_service(&error) {
        return BowerError::at(
            ErrorKind::NotSupported,
            "UDisks2 is not available on the system bus",
            point.clone(),
        );
    }
    BowerError::at(
        ErrorKind::Io,
        format!("UDisks2 {what} failed: {error}"),
        point.clone(),
    )
}

fn missing_service(error: &zbus::Error) -> bool {
    match error {
        zbus::Error::MethodError(name, _, _) => {
            name.as_str() == "org.freedesktop.DBus.Error.ServiceUnknown"
                || name.as_str() == "org.freedesktop.DBus.Error.NameHasNoOwner"
        }
        zbus::Error::FDO(inner) => matches!(
            inner.as_ref(),
            zbus::fdo::Error::ServiceUnknown(_) | zbus::fdo::Error::NameHasNoOwner(_)
        ),
        _ => false,
    }
}

fn no_device(point: &Location) -> BowerError {
    BowerError::at(
        ErrorKind::NotFound,
        "no UDisks2 block device holds this mount point",
        point.clone(),
    )
}

#[cfg(test)]
fn mount_at(address: &str, point: &Location) -> Result<()> {
    let connection = zbus::blocking::connection::Builder::address(address)
        .and_then(|builder| builder.method_timeout(CALL_TIMEOUT).build())
        .map_err(unavailable)?;
    mount_on(&connection, point)
}

#[cfg(test)]
mod tests {
    use bower_shared::{ErrorKind, Location};

    use super::{BlockDevice, find_block, is_mount_signal, mount_at};

    fn block(path: &str, mount_points: &[&[u8]], device: Option<&[u8]>) -> BlockDevice {
        BlockDevice {
            path: path.to_string(),
            mount_points: mount_points.iter().map(|row| row.to_vec()).collect(),
            device: device.map(|row| row.to_vec()),
            drive: None,
        }
    }

    #[test]
    fn a_mount_with_no_udisks2_names_udisks2() {
        let point = Location::new_local("/tmp");
        let error = mount_at("unix:path=/nonexistent/bower-udisks2", &point)
            .expect_err("the mount call fails with no bus");
        assert_eq!(error.kind, ErrorKind::NotSupported);
        assert!(
            error.message.contains("UDisks2"),
            "the message names UDisks2: {}",
            error.message
        );
    }

    #[test]
    fn the_lookup_matches_a_mount_point_and_a_device_path() {
        let blocks = vec![
            block(
                "/org/freedesktop/UDisks2/block_devices/sda1",
                &[b"/"],
                Some(b"/dev/sda1"),
            ),
            block(
                "/org/freedesktop/UDisks2/block_devices/sdb1",
                &[b"/mnt/data"],
                Some(b"/dev/sdb1"),
            ),
        ];
        let mounted = Location::new_local("/mnt/data");
        let device = Location::new_local("/dev/sdb1");
        let stranger = Location::new_local("/mnt/other");
        assert_eq!(
            find_block(&blocks, &mounted).map(|block| block.path.as_str()),
            Some("/org/freedesktop/UDisks2/block_devices/sdb1")
        );
        assert_eq!(
            find_block(&blocks, &device).map(|block| block.path.as_str()),
            Some("/org/freedesktop/UDisks2/block_devices/sdb1")
        );
        assert!(find_block(&blocks, &stranger).is_none());
    }

    #[test]
    fn the_mount_signal_filter_accepts_object_manager_and_properties_signals() {
        assert!(is_mount_signal(
            Some("org.freedesktop.DBus.ObjectManager"),
            Some("InterfacesAdded")
        ));
        assert!(is_mount_signal(
            Some("org.freedesktop.DBus.ObjectManager"),
            Some("InterfacesRemoved")
        ));
        assert!(is_mount_signal(
            Some("org.freedesktop.DBus.Properties"),
            Some("PropertiesChanged")
        ));
    }

    #[test]
    fn the_mount_signal_filter_rejects_unrelated_signals() {
        assert!(!is_mount_signal(
            Some("org.freedesktop.DBus.ObjectManager"),
            Some("GetManagedObjects")
        ));
        assert!(!is_mount_signal(
            Some("org.freedesktop.DBus.Properties"),
            Some("InterfacesAdded")
        ));
        assert!(!is_mount_signal(
            Some("org.freedesktop.UDisks2.Filesystem"),
            Some("PropertiesChanged")
        ));
        assert!(!is_mount_signal(None, Some("InterfacesAdded")));
        assert!(!is_mount_signal(
            Some("org.freedesktop.DBus.ObjectManager"),
            None
        ));
        assert!(!is_mount_signal(None, None));
    }
}
