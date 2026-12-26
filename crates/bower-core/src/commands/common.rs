//! Guards and shared helpers for the command modules.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use bower_fs::Storage;
use bower_shared::{Kind, Location, PaneId, Scheme, SshSession, TabId, UNBOUND};

use crate::FocusId;
use crate::command::SchemeClass;
use crate::io::{IoJob, IoReply};
use crate::layout::{Pane, Tab};
use crate::plan::{
    ConflictChoice, ConflictPolicy, ConflictPrompt, Plan, PlanItem, PlanKind, PlanRequest,
    build_plan,
};
use crate::register::{item_list, rebind_items};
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
    items.iter().any(|item| scheme_class_of(item) != first)
}

/// True when every item of the list holds the scheme class `class`.
pub(super) fn all_scheme(items: &[Location], class: SchemeClass) -> bool {
    !items.is_empty() && items.iter().all(|item| scheme_class_of(item) == class)
}

/// True when one location uses the SSH scheme.
pub(super) fn is_remote_scheme(at: &Location) -> bool {
    matches!(at.scheme, Scheme::Ssh { .. })
}

/// Reject one command that has no path for a remote scheme (design section 4).
pub(super) fn reject_remote_scheme(items: &[Location]) -> Option<Outcome> {
    items
        .iter()
        .any(is_remote_scheme)
        .then(|| Outcome::rejected("the command refuses a remote scheme"))
}

/// The first SSH session of a non-empty remote item list.
pub(super) fn first_remote_session(items: &[Location]) -> Option<SshSession> {
    items.iter().find_map(|item| match &item.scheme {
        Scheme::Ssh { session, .. } => Some(*session),
        Scheme::Local | Scheme::Archive { .. } => None,
    })
}

/// The active tab, its focused pane, and the listing generation.
///
/// The call answers the pane held by the tab focus when the app focus sits on
/// another region.
pub(super) fn active_tab_target(
    state: &AppState,
) -> std::result::Result<(TabId, PaneId, u64), Outcome> {
    let tab = state
        .active_tab()
        .ok_or_else(|| Outcome::rejected("the tab is gone"))?;
    let pane_id = state.focused_pane().unwrap_or(tab.focus);
    let pane = tab
        .panes
        .get(&pane_id)
        .ok_or_else(|| Outcome::rejected("the pane is gone"))?;
    Ok((tab.id, pane_id, pane.listing.generation))
}

/// Submit one remote directory read through the IO seam (D-14).
pub(super) fn submit_remote_listing(
    cx: &CmdCtx,
    tab: TabId,
    pane: PaneId,
    session: SshSession,
    generation: u64,
    at: Location,
) {
    let storage = Arc::clone(cx.storage);
    let read_at = at.clone();
    let work = Box::new(move || match storage.read_dir(&read_at) {
        Ok(listing) => {
            let at = listing.at.clone();
            IoReply::Listing {
                tab,
                pane,
                session,
                at,
                listing,
                generation,
            }
        }
        Err(error) => IoReply::Error {
            tab,
            pane,
            session,
            message: error.message,
            generation,
        },
    });
    cx.io.submit(IoJob {
        tab,
        pane,
        session,
        generation,
        work,
    });
}

/// Submit one remote plan build through the IO seam (D-14).
///
/// The call rejects a remote location without an active tab session before
/// any storage call.
pub(super) fn submit_remote_plan(
    cx: &CmdCtx,
    tab: TabId,
    pane: PaneId,
    session: SshSession,
    generation: u64,
    build: impl FnOnce(&dyn Storage) -> std::result::Result<Plan, Outcome> + Send + 'static,
) -> Outcome {
    if session == UNBOUND {
        return Outcome::rejected("the remote location holds no tab session");
    }
    let storage = Arc::clone(cx.storage);
    let work = Box::new(move || match build(&*storage) {
        Ok(plan) => IoReply::Plan {
            tab,
            pane,
            session,
            plan,
            generation,
        },
        Err(Outcome::Rejected(message)) => IoReply::Error {
            tab,
            pane,
            session,
            message,
            generation,
        },
        Err(other) => IoReply::Error {
            tab,
            pane,
            session,
            message: other.to_string(),
            generation,
        },
    });
    cx.io.submit(IoJob {
        tab,
        pane,
        session,
        generation,
        work,
    });
    Outcome::Handled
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

/// Parse one structured conflict answer (R-6, D-3).
pub(super) fn conflict_choice_of(answer: &str) -> Option<ConflictChoice> {
    let lower = answer.trim().to_ascii_lowercase();
    let (choice, apply_all) = match lower.strip_suffix(":all") {
        Some(choice) => (choice.trim(), true),
        None => (lower.as_str(), false),
    };
    let policy = match choice {
        "replace" => ConflictPolicy::Replace,
        "keep both" | "keep-both" => ConflictPolicy::KeepBoth,
        "skip" => ConflictPolicy::Skip,
        _ => return None,
    };
    Some(ConflictChoice { policy, apply_all })
}

/// The conflict policy of one typed answer (R-27, DR-9, A-3).
#[cfg(test)]
pub(super) fn conflict_policy_of(answer: &str) -> Option<ConflictPolicy> {
    conflict_choice_of(answer).map(|choice| choice.policy)
}

/// The structured prompt text of one conflict answer (R-6, D-3).
///
/// The view re-invokes the command with this text as the answer prompt, so
/// the command can find the chosen entry again.
#[cfg(test)]
pub(super) fn conflict_label(prompt: &ConflictPrompt) -> String {
    Outcome::Conflict(prompt.clone()).to_string()
}
/// Read the size and modification time of one conflict path.
///
/// A remote path answers none without a storage call, so the window thread
/// reads no remote metadata.
fn conflict_metadata(storage: &dyn Storage, at: &Location) -> (Option<u64>, Option<SystemTime>) {
    if is_remote_scheme(at) {
        return (None, None);
    }
    match storage.stat(at) {
        Ok(entry) => (Some(entry.size), entry.modified),
        Err(_) => (None, None),
    }
}

/// Build one structured conflict prompt with source and target metadata
/// (R-6, D-3).
pub(super) fn conflict_prompt_of(
    storage: &dyn Storage,
    source: &Location,
    target: &Location,
    remaining: usize,
) -> ConflictPrompt {
    let (source_size, source_mtime) = conflict_metadata(storage, source);
    let (target_size, target_mtime) = conflict_metadata(storage, target);
    ConflictPrompt {
        source: source.clone(),
        target: target.clone(),
        source_size,
        source_mtime,
        target_size,
        target_mtime,
        remaining,
    }
}

/// Resolve one conflict from the answer of the re-invoked command (R-6, D-3).
///
/// A call with no answer gives `Outcome::Conflict`. A call with an answer
/// that names no choice rejects the command.
pub(super) fn conflict_choice(
    cx: &CmdCtx,
    source: &Location,
    target: &Location,
    remaining: usize,
) -> std::result::Result<ConflictChoice, Outcome> {
    let prompt = conflict_prompt_of(cx.storage.as_ref(), source, target, remaining);
    let Some(answer) = cx.answer else {
        return Err(Outcome::Conflict(prompt));
    };
    match conflict_choice_of(&answer.text) {
        Some(choice) => Ok(choice),
        None => Err(Outcome::rejected("the answer names no conflict policy")),
    }
}

/// Build one plan from the item list and the target directory.
///
/// The call asks once for the whole plan when the target holds a name (R-27,
/// DR-9).
pub(super) fn submit_plan(cx: &mut CmdCtx, kind: PlanKind, other_target: bool) -> Outcome {
    let mut sources = item_list(cx.state);
    if sources.is_empty() {
        return Outcome::rejected("the pane holds no entry to act on");
    }
    rebind_items(cx.state, &mut sources);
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
    let target = crate::ssh::rebind(cx.state, &target);
    let call = PasteCall {
        kind,
        sources: &sources,
        target: &target,
        policy: paste_policy(kind),
    };
    if plan_touches_remote(&call) {
        return submit_remote_paste(cx, call);
    }
    let plan = match paste_plan(cx, call) {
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

/// True when a call uses an SSH source or target.
pub(super) fn plan_touches_remote(call: &PasteCall<'_>) -> bool {
    call.sources.iter().any(is_remote_scheme) || is_remote_scheme(call.target)
}

/// The SSH session that one remote call waits on.
///
/// A remote target names the waiting pane session. A local target uses the
/// first remote source session.
fn remote_call_session(call: &PasteCall<'_>) -> Option<SshSession> {
    match &call.target.scheme {
        Scheme::Ssh { session, .. } => Some(*session),
        Scheme::Local | Scheme::Archive { .. } => first_remote_session(call.sources),
    }
}

/// The first conflict candidate of one remote paste (R-6, D-3).
fn remote_conflict(call: &PasteCall<'_>) -> (Location, Location, usize) {
    let source = call
        .sources
        .first()
        .cloned()
        .unwrap_or_else(|| call.target.clone());
    let target = source
        .file_name()
        .map_or_else(|| call.target.clone(), |name| call.target.join(name));
    let remaining = call
        .sources
        .iter()
        .filter(|item| item.file_name().is_some())
        .count()
        .max(1);
    (source, target, remaining)
}

/// Submit one remote paste or other plan call through the IO seam (R-9, D-14).
pub(super) fn submit_remote_paste(cx: &CmdCtx, call: PasteCall<'_>) -> Outcome {
    if !matches!(call.kind, PlanKind::Copy | PlanKind::Move) {
        return Outcome::rejected("the plan kind is not supported on a remote scheme");
    }
    let (tab, pane, generation) = match active_tab_target(cx.state) {
        Ok(target) => target,
        Err(outcome) => return outcome,
    };
    let Some(session) = remote_call_session(&call) else {
        return Outcome::rejected("the remote location holds no tab session");
    };
    let policy = match call.policy {
        ConflictPolicy::Ask => {
            let (source, target, remaining) = remote_conflict(&call);
            match conflict_choice(cx, &source, &target, remaining) {
                Ok(choice) => choice.policy,
                Err(outcome) => return outcome,
            }
        }
        policy => policy,
    };
    let kind = call.kind;
    let sources = call.sources.to_vec();
    let target = call.target.clone();
    submit_remote_plan(cx, tab, pane, session, generation, move |storage| {
        let request = PlanRequest {
            kind,
            sources,
            target,
            policy,
            storage,
        };
        build_plan(&request).map_err(|error| Outcome::rejected(error.to_string()))
    })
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
/// once for the whole plan. The call gives the conflict prompt, and it builds
/// the plan again with the answer.
pub(super) fn paste_plan(
    cx: &mut CmdCtx,
    call: PasteCall<'_>,
) -> std::result::Result<Plan, Outcome> {
    let plan = build_paste_plan(&call, &**cx.storage)?;
    let conflicts: Vec<(Location, Location)> = plan
        .items
        .iter()
        .filter(|item| item.policy == ConflictPolicy::Ask)
        .map(|item| (item.from.clone(), item.to.clone()))
        .collect();
    let Some((first_from, first_to)) = conflicts.first().cloned() else {
        return Ok(plan);
    };
    let choice = conflict_choice(cx, &first_from, &first_to, conflicts.len())?;
    if choice.apply_all {
        let call = PasteCall {
            policy: choice.policy,
            ..call
        };
        return build_paste_plan(&call, &**cx.storage);
    }
    let mut plan = plan;
    apply_conflict_to_first(&mut plan, &first_from, choice.policy, cx.storage.as_ref())?;
    let remaining_count = plan
        .items
        .iter()
        .filter(|item| item.policy == ConflictPolicy::Ask)
        .count();
    let next = plan
        .items
        .iter()
        .find(|item| item.policy == ConflictPolicy::Ask)
        .map(|item| (item.from.clone(), item.to.clone()));
    if let Some((source, target)) = next {
        return Err(Outcome::Conflict(conflict_prompt_of(
            cx.storage.as_ref(),
            &source,
            &target,
            remaining_count,
        )));
    }
    Ok(plan)
}

/// Apply one conflict choice to the first unresolved plan item (R-6).
fn apply_conflict_to_first(
    plan: &mut Plan,
    first_from: &Location,
    policy: ConflictPolicy,
    storage: &dyn Storage,
) -> std::result::Result<(), Outcome> {
    let index = plan
        .items
        .iter()
        .position(|item| item.from == *first_from && item.policy == ConflictPolicy::Ask)
        .ok_or_else(|| Outcome::rejected("the conflict entry is gone"))?;
    match policy {
        ConflictPolicy::Replace => plan.items[index].policy = ConflictPolicy::Replace,
        ConflictPolicy::Skip => {
            plan.items.remove(index);
        }
        ConflictPolicy::KeepBoth => {
            let item = &mut plan.items[index];
            let parent = item
                .to
                .parent()
                .ok_or_else(|| Outcome::rejected("the conflict target has no parent folder"))?;
            let name = item
                .to
                .file_name()
                .ok_or_else(|| Outcome::rejected("the conflict target has no name"))?;
            let taken = |candidate: &std::ffi::OsStr| storage.stat(&parent.join(candidate)).is_ok();
            item.to = parent.join(crate::plan::keep_both_name(name, &taken));
            item.policy = ConflictPolicy::Replace;
        }
        ConflictPolicy::Ask => {
            return Err(Outcome::rejected("the answer names no conflict policy"));
        }
    }
    Ok(())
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
