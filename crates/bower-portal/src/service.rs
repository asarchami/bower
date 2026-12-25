//! The `org.freedesktop.impl.portal.FileChooser` service (R-225, R-228,
//! R-237, N-46, N-47, AG-33, AG-36, AG-38, D-222, D-231, D-232).
//!
//! The service exports the FileChooser interface on one zbus connection. Each
//! method call checks the caller owner, validates the handle and options, and
//! exports one Request object at the `handle` path. The method reply stays
//! pending on a `oneshot` waiter until accept, cancel, or `Close`.
//!
//! The picker window loop receives [`RequestMessage`] values on the request
//! channel and sends one [`PickerOutcome`] on the outcome channel.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use bower_core::{MAX_TEXT_BYTES, PickerMode, PickerOutcome};
use zbus::Connection;
use zbus::message::Header;
use zbus::object_server::ObjectServer;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

use crate::channel::{OutcomeReceiver, RequestId, RequestMessage, RequestSender};
use crate::request::decode_request;
use crate::request_object::{RequestObject, emit_created};
use crate::result::result_map;

/// The backend bus name (R-225).
pub const BUS_NAME: &str = "org.freedesktop.impl.portal.desktop.bower";

/// The backend object path (R-225).
pub const OBJECT_PATH: &str = "/org/freedesktop/portal/desktop";

/// The FileChooser backend interface name (R-225).
pub const FILE_CHOOSER_INTERFACE: &str = "org.freedesktop.impl.portal.FileChooser";

/// The frontend bus name (R-237).
pub const FRONTEND_BUS_NAME: &str = "org.freedesktop.portal.Desktop";

/// The prefix of one Request handle path (R-228).
const REQUEST_PREFIX: &str = "/org/freedesktop/portal/desktop/request/";

/// The response code of an accepted result.
const RESPONSE_SUCCESS: u32 = 0;

/// The response code of a cancel.
const RESPONSE_CANCEL: u32 = 1;

/// The response code of a failure.
const RESPONSE_FAIL: u32 = 2;

/// Serve the FileChooser backend on one connection (R-225, R-228).
///
/// The call exports the interface, requests [`BUS_NAME`], and waits until the
/// connection closes. The caller runs this function on a worker thread.
pub fn serve(
    connection: Connection,
    requests: RequestSender,
    outcomes: OutcomeReceiver,
) -> zbus::Result<()> {
    zbus::block_on(serve_connection(connection, requests, outcomes))
}

/// Export the interface and request the backend bus name.
async fn export(
    connection: &Connection,
    requests: RequestSender,
    outcomes: OutcomeReceiver,
) -> zbus::Result<()> {
    let service = FileChooser::new(requests, outcomes);
    let _ = connection.object_server().at(OBJECT_PATH, service).await?;
    connection.request_name(BUS_NAME).await?;
    Ok(())
}

/// Serve one connection until it closes.
async fn serve_connection(
    connection: Connection,
    requests: RequestSender,
    outcomes: OutcomeReceiver,
) -> zbus::Result<()> {
    export(&connection, requests, outcomes).await?;
    connection.closed().await;
    Ok(())
}

/// True when the caller is the owner of `org.freedesktop.portal.Desktop`.
pub(crate) async fn caller_is_frontend(connection: &Connection, header: &Header<'_>) -> bool {
    let Some(sender) = header.sender() else {
        return false;
    };
    let Ok(name) = zbus::names::BusName::from_static_str(FRONTEND_BUS_NAME) else {
        return false;
    };
    let Ok(proxy) = zbus::fdo::DBusProxy::new(connection).await else {
        return false;
    };
    match proxy.get_name_owner(name).await {
        Ok(owner) => owner.as_str() == sender.as_str(),
        Err(_) => false,
    }
}

/// True when one handle path has the Request form (R-228, R-237).
fn valid_handle_path(handle: &str) -> bool {
    let Some(rest) = handle.strip_prefix(REQUEST_PREFIX) else {
        return false;
    };
    let segments: Vec<&str> = rest.split('/').collect();
    if !(2..=3).contains(&segments.len()) {
        return false;
    }
    segments.iter().all(|segment| !segment.is_empty())
}

/// The frontend parent window string from the method argument (D-232).
fn parent_window_of(parent_window: String) -> Option<String> {
    if parent_window.is_empty() {
        None
    } else {
        Some(parent_window)
    }
}

/// The reply of one failure with no results.
fn failed() -> (u32, HashMap<String, OwnedValue>) {
    (RESPONSE_FAIL, HashMap::new())
}

/// Turn one picker outcome into a response code and a result map (R-228).
fn response_of(outcome: PickerOutcome, mode: &PickerMode) -> (u32, HashMap<String, OwnedValue>) {
    match outcome {
        PickerOutcome::Cancelled => (RESPONSE_CANCEL, HashMap::new()),
        PickerOutcome::Failed(_) => failed(),
        accepted @ PickerOutcome::Accepted { .. } => match result_map(accepted, mode) {
            Ok(results) => (RESPONSE_SUCCESS, results),
            Err(_) => failed(),
        },
    }
}

/// The per-handle state of one active call.
#[derive(Debug, Default)]
pub(crate) struct RequestRegistry {
    inner: Mutex<HashMap<String, ActiveRequest>>,
}

#[derive(Debug)]
struct ActiveRequest {
    id: RequestId,
    opened: bool,
    closed: bool,
}

/// The result of one attempt to open a picker window.
pub(crate) enum OpenOutcome {
    /// The window loop received the open message.
    Opened,
    /// The frontend closed the request before the window opened.
    Closed,
    /// No active entry exists for the handle.
    Absent,
    /// The window loop is absent.
    Disconnected,
}

impl RequestRegistry {
    /// Create one empty registry.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Add one request entry. False means the handle is already active.
    pub(crate) fn begin(&self, handle: &str, id: &str) -> bool {
        let mut inner = lock(&self.inner);
        if inner.contains_key(handle) {
            return false;
        }
        inner.insert(
            handle.to_string(),
            ActiveRequest {
                id: id.to_string(),
                opened: false,
                closed: false,
            },
        );
        true
    }

    /// Send the open message unless the frontend closes the request first.
    ///
    /// The send runs under the registry lock, so one Close message always
    /// follows the open message of the same request.
    pub(crate) fn open(
        &self,
        handle: &str,
        id: &str,
        message: RequestMessage,
        requests: &RequestSender,
    ) -> OpenOutcome {
        let mut inner = lock(&self.inner);
        let Some(entry) = inner.get_mut(handle) else {
            return OpenOutcome::Absent;
        };
        if entry.id != id {
            return OpenOutcome::Absent;
        }
        if entry.closed {
            return OpenOutcome::Closed;
        }
        if requests.send(message) {
            entry.opened = true;
            OpenOutcome::Opened
        } else {
            OpenOutcome::Disconnected
        }
    }

    /// Mark one request closed and notify the window loop when it opened.
    ///
    /// True means this call made the close transition.
    pub(crate) fn close(&self, handle: &str, id: &str, requests: &RequestSender) -> bool {
        let mut inner = lock(&self.inner);
        let Some(entry) = inner.get_mut(handle) else {
            return false;
        };
        if entry.id != id || entry.closed {
            return false;
        }
        entry.closed = true;
        if entry.opened {
            let _ = requests.send(RequestMessage::Close { id: id.to_string() });
        }
        true
    }

    /// Remove one request entry after the reply.
    pub(crate) fn finish(&self, handle: &str, id: &str) {
        let mut inner = lock(&self.inner);
        if inner.get(handle).is_some_and(|entry| entry.id == id) {
            inner.remove(handle);
        }
    }
}

/// The `org.freedesktop.impl.portal.FileChooser` interface (R-225).
struct FileChooser {
    requests: RequestSender,
    outcomes: OutcomeReceiver,
    active: Arc<RequestRegistry>,
    next_id: AtomicU64,
}

impl FileChooser {
    fn new(requests: RequestSender, outcomes: OutcomeReceiver) -> Self {
        Self {
            requests,
            outcomes,
            active: Arc::new(RequestRegistry::new()),
            next_id: AtomicU64::new(1),
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn handle_call(
        &self,
        mode: PickerMode,
        handle: OwnedObjectPath,
        app_id: String,
        parent_window: String,
        title: String,
        options: HashMap<String, OwnedValue>,
        header: &Header<'_>,
        connection: &Connection,
        object_server: &ObjectServer,
    ) -> (u32, HashMap<String, OwnedValue>) {
        if !caller_is_frontend(connection, header).await {
            return failed();
        }
        let handle_text = handle.as_str().to_string();
        if !valid_handle_path(&handle_text) {
            return failed();
        }
        if app_id.len() > MAX_TEXT_BYTES || parent_window.len() > MAX_TEXT_BYTES {
            return failed();
        }
        let mut request = match decode_request(mode.clone(), &title, &options) {
            Ok(request) => request,
            Err(_) => return failed(),
        };
        request.parent_window = parent_window_of(parent_window);
        let result_mode = request.mode.clone();
        let number = self.next_id.fetch_add(1, Ordering::Relaxed);
        let id = format!("{handle_text}#{number}");
        if !self.active.begin(&handle_text, &id) {
            return failed();
        }
        let wait = self.outcomes.wait(&id);
        let request_object = RequestObject::new(
            id.clone(),
            handle_text.clone(),
            (
                self.outcomes.clone(),
                self.requests.clone(),
                Arc::clone(&self.active),
            ),
        );
        let added = object_server
            .at(handle_text.as_str(), request_object)
            .await
            .unwrap_or_default();
        if !added {
            drop(wait);
            self.active.finish(&handle_text, &id);
            return failed();
        }
        if emit_created(connection, &handle_text).await.is_err() {
            self.remove_request_object(object_server, &handle_text)
                .await;
            drop(wait);
            self.active.finish(&handle_text, &id);
            return failed();
        }
        let open = self.active.open(
            &handle_text,
            &id,
            RequestMessage::Open {
                id: id.clone(),
                request,
            },
            &self.requests,
        );
        match open {
            OpenOutcome::Opened | OpenOutcome::Closed => {}
            OpenOutcome::Absent | OpenOutcome::Disconnected => {
                drop(wait);
                self.remove_request_object(object_server, &handle_text)
                    .await;
                self.active.finish(&handle_text, &id);
                return failed();
            }
        }
        let outcome = wait.await;
        let reply = response_of(outcome, &result_mode);
        self.remove_request_object(object_server, &handle_text)
            .await;
        self.active.finish(&handle_text, &id);
        reply
    }

    async fn remove_request_object(&self, object_server: &ObjectServer, handle: &str) {
        let _ = object_server.remove::<RequestObject, _>(handle).await;
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl FileChooser {
    /// Present a file chooser for one or more files (R-225, R-226).
    #[allow(clippy::too_many_arguments)]
    #[zbus(out_args("response", "results"))]
    async fn open_file(
        &self,
        handle: OwnedObjectPath,
        app_id: String,
        parent_window: String,
        title: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
        #[zbus(object_server)] object_server: &ObjectServer,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let mode = PickerMode::Open {
            multiple: false,
            directory: false,
        };
        self.handle_call(
            mode,
            handle,
            app_id,
            parent_window,
            title,
            options,
            &header,
            connection,
            object_server,
        )
        .await
    }

    /// Present a file chooser for one save path (R-225, R-227).
    #[allow(clippy::too_many_arguments)]
    #[zbus(out_args("response", "results"))]
    async fn save_file(
        &self,
        handle: OwnedObjectPath,
        app_id: String,
        parent_window: String,
        title: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
        #[zbus(object_server)] object_server: &ObjectServer,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let mode = PickerMode::Save {
            current_name: None,
            current_folder: None,
            current_file: None,
        };
        self.handle_call(
            mode,
            handle,
            app_id,
            parent_window,
            title,
            options,
            &header,
            connection,
            object_server,
        )
        .await
    }

    /// Present a folder chooser for a save file list (R-225, R-227).
    #[allow(clippy::too_many_arguments)]
    #[zbus(out_args("response", "results"))]
    async fn save_files(
        &self,
        handle: OwnedObjectPath,
        app_id: String,
        parent_window: String,
        title: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
        #[zbus(object_server)] object_server: &ObjectServer,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let mode = PickerMode::SaveFiles { files: Vec::new() };
        self.handle_call(
            mode,
            handle,
            app_id,
            parent_window,
            title,
            options,
            &header,
            connection,
            object_server,
        )
        .await
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::ffi::OsString;
    use std::io::{BufRead, BufReader};
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc::{self, Receiver};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    use bower_core::{PickerMode, PickerOutcome, PickerRequest};
    use bower_shared::uri::percent_encode_path;
    use bower_shared::{Location, Scheme};
    use zbus::blocking::Connection as BlockingConnection;
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

    use super::*;
    use crate::channel::{
        OutcomeSender, RequestMessage, RequestReceiver, outcome_channel, request_channel,
    };
    use crate::request_object::{CREATED_SIGNAL, REQUEST_INTERFACE};
    use crate::test_support::take;

    type Reply = (u32, HashMap<String, OwnedValue>);

    struct PrivateBus {
        address: String,
        daemon: Child,
    }

    impl PrivateBus {
        fn start() -> Self {
            let mut daemon = Command::new("dbus-daemon")
                .args(["--session", "--nofork", "--print-address=1"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .expect("dbus-daemon starts");
            let stdout = daemon.stdout.take().expect("the address pipe");
            let mut line = String::new();
            BufReader::new(stdout)
                .read_line(&mut line)
                .expect("the bus address line");
            Self {
                address: line.trim().to_string(),
                daemon,
            }
        }

        fn connect_async(&self) -> zbus::Connection {
            zbus::block_on(
                zbus::connection::Builder::address(self.address.as_str())
                    .expect("the address parses")
                    .build(),
            )
            .expect("the service connection opens")
        }

        fn frontend(&self) -> BlockingConnection {
            zbus::blocking::connection::Builder::address(self.address.as_str())
                .expect("the address parses")
                .method_timeout(Duration::from_secs(10))
                .name(FRONTEND_BUS_NAME)
                .expect("the frontend name is valid")
                .build()
                .expect("the frontend connection opens")
        }

        fn client(&self) -> BlockingConnection {
            zbus::blocking::connection::Builder::address(self.address.as_str())
                .expect("the address parses")
                .method_timeout(Duration::from_secs(10))
                .build()
                .expect("the client connection opens")
        }
    }

    impl Drop for PrivateBus {
        fn drop(&mut self) {
            let _ = self.daemon.kill();
            let _ = self.daemon.wait();
        }
    }

    struct Fixture {
        bus: PrivateBus,
        _connection: zbus::Connection,
        request_receiver: RequestReceiver,
        outcomes: OutcomeSender,
    }

    impl Fixture {
        fn start() -> Self {
            let bus = PrivateBus::start();
            let connection = bus.connect_async();
            let (requests, request_receiver) = request_channel();
            let (outcomes, outcomes_receiver) = outcome_channel();
            zbus::block_on(export(&connection, requests, outcomes_receiver))
                .expect("the service exports");
            Self {
                bus,
                _connection: connection,
                request_receiver,
                outcomes,
            }
        }

        fn frontend(&self) -> BlockingConnection {
            self.bus.frontend()
        }

        fn client(&self) -> BlockingConnection {
            self.bus.client()
        }

        fn receive(&self) -> RequestMessage {
            self.request_receiver
                .recv_timeout(Duration::from_secs(10))
                .expect("a request message arrives")
        }

        fn receive_open(&self) -> (RequestId, PickerRequest) {
            match self.receive() {
                RequestMessage::Open { id, request } => (id, request),
                other => panic!("expected an Open message, got {other:?}"),
            }
        }

        fn no_message(&self) -> bool {
            self.request_receiver
                .recv_timeout(Duration::from_millis(150))
                .is_err()
        }
    }

    fn handle_path(token: &str) -> OwnedObjectPath {
        OwnedObjectPath::try_from(format!(
            "/org/freedesktop/portal/desktop/request/1_42/{token}"
        ))
        .expect("the handle path is valid")
    }

    fn owned_value<T: Into<Value<'static>>>(value: T) -> OwnedValue {
        OwnedValue::try_from(value.into()).expect("the value encodes")
    }

    fn accepted(path: &str) -> PickerOutcome {
        PickerOutcome::Accepted {
            paths: vec![Location::new_local(path)],
            choices: Vec::new(),
            current_filter: None,
        }
    }

    fn call_method(
        connection: &BlockingConnection,
        method: &str,
        handle: &OwnedObjectPath,
        app_id: &str,
        parent_window: &str,
        title: &str,
        options: HashMap<String, OwnedValue>,
    ) -> Reply {
        let message = connection
            .call_method(
                Some(BUS_NAME),
                OBJECT_PATH,
                Some(FILE_CHOOSER_INTERFACE),
                method,
                &(handle.clone(), app_id, parent_window, title, options),
            )
            .expect("the FileChooser call replies");
        message
            .body()
            .deserialize()
            .expect("the FileChooser reply decodes")
    }

    fn call_open(
        call: (
            &BlockingConnection,
            &OwnedObjectPath,
            &str,
            HashMap<String, OwnedValue>,
        ),
    ) -> Reply {
        let (connection, handle, title, options) = call;
        call_method(
            connection,
            "OpenFile",
            handle,
            "org.example.App",
            "x11:parent",
            title,
            options,
        )
    }

    fn spawn_call(
        connection: &BlockingConnection,
        method: &'static str,
        handle: OwnedObjectPath,
        parent_window: &'static str,
        title: &'static str,
        options: HashMap<String, OwnedValue>,
    ) -> JoinHandle<Reply> {
        let connection = connection.clone();
        thread::spawn(move || {
            call_method(
                &connection,
                method,
                &handle,
                "org.example.App",
                parent_window,
                title,
                options,
            )
        })
    }

    fn spawn_open(
        connection: &BlockingConnection,
        handle: &OwnedObjectPath,
        title: &'static str,
    ) -> JoinHandle<Reply> {
        spawn_call(
            connection,
            "OpenFile",
            handle.clone(),
            "x11:parent",
            title,
            HashMap::new(),
        )
    }

    fn introspect(
        connection: &BlockingConnection,
        handle: &OwnedObjectPath,
    ) -> zbus::Result<String> {
        let message = connection.call_method(
            Some(BUS_NAME),
            handle.as_str(),
            Some("org.freedesktop.DBus.Introspectable"),
            "Introspect",
            &(),
        )?;
        message.body().deserialize()
    }

    fn close_request(
        connection: &BlockingConnection,
        handle: &OwnedObjectPath,
    ) -> zbus::Result<()> {
        connection
            .call_method(
                Some(BUS_NAME),
                handle.as_str(),
                Some(REQUEST_INTERFACE),
                "Close",
                &(),
            )
            .map(|_| ())
    }

    fn created_monitor(connection: &BlockingConnection, handle: &OwnedObjectPath) -> Receiver<()> {
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(REQUEST_INTERFACE)
            .expect("the Request interface name is valid")
            .member(CREATED_SIGNAL)
            .expect("the Created signal name is valid")
            .path(handle.as_str())
            .expect("the handle path is valid")
            .build();
        let mut messages =
            zbus::blocking::MessageIterator::for_match_rule(rule, connection, Some(16))
                .expect("the match rule registers");
        let expected_path = handle.as_str().to_string();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            if let Some(Ok(message)) = messages.next() {
                assert_eq!(
                    message
                        .header()
                        .interface()
                        .expect("the signal interface")
                        .as_str(),
                    REQUEST_INTERFACE
                );
                assert_eq!(
                    message
                        .header()
                        .member()
                        .expect("the signal member")
                        .as_str(),
                    CREATED_SIGNAL
                );
                assert_eq!(
                    message.header().path().expect("the signal path").as_str(),
                    expected_path
                );
                let _ = sender.send(());
            }
        });
        receiver
    }

    #[test]
    fn service_accept_exports_request_emits_created_and_replies()
    -> Result<(), Box<dyn std::error::Error>> {
        let fixture = Fixture::start();
        let frontend = fixture.frontend();
        let handle = handle_path("open1");
        let created = created_monitor(&frontend, &handle);
        let calling = spawn_open(&frontend, &handle, "Open File");
        let (id, request) = fixture.receive_open();
        assert_eq!(request.title, "Open File");
        assert_eq!(request.parent_window.as_deref(), Some("x11:parent"));
        assert_eq!(
            request.mode,
            PickerMode::Open {
                multiple: false,
                directory: false,
            }
        );
        created.recv_timeout(Duration::from_secs(10))?;
        let xml = introspect(&frontend, &handle)?;
        assert!(xml.contains(REQUEST_INTERFACE));
        assert!(xml.contains("name=\"Close\""));
        assert!(xml.contains("name=\"Created\""));
        let path = std::env::temp_dir().join(format!(
            "bower-portal-service-open-{}.txt",
            std::process::id()
        ));
        std::fs::write(&path, b"data")?;
        let path_text = path.to_string_lossy().into_owned();
        assert!(fixture.outcomes.send(&id, accepted(&path_text)));
        let (response, mut results) = calling
            .join()
            .map_err(|_| std::io::Error::other("the call thread fails"))?;
        assert_eq!(response, 0);
        let base = percent_encode_path(path.as_os_str().as_bytes());
        assert_eq!(
            take::<Vec<String>>(&mut results, "uris"),
            vec![format!("file://{base}")]
        );
        assert!(take::<bool>(&mut results, "writable"));
        assert!(take::<Vec<(String, String)>>(&mut results, "choices").is_empty());
        assert!(results.is_empty());
        assert!(introspect(&frontend, &handle).is_err());
        assert!(!fixture.outcomes.send(&id, PickerOutcome::Cancelled));
        std::fs::remove_file(&path)?;
        Ok(())
    }

    #[test]
    fn service_cancel_outcome_replies_response_one() {
        let fixture = Fixture::start();
        let frontend = fixture.frontend();
        let handle = handle_path("cancel1");
        let calling = spawn_open(&frontend, &handle, "Open File");
        let (id, _request) = fixture.receive_open();
        assert!(fixture.outcomes.send(&id, PickerOutcome::Cancelled));
        let (response, results) = calling.join().expect("the call thread finishes");
        assert_eq!(response, 1);
        assert!(results.is_empty());
        assert!(introspect(&frontend, &handle).is_err());
        assert!(!fixture.outcomes.send(&id, accepted("/tmp/late.txt")));
    }

    #[test]
    fn service_close_replies_cancel_and_removes_the_request() {
        let fixture = Fixture::start();
        let frontend = fixture.frontend();
        let handle = handle_path("close1");
        let calling = spawn_open(&frontend, &handle, "Open File");
        let (id, _request) = fixture.receive_open();
        close_request(&frontend, &handle).expect("Close succeeds");
        assert_eq!(fixture.receive(), RequestMessage::Close { id: id.clone() });
        let (response, results) = calling.join().expect("the call thread finishes");
        assert_eq!(response, 1);
        assert!(results.is_empty());
        assert!(!fixture.outcomes.send(&id, accepted("/tmp/late.txt")));
        assert!(introspect(&frontend, &handle).is_err());
        assert!(close_request(&frontend, &handle).is_err());
    }

    #[test]
    fn service_failed_outcome_replies_response_two() {
        let fixture = Fixture::start();
        let frontend = fixture.frontend();
        let handle = handle_path("failed1");
        let calling = spawn_open(&frontend, &handle, "Open File");
        let (id, _request) = fixture.receive_open();
        assert!(
            fixture
                .outcomes
                .send(&id, PickerOutcome::Failed("read failed".to_string()))
        );
        let (response, results) = calling.join().expect("the call thread finishes");
        assert_eq!(response, 2);
        assert!(results.is_empty());
        assert!(introspect(&frontend, &handle).is_err());
    }

    #[test]
    fn service_non_local_accept_replies_response_two() {
        let fixture = Fixture::start();
        let frontend = fixture.frontend();
        let handle = handle_path("remote1");
        let calling = spawn_open(&frontend, &handle, "Open File");
        let (id, _request) = fixture.receive_open();
        let remote = Location::from_parts(
            Scheme::Ssh {
                destination: "host".to_string(),
                session: bower_shared::UNBOUND,
            },
            PathBuf::from("/far"),
        );
        let outcome = PickerOutcome::Accepted {
            paths: vec![remote],
            choices: Vec::new(),
            current_filter: None,
        };
        assert!(fixture.outcomes.send(&id, outcome));
        let (response, results) = calling.join().expect("the call thread finishes");
        assert_eq!(response, 2);
        assert!(results.is_empty());
    }

    #[test]
    fn service_rejects_bad_input_with_response_two() {
        let fixture = Fixture::start();
        let frontend = fixture.frontend();
        let handle = handle_path("bad1");
        let mut options = HashMap::new();
        options.insert("modal".to_string(), owned_value("yes".to_string()));
        let (response, results) = call_open((&frontend, &handle, "Open File", options));
        assert_eq!(response, 2);
        assert!(results.is_empty());
        assert!(fixture.no_message());
        assert!(introspect(&frontend, &handle).is_err());
    }

    #[test]
    fn service_rejects_a_bad_handle_with_response_two() {
        let fixture = Fixture::start();
        let frontend = fixture.frontend();
        let handle = OwnedObjectPath::try_from("/org/freedesktop/portal/desktop/request/1_42")
            .expect("the path is a valid object path");
        let (response, results) = call_open((&frontend, &handle, "Open File", HashMap::new()));
        assert_eq!(response, 2);
        assert!(results.is_empty());
        assert!(fixture.no_message());
        assert!(introspect(&frontend, &handle).is_err());
    }

    #[test]
    fn service_rejects_a_duplicate_handle_with_response_two() {
        let fixture = Fixture::start();
        let frontend = fixture.frontend();
        let handle = handle_path("duplicate1");
        let calling = spawn_open(&frontend, &handle, "First");
        let (id, _request) = fixture.receive_open();
        let (response, results) = call_open((&frontend, &handle, "Second", HashMap::new()));
        assert_eq!(response, 2);
        assert!(results.is_empty());
        assert!(fixture.no_message());
        close_request(&frontend, &handle).expect("Close succeeds");
        assert_eq!(fixture.receive(), RequestMessage::Close { id });
        let (response, results) = calling.join().expect("the call thread finishes");
        assert_eq!(response, 1);
        assert!(results.is_empty());
        assert!(introspect(&frontend, &handle).is_err());
    }

    #[test]
    fn service_rejects_a_caller_other_than_the_frontend_owner() {
        let fixture = Fixture::start();
        let _frontend = fixture.frontend();
        let client = fixture.client();
        let handle = handle_path("caller1");
        let (response, results) = call_open((&client, &handle, "Open File", HashMap::new()));
        assert_eq!(response, 2);
        assert!(results.is_empty());
        assert!(fixture.no_message());
        assert!(introspect(&client, &handle).is_err());
    }

    #[test]
    fn service_keeps_two_concurrent_requests_separate() {
        let fixture = Fixture::start();
        let frontend = fixture.frontend();
        let handle_first = handle_path("first1");
        let handle_second = handle_path("second1");
        let call_first = spawn_call(
            &frontend,
            "OpenFile",
            handle_first.clone(),
            "x11:first",
            "First",
            HashMap::new(),
        );
        let call_second = spawn_call(
            &frontend,
            "OpenFile",
            handle_second.clone(),
            "x11:second",
            "Second",
            HashMap::new(),
        );
        let (id_a, request_a) = fixture.receive_open();
        let (id_b, request_b) = fixture.receive_open();
        assert_ne!(id_a, id_b);
        let (first_id, first_request, second_id, second_request) = if request_a.title == "First" {
            (id_a, request_a, id_b, request_b)
        } else {
            (id_b, request_b, id_a, request_a)
        };
        assert_eq!(first_request.title, "First");
        assert_eq!(first_request.parent_window.as_deref(), Some("x11:first"));
        assert_eq!(second_request.title, "Second");
        assert_eq!(second_request.parent_window.as_deref(), Some("x11:second"));
        assert!(introspect(&frontend, &handle_first).is_ok());
        assert!(introspect(&frontend, &handle_second).is_ok());
        assert!(fixture.outcomes.send(&first_id, accepted("/tmp/first.txt")));
        let (response, mut results) = call_first.join().expect("the first call finishes");
        assert_eq!(response, 0);
        assert_eq!(
            take::<Vec<String>>(&mut results, "uris"),
            vec!["file:///tmp/first.txt"]
        );
        assert!(!call_second.is_finished());
        assert!(introspect(&frontend, &handle_second).is_ok());
        assert!(
            fixture
                .outcomes
                .send(&second_id, accepted("/tmp/second.txt"))
        );
        let (response, mut results) = call_second.join().expect("the second call finishes");
        assert_eq!(response, 0);
        assert_eq!(
            take::<Vec<String>>(&mut results, "uris"),
            vec!["file:///tmp/second.txt"]
        );
        assert!(introspect(&frontend, &handle_first).is_err());
        assert!(introspect(&frontend, &handle_second).is_err());
    }

    #[test]
    fn service_save_file_serves_the_save_mode() {
        let fixture = Fixture::start();
        let frontend = fixture.frontend();
        let handle = handle_path("save1");
        let calling = spawn_call(
            &frontend,
            "SaveFile",
            handle.clone(),
            "",
            "Save File",
            HashMap::new(),
        );
        let (id, request) = fixture.receive_open();
        assert_eq!(request.title, "Save File");
        assert_eq!(request.parent_window, None);
        assert!(matches!(request.mode, PickerMode::Save { .. }));
        assert!(fixture.outcomes.send(&id, accepted("/tmp/out.txt")));
        let (response, mut results) = calling.join().expect("the call thread finishes");
        assert_eq!(response, 0);
        assert_eq!(
            take::<Vec<String>>(&mut results, "uris"),
            vec!["file:///tmp/out.txt"]
        );
        assert!(introspect(&frontend, &handle).is_err());
    }

    #[test]
    fn service_save_files_serves_files_and_rejects_an_empty_list() {
        let fixture = Fixture::start();
        let frontend = fixture.frontend();
        let bad_handle = handle_path("savebad1");
        let mut bad_options = HashMap::new();
        bad_options.insert("files".to_string(), owned_value(Vec::<Vec<u8>>::new()));
        let (response, results) = call_method(
            &frontend,
            "SaveFiles",
            &bad_handle,
            "org.example.App",
            "",
            "Save Files",
            bad_options,
        );
        assert_eq!(response, 2);
        assert!(results.is_empty());
        assert!(fixture.no_message());
        let handle = handle_path("savefiles1");
        let mut options = HashMap::new();
        options.insert(
            "files".to_string(),
            owned_value(vec![b"one.txt\0".to_vec(), b"two.txt\0".to_vec()]),
        );
        let calling = spawn_call(
            &frontend,
            "SaveFiles",
            handle.clone(),
            "x11:parent",
            "Save Files",
            options,
        );
        let (id, request) = fixture.receive_open();
        match &request.mode {
            PickerMode::SaveFiles { files } => assert_eq!(
                files,
                &vec![OsString::from("one.txt"), OsString::from("two.txt")]
            ),
            other => panic!("expected SaveFiles, got {other:?}"),
        }
        let folder = format!("/tmp/bower-portal-service-savefiles-{}", std::process::id());
        let outcome = PickerOutcome::Accepted {
            paths: vec![Location::new_local(&folder)],
            choices: Vec::new(),
            current_filter: None,
        };
        assert!(fixture.outcomes.send(&id, outcome));
        let (response, mut results) = calling.join().expect("the call thread finishes");
        assert_eq!(response, 0);
        assert_eq!(
            take::<Vec<String>>(&mut results, "uris"),
            vec![
                format!("file://{folder}/one.txt"),
                format!("file://{folder}/two.txt"),
            ]
        );
        assert!(introspect(&frontend, &handle).is_err());
    }

    #[test]
    fn service_registry_close_before_open_skips_the_window() {
        let registry = RequestRegistry::new();
        let (requests, receiver) = request_channel();
        let handle = "/org/freedesktop/portal/desktop/request/1_42/closed1";
        let id = format!("{handle}#7");
        assert!(registry.begin(handle, &id));
        assert!(registry.close(handle, &id, &requests));
        let request = PickerRequest {
            mode: PickerMode::Open {
                multiple: false,
                directory: false,
            },
            title: "Closed".to_string(),
            accept_label: None,
            modal: true,
            parent_window: None,
            current_folder: None,
            filters: Vec::new(),
            current_filter: None,
            choices: Vec::new(),
        };
        let outcome = registry.open(
            handle,
            &id,
            RequestMessage::Open {
                id: id.clone(),
                request,
            },
            &requests,
        );
        assert!(matches!(outcome, OpenOutcome::Closed));
        assert!(receiver.recv_timeout(Duration::from_millis(100)).is_err());
        registry.finish(handle, &id);
        let next = format!("{handle}#8");
        assert!(registry.begin(handle, &next));
        registry.finish(handle, &next);
    }
}
