//! The provider registry and the request key (design section 8).
//!
//! The registry orders the providers by priority, and the first match wins. The
//! queue holds one pending key, so the caller drops the result of an older
//! request (R-24).

use bower_shared::{Entry, Location};

use crate::icon::fallback_body;
use crate::types::{CancelToken, PreviewBody, PreviewKey, PreviewProvider, PreviewRequest};

/// The providers in priority order (design section 8).
///
/// A lower priority number wins. Two providers with the same priority keep the
/// order that the caller gives.
pub struct PreviewRegistry {
    providers: Vec<Box<dyn PreviewProvider>>,
}

impl PreviewRegistry {
    /// Build a registry and sort the providers by priority.
    ///
    /// The sort is stable, so the add order stays for a tie.
    pub fn new(mut providers: Vec<Box<dyn PreviewProvider>>) -> Self {
        providers.sort_by_key(|provider| provider.priority());
        Self { providers }
    }

    /// The providers in priority order.
    pub fn providers(&self) -> &[Box<dyn PreviewProvider>] {
        &self.providers
    }

    /// True when the registry holds no provider.
    pub fn is_empty(&self) -> bool {
        self.providers.is_empty()
    }

    /// The count of the providers.
    pub fn len(&self) -> usize {
        self.providers.len()
    }

    /// The first provider that matches the entry at the place.
    pub fn provider_for(&self, entry: &Entry, at: &Location) -> Option<&dyn PreviewProvider> {
        self.providers
            .iter()
            .map(|provider| provider.as_ref())
            .find(|provider| provider.matches(entry, at))
    }

    /// The body of one request (R-23).
    ///
    /// The first matching provider renders a clone of the request. No match
    /// gives a message body.
    pub fn render(&self, req: &PreviewRequest, cancel: &CancelToken) -> PreviewBody {
        let Some(provider) = self.provider_for(&req.entry, &req.at) else {
            return fallback_body("no preview for this entry");
        };
        provider.render(req.clone(), cancel)
    }
}

/// The key of the preview request in flight (design sections 4 and 8).
#[derive(Debug, Default)]
pub struct PreviewQueue {
    pending: Option<PreviewKey>,
}

impl PreviewQueue {
    /// Request one key.
    ///
    /// A duplicate request returns `false` and keeps the pending key. A new
    /// request stores the key and returns `true`.
    pub fn request(&mut self, key: PreviewKey) -> bool {
        if self.pending.as_ref() == Some(&key) {
            return false;
        }
        self.pending = Some(key);
        true
    }

    /// The pending key.
    pub fn pending(&self) -> Option<&PreviewKey> {
        self.pending.as_ref()
    }

    /// True only when the key is the pending key.
    ///
    /// The caller drops a result with an older key (R-24).
    pub fn accept(&self, key: &PreviewKey) -> bool {
        self.pending.as_ref() == Some(key)
    }

    /// Drop the pending key.
    pub fn clear(&mut self) {
        self.pending = None;
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bower_shared::Scheme;

    use super::*;

    fn at() -> Location {
        Location::from_parts(Scheme::Local, PathBuf::from("/tmp/entry"))
    }

    fn request() -> PreviewRequest {
        PreviewRequest {
            at: at(),
            entry: Entry::file("entry"),
            generation: 1,
        }
    }

    fn key(generation: u64) -> PreviewKey {
        PreviewKey {
            at: at(),
            generation,
            scroll: 0,
        }
    }

    /// A fake provider that answers with one message.
    struct FakeProvider {
        priority: u8,
        label: &'static str,
        matches: bool,
    }

    fn fake(priority: u8, label: &'static str) -> Box<dyn PreviewProvider> {
        Box::new(FakeProvider {
            priority,
            label,
            matches: true,
        })
    }

    fn skipped(priority: u8) -> Box<dyn PreviewProvider> {
        Box::new(FakeProvider {
            priority,
            label: "skipped",
            matches: false,
        })
    }

    impl PreviewProvider for FakeProvider {
        fn priority(&self) -> u8 {
            self.priority
        }

        fn matches(&self, _entry: &Entry, _at: &Location) -> bool {
            self.matches
        }

        fn render(&self, _req: PreviewRequest, _cancel: &CancelToken) -> PreviewBody {
            PreviewBody::Message(self.label.to_string())
        }
    }

    fn body_of(registry: &PreviewRegistry) -> PreviewBody {
        registry.render(&request(), &CancelToken::new())
    }

    fn pending_is(queue: &PreviewQueue, key: &PreviewKey) -> bool {
        queue.pending() == Some(key)
    }

    #[test]
    fn a_lower_priority_number_wins() {
        let registry = PreviewRegistry::new(vec![fake(5, "high number"), fake(1, "low number")]);
        assert_eq!(registry.len(), 2);
        assert!(!registry.is_empty());
        assert_eq!(registry.providers()[0].priority(), 1);
        let found = registry
            .provider_for(&request().entry, &at())
            .expect("one provider matches");
        assert_eq!(found.priority(), 1);
        assert_eq!(
            body_of(&registry),
            PreviewBody::Message("low number".to_string())
        );
    }

    #[test]
    fn an_equal_priority_keeps_the_add_order() {
        let registry = PreviewRegistry::new(vec![fake(1, "first"), fake(1, "second")]);
        assert_eq!(registry.providers()[0].priority(), 1);
        assert_eq!(
            body_of(&registry),
            PreviewBody::Message("first".to_string())
        );
    }

    #[test]
    fn a_provider_with_no_match_is_skipped() {
        let registry = PreviewRegistry::new(vec![skipped(0), fake(1, "the match")]);
        let entry = Entry::file("entry");
        let found = registry
            .provider_for(&entry, &at())
            .expect("one provider matches");
        assert_eq!(found.priority(), 1);
        assert_eq!(
            body_of(&registry),
            PreviewBody::Message("the match".to_string())
        );
    }

    #[test]
    fn a_registry_with_no_match_answers_with_a_message() {
        let registry = PreviewRegistry::new(vec![skipped(0)]);
        let body = body_of(&registry);
        assert!(body.is_message());
        assert_eq!(
            body,
            PreviewBody::Message("no preview for this entry".to_string())
        );

        let empty = PreviewRegistry::new(Vec::new());
        assert!(empty.is_empty());
        assert_eq!(empty.len(), 0);
        assert!(empty.provider_for(&Entry::file("entry"), &at()).is_none());
        assert!(body_of(&empty).is_message());
    }

    #[test]
    fn a_duplicate_request_keeps_the_pending_key() {
        let mut queue = PreviewQueue::default();
        assert!(queue.pending().is_none());

        let first = key(1);
        assert!(queue.request(first.clone()));
        assert!(!queue.request(first.clone()));
        assert!(pending_is(&queue, &first));

        let second = key(2);
        assert!(queue.request(second.clone()));
        assert!(pending_is(&queue, &second));
    }

    #[test]
    fn a_stale_key_drops_its_result() {
        let mut queue = PreviewQueue::default();
        let first = key(1);
        let second = key(2);
        queue.request(first.clone());
        queue.request(second.clone());
        assert!(!queue.accept(&first));
        assert!(queue.accept(&second));
    }

    #[test]
    fn a_clear_drops_the_pending_key() {
        let mut queue = PreviewQueue::default();
        let first = key(1);
        queue.request(first.clone());
        queue.clear();
        assert!(queue.pending().is_none());
        assert!(!queue.accept(&first));
    }
}
