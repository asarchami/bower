//! The preview child worker, its slot locks, and temp cleanup.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use bower_core::ProcessSpec;
use bower_fs::Storage;
use bower_shared::Location;

use super::Root;

/// The time between two exit checks of the preview worker (R-99).
const PREVIEW_POLL: Duration = Duration::from_millis(10);

/// The one waiting preview child (R-99, D-81, AG-13).
///
/// The slot holds the child, so the window can kill it at exit. One worker
/// thread waits for the exit and clears the slot (N-16).
pub struct PreviewChild {
    /// The running child. The worker clears the slot after the exit.
    slot: Arc<Mutex<Option<Child>>>,
    storage: Arc<dyn Storage>,
    temp_path: Option<PathBuf>,
}

impl PreviewChild {
    /// Start one waiting child and one worker thread (R-99, R-101, N-16).
    ///
    /// A missing program gives the error of the start, and the caller shows
    /// one notice (R-101). The worker removes `temp_path` after the exit
    /// (R-124, D-118).
    pub(super) fn start(spec: &ProcessSpec, storage: Arc<dyn Storage>) -> std::io::Result<Self> {
        // The child keeps no pipe to the app, so the window never waits on a
        // pipe (R-37).
        let child = match Command::new(&spec.program)
            .args(&spec.args)
            .current_dir(&spec.cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(error) => {
                remove_temp(storage.as_ref(), spec.temp_path.as_deref());
                return Err(error);
            }
        };
        let slot = Arc::new(Mutex::new(Some(child)));
        let worker_slot = Arc::clone(&slot);
        let worker_storage = Arc::clone(&storage);
        let worker_temp = spec.temp_path.clone();
        let built = std::thread::Builder::new()
            .name("bower-preview".to_string())
            .spawn(move || wait_for_exit(worker_slot, worker_storage, worker_temp));
        if let Err(error) = built {
            // A child with no worker would fill the slot for ever, so the
            // error path kills it (R-99, AG-13).
            kill_in(&slot);
            remove_temp(storage.as_ref(), spec.temp_path.as_deref());
            return Err(error);
        }
        Ok(Self {
            slot,
            storage,
            temp_path: spec.temp_path.clone(),
        })
    }

    /// True while the child runs (R-99).
    fn is_open(&self) -> bool {
        lock_slot(&self.slot).is_some()
    }

    /// Kill the child and collect it (AG-13).
    pub(super) fn close(&self) {
        kill_in(&self.slot);
    }
}

impl Drop for PreviewChild {
    /// Kill a child that still runs, then collect it (AG-13).
    fn drop(&mut self) {
        kill_in(&self.slot);
        remove_temp(self.storage.as_ref(), self.temp_path.as_deref());
    }
}

/// Take the child of the slot, kill it, and collect it (AG-13).
fn kill_in(slot: &Mutex<Option<Child>>) {
    let child = lock_slot(slot).take();
    if let Some(mut child) = child {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Wait for the child and clear the slot after the exit (R-99, N-16).
///
/// The worker holds the lock for one short call, so the window can take the
/// child and kill it (AG-13). A blocking `wait` holds the lock and stops the
/// kill, so the worker uses `try_wait` with a short sleep. The worker removes
/// `temp_path` after the exit (R-124, D-118).
fn wait_for_exit(
    slot: Arc<Mutex<Option<Child>>>,
    storage: Arc<dyn Storage>,
    temp_path: Option<PathBuf>,
) {
    loop {
        let exited = {
            let mut guard = lock_slot(&slot);
            match guard.as_mut() {
                Some(child) => matches!(child.try_wait(), Ok(Some(_)) | Err(_)),
                None => true,
            }
        };
        if exited {
            lock_slot(&slot).take();
            remove_temp(storage.as_ref(), temp_path.as_deref());
            return;
        }
        std::thread::sleep(PREVIEW_POLL);
    }
}

/// Remove the runtime temp file of one preview request (R-124, D-118).
fn remove_temp(storage: &dyn Storage, path: Option<&Path>) {
    if let Some(path) = path {
        let _ = storage.remove(&Location::new_local(path));
    }
}

/// Clear the dead preview runtime folders at app start (R-12, AG-3, D-5).
///
/// The call scans `preview::runtime_root_dir()`. It skips the folder of the
/// current process, removes each other numeric `<pid>` folder when
/// `/proc/<pid>` does not exist, and leaves live folders and non-PID entries
/// untouched. A missing root folder changes nothing.
pub fn clear_preview_runtime(storage: &dyn Storage) {
    let root = Location::new_local(bower_core::preview::runtime_root_dir());
    let Ok(listing) = storage.read_dir(&root) else {
        return;
    };
    let own_pid = std::process::id().to_string();
    for entry in listing.entries.iter() {
        let name = entry.name_lossy();
        if !entry.kind.is_dir() || name == own_pid || !is_pid_name(&name) {
            continue;
        }
        let proc_entry = Location::new_local(format!("/proc/{name}"));
        if storage.stat(&proc_entry).is_ok() {
            continue;
        }
        let _ = storage.remove(&root.join(&entry.name));
    }
}

/// True when `name` holds decimal digits only, as a process id does.
fn is_pid_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit())
}

/// Remove the preview runtime folder of the current process at exit
/// (R-12, AG-3, D-5).
pub(super) fn remove_current_preview_runtime(storage: &dyn Storage) {
    let _ = storage.remove(&Location::new_local(bower_core::preview::runtime_dir()));
}

/// Lock the preview slot. A poisoned lock gives its inner value.
fn lock_slot(slot: &Mutex<Option<Child>>) -> MutexGuard<'_, Option<Child>> {
    slot.lock().unwrap_or_else(|error| error.into_inner())
}

/// Lock one shared value. A poisoned lock gives its inner value.
pub(super) fn lock_value<T>(slot: &Mutex<T>) -> MutexGuard<'_, T> {
    slot.lock().unwrap_or_else(|error| error.into_inner())
}

impl Root {
    /// Drop the handle of a preview child that exited (R-99).
    pub(super) fn sync_preview_child(&mut self) {
        if self
            .preview_child
            .as_ref()
            .is_some_and(|child| !child.is_open())
        {
            self.preview_child = None;
        }
    }
}
