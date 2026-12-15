//! The bounded directory walk below one location.

use bower_shared::{Location, Result};

/// The limits of one walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WalkOptions {
    /// The largest directory depth to enter.
    pub max_depth: usize,
    /// The largest row count to return.
    pub max_rows: usize,
}

impl Default for WalkOptions {
    fn default() -> Self {
        Self {
            max_depth: 8,
            max_rows: 100_000,
        }
    }
}

/// List the entries below one directory.
///
/// A symlink is not followed, so a loop cannot start. A directory that the
/// user cannot read drops from the result.
pub fn walk(root: &Location, options: WalkOptions) -> Result<Vec<Location>> {
    let mut rows = Vec::new();
    let walker = walkdir::WalkDir::new(&root.path)
        .min_depth(1)
        .max_depth(options.max_depth)
        .follow_links(false)
        .into_iter()
        .filter_map(|entry| entry.ok());
    for entry in walker {
        if rows.len() == options.max_rows {
            break;
        }
        let path = entry.path();
        rows.push(Location::new_local(path));
    }
    Ok(rows)
}
