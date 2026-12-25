//! The channels between the FileChooser service and the picker windows
//! (R-228, N-46, N-47, D-222).
//!
//! One request channel sends [`RequestMessage`] values from the service to the
//! picker window loop. One outcome channel sends [`PickerOutcome`] values from
//! the window loop to the pending method call. Each pending method call waits
//! on a `oneshot` future. The future uses one `Arc<Mutex<State>>` and one
//! `Waker`, so the crate needs no channel crate and no blocking wait.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::mpsc::{self, Receiver as MpscReceiver, Sender as MpscSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};

use bower_core::{PickerOutcome, PickerRequest};

/// The id of one picker request. It is unique in one service process.
pub type RequestId = String;

/// One message from the service to the picker window loop.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum RequestMessage {
    /// Open one picker window for one request.
    Open {
        /// The request id for the outcome reply.
        id: RequestId,
        /// The decoded picker request.
        request: PickerRequest,
    },
    /// Close the picker window of one request.
    Close {
        /// The request id that the frontend closed.
        id: RequestId,
    },
}

/// The sending end of the request channel.
#[derive(Clone, Debug)]
pub struct RequestSender {
    sender: MpscSender<RequestMessage>,
}

impl RequestSender {
    /// Build one sender from a `std::sync::mpsc` sender.
    pub fn new(sender: MpscSender<RequestMessage>) -> Self {
        Self { sender }
    }

    /// Send one message to the picker window loop.
    ///
    /// False means the window loop is absent. The message drops.
    pub fn send(&self, message: RequestMessage) -> bool {
        self.sender.send(message).is_ok()
    }
}

/// The receiving end of the request channel.
pub type RequestReceiver = MpscReceiver<RequestMessage>;

/// Create one request channel for the service and the picker window loop.
pub fn request_channel() -> (RequestSender, RequestReceiver) {
    let (sender, receiver) = mpsc::channel();
    (RequestSender::new(sender), receiver)
}

/// The one-shot waker channel of one pending method reply (D-222).
pub mod oneshot {
    use super::*;

    struct State<T> {
        value: Option<T>,
        waker: Option<Waker>,
        closed: bool,
    }

    /// The sending end of one one-shot waker channel.
    pub struct Sender<T> {
        state: Arc<Mutex<State<T>>>,
    }

    /// The receiving end of one one-shot waker channel.
    pub struct Receiver<T> {
        state: Arc<Mutex<State<T>>>,
    }

    /// Create one one-shot waker channel.
    pub fn channel<T>() -> (Sender<T>, Receiver<T>) {
        let state = Arc::new(Mutex::new(State {
            value: None,
            waker: None,
            closed: false,
        }));
        (
            Sender {
                state: Arc::clone(&state),
            },
            Receiver { state },
        )
    }

    impl<T> Sender<T> {
        /// Send the one value and wake the waiting task.
        ///
        /// A value sent after the receiver resolved drops and gives an error.
        pub fn send(self, value: T) -> Result<(), T> {
            let waker = {
                let mut state = lock(&self.state);
                if state.value.is_some() {
                    return Err(value);
                }
                state.value = Some(value);
                state.waker.take()
            };
            if let Some(waker) = waker {
                waker.wake();
            }
            Ok(())
        }
    }

    impl<T> Drop for Sender<T> {
        fn drop(&mut self) {
            let waker = {
                let mut state = lock(&self.state);
                state.closed = true;
                state.waker.take()
            };
            if let Some(waker) = waker {
                waker.wake();
            }
        }
    }

    impl<T> Receiver<T> {
        /// True when a value waits or the sender closed.
        pub fn is_ready(&self) -> bool {
            let state = lock(&self.state);
            state.value.is_some() || state.closed
        }
    }

    impl<T> Future for Receiver<T> {
        type Output = Option<T>;

        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            let this = self.get_mut();
            let mut state = lock(&this.state);
            if let Some(value) = state.value.take() {
                return Poll::Ready(Some(value));
            }
            if state.closed {
                return Poll::Ready(None);
            }
            state.waker = Some(cx.waker().clone());
            Poll::Pending
        }
    }
}

struct OutcomeState {
    waiters: Mutex<HashMap<RequestId, oneshot::Sender<PickerOutcome>>>,
}

/// The sending end of the outcome channel.
///
/// The picker window loop sends one outcome for each open request.
#[derive(Clone)]
pub struct OutcomeSender {
    inner: Arc<OutcomeState>,
}

/// The receiving end of the outcome channel.
///
/// The service registers one waiter for each pending method call.
#[derive(Clone)]
pub struct OutcomeReceiver {
    inner: Arc<OutcomeState>,
}

/// Create one outcome channel for the service and the picker window loop.
pub fn outcome_channel() -> (OutcomeSender, OutcomeReceiver) {
    let inner = Arc::new(OutcomeState {
        waiters: Mutex::new(HashMap::new()),
    });
    (
        OutcomeSender {
            inner: Arc::clone(&inner),
        },
        OutcomeReceiver { inner },
    )
}

impl OutcomeReceiver {
    /// Register one waiter for one request id.
    pub fn wait(&self, id: &str) -> OutcomeWait {
        let id = id.to_string();
        let (sender, receiver) = oneshot::channel();
        lock(&self.inner.waiters).insert(id.clone(), sender);
        OutcomeWait {
            id,
            inner: Arc::clone(&self.inner),
            receiver: Some(receiver),
        }
    }

    /// Wake the waiter of one request id with an accepted outcome.
    pub fn resolve(&self, id: &str, outcome: PickerOutcome) -> bool {
        let sender = lock(&self.inner.waiters).remove(id);
        match sender {
            Some(sender) => sender.send(outcome).is_ok(),
            None => false,
        }
    }

    /// Wake the waiter of one request id with a cancel outcome.
    ///
    /// True means one pending waiter existed.
    pub fn cancel(&self, id: &str) -> bool {
        self.resolve(id, PickerOutcome::Cancelled)
    }
}

impl OutcomeSender {
    /// Send the outcome of one request id to its waiting method call.
    ///
    /// False means that no call waits for the id. A late result drops.
    pub fn send(&self, id: &str, outcome: PickerOutcome) -> bool {
        let sender = lock(&self.inner.waiters).remove(id);
        match sender {
            Some(sender) => sender.send(outcome).is_ok(),
            None => false,
        }
    }
}

/// The future of one pending FileChooser method call.
pub struct OutcomeWait {
    id: RequestId,
    inner: Arc<OutcomeState>,
    receiver: Option<oneshot::Receiver<PickerOutcome>>,
}

impl OutcomeWait {
    /// True when an outcome waits or the sender closed.
    pub fn is_ready(&self) -> bool {
        self.receiver
            .as_ref()
            .is_some_and(oneshot::Receiver::is_ready)
    }
}

impl Future for OutcomeWait {
    type Output = PickerOutcome;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let polled = {
            let Some(receiver) = this.receiver.as_mut() else {
                return Poll::Pending;
            };
            Pin::new(receiver).poll(cx)
        };
        match polled {
            Poll::Ready(Some(outcome)) => {
                this.receiver = None;
                Poll::Ready(outcome)
            }
            Poll::Ready(None) => {
                this.receiver = None;
                Poll::Ready(PickerOutcome::Failed(
                    "the picker closed without an outcome".to_string(),
                ))
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

impl Drop for OutcomeWait {
    fn drop(&mut self) {
        lock(&self.inner.waiters).remove(self.id.as_str());
    }
}

/// Lock one mutex without a panic on poison.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
