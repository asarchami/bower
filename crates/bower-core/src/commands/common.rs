//! Guards and shared helpers for the command modules.

use std::path::{Path, PathBuf};

use bower_fs::Storage;
use bower_shared::{Kind, Location, Scheme};

use crate::FocusId;
use crate::command::SchemeClass;
use crate::layout::{Pane, Tab};
use crate::plan::{ConflictPolicy, Plan, PlanItem, PlanKind, PlanRequest, build_plan};
use crate::register::item_list;
use crate::state::AppState;
use crate::task::{Priority, TaskId};
use crate::{CmdCtx, Outcome};

// The shared `Command` metadata methods for the command modules.
macro_rules! command_meta {
    ($id:expr, $title:expr, $group:expr, $keys:expr) => {
        fn id(&self) -> CommandId {
            CommandId($id)
        }

        fn title(&self) -> &'static str {
            $title
        }

        fn group(&self) -> Group {
            $group
        }

        fn default_keys(&self) -> &'static [&'static str] {
            $keys
        }
    };
}
pub(super) use command_meta;

/// True when the focused pane shows an archive (R-122, R-132).
pub(crate) fn in_archive(state: &AppState) -> bool {
    state
        .active_tab()
        .and_then(Tab::focused)
        .is_some_and(|pane| matches!(pane.at.scheme, Scheme::Archive { .. }))
}

/// True when the focused pane holds root mode (R-103).
pub(crate) fn root_mode_pane(state: &AppState) -> bool {
    state
        .active_tab()
        .and_then(Tab::focused)
        .is_some_and(|pane| pane.root)
}

/// True when the user storage can read `at` (R-139, D-119).
///
/// The root-only rule uses the user storage, not the elevated storage. A file
/// opens with read access, and a directory returns a readable listing.
pub(crate) fn user_can_read(storage: &dyn Storage, at: &Location) -> bool {
    match storage.stat(at) {
        Ok(entry) => match entry.kind {
            Kind::Dir => storage.read_dir(at).is_ok_and(|listing| listing.readable),
            Kind::File => storage.read_prefix(at, 0).is_ok(),
            _ => true,
        },
        Err(_) => false,
    }
}

/// Reject one write command inside an archive (R-122, D-107).
///
/// The palette hides the row through `Command::archive_ok`, and the run
/// rejects the key of `keymap.toml` too, so an archive changes no file.
pub(super) fn no_archive(cx: &CmdCtx) -> Option<Outcome> {
    in_archive(cx.state).then(|| Outcome::rejected("not supported inside an archive"))
}

/// Run one write command after the archive guard (R-122, D-107).
pub(super) fn guarded(cx: &mut CmdCtx, run: impl FnOnce(&mut CmdCtx) -> Outcome) -> Outcome {
    if let Some(outcome) = no_archive(cx) {
        return outcome;
    }
    run(cx)
}

/// The scheme class of one location (design section 4).
pub(super) fn scheme_class_of(at: &Location) -> SchemeClass {
    match &at.scheme {
        Scheme::Local => SchemeClass::Local,
        Scheme::Archive { .. } => SchemeClass::Archive,
        Scheme::Ssh { .. } => SchemeClass::Ssh,
    }
}

/// True when the item list holds more than one scheme class (D-15).
pub(super) fn mixed_scheme(items: &[Location]) -> bool {
    let Some(first) = items.first().map(scheme_class_of) else {
        return false;
    };
    items
        .iter()
        .any(|item| scheme_class_of(item) != first)
}

/// True when every item of the list holds the scheme class `class`.
pub(super) fn all_scheme(items: &[Location], class: SchemeClass) -> bool {
    !items.is_empty()
        && items
            .iter()
            .all(|item| scheme_class_of(item) == class)
}

/// Submit one metadata worker and answer at once (R-137).
pub(super) fn write_metadata(
    cx: &CmdCtx,
    label: &'static str,
    write: impl FnOnce() -> bower_shared::Result<String> + Send + 'static,
) {
    cx.tasks
        .submit_blocking(label, Priority::User, Box::new(write));
}

/// The directory that receives the plan items.
///
/// The call gives the directory of the focused pane. When `other` is true, it
/// gives the directory of the pane beside the focused pane, and the tab must
/// hold two panes (R-14).
pub(super) fn target_dir(state: &AppState, other: bool) -> Option<Location> {
    let tab = state.active_tab()?;
    let focused = state.focused_pane()?;
    if !other {
        return tab.panes.get(&focused).map(|pane| pane.at.clone());
    }
    if tab.panes.len() != 2 {
        return None;
    }
    tab.panes
        .keys()
        .find(|id| **id != focused)
        .and_then(|id| tab.panes.get(id))
        .map(|pane| pane.at.clone())
}

/// The real folder of one pane place (R-138, D-120).
///
/// A pane inside an archive answers the folder of the container file. A shell
/// and a terminal need a real directory.
pub(super) fn working_dir(at: &Location) -> Location {
    match &at.scheme {
        Scheme::Archive { container } => {
            let folder = container
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("/"));
            Location::from_parts(Scheme::Local, folder)
        }
        _ => at.clone(),
    }
}

/// The conflict policy of one typed answer (R-27, DR-9).
pub(super) fn conflict_policy_of(answer: &str) -> Option<ConflictPolicy> {
    match answer.trim().to_ascii_lowercase().as_str() {
        "replace" => Some(ConflictPolicy::Replace),
        "keep both" => Some(ConflictPolicy::KeepBoth),
        "skip" => Some(ConflictPolicy::Skip),
        "ask each" => Some(ConflictPolicy::Ask),
        _ => None,
    }
}

/// Build one plan from the item list and the target directory.
///
/// The call asks once for the whole plan when the target holds a name (R-27,
/// DR-9).
pub(super) fn submit_plan(cx: &mut CmdCtx, kind: PlanKind, other_target: bool) -> Outcome {
    let sources = item_list(cx.state);
    if sources.is_empty() {
        return Outcome::rejected("the pane holds no entry to act on");
    }
    // A trash or a delete reads no target name, so it asks no conflict
    // question (R-130). The item itself is the only path.
    if matches!(kind, PlanKind::Trash | PlanKind::Delete) {
        let items = sources
            .into_iter()
            .map(|from| PlanItem {
                to: from.clone(),
                from,
                policy: ConflictPolicy::Replace,
            })
            .collect();
        let plan = Plan {
            kind,
            items,
            total_bytes: None,
        };
        submit_and_drop(cx, plan);
        return Outcome::Handled;
    }
    let Some(target) = target_dir(cx.state, other_target) else {
        return Outcome::rejected("the tab holds no second pane");
    };
    let plan = match paste_plan(
        cx,
        PasteCall {
            kind,
            sources: &sources,
            target: &target,
            policy: paste_policy(kind),
        },
    ) {
        Ok(plan) => plan,
        Err(outcome) => return outcome,
    };
    submit_and_drop(cx, plan);
    Outcome::Handled
}

/// The conflict policy of one paste or plan kind (R-27, R-110).
///
/// A copy keeps both entries. A move, a trash, and another plan ask the user
/// when the target holds the name.
pub(super) fn paste_policy(kind: PlanKind) -> ConflictPolicy {
    match kind {
        PlanKind::Copy => ConflictPolicy::KeepBoth,
        _ => ConflictPolicy::Ask,
    }
}

/// One paste or plan request on the item list (R-27, R-110).
pub(super) struct PasteCall<'a> {
    pub(super) kind: PlanKind,
    pub(super) sources: &'a [Location],
    pub(super) target: &'a Location,
    pub(super) policy: ConflictPolicy,
}

/// Build one plan for the call (R-27, R-110).
fn build_paste_plan(
    call: &PasteCall<'_>,
    storage: &dyn Storage,
) -> std::result::Result<Plan, Outcome> {
    let request = PlanRequest {
        kind: call.kind,
        sources: call.sources.to_vec(),
        target: call.target.clone(),
        policy: call.policy,
        storage,
    };
    build_plan(&request).map_err(|error| Outcome::rejected(error.to_string()))
}

/// The plan of one paste or one other operation on the item list (R-27, R-110).
///
/// A target that holds a name applies the given policy. The `Ask` policy asks
/// once for the whole plan. The call builds the plan again with the answer.
pub(super) fn paste_plan(
    cx: &mut CmdCtx,
    call: PasteCall<'_>,
) -> std::result::Result<Plan, Outcome> {
    let plan = build_paste_plan(&call, &**cx.storage)?;
    if !plan
        .items
        .iter()
        .any(|item| item.policy == ConflictPolicy::Ask)
    {
        return Ok(plan);
    }
    let value = cx.ask("The target holds an entry with this name", "replace")?;
    let Some(policy) = conflict_policy_of(&value) else {
        return Err(Outcome::rejected("the answer names no conflict policy"));
    };
    let call = PasteCall { policy, ..call };
    build_paste_plan(&call, &**cx.storage)
}

/// Submit one plan and drop the marks of the entries that it removes.
pub(super) fn submit_and_drop(cx: &mut CmdCtx, plan: Plan) -> TaskId {
    let dropped = match plan.kind {
        PlanKind::Trash | PlanKind::Delete => plan
            .items
            .iter()
            .map(|item| item.from.clone())
            .collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    let id = cx.tasks.submit(plan, Priority::User);
    for from in &dropped {
        cx.state.marks.remove(from);
    }
    id
}

/// The focused pane of the active tab (design section 3.4).
pub(super) fn focused_pane(state: &mut AppState) -> Option<&mut Pane> {
    // A pane command acts only when a pane holds the focus, so `j` on the
    // sidebar moves the sidebar and not a hidden pane (R-13, D-32).
    let FocusId::Pane(id) = state.focus else {
        return None;
    };
    state.active_tab_mut()?.panes.get_mut(&id)
}
