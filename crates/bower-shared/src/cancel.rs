//! The cancel token that tasks and preview requests share.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The cancel flag of one task or one preview request.
///
/// A clone points at the same flag. The task engine reads the flag between
/// items and inside a copy chunk (design section 4). The type lives in
/// `bower-shared`, because `bower-fs`, `bower-core`, and `bower-preview` all
/// read it (D-37).
#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    /// A token that no one cancels.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the flag. Every clone sees the cancel.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// True after one `cancel` call.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancel_reaches_every_clone() {
        let token = CancelToken::new();
        let other = token.clone();
        assert!(!token.is_cancelled());
        other.cancel();
        assert!(token.is_cancelled());
    }
}
