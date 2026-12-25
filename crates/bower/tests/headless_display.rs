//! The GUI start fails with a clear error without a Wayland display (R-3).

use std::process::Command;

#[test]
fn an_empty_wayland_display_exits_nonzero_with_a_message() -> Result<(), Box<dyn std::error::Error>>
{
    let output = Command::new(env!("CARGO_BIN_EXE_bower"))
        .env_clear()
        .env("WAYLAND_DISPLAY", "")
        .output()?;
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("WAYLAND_DISPLAY"), "{stderr}");
    Ok(())
}

#[test]
fn a_missing_wayland_display_exits_nonzero_with_a_message() -> Result<(), Box<dyn std::error::Error>>
{
    let output = Command::new(env!("CARGO_BIN_EXE_bower"))
        .env_clear()
        .output()?;
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("WAYLAND_DISPLAY"), "{stderr}");
    Ok(())
}
