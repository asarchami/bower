#![cfg(feature = "stress")]
// The memory gate reads /proc, so this test needs the file system. The ban
// covers the crate source and not this test (design section 2).
#![allow(clippy::disallowed_methods)]

//! The performance gates of design section 15 (N-1, N-2, N-4, N-6, N-18).
//!
//! Every gate prints its measure and the compositor scale. The tests run in
//! the debug profile, so each number is above a release build. The bounds
//! come from the requirements and the test does not loosen them.

use std::hint::black_box;
use std::ops::Range;
use std::sync::Arc;
use std::time::Instant;

use bower_config::{LineMode, Theme};
use bower_core::{AppState, Pane, Tab};
use bower_fs::testing::fixture_dir;
use bower_fs::{
    BoxReader, ElevatedRouter, Local, Mount, Progress, Router, Storage, WatchSink, WatcherHandle,
};
use bower_shared::{CancelToken, Entry, Listing, Location, PaneId, TabId};
use bower_ui::pane::{self, ROW_HEIGHT, RowSource};
use bower_ui::root;
use bower_ui::shell::STATUS_HEIGHT;
use bower_ui::status::StatusView;

/// The row count of the large directory (N-2, N-6).
const COUNT: usize = 100_000;

/// The frames of one timed loop.
const FRAMES: usize = 1_000;

/// The runs of the cold start gate.
const COLD_START_RUNS: usize = 5;

/// The cold start bound of N-1, in milliseconds.
const COLD_START_BUDGET_MS: f64 = 300.0;

/// The frame bound of N-2 and N-4, in milliseconds.
///
/// 1000 ms divided by 120 frames per second is 8.3 ms. The gate uses 8 ms.
const FRAME_BUDGET_MS: f64 = 8.0;

/// The memory bound of N-6, in megabytes.
const MEMORY_BUDGET_MB: u64 = 500;

/// The viewport height of one pane, in logical pixels.
const VIEWPORT_HEIGHT: f32 = 880.0;

/// The entry count of the root-mode listing gate (N-18).
const ROOT_COUNT: usize = 10_000;

/// The root-mode listing bound of N-18, in milliseconds.
const ROOT_BUDGET_MS: f64 = 2_000.0;

/// The fixture listing of one large directory.
fn listing() -> Listing {
    let at = Location::new_local("/fixture");
    Listing {
        at,
        entries: Arc::from(fixture_dir(COUNT).expect("the in-memory fixture")),
        generation: 1,
        readable: true,
        truncated: false,
    }
}

/// One boot state with one tab and one pane.
fn state_from(listing: &Listing) -> AppState {
    let pane = Pane::new(PaneId(1), listing.clone());
    AppState::new(Tab::new(TabId(1), pane))
}

/// The fake elevated storage of the root-mode listing gate (N-18).
///
/// `read_dir` builds 10 000 entries, and every other call goes to `Local`.
struct FakeElevated {
    inner: Local,
    count: usize,
}

impl FakeElevated {
    fn new(count: usize) -> Self {
        Self {
            inner: Local::new(),
            count,
        }
    }
}

impl Storage for FakeElevated {
    fn read_dir(&self, at: &Location) -> bower_fs::Result<Listing> {
        Ok(Listing {
            at: at.clone(),
            entries: Arc::from(fixture_dir(self.count).expect("the in-memory fixture")),
            generation: 1,
            readable: true,
            truncated: false,
        })
    }

    fn stat(&self, at: &Location) -> bower_fs::Result<Entry> {
        self.inner.stat(at)
    }

    fn read_prefix(&self, at: &Location, max: u64) -> bower_fs::Result<Vec<u8>> {
        self.inner.read_prefix(at, max)
    }

    fn read(&self, at: &Location, range: Range<u64>) -> bower_fs::Result<BoxReader> {
        self.inner.read(at, range)
    }

    fn write(&self, at: &Location, data: &[u8]) -> bower_fs::Result<()> {
        self.inner.write(at, data)
    }

    fn create_dir(&self, at: &Location) -> bower_fs::Result<()> {
        self.inner.create_dir(at)
    }

    fn create_file(&self, at: &Location) -> bower_fs::Result<()> {
        self.inner.create_file(at)
    }

    fn remove(&self, at: &Location) -> bower_fs::Result<()> {
        self.inner.remove(at)
    }

    fn trash(&self, at: &Location) -> bower_fs::Result<()> {
        self.inner.trash(at)
    }

    fn rename(&self, from: &Location, to: &Location) -> bower_fs::Result<()> {
        self.inner.rename(from, to)
    }

    fn copy(
        &self,
        from: &Location,
        to: &Location,
        watch: Progress,
        cancel: &CancelToken,
    ) -> bower_fs::Result<()> {
        self.inner.copy(from, to, watch, cancel)
    }

    fn symlink(&self, target: &Location, at: &Location) -> bower_fs::Result<()> {
        self.inner.symlink(target, at)
    }

    fn hard_link(&self, from: &Location, to: &Location) -> bower_fs::Result<()> {
        self.inner.hard_link(from, to)
    }

    fn free_space(&self, at: &Location) -> bower_fs::Result<Option<u64>> {
        self.inner.free_space(at)
    }

    fn mounts(&self) -> bower_fs::Result<Vec<Mount>> {
        self.inner.mounts()
    }

    fn watch(&self, at: &Location, sink: WatchSink) -> bower_fs::Result<WatcherHandle> {
        self.inner.watch(at, sink)
    }
}

/// The work of one scroll frame: the visible range and the row labels.
fn draw_frame(rows: &RowSource, scroll: f32) -> usize {
    let range = pane::visible_rows(scroll, VIEWPORT_HEIGHT, ROW_HEIGHT, rows.count());
    let mut written = 0;
    for index in range {
        written += black_box(rows.label(index)).len();
    }
    black_box(written)
}

/// The work of one status bar build and draw: the fields and the bar element.
fn draw_status(state: &AppState, theme: &Theme) -> usize {
    let view = StatusView::new(state.status());
    let line = view.text();
    black_box(view.element(theme, STATUS_HEIGHT));
    line.len()
}

/// The work of one cursor step and the frame that follows the step.
fn cursor_frame(pane: &mut Pane, rows: &RowSource) -> usize {
    let next = pane.cursor + 1;
    pane.cursor = if next < rows.count() { next } else { 0 };
    let scroll = pane.cursor as f32 * ROW_HEIGHT;
    draw_frame(rows, scroll)
}

/// One cold start: the boot state and the rows of the first frame.
fn cold_start(listing: &Listing) -> f64 {
    let started = Instant::now();
    let state = state_from(listing);
    let rows = root::boot_rows(&state);
    black_box(rows.len());
    started.elapsed().as_secs_f64() * 1_000.0
}

/// The compositor scale of the session, or `unset`.
fn compositor_scale() -> String {
    for key in ["WINIT_X11_SCALE_FACTOR", "GDK_SCALE"] {
        if let Ok(value) = std::env::var(key) {
            return format!("{key}={value}");
        }
    }
    "unset".to_string()
}

/// The resident memory of this process, in megabytes.
fn rss_mb() -> Result<f64, String> {
    let text = std::fs::read_to_string("/proc/self/status")
        .map_err(|error| format!("/proc/self/status: {error}"))?;
    let line = text
        .lines()
        .find(|line| line.starts_with("VmRSS:"))
        .ok_or("VmRSS is absent")?;
    let kb: u64 = line
        .split_whitespace()
        .nth(1)
        .ok_or("VmRSS holds no number")?
        .parse()
        .map_err(|error| format!("VmRSS: {error}"))?;
    Ok(kb as f64 / 1024.0)
}

/// N-1: the first frame of one tab over 100 000 rows.
#[test]
fn cold_start_under_300_ms() {
    let listing = listing();
    let scale = compositor_scale();
    // One warm-up run, so the first call does not count.
    black_box(cold_start(&listing));
    let mut total = 0.0;
    let mut worst: f64 = 0.0;
    for _ in 0..COLD_START_RUNS {
        let ms = cold_start(&listing);
        total += ms;
        worst = worst.max(ms);
    }
    let mean = total / COLD_START_RUNS as f64;
    println!(
        "N-1 cold start: {mean:.3} ms mean, {worst:.3} ms worst, budget \
         {COLD_START_BUDGET_MS:.0} ms, compositor scale {scale}"
    );
    assert!(
        mean < COLD_START_BUDGET_MS,
        "cold start {mean:.3} ms is above {COLD_START_BUDGET_MS:.0} ms"
    );
}

/// R-135: a status bar build and draw over 100 000 entries stays inside one
/// frame.
#[test]
fn status_bar_under_the_frame_budget_for_100_000_entries() {
    let listing = listing();
    let state = state_from(&listing);
    let theme = Theme::default();
    let scale = compositor_scale();
    // One warm-up frame, so the first call does not count.
    black_box(draw_status(&state, &theme));
    let started = Instant::now();
    let mut written = 0;
    for _ in 0..FRAMES {
        written += draw_status(&state, &theme);
    }
    black_box(written);
    let per_frame = started.elapsed().as_secs_f64() * 1_000.0 / FRAMES as f64;
    println!(
        "status bar on {COUNT} entries: {per_frame:.4} ms per frame over {FRAMES} \
         frames, budget {FRAME_BUDGET_MS:.1} ms, compositor scale {scale}"
    );
    assert!(
        per_frame < FRAME_BUDGET_MS,
        "status bar frame {per_frame:.4} ms is above {FRAME_BUDGET_MS:.1} ms"
    );
}

/// N-18: a root-mode listing of 10 000 entries through the elevated router
/// with a fake storage.
#[test]
fn root_mode_listing_of_10_000_entries_under_2_s() {
    let at = Location::new_local("/root-only");
    let base: Arc<dyn Storage> = Arc::new(Router::new());
    let elevated: Arc<dyn Storage> = Arc::new(FakeElevated::new(ROOT_COUNT));
    let router = ElevatedRouter::new(base, elevated);
    let started = Instant::now();
    let listing = router.read_dir(&at).expect("the root-mode listing");
    let pane = Pane::new(PaneId(1), listing);
    let rows = RowSource::new(&pane, LineMode::Name, Vec::new());
    black_box(rows.count());
    let elapsed = started.elapsed().as_secs_f64() * 1_000.0;
    assert_eq!(rows.count(), ROOT_COUNT);
    println!(
        "N-18 root-mode listing: {elapsed:.3} ms for {ROOT_COUNT} entries, budget \
         {ROOT_BUDGET_MS:.0} ms"
    );
    assert!(
        elapsed < ROOT_BUDGET_MS,
        "root-mode listing took {elapsed:.3} ms, and N-18 allows {ROOT_BUDGET_MS:.0} ms"
    );
}

/// N-2: 120 frames per second over 100 000 rows.
#[test]
fn a_scroll_frame_under_8_ms() {
    let listing = listing();
    let pane = Pane::new(PaneId(1), listing);
    let rows = RowSource::new(&pane, LineMode::Name, Vec::new());
    let scale = compositor_scale();
    // One warm-up frame, so the first call does not count.
    black_box(draw_frame(&rows, 0.0));
    let started = Instant::now();
    let mut written = 0;
    for frame in 0..FRAMES {
        written += draw_frame(&rows, frame as f32 * ROW_HEIGHT);
    }
    black_box(written);
    let per_frame = started.elapsed().as_secs_f64() * 1_000.0 / FRAMES as f64;
    println!(
        "N-2 scroll on {COUNT} entries: {per_frame:.4} ms per frame over {FRAMES} \
         frames, budget {FRAME_BUDGET_MS:.1} ms, compositor scale {scale}"
    );
    assert!(
        per_frame < FRAME_BUDGET_MS,
        "scroll frame {per_frame:.4} ms is above {FRAME_BUDGET_MS:.1} ms"
    );
}

/// N-4: one cursor step inside one frame.
#[test]
fn a_cursor_move_inside_one_frame() {
    let listing = listing();
    let mut pane = Pane::new(PaneId(1), listing);
    let rows = RowSource::new(&pane, LineMode::Name, Vec::new());
    let scale = compositor_scale();
    // One warm-up move, so the first call does not count.
    black_box(cursor_frame(&mut pane, &rows));
    let started = Instant::now();
    let mut written = 0;
    for _ in 0..FRAMES {
        written += cursor_frame(&mut pane, &rows);
    }
    black_box(written);
    let per_move = started.elapsed().as_secs_f64() * 1_000.0 / FRAMES as f64;
    println!(
        "N-4 cursor move on {COUNT} entries: {per_move:.4} ms per move over \
         {FRAMES} moves, budget {FRAME_BUDGET_MS:.1} ms, compositor scale {scale}"
    );
    assert!(
        per_move < FRAME_BUDGET_MS,
        "cursor move {per_move:.4} ms is above {FRAME_BUDGET_MS:.1} ms"
    );
}

/// N-6: the resident memory with one 100 000 entry directory.
#[test]
fn memory_under_500_mb() {
    let listing = listing();
    let state = state_from(&listing);
    let rows = root::boot_rows(&state);
    black_box(rows.len());
    let scale = compositor_scale();
    match rss_mb() {
        Ok(mb) => {
            println!(
                "N-6 memory: {mb:.1} MB resident, budget {MEMORY_BUDGET_MB} MB, \
                 compositor scale {scale}"
            );
            assert!(
                mb < MEMORY_BUDGET_MB as f64,
                "memory {mb:.1} MB is above {MEMORY_BUDGET_MB} MB"
            );
        }
        Err(reason) => {
            println!("N-6 memory: skipped, {reason}, compositor scale {scale}");
        }
    }
}
