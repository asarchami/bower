//! The XDG Desktop Portal FileChooser backend mapping and service (R-225 to
//! R-228, R-237, R-238, C-43, C-49, D-221).
//!
//! This crate owns the D-Bus option decode, the result map, the FileChooser
//! service, the Request objects, and the channels to the picker windows.

// The portal diagnostic reads the user files and the unit state (R-232, D-233).
#![allow(clippy::disallowed_methods)]

pub mod boot;
pub mod channel;
pub mod check;
pub mod request;
mod request_object;
pub mod result;
pub mod service;

pub use channel::{
    OutcomeReceiver, OutcomeSender, RequestId, RequestMessage, RequestReceiver, RequestSender,
    outcome_channel, request_channel,
};
pub use request::{RequestError, decode_request};
pub use request_object::{CREATED_SIGNAL, REQUEST_INTERFACE};
pub use result::result_map;
pub use service::{BUS_NAME, FILE_CHOOSER_INTERFACE, FRONTEND_BUS_NAME, OBJECT_PATH, serve};
#[cfg(test)]
mod test_support;
