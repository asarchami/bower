//! The safe `$EDITOR` bulk rename planner and launch spec (R-7, A-3, A-7, AG-1).
//!
//! The plan builder reads no file system. The caller gives the `exists` seam
//! so a test needs no disk.

use std::collections::HashSet;
use std::path::Path;

use bower_shared::{BowerError, ErrorKind, Location, Result};

use crate::plan::{ConflictPolicy, Plan, PlanItem, PlanKind};
use crate::process::{ProcessSpec, SpawnMode};

/// The terminal fallback order of the editor wrapper (R-8, A-7).
const EDITOR_TERMINALS: &[&str] = &["ghostty", "kitty", "alacritty", "wezterm", "foot"];

/// Build the rename plan for the names that `$EDITOR` returned (R-7, A-3).
///
/// The call requires one edited name per source, rejects empty names, names
/// with a slash, duplicate targets, and targets that collide with an existing
/// entry. A cycle or a chain uses dependency order and a temporary name in
/// the source directory. The answer is one `Move` plan.
pub fn plan_editor_rename(
    sources: &[Location],
    edited_names: &[String],
    exists: impl Fn(&Location) -> bool,
) -> Result<Plan> {
    if sources.len() != edited_names.len() {
        return Err(BowerError::new(
            ErrorKind::Parse,
            "the editor name count does not match the source count",
        ));
    }
    let mut targets = Vec::with_capacity(sources.len());
    for (index, name) in edited_names.iter().enumerate() {
        validate_name(name)?;
        targets.push(target_for(&sources[index], name)?);
    }
    let mut seen_sources = HashSet::new();
    for source in sources {
        if !seen_sources.insert(source.clone()) {
            return Err(BowerError::new(
                ErrorKind::Conflict,
                "the rename source is a duplicate",
            ));
        }
    }
    let mut seen_targets = HashSet::new();
    for target in &targets {
        if !seen_targets.insert(target.clone()) {
            return Err(BowerError::new(
                ErrorKind::Conflict,
                "the editor target is a duplicate",
            ));
        }
    }
    let mut changed: Vec<(Location, Location)> = Vec::new();
    for (source, target) in sources.iter().zip(targets.iter()) {
        if source != target {
            changed.push((source.clone(), target.clone()));
        }
    }
    let moving: HashSet<Location> = changed.iter().map(|(from, _)| from.clone()).collect();
    for (_, target) in &changed {
        if exists(target) && !moving.contains(target) {
            return Err(BowerError::new(
                ErrorKind::Conflict,
                "the rename target is a collision: an existing entry stays",
            ));
        }
    }
    let mut occupied: HashSet<Location> = moving.iter().cloned().collect();
    let mut used: HashSet<Location> = sources.iter().chain(targets.iter()).cloned().collect();
    let mut pending = changed;
    let mut items = Vec::new();
    while !pending.is_empty() {
        if let Some(index) = pending
            .iter()
            .position(|(_, target)| !occupied.contains(target))
        {
            let (from, to) = pending.remove(index);
            occupied.remove(&from);
            occupied.insert(to.clone());
            used.insert(to.clone());
            items.push(plan_item(from, to));
            continue;
        }
        let (from, _) = pending[0].clone();
        let parent = from.parent().ok_or_else(|| {
            BowerError::new(
                ErrorKind::Parse,
                "the rename source holds no parent directory",
            )
        })?;
        let temp = temp_location(&parent, &mut used, &exists)?;
        occupied.remove(&from);
        occupied.insert(temp.clone());
        used.insert(temp.clone());
        items.push(plan_item(from, temp.clone()));
        pending[0].0 = temp;
    }
    Ok(Plan {
        kind: PlanKind::Move,
        items,
        total_bytes: None,
    })
}

/// Reject a name that cannot be one file name inside the source directory.
fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() {
        return Err(BowerError::new(
            ErrorKind::Parse,
            "the editor name is empty",
        ));
    }
    if name == "." || name == ".." {
        return Err(BowerError::new(
            ErrorKind::Parse,
            "the editor name is not a file name",
        ));
    }
    if name.contains('/') {
        return Err(BowerError::new(
            ErrorKind::Parse,
            "the editor name holds a slash",
        ));
    }
    if name.contains('\0') || name.contains('\n') || name.contains('\r') {
        return Err(BowerError::new(
            ErrorKind::Parse,
            "the editor name holds a control byte",
        ));
    }
    Ok(())
}

/// The target location of one edited name beside its source.
fn target_for(source: &Location, name: &str) -> Result<Location> {
    let parent = source.parent().ok_or_else(|| {
        BowerError::new(
            ErrorKind::Parse,
            "the rename source holds no parent directory",
        )
    })?;
    Ok(parent.join(name))
}

/// One plan item that moves `from` to `to`.
fn plan_item(from: Location, to: Location) -> PlanItem {
    PlanItem {
        from,
        to,
        policy: ConflictPolicy::Replace,
    }
}

/// A free temporary name in `parent`.
fn temp_location(
    parent: &Location,
    used: &mut HashSet<Location>,
    exists: &impl Fn(&Location) -> bool,
) -> Result<Location> {
    const ATTEMPTS: u64 = 1000;
    for number in 1..=ATTEMPTS {
        let name = if number == 1 {
            ".bower-tmp".to_string()
        } else {
            format!(".bower-tmp-{number}")
        };
        let candidate = parent.join(name);
        if !used.contains(&candidate) && !exists(&candidate) {
            return Ok(candidate);
        }
    }
    Err(BowerError::new(
        ErrorKind::Conflict,
        "no free temporary rename name is available",
    ))
}

/// Build the launch spec for the user `$EDITOR` (R-7, A-7).
///
/// A known GUI editor starts directly with its wait flag. Another program is
/// a terminal editor, so the call wraps it in the configured terminal from
/// `resolve_terminal`. The empty editor gives an error.
pub fn editor_launch_spec(
    editor: &str,
    terminal_template: &str,
    manifest_path: &Path,
    on_path: impl Fn(&str) -> bool,
) -> Result<ProcessSpec> {
    let tokens = split_command(editor);
    let Some((program, editor_args)) = tokens.split_first() else {
        return Err(BowerError::new(
            ErrorKind::NotFound,
            "the editor is empty; set $EDITOR or $VISUAL",
        ));
    };
    let cwd = manifest_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .to_path_buf();
    let manifest = manifest_path.to_string_lossy().into_owned();
    if let Some(wait_flag) = gui_wait_flag(program) {
        let mut args = editor_args.to_vec();
        if !wait_flag.is_empty() && !args.iter().any(|arg| arg == wait_flag) {
            args.push(wait_flag.to_string());
        }
        args.push(manifest);
        return Ok(ProcessSpec {
            program: program.clone(),
            args,
            cwd,
            mode: SpawnMode::Detached,
            temp_path: None,
        });
    }
    let terminal = resolve_editor_terminal(
        terminal_template,
        std::env::var("TERMINAL").ok().as_deref(),
        on_path,
    )
    .ok_or_else(|| {
        BowerError::new(
            ErrorKind::NotFound,
            "no terminal found; set [terminal].command or $TERMINAL",
        )
    })?;
    let mut words: Vec<String> = split_command(&terminal)
        .into_iter()
        .map(|token| shell_quote_if_needed(&token))
        .collect();
    words.push("-e".to_string());
    words.extend(tokens.iter().map(|token| shell_quote_if_needed(token)));
    words.push(shell_quote_if_needed(&manifest));
    Ok(ProcessSpec {
        program: "sh".to_string(),
        args: vec!["-c".to_string(), words.join(" ")],
        cwd,
        mode: SpawnMode::Detached,
        temp_path: None,
    })
}

/// The wait flag of one known GUI editor, or `None` for a terminal editor.
fn gui_wait_flag(program: &str) -> Option<&'static str> {
    let name = Path::new(program)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(program);
    match name {
        "code" | "zed" | "subl" | "gedit" | "gnome-text-editor" | "neovide" => Some("--wait"),
        "emacsclient" => Some(""),
        "kate" => Some("--block"),
        "gvim" => Some("-f"),
        _ => None,
    }
}

/// Split one editor or terminal command into whitespace-separated tokens.
fn split_command(command: &str) -> Vec<String> {
    command.split_whitespace().map(str::to_string).collect()
}

/// Quote one shell word with single quotes when it holds a special byte.
fn shell_quote_if_needed(word: &str) -> String {
    if !word.is_empty()
        && word.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'_' | b'-' | b'.' | b'/' | b':' | b'@' | b'+' | b',' | b'='
                )
        })
    {
        return word.to_string();
    }
    let escaped = word.replace('\'', "'\\''");
    format!("'{escaped}'")
}

/// Resolve the terminal command for a terminal editor (R-8, A-7).
fn resolve_editor_terminal(
    template: &str,
    terminal_env: Option<&str>,
    on_path: impl Fn(&str) -> bool,
) -> Option<String> {
    let template = template.trim();
    if !template.is_empty() && !template.eq_ignore_ascii_case("auto") {
        return Some(template.to_string());
    }
    if let Some(terminal) = terminal_env
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Some(terminal.to_string());
    }
    EDITOR_TERMINALS
        .iter()
        .copied()
        .find(|name| on_path(name))
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(dir: &str, name: &str) -> Location {
        Location::new_local(dir).join(name)
    }

    fn names(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn a_name_count_mismatch_is_rejected() {
        let sources = [at("/tmp/dir", "a")];
        let error = plan_editor_rename(&sources, &names(&["a", "b"]), |_| false)
            .expect_err("the count differs");
        assert_eq!(error.kind, ErrorKind::Parse);
        assert!(error.message.contains("count"));
    }

    #[test]
    fn an_empty_or_slash_name_is_rejected() {
        let sources = [at("/tmp/dir", "a")];
        for name in ["", "sub/a", ".", ".."] {
            let error = plan_editor_rename(&sources, &names(&[name]), |_| false)
                .expect_err("the name is invalid");
            assert_eq!(error.kind, ErrorKind::Parse, "{name:?}");
        }
    }

    #[test]
    fn a_duplicate_target_is_rejected() {
        let sources = [at("/tmp/dir", "a"), at("/tmp/dir", "b")];
        let error = plan_editor_rename(&sources, &names(&["c", "c"]), |_| false)
            .expect_err("the targets agree");
        assert_eq!(error.kind, ErrorKind::Conflict);
        assert!(error.message.contains("duplicate"));
    }

    #[test]
    fn a_target_that_exists_and_stays_is_a_collision() {
        let sources = [at("/tmp/dir", "a")];
        let target = at("/tmp/dir", "c");
        let error = plan_editor_rename(&sources, &names(&["c"]), |candidate| *candidate == target)
            .expect_err("the target stays");
        assert_eq!(error.kind, ErrorKind::Conflict);
        assert!(error.message.contains("collision"));
    }

    #[test]
    fn a_simple_rename_is_one_move_item() {
        let sources = [at("/tmp/dir", "a")];
        let plan =
            plan_editor_rename(&sources, &names(&["b"]), |_| false).expect("one rename plan");
        assert_eq!(plan.kind, PlanKind::Move);
        assert_eq!(plan.len(), 1);
        assert_eq!(plan.items[0].from, at("/tmp/dir", "a"));
        assert_eq!(plan.items[0].to, at("/tmp/dir", "b"));
    }

    #[test]
    fn an_unchanged_name_adds_no_move() {
        let sources = [at("/tmp/dir", "a"), at("/tmp/dir", "b")];
        let plan =
            plan_editor_rename(&sources, &names(&["a", "b"]), |_| false).expect("an empty plan");
        assert!(plan.is_empty());
    }

    #[test]
    fn a_swap_uses_a_two_phase_temp_rename() {
        let sources = [at("/tmp/dir", "a"), at("/tmp/dir", "b")];
        let existing = [at("/tmp/dir", "a"), at("/tmp/dir", "b")];
        let plan = plan_editor_rename(&sources, &names(&["b", "a"]), |candidate| {
            existing.contains(candidate)
        })
        .expect("the swap plan");
        assert_eq!(plan.kind, PlanKind::Move);
        assert_eq!(plan.len(), 3);
        assert_eq!(plan.items[0].from, at("/tmp/dir", "a"));
        assert_eq!(plan.items[0].to, at("/tmp/dir", ".bower-tmp"));
        assert_eq!(plan.items[1].from, at("/tmp/dir", "b"));
        assert_eq!(plan.items[1].to, at("/tmp/dir", "a"));
        assert_eq!(plan.items[2].from, at("/tmp/dir", ".bower-tmp"));
        assert_eq!(plan.items[2].to, at("/tmp/dir", "b"));
    }

    #[test]
    fn a_chain_moves_the_free_target_first() {
        let sources = [at("/tmp/dir", "a"), at("/tmp/dir", "b")];
        let existing = [at("/tmp/dir", "a"), at("/tmp/dir", "b")];
        let plan = plan_editor_rename(&sources, &names(&["b", "c"]), |candidate| {
            existing.contains(candidate)
        })
        .expect("the chain plan");
        assert_eq!(plan.len(), 2);
        assert_eq!(plan.items[0].from, at("/tmp/dir", "b"));
        assert_eq!(plan.items[0].to, at("/tmp/dir", "c"));
        assert_eq!(plan.items[1].from, at("/tmp/dir", "a"));
        assert_eq!(plan.items[1].to, at("/tmp/dir", "b"));
    }

    #[test]
    fn a_gui_editor_starts_directly_with_a_wait_flag() {
        let manifest = Path::new("/tmp/bower/manifest.txt");
        let spec = editor_launch_spec("code", "", manifest, |_| false).expect("the GUI spec");
        assert_eq!(spec.program, "code");
        assert_eq!(
            spec.args,
            vec![
                "--wait".to_string(),
                manifest.to_string_lossy().into_owned()
            ]
        );
        assert_eq!(spec.cwd, Path::new("/tmp/bower"));
        assert_eq!(spec.mode, SpawnMode::Detached);
    }

    #[test]
    fn every_known_gui_editor_starts_directly() {
        let manifest = Path::new("/tmp/manifest.txt");
        for editor in [
            "code",
            "zed",
            "subl",
            "kate",
            "gedit",
            "gnome-text-editor",
            "gvim",
            "neovide",
            "emacsclient",
        ] {
            let spec = editor_launch_spec(editor, "", manifest, |_| false)
                .unwrap_or_else(|error| panic!("{editor}: {error}"));
            assert_eq!(spec.program, editor);
            assert_eq!(
                spec.args.last().map(String::as_str),
                Some("/tmp/manifest.txt")
            );
        }
    }

    #[test]
    fn emacsclient_starts_without_a_wait_flag() {
        let manifest = Path::new("/tmp/manifest.txt");
        let spec = editor_launch_spec("emacsclient", "", manifest, |_| false)
            .expect("the emacsclient spec");
        assert_eq!(spec.program, "emacsclient");
        assert_eq!(spec.args, vec!["/tmp/manifest.txt".to_string()]);
    }

    #[test]
    fn a_terminal_editor_is_wrapped_in_the_terminal() {
        let manifest = Path::new("/tmp/manifest.txt");
        let spec = editor_launch_spec("nvim", "kitty --single-instance", manifest, |_| false)
            .expect("the terminal spec");
        assert_eq!(spec.program, "sh");
        assert_eq!(spec.args[0], "-c");
        assert_eq!(
            spec.args[1],
            "kitty --single-instance -e nvim /tmp/manifest.txt"
        );
        assert_eq!(spec.cwd, Path::new("/tmp"));
    }

    #[test]
    fn a_terminal_editor_uses_the_first_terminal_on_path() {
        let manifest = Path::new("/tmp/manifest.txt");
        let spec = editor_launch_spec("vim", "", manifest, |name| name == "foot")
            .expect("the default terminal spec");
        assert!(spec.args[1].contains("foot -e vim"), "{}", spec.args[1]);
    }

    #[test]
    fn a_terminal_editor_without_a_terminal_gives_an_error() {
        let manifest = Path::new("/tmp/manifest.txt");
        let error =
            editor_launch_spec("nano", "", manifest, |_| false).expect_err("no terminal exists");
        assert_eq!(error.kind, ErrorKind::NotFound);
    }

    #[test]
    fn an_empty_editor_gives_an_error() {
        let manifest = Path::new("/tmp/manifest.txt");
        let error = editor_launch_spec("  ", "", manifest, |_| true).expect_err("no editor exists");
        assert_eq!(error.kind, ErrorKind::NotFound);
    }
}
