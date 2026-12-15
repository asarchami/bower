//! Per-area command test modules.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bower_config::LineMode;
use bower_config::config::OpenerRule;
use bower_fs::undo::{JournalKind, JournalState, NewRecord};
use bower_fs::{Glob, Local, SortKey, Storage};
use bower_shared::{Entry, ErrorKind, Listing, Location, PaneId, Scheme, TabId};
use nix::unistd::{Gid, Group as UnixGroup, Uid};

use crate::Answer;
use crate::FocusId;
use crate::commands::*;
use crate::layout::{Axis, Node, Pane, Tab};
use crate::notifier::{NoticeKind, Notifier};
use crate::opener::OpenAction;
use crate::plan::{ConflictPolicy, Plan, PlanItem, PlanKind};
use crate::preview::{self};
use crate::register::uri_list;
use crate::state::{AppState, Place, PlaceKind};
use crate::tabs;
use crate::task::{Priority, TaskEngine, TaskState, TaskView};
use crate::{CmdCtx, Command, CommandId, Group, InputSpec, Outcome};

use crate::commands::test_support::*;

mod app;
mod create;
mod favorite;
mod file;
mod keymap;
mod metadata;
mod nav;
mod operation;
mod root_mode;
mod select;
mod sidebar_cmds;
mod tab;
mod task;
mod undo;
mod view;
