//! One directory read with its entries and generation.

use std::sync::Arc;

use crate::{Entry, Location};

/// One directory read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    /// The directory that the read names.
    pub at: Location,
    /// The entries in the read order.
    pub entries: Arc<[Entry]>,
    /// Bumped on every fresh read, so a stale result drops (design section 4).
    pub generation: u64,
    /// False when the backend cannot read the directory.
    pub readable: bool,
    /// True when the backend hit its entry cap.
    pub truncated: bool,
}

impl Listing {
    /// An empty but readable listing.
    pub fn empty(at: Location, generation: u64) -> Self {
        Self {
            at,
            entries: Arc::from(Vec::new()),
            generation,
            readable: true,
            truncated: false,
        }
    }

    /// A listing for a directory that the backend cannot read.
    pub fn unreadable(at: Location, generation: u64) -> Self {
        Self {
            at,
            entries: Arc::from(Vec::new()),
            generation,
            readable: false,
            truncated: false,
        }
    }

    /// The number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when the read holds no entry.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// One entry at `index`.
    pub fn get(&self, index: usize) -> Option<&Entry> {
        self.entries.get(index)
    }

    /// Keep the cursor inside the row count after a fresh read.
    pub fn clamp_cursor(&self, cursor: usize) -> usize {
        cursor.min(self.entries.len().saturating_sub(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_listing_clamps_to_zero() {
        let listing = Listing::empty(Location::new_local("/tmp"), 1);
        assert_eq!(listing.clamp_cursor(7), 0);
        assert!(listing.readable);
        assert!(listing.is_empty());
    }

    #[test]
    fn the_cursor_stays_inside_the_rows() {
        let at = Location::new_local("/tmp");
        let listing = Listing {
            at,
            entries: Arc::from(vec![Entry::file("a"), Entry::file("b")]),
            generation: 2,
            readable: true,
            truncated: false,
        };
        assert_eq!(listing.clamp_cursor(9), 1);
        assert_eq!(listing.len(), 2);
    }
}
