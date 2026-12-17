//! The `org.freedesktop.impl.portal.Request` object of one FileChooser call
//! (R-228, R-237, D-231).
//!
//! The service exports this object at the `handle` path before it waits. The
//! object emits `Created` and gives one `Close` method. `Close` cancels the
//! pending call and tells the picker window loop to close its window.

use std::sync::Arc;

use zbus::Connection;
use zbus::message::Header;
use zbus::object_server::SignalEmitter;

use crate::channel::{OutcomeReceiver, RequestId, RequestSender};
use crate::service::{RequestRegistry, caller_is_frontend};

/// The interface name of one portal request object.
pub const REQUEST_INTERFACE: &str = "org.freedesktop.impl.portal.Request";

/// The name of the `Created` signal of a Request object.
pub const CREATED_SIGNAL: &str = "Created";

/// One Request object of a FileChooser call.
pub struct RequestObject {
    id: RequestId,
    handle: String,
    outcomes: OutcomeReceiver,
    requests: RequestSender,
    active: Arc<RequestRegistry>,
}

impl RequestObject {
    /// Build one Request object for one call.
    pub fn new(
        id: RequestId,
        handle: String,
        channels: (OutcomeReceiver, RequestSender, Arc<RequestRegistry>),
    ) -> Self {
        let (outcomes, requests, active) = channels;
        Self {
            id,
            handle,
            outcomes,
            requests,
            active,
        }
    }
}

/// Emit `Created` on one exported Request object (R-228).
pub(crate) async fn emit_created(connection: &Connection, handle: &str) -> zbus::Result<()> {
    let emitter = SignalEmitter::new(connection, handle)?;
    emitter.emit(REQUEST_INTERFACE, CREATED_SIGNAL, &()).await
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Request")]
impl RequestObject {
    /// Close the dialog of this request and reply cancel (R-228).
    async fn close(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> zbus::fdo::Result<()> {
        if !caller_is_frontend(connection, &header).await {
            return Err(zbus::fdo::Error::AccessDenied(
                "the caller is not the portal frontend".to_string(),
            ));
        }
        if self.active.close(&self.handle, &self.id, &self.requests) {
            self.outcomes.cancel(&self.id);
        }
        Ok(())
    }

    /// Tell the frontend that the Request object is ready (R-228).
    #[zbus(signal)]
    async fn created(signal_emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}
