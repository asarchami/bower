use std::time::Instant;

use bower_core::search_entries;
use bower_shared::Entry;

const ENTRY_COUNT: usize = 100_000;
const LIMIT_MS: f64 = 16.0;

fn entries() -> Vec<Entry> {
    (0..ENTRY_COUNT)
        .map(|index| Entry::file(format!("entry-{index:06}.txt")))
        .collect()
}

#[test]
fn current_directory_filter_of_100k_entries_meets_the_16ms_gate() {
    let entries = entries();
    let started = Instant::now();
    let rows = search_entries(&entries, "entry-000042");
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    println!("100,000 entries in {elapsed_ms:.3} ms");

    assert_eq!(rows, vec![42]);
    if !cfg!(debug_assertions) {
        assert!(
            elapsed_ms < LIMIT_MS,
            "filter took {elapsed_ms:.3} ms, over the {LIMIT_MS} ms gate"
        );
    }
}

#[test]
fn wildcard_filter_of_100k_entries_stays_under_the_16ms_gate() {
    let entries = entries();
    let started = Instant::now();
    let rows = search_entries(&entries, "ENTRY-00004%.TXT");
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    println!("wildcard over 100,000 entries in {elapsed_ms:.3} ms");

    assert_eq!(rows.len(), 10);
    assert_eq!(rows[0], 40);
    if !cfg!(debug_assertions) {
        assert!(
            elapsed_ms < LIMIT_MS,
            "wildcard filter took {elapsed_ms:.3} ms, over the {LIMIT_MS} ms gate"
        );
    }
}
