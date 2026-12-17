// The test starts the binary in a temporary XDG home. The crate ban covers
// bower-core and bower-ui only (design section 2).
#![allow(clippy::disallowed_methods)]

use std::ffi::OsString;
use std::process::Command;
use std::sync::mpsc;
use std::time::Duration;

use bower::cli;
use bower_core::{PickerMode, PickerRequest};
use bower_portal::boot::{forward_requests, translate_request};

/// Run the test binary with a temporary HOME and XDG tree.
fn command(home: &std::path::Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_bower"));
    command
        .args(args)
        .env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .env("XDG_STATE_HOME", home.join("state"))
        .env("XDG_RUNTIME_DIR", home.join("runtime"))
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            format!("unix:path={}", home.join("no-bus").display()),
        );
    command
}

/// One open request with no filters and no choices.
fn open_request() -> PickerRequest {
    PickerRequest {
        mode: PickerMode::Open {
            multiple: false,
            directory: false,
        },
        title: "Open".to_string(),
        accept_label: None,
        modal: true,
        parent_window: None,
        current_folder: None,
        filters: Vec::new(),
        current_filter: None,
        choices: Vec::new(),
    }
}

#[test]
fn portal_hidden_argument_matches_at_the_first_position() {
    assert!(cli::portal_mode(&[OsString::from(cli::PORTAL_ARG)]));
    assert!(cli::portal_mode(&[
        OsString::from(cli::PORTAL_ARG),
        OsString::from("/tmp")
    ]));
    assert!(!cli::portal_mode(&[
        OsString::from("/tmp"),
        OsString::from(cli::PORTAL_ARG)
    ]));
    assert!(!cli::portal_mode(&[]));
}

#[test]
fn portal_check_flag_matches_alone() {
    assert!(cli::portal_check_mode(&[OsString::from(
        cli::PORTAL_CHECK_ARG
    )]));
    assert!(!cli::portal_check_mode(&[
        OsString::from(cli::PORTAL_CHECK_ARG),
        OsString::from("/tmp")
    ]));
    assert!(!cli::portal_check_mode(&[
        OsString::from("/tmp"),
        OsString::from(cli::PORTAL_CHECK_ARG)
    ]));
    assert!(!cli::portal_check_mode(&[]));
}

#[test]
fn portal_hidden_mode_runs_before_the_regular_parse() {
    let temp = tempfile::tempdir().expect("a temp directory");
    let output = command(temp.path(), &[cli::PORTAL_ARG, "--help"])
        .output()
        .expect("the binary runs");
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("the portal mode takes no other argument"),
        "{stderr:?}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!stdout.contains("bower [PATH]"), "{stdout:?}");
}

#[test]
fn portal_hidden_mode_runs_the_boot_entry() {
    let temp = tempfile::tempdir().expect("a temp directory");
    let home = temp.path();
    std::fs::create_dir_all(home.join("config")).expect("the config directory");
    std::fs::create_dir_all(home.join("data")).expect("the data directory");
    let output = command(home, &[cli::PORTAL_ARG])
        .output()
        .expect("the binary runs");
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("the portal service does not start"),
        "{stderr:?}"
    );
    assert!(stderr.contains("session bus"), "{stderr:?}");
}

#[test]
fn portal_boot_bridges_open_and_close_messages() {
    let (requests, request_receiver) = bower_portal::request_channel();
    let (ui_sender, ui_receiver) = mpsc::channel();
    let worker = std::thread::spawn(move || forward_requests(request_receiver, ui_sender));
    let request = open_request();
    assert!(requests.send(bower_portal::RequestMessage::Open {
        id: "request-1".to_string(),
        request: request.clone(),
    }));
    assert!(requests.send(bower_portal::RequestMessage::Close {
        id: "request-1".to_string(),
    }));
    assert_eq!(
        ui_receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("the open message"),
        bower_ui::picker::PickerRequestMessage::Open {
            id: "request-1".to_string(),
            request,
        }
    );
    assert_eq!(
        ui_receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("the close message"),
        bower_ui::picker::PickerRequestMessage::Close {
            id: "request-1".to_string(),
        }
    );
    drop(requests);
    worker.join().expect("the bridge thread");
}

#[test]
fn portal_boot_close_translation_keeps_the_request_id() {
    assert_eq!(
        translate_request(bower_portal::RequestMessage::Close {
            id: "handle#1".to_string(),
        }),
        bower_ui::picker::PickerRequestMessage::Close {
            id: "handle#1".to_string(),
        }
    );
}
