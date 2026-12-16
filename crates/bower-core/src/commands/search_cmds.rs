//! Current and recursive find commands (R-216, D-201).

use crate::{CmdCtx, Command, CommandId, Group, Outcome};

use super::common::*;

#[derive(Clone, Copy, Debug, Default)]
/// Open the current-directory search dialog (R-201, D-198).
pub struct FindCurrent;

impl Command for FindCurrent {
    command_meta!(
        "find:current",
        "Find here",
        Group::Navigate,
        &["/", "<leader>f"]
    );

    /// The find rows stay in Navigate and join the palette (D-201).
    fn in_palette(&self) -> bool {
        true
    }

    fn run(&self, _cx: &mut CmdCtx) -> Outcome {
        Outcome::Handled
    }
}

#[derive(Clone, Copy, Debug, Default)]
/// Open the recursive search modal (R-208, D-198).
pub struct FindRecursive;

impl Command for FindRecursive {
    command_meta!(
        "find:recursive",
        "Find below",
        Group::Navigate,
        &["<leader>/"]
    );

    /// The find rows stay in Navigate and join the palette (D-201).
    fn in_palette(&self) -> bool {
        true
    }

    /// Recursive search does not run inside an archive (R-209, D-208).
    fn archive_ok(&self) -> bool {
        false
    }

    fn run(&self, _cx: &mut CmdCtx) -> Outcome {
        Outcome::Handled
    }
}
