// The live test needs the file system and a real SSH destination. The crate
// ban covers bower-core and bower-ui only (design section 2).
#![allow(clippy::disallowed_methods)]

use std::ffi::OsString;
use std::io::Read;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use bower_fs::ssh::{
    ConnectionState, Encoder, HomeProbe, PacketType, Priority, SshPool, SshStorage,
    decode_extended_reply, decode_name, decode_status, encode_extended_request,
    encode_realpath_request, probe_home,
};
use bower_fs::{Progress, ProgressMsg, Storage};
use bower_shared::{
    BowerError, CancelToken, ErrorKind, Kind, Listing, Location, Scheme, SshSession,
};

/// The name of the environment variable that holds the live destination.
const DESTINATION_ENV: &str = "BOWER_SSH_TEST_DESTINATION";

/// One remote test folder that the drop removes.
struct RemoteFolder {
    storage: SshStorage,
    at: Location,
}

impl Drop for RemoteFolder {
    fn drop(&mut self) {
        let _ = self.storage.remove(&self.at);
    }
}

/// True when one listing holds the entry name.
fn has_entry(listing: &Listing, wanted: &str) -> bool {
    listing
        .entries
        .iter()
        .any(|entry| entry.name_lossy() == wanted)
}

/// Find the remote home through the extension probe (design section 2).
fn remote_home(pool: &Arc<SshPool>, session: SshSession, scheme: &Scheme) -> Location {
    let extensions = pool
        .extensions(session)
        .expect("the connected session holds its extensions");
    let bytes = probe_home(&extensions, |probe| {
        let reply = pool.request(session, Priority::Navigation, |id| match probe {
            HomeProbe::HomeDirectory => {
                let mut encoder = Encoder::new();
                encoder.string(b"")?;
                encode_extended_request(id, b"home-directory", &encoder.into_bytes())
            }
            HomeProbe::ExpandPath => {
                let mut encoder = Encoder::new();
                encoder.string(b"~")?;
                encode_extended_request(id, b"expand-path@openssh.com", &encoder.into_bytes())
            }
            HomeProbe::Realpath => encode_realpath_request(id, b"."),
        })?;
        match reply.kind {
            PacketType::ExtendedReply => Ok(decode_extended_reply(&reply)?.1),
            PacketType::Name => {
                let (_, entries) = decode_name(&reply)?;
                Ok(entries
                    .into_iter()
                    .next()
                    .map(|entry| entry.name)
                    .unwrap_or_default())
            }
            PacketType::Status => {
                let (_, status) = decode_status(&reply)?;
                match status.to_error() {
                    Some(error) => Err(error),
                    None => Ok(Vec::new()),
                }
            }
            other => Err(BowerError::parse(format!(
                "the home probe reply holds the packet type {other:?}"
            ))),
        }
    });
    Location::from_parts(scheme.clone(), PathBuf::from(OsString::from_vec(bytes)))
}

#[test]
#[ignore = "needs BOWER_SSH_TEST_DESTINATION and a reachable SFTP host"]
fn live_ssh_round_trip_covers_every_operation() {
    let Ok(destination) = std::env::var(DESTINATION_ENV) else {
        eprintln!("skipping the live SSH test: {DESTINATION_ENV} is unset");
        return;
    };
    let destination = destination.trim();
    if destination.is_empty() {
        eprintln!("skipping the live SSH test: {DESTINATION_ENV} is empty");
        return;
    }

    let pool = Arc::new(SshPool::new());
    let storage = SshStorage::new(Arc::clone(&pool));
    let session = SshSession(1);
    pool.connect(session, destination)
        .expect("connect the live SSH session");
    assert_eq!(pool.state(session), Some(ConnectionState::Ready));
    assert_eq!(pool.destination(session).as_deref(), Some(destination));
    assert!(pool.limits(session).is_some(), "the session holds limits");

    let scheme = Scheme::Ssh {
        destination: destination.to_string(),
        session,
    };
    let home = remote_home(&pool, session, &scheme);
    assert!(home.path.is_absolute(), "the remote home is absolute");
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the system clock")
        .as_nanos();
    let root = home.join(format!("bower-live-{}-{nanos}", std::process::id()));
    let _cleanup = RemoteFolder {
        storage: storage.clone(),
        at: root.clone(),
    };
    storage
        .create_dir(&root)
        .expect("create the remote test folder");

    let listing = storage
        .read_dir(&root)
        .expect("list the remote test folder");
    assert!(listing.readable);
    assert!(listing.entries.is_empty());

    let payload: Vec<u8> = (0..200_000u32).map(|index| (index % 251) as u8).collect();
    let original = root.join("original.bin");
    storage
        .write(&original, &payload)
        .expect("write the remote file");
    let entry = storage.stat(&original).expect("stat the remote file");
    assert_eq!(entry.kind, Kind::File);
    assert_eq!(entry.size, payload.len() as u64);

    let listing = storage
        .read_dir(&root)
        .expect("list the written remote file");
    assert!(has_entry(&listing, "original.bin"));

    let prefix = storage
        .read_prefix(&original, 64)
        .expect("read the remote file prefix");
    assert_eq!(prefix, payload[..64]);
    let mut reader = storage
        .read(&original, 0..payload.len() as u64)
        .expect("open the remote file");
    let mut read_back = Vec::new();
    reader
        .read_to_end(&mut read_back)
        .expect("read the remote file");
    assert_eq!(read_back, payload);

    let renamed = root.join("renamed.bin");
    storage
        .rename(&original, &renamed)
        .expect("rename the remote file");
    assert_eq!(
        storage
            .read_prefix(&renamed, 64)
            .expect("read the renamed file"),
        payload[..64]
    );
    let error = storage
        .stat(&original)
        .expect_err("the old remote name is gone");
    assert_eq!(error.kind, ErrorKind::NotFound);

    let copy = root.join("copy.bin");
    let messages = Arc::new(Mutex::new(Vec::new()));
    let watch = Progress::new({
        let messages = Arc::clone(&messages);
        move |message| {
            messages.lock().expect("the progress lock").push(message);
        }
    });
    storage
        .copy(&renamed, &copy, watch, &CancelToken::new())
        .expect("copy the remote file");
    let copied = storage
        .read_prefix(&copy, payload.len() as u64)
        .expect("read the remote copy");
    assert_eq!(copied, payload);
    assert!(
        messages
            .lock()
            .expect("the progress lock")
            .iter()
            .any(|message| matches!(message, ProgressMsg::Done))
    );

    storage.reconnect_ssh(session);
    assert_eq!(pool.state(session), Some(ConnectionState::Ready));
    let listing = storage.read_dir(&root).expect("list after the reconnect");
    assert!(has_entry(&listing, "renamed.bin"));
    assert!(has_entry(&listing, "copy.bin"));
    assert_eq!(
        storage
            .read_prefix(&renamed, 64)
            .expect("read after reconnect"),
        payload[..64]
    );

    storage.remove(&copy).expect("delete the remote copy");
    let error = storage
        .stat(&copy)
        .expect_err("the deleted remote copy is gone");
    assert_eq!(error.kind, ErrorKind::NotFound);
    storage
        .remove(&root)
        .expect("delete the remote test folder");
    let error = storage
        .stat(&root)
        .expect_err("the removed remote folder is gone");
    assert_eq!(error.kind, ErrorKind::NotFound);
    pool.close(session);
}
